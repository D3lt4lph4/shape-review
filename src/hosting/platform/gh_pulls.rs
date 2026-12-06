//! Real pull requests, read with the GitHub command-line tool `gh` when it is there.
//!
//! `shape` never talks to GitHub itself (no HTTP library, no token of its own): it runs
//! `gh pr list` read-only, with the reviewed repository as working directory and the GitHub
//! repository named explicitly, and reads the JSON it prints. When `gh` is missing or not
//! signed in, the merge requests are built exactly as without it.

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The fields asked of `gh pr list --json`.
const FIELDS: &str = "number,title,url,state,isDraft,headRefName,baseRefName,author,updatedAt";

/// How many open pull requests are read at most.
const LIMIT: &str = "500";

/// Where the pull requests come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// Ask `gh` (the default).
    Gh,
    /// Read the JSON `gh pr list --json ...` would print from a file (for tests).
    File(PathBuf),
    /// Do not look for pull requests (`--no-github`).
    Off,
}

/// One open pull request, as `gh pr list --json` describes it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub url: String,
    /// `OPEN`, `CLOSED` or `MERGED`.
    pub state: String,
    #[serde(default)]
    pub is_draft: bool,
    /// The branch it would merge.
    pub head_ref_name: String,
    /// The branch it would merge into.
    pub base_ref_name: String,
    #[serde(default)]
    pub author: Option<Author>,
}

/// Who opened a pull request.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Author {
    pub login: String,
}

/// The pull requests to match merge requests with, or why there are none: a line to print.
pub fn pull_requests(
    repo: &Path,
    source: &Source,
) -> std::result::Result<Vec<PullRequest>, String> {
    match source {
        Source::Off => Ok(Vec::new()),
        Source::File(path) => std::fs::read_to_string(path)
            .map_err(|e| format!("could not read {}: {e}", path.display()))
            .and_then(|text| parse(&text).map_err(|e| format!("{e:#}"))),
        Source::Gh => {
            let Some(url) = crate::hosting::git::remote_url(repo, "origin") else {
                return Err("the repository has no `origin` remote".to_string());
            };
            let Some(slug) = github_slug(&url) else {
                return Err(format!("`origin` ({url}) is not on github.com"));
            };
            run_gh("gh", repo, &slug)
                .and_then(|text| parse(&text))
                .map_err(|e| format!("{e:#}"))
        }
    }
}

/// Runs `<program> pr list` for the GitHub repository `slug` (`owner/name`), with `repo` as
/// working directory, and returns what it prints.
fn run_gh(program: &str, repo: &Path, slug: &str) -> Result<String> {
    let output = Command::new(program)
        .current_dir(repo)
        .args(["pr", "list", "--repo", slug, "--state", "open"])
        .args(["--limit", LIMIT, "--json", FIELDS])
        // Never wait for a question that nobody can answer.
        .env("GH_PROMPT_DISABLED", "1")
        .output();
    let output = match output {
        Ok(output) => output,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            bail!("the GitHub CLI `gh` is not installed (see docs/mr-index.md)")
        }
        Err(e) => return Err(e).context("could not run `gh`"),
    };
    if !output.status.success() {
        let why = String::from_utf8_lossy(&output.stderr);
        let first = why
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim();
        bail!("`gh pr list` failed ({first}); run `gh auth login` once");
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Reads the JSON array `gh pr list --json` prints.
pub fn parse(text: &str) -> Result<Vec<PullRequest>> {
    serde_json::from_str(text).context("the pull request list is not the JSON `gh` prints")
}

/// `owner/name` of a GitHub remote URL: `https://github.com/o/r(.git)`, `git@github.com:o/r.git`
/// or `ssh://git@github.com/o/r.git`. `None` for a remote elsewhere.
pub fn github_slug(url: &str) -> Option<String> {
    let url = url.trim();
    let rest = [
        "https://github.com/",
        "http://github.com/",
        "ssh://git@github.com/",
        "git@github.com:",
    ]
    .iter()
    .find_map(|prefix| url.strip_prefix(prefix))?;
    let rest = rest.trim_end_matches('/');
    let rest = rest.strip_suffix(".git").unwrap_or(rest);
    let mut parts = rest.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    (!owner.is_empty() && !name.is_empty() && parts.next().is_none())
        .then(|| format!("{owner}/{name}"))
}

/// The open pull request whose head is the branch `local_name` (a branch name without its
/// remote), the most recent one when there are several.
pub fn for_branch<'p>(prs: &'p [PullRequest], local_name: &str) -> Option<&'p PullRequest> {
    prs.iter()
        .filter(|pr| pr.head_ref_name == local_name)
        .max_by_key(|pr| pr.number)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"[
      {"number": 12, "title": "Front end of epic 8", "url": "https://github.com/o/r/pull/12",
       "state": "OPEN", "isDraft": false, "headRefName": "epic-8", "baseRefName": "main",
       "author": {"login": "ann"}, "updatedAt": "2026-11-28T10:04:00Z"},
      {"number": 15, "title": "Second try", "url": "https://github.com/o/r/pull/15",
       "state": "OPEN", "isDraft": true, "headRefName": "epic-8", "baseRefName": "develop",
       "author": {"login": "bob"}, "updatedAt": "2026-11-29T10:04:00Z"},
      {"number": 3, "title": "Docs", "url": "https://github.com/o/r/pull/3", "state": "OPEN",
       "isDraft": false, "headRefName": "feat/docs", "baseRefName": "main", "author": null,
       "updatedAt": "2026-10-01T00:00:00Z"}
    ]"#;

    #[test]
    fn the_list_is_read_and_matched_by_head_branch() {
        let prs = parse(LIST).expect("valid");
        assert_eq!(prs.len(), 3);
        let pr = for_branch(&prs, "epic-8").expect("matched");
        assert_eq!((pr.number, pr.is_draft), (15, true));
        assert_eq!(pr.base_ref_name, "develop");
        assert_eq!(pr.author.as_ref().map(|a| a.login.as_str()), Some("bob"));
        assert_eq!(for_branch(&prs, "feat/docs").map(|p| p.number), Some(3));
        assert!(for_branch(&prs, "other").is_none());
        assert!(parse("{\"not\": \"a list\"}").is_err());
    }

    #[test]
    fn github_remotes_give_owner_and_name() {
        assert_eq!(
            github_slug("git@github.com:o/r.git").as_deref(),
            Some("o/r")
        );
        assert_eq!(
            github_slug("https://github.com/o/r").as_deref(),
            Some("o/r")
        );
        assert_eq!(
            github_slug("https://github.com/o/r.git/").as_deref(),
            Some("o/r")
        );
        assert_eq!(
            github_slug("ssh://git@github.com/o/r.git").as_deref(),
            Some("o/r")
        );
        assert_eq!(github_slug("https://gitlab.com/o/r.git"), None);
        assert_eq!(github_slug("https://github.com/o"), None);
    }

    #[test]
    fn a_missing_gh_says_so() {
        let err = run_gh("gh-that-is-not-installed", Path::new("."), "o/r").expect_err("missing");
        assert!(format!("{err:#}").contains("not installed"), "{err:#}");
    }
}
