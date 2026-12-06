//! The tool's own bare copy of each repository, `repos/<name>.git` in the home folder: created
//! on first use and fetched into afterwards. The source is only ever read; a local clone is
//! fetched from, never written to.

use crate::hosting::proc;
use crate::hosting::settings::source::Source;
use crate::hosting::settings::PlatformKind;
use anyhow::{bail, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The folder of the mirrors inside the home folder.
pub const MIRRORS: &str = "repos";

/// How long reading a remote's default branch or a clone's `origin` may take.
const SHORT: Duration = Duration::from_secs(30);

/// The mirror of the repository called `name`.
pub fn path(home: &Path, name: &str) -> PathBuf {
    home.join(MIRRORS).join(format!("{name}.git"))
}

/// The refs fetched into the mirror: every branch; for a local clone its remote-tracking
/// branches too (they are often fresher than its local ones); and the platform's merge request
/// heads (`refs/pull/*/head` on GitHub, `refs/merge-requests/*/head` on GitLab; both from a
/// local clone, which may hold either).
pub fn refspecs(source: &Source, kind: Option<PlatformKind>) -> Vec<&'static str> {
    let local = matches!(source, Source::Path(_));
    let mut specs = vec!["+refs/heads/*:refs/heads/*"];
    if local {
        specs.push("+refs/remotes/*:refs/remotes/*");
    }
    if local || kind == Some(PlatformKind::Github) {
        specs.push("+refs/pull/*/head:refs/pull/*/head");
    }
    if local || kind == Some(PlatformKind::Gitlab) {
        specs.push("+refs/merge-requests/*/head:refs/merge-requests/*/head");
    }
    specs
}

/// Creates the mirror when it is not there yet, then fetches `refspecs` from the source,
/// removing refs the source no longer has. Returns whether the mirror was created.
pub fn update(mirror: &Path, source: &Source, refspecs: &[&str], limit: Duration) -> Result<bool> {
    if let Source::Path(folder) = source {
        if !folder.is_dir() {
            bail!("the source folder {} does not exist", folder.display());
        }
    }
    let created = !mirror.join("HEAD").is_file();
    if created {
        std::fs::create_dir_all(mirror)?;
        let at = mirror.display().to_string();
        proc::git(&["init", "--bare", "--quiet", "--", &at], SHORT, &[])?;
    }
    let at = mirror.display().to_string();
    let from = source.git_arg();
    let safe = source.display();
    let mut args = vec![
        "-C",
        &at,
        "fetch",
        "--prune",
        "--no-tags",
        "--quiet",
        "--no-write-fetch-head",
        "--",
        &from,
    ];
    args.extend_from_slice(refspecs);
    proc::git(&args, limit, &[(&from, &safe)])?;
    Ok(created)
}

/// The source's default branch. For a URL, the branch the remote's `HEAD` points to. For a
/// local clone, the branch its `origin/HEAD` points to, else `main`, else `master`, else its
/// checked-out branch (which is often a feature branch, hence last). `None` when it cannot be
/// told.
pub fn default_branch(source: &Source) -> Option<String> {
    let from = source.git_arg();
    let names = [
        "HEAD",
        "refs/remotes/origin/HEAD",
        "refs/heads/main",
        "refs/heads/master",
    ];
    let mut args = vec!["ls-remote", "--symref", "--", from.as_str()];
    args.extend(names);
    let out = proc::git(&args, SHORT, &[]).ok()?;
    parse_default(&out, matches!(source, Source::Path(_)))
}

/// Reads `ls-remote --symref` lines (`ref: refs/heads/main<TAB>HEAD`, `<hash><TAB><ref>`) and
/// picks the default branch in the order [`default_branch`] gives.
fn parse_default(out: &str, local: bool) -> Option<String> {
    let (mut head, mut origin_head) = (None, None);
    let (mut main, mut master) = (false, false);
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("ref: ") {
            let Some((target, name)) = rest.split_once('\t') else {
                continue;
            };
            match name {
                "refs/remotes/origin/HEAD" => {
                    origin_head = target
                        .strip_prefix("refs/remotes/origin/")
                        .map(str::to_string)
                }
                "HEAD" => head = target.strip_prefix("refs/heads/").map(str::to_string),
                _ => {}
            }
        } else if let Some((_, name)) = line.split_once('\t') {
            main |= name == "refs/heads/main";
            master |= name == "refs/heads/master";
        }
    }
    let fallback = || {
        if main {
            Some("main".to_string())
        } else if master {
            Some("master".to_string())
        } else {
            None
        }
    };
    if local {
        origin_head.or_else(fallback).or(head)
    } else {
        head.or_else(fallback)
    }
}

/// The URL of the `origin` remote of a local clone (read, not changed).
pub fn origin_of(source: &Source) -> Option<String> {
    let Source::Path(folder) = source else {
        return None;
    };
    if !folder.is_dir() {
        return None;
    }
    let at = folder.display().to_string();
    let out = proc::git(&["-C", &at, "remote", "get-url", "origin"], SHORT, &[]).ok()?;
    let url = out.trim().to_string();
    (!url.is_empty()).then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_branch_of_a_clone_prefers_origin_head_then_main() {
        let both = "ref: refs/heads/epic-8\tHEAD\nabc\tHEAD\nref: refs/remotes/origin/trunk\trefs/remotes/origin/HEAD\nabc\trefs/remotes/origin/HEAD\nabc\trefs/heads/main\n";
        assert_eq!(parse_default(both, true).as_deref(), Some("trunk"));
        let no_origin = "ref: refs/heads/feat/x\tHEAD\nabc\tHEAD\nabc\trefs/heads/main\n";
        assert_eq!(parse_default(no_origin, true).as_deref(), Some("main"));
        let only_head = "ref: refs/heads/feat/x\tHEAD\nabc\tHEAD\n";
        assert_eq!(parse_default(only_head, true).as_deref(), Some("feat/x"));
        // A remote's HEAD is its default branch.
        assert_eq!(parse_default(no_origin, false).as_deref(), Some("feat/x"));
        assert_eq!(parse_default("abc\tHEAD\n", false), None);
    }

    #[test]
    fn refspecs_follow_the_source_and_platform() {
        let url = Source::parse("git@github.com:o/r.git").expect("valid");
        assert_eq!(
            refspecs(&url, Some(PlatformKind::Github)),
            [
                "+refs/heads/*:refs/heads/*",
                "+refs/pull/*/head:refs/pull/*/head"
            ]
        );
        assert_eq!(refspecs(&url, None), ["+refs/heads/*:refs/heads/*"]);
        let local = Source::parse(r"C:\git\x").expect("valid");
        assert_eq!(refspecs(&local, None).len(), 4);
    }
}
