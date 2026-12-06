//! Reads a git repository by running the `git` executable.
//!
//! Nothing here touches the working folder: files are read from the object database, so any
//! commit can be inspected without checking it out. Every call is read-only.

use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

/// One file in a commit: its path and the id of its content (the blob hash).
///
/// Two files with the same blob id have identical content, which gives a cheap "did this
/// file change" test without reading the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeEntry {
    pub path: String,
    pub blob: String,
}

/// Lines added and removed in one file, from `git diff --numstat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LineCounts {
    pub added: usize,
    pub removed: usize,
}

/// Runs `git -C <repo> <args...>` and returns its standard output as bytes.
///
/// Returns bytes rather than a `String` because file content is not guaranteed to be UTF-8.
fn run_git(repo: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .context("could not run the `git` executable; is git installed and on PATH?")?;
    if !output.status.success() {
        bail!(
            "`git {}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(output.stdout)
}

/// Refuses a ref that git would read as an option (such as `--output=...`).
fn check_rev(rev: &str) -> Result<()> {
    if rev.is_empty() || rev.starts_with('-') {
        bail!("`{rev}` is not a valid git ref");
    }
    Ok(())
}

/// Lists every file of the commit `rev`, with its blob id.
pub fn list_files(repo: &Path, rev: &str) -> Result<Vec<TreeEntry>> {
    check_rev(rev)?;
    let out = run_git(repo, &["ls-tree", "-r", "-z", rev])
        .with_context(|| format!("could not list the files at `{rev}`"))?;
    Ok(parse_ls_tree(&String::from_utf8_lossy(&out)))
}

/// Parses `git ls-tree -r -z` output: `<mode> <type> <blob>\t<path>` entries ended by NUL.
fn parse_ls_tree(output: &str) -> Vec<TreeEntry> {
    output
        .split('\0')
        .filter_map(|entry| {
            let (meta, path) = entry.split_once('\t')?;
            let mut parts = meta.split(' ');
            let (_mode, kind, blob) = (parts.next()?, parts.next()?, parts.next()?);
            // Submodules show up as `commit` entries; they have no readable content.
            (kind == "blob").then(|| TreeEntry {
                path: path.to_string(),
                blob: blob.to_string(),
            })
        })
        .collect()
}

/// Reads the content of one blob as text (invalid UTF-8 is replaced, not rejected).
pub fn read_blob(repo: &Path, blob: &str) -> Result<String> {
    let bytes = run_git(repo, &["cat-file", "blob", blob])
        .with_context(|| format!("could not read blob {blob}"))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The abbreviated commit hash that `rev` points to.
pub fn short_commit(repo: &Path, rev: &str) -> Result<String> {
    check_rev(rev)?;
    let spec = format!("{rev}^{{commit}}");
    let out = run_git(repo, &["rev-parse", "--verify", "--short", &spec])
        .with_context(|| format!("`{rev}` is not a commit of this repository"))?;
    Ok(String::from_utf8_lossy(&out).trim().to_string())
}

/// Lines added and removed per file between two commits (renames are shown as delete + add).
pub fn numstat(repo: &Path, base: &str, head: &str) -> Result<HashMap<String, LineCounts>> {
    check_rev(base)?;
    check_rev(head)?;
    let out = run_git(
        repo,
        &["diff", "--numstat", "--no-renames", "-z", base, head],
    )
    .with_context(|| format!("could not diff `{base}` and `{head}`"))?;
    Ok(parse_numstat(&String::from_utf8_lossy(&out)))
}

/// A branch of the repository, local or remote-tracking, with the full hash of its tip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    /// The short name: `epic-8` for a local branch, `origin/epic-8` for a remote-tracking one.
    pub name: String,
    /// The remote of a remote-tracking branch (`origin`); `None` for a local branch.
    pub remote: Option<String>,
    /// The full hash of the commit the branch points to.
    pub commit: String,
}

impl Branch {
    /// The name without the remote: `epic-8` for both `epic-8` and `origin/epic-8`.
    pub fn local_name(&self) -> &str {
        match &self.remote {
            Some(remote) => &self.name[remote.len() + 1..],
            None => &self.name,
        }
    }
}

/// Every local and remote-tracking branch, leaving out symbolic refs such as `origin/HEAD`.
pub fn branches(repo: &Path) -> Result<Vec<Branch>> {
    let out = run_git(
        repo,
        &[
            "for-each-ref",
            "--format=%(refname)%00%(objectname)%00%(symref)",
            "refs/heads",
            "refs/remotes",
        ],
    )
    .context("could not list the branches")?;
    Ok(parse_branches(&String::from_utf8_lossy(&out)))
}

/// Parses `for-each-ref` lines of `<full ref name> NUL <hash> NUL <symref target>`.
fn parse_branches(output: &str) -> Vec<Branch> {
    output
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('\0');
            let (refname, commit, symref) = (parts.next()?, parts.next()?, parts.next()?);
            if !symref.is_empty() {
                return None;
            }
            if let Some(name) = refname.strip_prefix("refs/heads/") {
                return Some(Branch {
                    name: name.to_string(),
                    remote: None,
                    commit: commit.to_string(),
                });
            }
            let name = refname.strip_prefix("refs/remotes/")?;
            let (remote, rest) = name.split_once('/')?;
            (rest != "HEAD").then(|| Branch {
                name: name.to_string(),
                remote: Some(remote.to_string()),
                commit: commit.to_string(),
            })
        })
        .collect()
}

/// The full names of every ref of the repository (`refs/heads/main`, `refs/pull/7/head`).
pub fn ref_names(repo: &Path) -> Result<Vec<String>> {
    let out = run_git(repo, &["for-each-ref", "--format=%(refname)"])
        .context("could not list the refs")?;
    Ok(String::from_utf8_lossy(&out)
        .lines()
        .map(str::to_string)
        .collect())
}

/// The full hash of the commit `rev` points to, or `None` when it names no commit.
pub fn resolve_commit(repo: &Path, rev: &str) -> Option<String> {
    check_rev(rev).ok()?;
    let spec = format!("{rev}^{{commit}}");
    let out = run_git(repo, &["rev-parse", "--verify", "--quiet", &spec]).ok()?;
    let hash = String::from_utf8_lossy(&out).trim().to_string();
    (!hash.is_empty()).then_some(hash)
}

/// The branch that `origin/HEAD` points to, without the remote (`main`), if there is one.
pub fn default_branch(repo: &Path) -> Option<String> {
    let out = run_git(
        repo,
        &[
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ],
    )
    .ok()?;
    let name = String::from_utf8_lossy(&out).trim().to_string();
    name.strip_prefix("origin/").map(str::to_string)
}

/// The URL of the remote called `name` (`origin`), if there is one.
pub fn remote_url(repo: &Path, name: &str) -> Option<String> {
    check_rev(name).ok()?;
    let out = run_git(repo, &["remote", "get-url", name]).ok()?;
    let url = String::from_utf8_lossy(&out).trim().to_string();
    (!url.is_empty()).then_some(url)
}

/// The best common ancestor of two commits, or `None` when they share no history.
pub fn merge_base(repo: &Path, a: &str, b: &str) -> Option<String> {
    check_rev(a).ok()?;
    check_rev(b).ok()?;
    let out = run_git(repo, &["merge-base", a, b]).ok()?;
    let hash = String::from_utf8_lossy(&out).trim().to_string();
    (!hash.is_empty()).then_some(hash)
}

/// How many commits `to` has that `from` does not (`git rev-list --count from..to`).
pub fn count_ahead(repo: &Path, from: &str, to: &str) -> Result<usize> {
    check_rev(from)?;
    check_rev(to)?;
    let range = format!("{from}..{to}");
    let out = run_git(repo, &["rev-list", "--count", &range])?;
    String::from_utf8_lossy(&out)
        .trim()
        .parse()
        .with_context(|| format!("could not count the commits of {range}"))
}

/// What a commit says about itself: first line of its message, author and date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitInfo {
    pub subject: String,
    pub author: String,
    /// The committer date, ISO 8601 with its offset (`2026-11-28T10:04:00+01:00`).
    pub date: String,
    /// The committer date in seconds since 1970, for sorting.
    pub timestamp: i64,
}

/// The subject, author name and committer date of one commit.
pub fn commit_info(repo: &Path, commit: &str) -> Result<CommitInfo> {
    check_rev(commit)?;
    let out = run_git(
        repo,
        &["show", "-s", "--format=%s%x00%an%x00%cI%x00%ct", commit],
    )
    .with_context(|| format!("could not read commit {commit}"))?;
    parse_commit_info(&String::from_utf8_lossy(&out))
        .with_context(|| format!("unexpected `git show` output for {commit}"))
}

/// Parses `<subject> NUL <author> NUL <ISO date> NUL <seconds>`.
fn parse_commit_info(output: &str) -> Option<CommitInfo> {
    let mut parts = output.trim_end().split('\0');
    let (subject, author, date, seconds) =
        (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    Some(CommitInfo {
        subject: subject.to_string(),
        author: author.to_string(),
        date: date.to_string(),
        timestamp: seconds.trim().parse().ok()?,
    })
}

/// Parses `git diff --numstat -z` output: `<added>\t<removed>\t<path>` entries ended by NUL.
fn parse_numstat(output: &str) -> HashMap<String, LineCounts> {
    output
        .split('\0')
        .filter_map(|entry| {
            let mut parts = entry.splitn(3, '\t');
            let (added, removed, path) = (parts.next()?, parts.next()?, parts.next()?);
            // Binary files report `-` for both counts; they count as 0.
            let counts = LineCounts {
                added: added.parse().unwrap_or(0),
                removed: removed.parse().unwrap_or(0),
            };
            Some((path.to_string(), counts))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ls_tree_keeps_blobs_only() {
        let raw = "100644 blob aaa111\ta/B.java\x00160000 commit bbb222\tsub\x00100644 blob ccc333\tpom.xml\0";
        let entries = parse_ls_tree(raw);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].path, "a/B.java");
        assert_eq!(entries[0].blob, "aaa111");
        assert_eq!(entries[1].path, "pom.xml");
    }

    #[test]
    fn numstat_reads_counts_and_binary_files() {
        let stats = parse_numstat("3\t1\tsrc/A.java\0-\t-\timg.png\0");
        assert_eq!(
            stats["src/A.java"],
            LineCounts {
                added: 3,
                removed: 1
            }
        );
        assert_eq!(stats["img.png"], LineCounts::default());
    }

    #[test]
    fn branches_leave_out_symbolic_refs() {
        let raw = "refs/heads/epic-8\0aaa\0\nrefs/heads/feat/x\0bbb\0\n\
                   refs/remotes/origin/HEAD\0ccc\0refs/remotes/origin/main\n\
                   refs/remotes/origin/epic-8\0aaa\0\n";
        let branches = parse_branches(raw);
        let names: Vec<_> = branches.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["epic-8", "feat/x", "origin/epic-8"]);
        assert_eq!(branches[2].remote.as_deref(), Some("origin"));
        assert_eq!(branches[2].local_name(), "epic-8");
        assert_eq!(branches[1].local_name(), "feat/x");
    }

    #[test]
    fn commit_info_is_read_from_nul_separated_fields() {
        let info = parse_commit_info(
            "Add a thing\0Ann Smith\x002026-11-28T10:04:00+01:00\x001795000000\n",
        )
        .expect("parses");
        assert_eq!(info.subject, "Add a thing");
        assert_eq!(info.author, "Ann Smith");
        assert_eq!(info.timestamp, 1_795_000_000);
        assert!(parse_commit_info("only one field").is_none());
    }

    #[test]
    fn options_are_not_accepted_as_refs() {
        assert!(check_rev("--output=x").is_err());
        assert!(check_rev("main").is_ok());
    }
}
