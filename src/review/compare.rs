//! Compares any two commits of a followed repository on request, in its mirror, and keeps the
//! graph in the repository's data folder, under `compare/`.
//!
//! The two refs come from outside, so each is checked first ([`check_ref`]): a branch name of a
//! narrow form, or a commit id of 7 to 40 hex digits. Each is then resolved to a full commit id,
//! a commit and nothing else, and only those ids are handed to git from then on. A branch name is
//! looked up only where `shape sync` finds branches ([`NAMESPACES`]).
//!
//! As `shape sync` does for a branch, the head is compared from its merge base with the base, so
//! that work merged into the base after the head started does not show up as removed. The graph
//! is built with the same builder and options, so that comparing a branch with the target gives
//! the graph sync wrote for it; only the names of the two sides differ (the full commit ids here,
//! the branch names there), so that a kept graph depends on its two commits alone.

use crate::graph::diff::SourceMode;
use crate::graph::tables::TablePaths;
use crate::hosting::git;
use crate::hosting::settings::{check_branch, simple_branch};
use crate::model::{Language, FORMAT_VERSION};
use crate::review::mrs::index;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The folder of the kept comparisons, inside the repository's data folder.
pub const FOLDER: &str = "compare";

/// How many comparisons are kept per repository; the oldest beyond it are removed.
pub const KEEP: usize = 30;

/// Where a branch name is looked up in a mirror, in this order: its branches, then the
/// remote-tracking branches of a local clone, named with their remote (`origin/x`) or without
/// it (`x`). These are the refs `shape sync` lists as branches and resolves its target in.
pub const NAMESPACES: [&str; 3] = ["refs/heads/", "refs/remotes/", "refs/remotes/origin/"];

/// Whether `value` is written as a commit id: 7 to 40 lower-case hex digits.
pub fn is_commit_id(value: &str) -> bool {
    (7..=40).contains(&value.len()) && value.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

/// Whether `value` is a branch name in the form accepted from a page: [`simple_branch`], then
/// [`check_branch`].
fn is_branch_name(value: &str) -> bool {
    simple_branch(value) && check_branch(value).is_ok()
}

/// Refuses a ref that is neither a branch name ([`simple_branch`] and [`check_branch`]) nor a
/// commit id ([`is_commit_id`]). No accepted value starts with `-` or holds `..`, `^`, `~`, `:`,
/// `@`, a space or a control character, so git can never read one as an option or a revision
/// expression. `side` names the ref in the refusal (`base` or `head`).
pub fn check_ref(side: &str, value: &str) -> Result<(), String> {
    if is_commit_id(value) || is_branch_name(value) {
        Ok(())
    } else {
        Err(format!(
            "{side} is not a branch name or a commit id of 7 to 40 hex digits"
        ))
    }
}

/// The full id of the commit `value` names in `mirror`: first as a branch in [`NAMESPACES`],
/// then as a commit id, which must then begin the id found (so that no other ref of the same
/// name is followed). `None` when it names no commit there. `value` must pass [`check_ref`].
pub fn resolve(mirror: &Path, value: &str) -> Option<String> {
    if is_branch_name(value) {
        for namespace in NAMESPACES {
            if let Some(commit) = git::resolve_commit(mirror, &format!("{namespace}{value}")) {
                return Some(commit);
            }
        }
    }
    if is_commit_id(value) {
        return git::resolve_commit(mirror, value).filter(|c| c.starts_with(value));
    }
    None
}

/// The name of a kept comparison: the full ids of the two commits compared, the graph format
/// version and the languages read, such as `<base>-<head>.v4.rust.json`.
pub fn file_name(base: &str, head: &str, langs: &[Language]) -> String {
    format!(
        "{base}-{head}.v{FORMAT_VERSION}.{}.json",
        crate::extract::languages_name(langs)
    )
}

/// Why a comparison is not made.
#[derive(Debug)]
pub enum Refused {
    /// A ref is not of an accepted form; the reason.
    BadRef(String),
    /// The repository has no mirror yet: it was never synced.
    NoMirror,
    /// This ref (`base` or `head`) names no commit in the mirror.
    NoSuchRef(&'static str),
    /// The two commits share no history.
    NoHistory,
    /// Something else went wrong.
    Failed(anyhow::Error),
}

/// One comparison, its refs resolved: what to build and where it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    /// The full id of the merge base of the two commits asked for.
    pub base: String,
    /// The full id of the head commit.
    pub head: String,
    pub langs: Vec<Language>,
    /// The file it is kept in.
    pub file: PathBuf,
}

/// Checks and resolves the refs `base` and `head` of the repository whose mirror is `mirror` and
/// whose data folder is `out_dir`, and says what to build. The languages are `lang` when the
/// settings name one, else those found at the target's tip as sync last recorded it (else at the
/// head), as sync does.
pub fn prepare(
    mirror: &Path,
    out_dir: &Path,
    lang: Option<Language>,
    base: &str,
    head: &str,
) -> Result<Comparison, Refused> {
    check_ref("base", base).map_err(Refused::BadRef)?;
    check_ref("head", head).map_err(Refused::BadRef)?;
    if !mirror.join("HEAD").is_file() {
        return Err(Refused::NoMirror);
    }
    let base = resolve(mirror, base).ok_or(Refused::NoSuchRef("base"))?;
    let head = resolve(mirror, head).ok_or(Refused::NoSuchRef("head"))?;
    let base = git::merge_base(mirror, &base, &head).ok_or(Refused::NoHistory)?;
    let langs = match lang {
        Some(lang) => vec![lang],
        None => {
            let target = index::read(out_dir)
                .map(|i| i.target.commit)
                .filter(|c| is_commit_id(c) && git::resolve_commit(mirror, c).is_some());
            let at = target.as_deref().unwrap_or(&head);
            crate::graph::build::detect_languages(mirror, at).map_err(Refused::Failed)?
        }
    };
    let file = out_dir.join(FOLDER).join(file_name(&base, &head, &langs));
    Ok(Comparison {
        base,
        head,
        langs,
        file,
    })
}

/// The kept graph of `comparison`, if it was built before.
pub fn read_kept(comparison: &Comparison) -> Option<Vec<u8>> {
    std::fs::read(&comparison.file).ok()
}

/// Builds the graph of `comparison` in `mirror`, named after the repository `repo`, with the
/// tables read from `tables`, as sync builds a branch's; keeps it (written to a temporary file,
/// then renamed), removes the oldest kept beyond [`KEEP`], and returns its bytes. When it is
/// kept already, it is read instead.
pub fn compute(
    mirror: &Path,
    repo: &str,
    comparison: &Comparison,
    tables: &TablePaths,
) -> Result<Vec<u8>> {
    if let Some(kept) = read_kept(comparison) {
        return Ok(kept);
    }
    let langs = &comparison.langs;
    let (roles, tables) = tables.load(langs)?;
    let mut graph = crate::graph::build::diff_graph(
        mirror,
        &comparison.base,
        &comparison.head,
        langs,
        &roles,
        &tables,
        SourceMode::Changed,
    )?;
    graph.repo = repo.to_string();
    let json = serde_json::to_string_pretty(&graph).context("could not serialise the graph")?;
    let folder = comparison
        .file
        .parent()
        .context("a kept comparison has a folder")?;
    std::fs::create_dir_all(folder)
        .with_context(|| format!("could not create {}", folder.display()))?;
    keep(&comparison.file, json.as_bytes())?;
    prune(folder, KEEP);
    Ok(json.into_bytes())
}

/// Writes `bytes` to a temporary file beside `file`, then renames it over `file`.
fn keep(file: &Path, bytes: &[u8]) -> Result<()> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let temporary = file.with_extension(format!(
        "json.{}.{}.tmp",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    let done = std::fs::write(&temporary, bytes).and_then(|_| std::fs::rename(&temporary, file));
    if done.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    done.with_context(|| format!("could not write {}", file.display()))
}

/// Removes the oldest kept comparisons of `folder` (the `.json` files, by modification time)
/// beyond the `keep` newest; returns how many were removed.
pub fn prune(folder: &Path, keep: usize) -> usize {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return 0;
    };
    let mut kept: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".json"))
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            let modified = meta.modified().ok()?;
            meta.is_file().then(|| (modified, e.path()))
        })
        .collect();
    if kept.len() <= keep {
        return 0;
    }
    kept.sort();
    let extra = kept.len() - keep;
    kept.iter()
        .take(extra)
        .filter(|(_, path)| std::fs::remove_file(path).is_ok())
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn the_refs_accepted() {
        let full = "0123456789abcdef0123456789abcdef01234567";
        for good in [
            "main",
            "epic-8",
            "feat/x-y_z",
            "release/1.2",
            "_x",
            "HEAD",
            "abc1234",
            full,
            "ABCDEF1",
        ] {
            assert!(check_ref("base", good).is_ok(), "{good:?} should pass");
        }
        let too_long_branch = "a".repeat(256);
        for bad in [
            "",
            "-x",
            "--output=x",
            "-",
            "a..b",
            "main..fix",
            "main...fix",
            "HEAD~1",
            "HEAD^",
            "main^{tree}",
            "x:y",
            ":/text",
            "main@{1}",
            "@{-1}",
            "@",
            "a b",
            " main",
            "main ",
            "a\tb",
            "a\nb",
            "a\u{0}b",
            "a\u{7f}b",
            ".x",
            "/x",
            "x/",
            "a//b",
            "x.lock",
            "x.",
            "a?",
            "a*",
            "a[",
            "a\\b",
            "é",
            &too_long_branch,
        ] {
            let refused = check_ref("head", bad).unwrap_err();
            assert_eq!(
                refused, "head is not a branch name or a commit id of 7 to 40 hex digits",
                "{bad:?}"
            );
        }
        // Hex of the wrong length is a commit id only from 7 to 40 digits.
        assert!(!is_commit_id("abc123"));
        assert!(!is_commit_id(&format!("{full}0")));
        assert!(!is_commit_id("ABCDEF1"));
        assert!(is_commit_id("abc1234"));
    }

    #[test]
    fn the_name_of_a_kept_comparison() {
        let base = "a".repeat(40);
        let head = "b".repeat(40);
        assert_eq!(
            file_name(&base, &head, &[Language::Rust]),
            format!("{base}-{head}.v{FORMAT_VERSION}.rust.json")
        );
        assert_eq!(
            file_name(&base, &head, &[Language::Java, Language::TypeScript]),
            format!("{base}-{head}.v{FORMAT_VERSION}.java+typescript.json")
        );
        let name = file_name(&base, &head, &[Language::Java, Language::TypeScript]);
        assert!(!name.starts_with('.') && !name.contains(['/', '\\', ':', ' ']));
    }

    #[test]
    fn the_oldest_beyond_the_limit_are_removed() {
        let folder =
            std::env::temp_dir().join(format!("shape-compare-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let start = SystemTime::now() - Duration::from_secs(3600);
        for i in 0..5u64 {
            let path = folder.join(format!("{i}.json"));
            std::fs::write(&path, "{}").unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            // Written in an order unlike their names: 3 is the oldest, then 1, 4, 0, 2.
            let age = [3, 1, 4, 0, 2].iter().position(|n| *n == i).unwrap() as u64;
            file.set_modified(start + Duration::from_secs(age * 60))
                .unwrap();
        }
        std::fs::write(folder.join("x.json.1.2.tmp"), "").unwrap();
        assert_eq!(prune(&folder, 10), 0);
        assert_eq!(prune(&folder, 3), 2);
        let mut left: Vec<String> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["0.json", "2.json", "4.json", "x.json.1.2.tmp"]);
        assert_eq!(prune(&folder.join("missing"), 1), 0);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
