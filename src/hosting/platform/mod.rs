//! Open merge requests read from a repository's platform: GitHub pull requests or GitLab merge
//! requests, through the platform's command-line tool (`gh`, `glab`) when it is installed, else
//! through its API with a token and `curl`.
//!
//! `shape` has no HTTP library: `gh`, `glab` or `curl` do the talking. A token is only ever read
//! from the environment variable the settings name, and handed to `curl` on its standard input,
//! never on a command line, in a URL or in a log.

pub mod curl;
pub mod gh_pulls;
pub mod github;
pub mod gitlab;

use crate::hosting::proc::{self, Failure};
use crate::hosting::settings::{Platform, PlatformKind};
use anyhow::{bail, Context, Result};
use serde::de::DeserializeOwned;
use std::collections::HashSet;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

/// How long a platform's command-line tool may take for the whole list.
const CLI_LIMIT: Duration = Duration::from_secs(120);

/// How many merge requests one page holds.
pub const PER_PAGE: usize = 100;

/// How many pages are read at most (10,000 merge requests).
const MAX_PAGES: u32 = 100;

/// One open merge request (a GitHub pull request or a GitLab merge request).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeRequest {
    /// The pull request number, or the merge request's `iid`.
    pub number: u64,
    pub title: String,
    /// Its page on the platform.
    pub url: String,
    /// `open` (GitLab's `opened` is written `open` too).
    pub state: String,
    pub draft: bool,
    /// The branch it would merge (in another project when `from_fork`).
    pub head_branch: String,
    /// The branch it would merge into.
    pub base_branch: String,
    /// Who opened it.
    pub author: Option<String>,
    /// When it last changed on the platform.
    pub updated_at: Option<String>,
    /// Its branch lives in another project (a fork): only the platform's own head ref has it.
    pub from_fork: bool,
}

/// The merge requests read, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    pub mrs: Vec<MergeRequest>,
    /// `gh`, `glab`, `token` or `file`.
    pub via: &'static str,
}

/// Reads the open merge requests of `project` on `platform`: from `file` when given (the JSON
/// the platform's API returns, for tests), else with its command-line tool, else with its
/// token. Returns the one line saying why when none of them works.
pub fn read(platform: &Platform, project: &str, file: Option<&Path>) -> Result<Read, String> {
    if let Some(file) = file {
        let text = std::fs::read_to_string(file)
            .map_err(|e| format!("could not read {}: {e}", file.display()))?;
        return map(platform.kind, &text)
            .map(|mrs| Read { mrs, via: "file" })
            .map_err(|e| format!("{e:#}"));
    }
    let Some(host) = platform.effective_host() else {
        return Err(format!("the platform `{}` has no host", platform.name));
    };
    let mut reasons = Vec::new();
    if let (true, Some(cli)) = (platform.cli, platform.kind.cli()) {
        match run_cli(platform.kind, cli, &host, project) {
            Ok(mrs) => return Ok(Read { mrs, via: cli }),
            Err(why) => reasons.push(format!("{cli}: {why}")),
        }
    }
    match token(platform) {
        Ok(Some(token)) => match read_with_token(platform.kind, &host, project, &token) {
            Ok(mrs) => return Ok(Read { mrs, via: "token" }),
            Err(why) => reasons.push(format!("token: {why:#}")),
        },
        Ok(None) if !reasons.is_empty() => reasons.push("no token_env set".to_string()),
        Ok(None) => {}
        Err(why) => reasons.push(why),
    }
    if reasons.is_empty() {
        let why = match platform.kind {
            PlatformKind::Git => "it is plain git, with no merge requests".to_string(),
            _ => "no command-line tool allowed and no token_env set".to_string(),
        };
        return Err(format!("platform `{}`: {why}", platform.name));
    }
    Err(reasons.join("; "))
}

/// The token from the environment variable the platform names: `None` when it names none,
/// an error line (with the variable's name, never its value) when it is not set.
fn token(platform: &Platform) -> Result<Option<String>, String> {
    let Some(variable) = &platform.token_env else {
        return Ok(None);
    };
    match std::env::var(variable) {
        Ok(value) if !value.trim().is_empty() => Ok(Some(value.trim().to_string())),
        _ => Err(format!(
            "token: the environment variable `{variable}` is not set"
        )),
    }
}

/// Runs `gh api` or `glab api` over every page and maps what it prints.
fn run_cli(
    kind: PlatformKind,
    cli: &str,
    host: &str,
    project: &str,
) -> Result<Vec<MergeRequest>, String> {
    let endpoint = match kind {
        PlatformKind::Github => github::endpoint(project),
        PlatformKind::Gitlab => gitlab::endpoint(project),
        PlatformKind::Git => return Err("no command-line tool".to_string()),
    };
    let mut command = Command::new(cli);
    command
        .args(["api", "--hostname", host, "--paginate", "--", &endpoint])
        // Never wait for a question that nobody can answer.
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_PROMPT", "1")
        .env("NO_COLOR", "1");
    let done = match proc::run(command, None, CLI_LIMIT) {
        Ok(done) => done,
        Err(Failure::NotFound) => return Err("not installed".to_string()),
        Err(failure) => return Err(failure.to_string()),
    };
    if !done.status.success() {
        let line = done.error_line(false);
        return Err(format!(
            "failed ({line}); sign in once with `{cli} auth login`"
        ));
    }
    map(kind, &String::from_utf8_lossy(&done.stdout)).map_err(|e| format!("{e:#}"))
}

/// Reads every page from the API with `curl` and the token.
fn read_with_token(
    kind: PlatformKind,
    host: &str,
    project: &str,
    token: &str,
) -> Result<Vec<MergeRequest>> {
    let (base, header) = match kind {
        PlatformKind::Github => (
            github::api_base(host),
            format!("Authorization: Bearer {token}"),
        ),
        PlatformKind::Gitlab => (gitlab::api_base(host), format!("PRIVATE-TOKEN: {token}")),
        PlatformKind::Git => bail!("plain git has no API"),
    };
    let endpoint = match kind {
        PlatformKind::Github => github::endpoint(project),
        _ => gitlab::endpoint(project),
    };
    let headers = [
        header.as_str(),
        "Accept: application/json",
        "User-Agent: shape",
    ];
    let pages = pages(|page| curl::get(&format!("{base}/{endpoint}&page={page}"), &headers))?;
    map(kind, &pages.join("\n"))
}

/// Calls `fetch(1)`, `fetch(2)`, ... until a page holds fewer than [`PER_PAGE`] items, and
/// returns every page's text.
pub fn pages(mut fetch: impl FnMut(u32) -> Result<String>) -> Result<Vec<String>> {
    let mut all = Vec::new();
    for page in 1..=MAX_PAGES {
        let text = fetch(page)?;
        let items: Vec<serde_json::Value> = serde_json::from_str(&text)
            .with_context(|| format!("page {page} of the answer is not a JSON list"))?;
        all.push(text);
        if items.len() < PER_PAGE {
            return Ok(all);
        }
    }
    bail!(
        "more than {} merge requests; stopped reading",
        PER_PAGE as u32 * MAX_PAGES
    )
}

/// Maps the API's JSON (one list, or several pages one after the other as `gh api --paginate`
/// prints them) into merge requests.
pub fn map(kind: PlatformKind, text: &str) -> Result<Vec<MergeRequest>> {
    match kind {
        PlatformKind::Github => Ok(lists::<github::Pull>(text)?
            .into_iter()
            .map(github::Pull::into_mr)
            .collect()),
        PlatformKind::Gitlab => Ok(lists::<gitlab::Mr>(text)?
            .into_iter()
            .map(gitlab::Mr::into_mr)
            .collect()),
        PlatformKind::Git => bail!("plain git has no merge requests"),
    }
}

/// Every item of one or more JSON lists written one after the other.
fn lists<T: DeserializeOwned>(text: &str) -> Result<Vec<T>> {
    let mut items = Vec::new();
    for list in serde_json::Deserializer::from_str(text).into_iter::<Vec<T>>() {
        items.extend(list.context("the answer is not the list of merge requests the API returns")?);
    }
    Ok(items)
}

/// The ref the platform keeps for a merge request's head, fetched into the mirror:
/// `refs/pull/<n>/head` on GitHub, `refs/merge-requests/<iid>/head` on GitLab.
pub fn platform_ref(kind: PlatformKind, number: u64) -> Option<String> {
    match kind {
        PlatformKind::Github => Some(format!("refs/pull/{number}/head")),
        PlatformKind::Gitlab => Some(format!("refs/merge-requests/{number}/head")),
        PlatformKind::Git => None,
    }
}

/// The ref to compare a merge request to, among the refs of the mirror: the platform's own head
/// ref when it was fetched (exactly what the platform shows), else its branch (local, then
/// `origin/`), unless the branch lives in a fork. `None` when none is there.
pub fn head_ref(kind: PlatformKind, mr: &MergeRequest, refs: &HashSet<String>) -> Option<String> {
    if let Some(own) = platform_ref(kind, mr.number).filter(|r| refs.contains(r)) {
        return Some(own);
    }
    if mr.from_fork {
        return None;
    }
    [
        format!("refs/heads/{}", mr.head_branch),
        format!("refs/remotes/origin/{}", mr.head_branch),
    ]
    .into_iter()
    .find(|r| refs.contains(r))
}

/// Percent-encodes a project path for a URL (`group/sub/name` is `group%2Fsub%2Fname`).
pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mr(number: u64, branch: &str, fork: bool) -> MergeRequest {
        MergeRequest {
            number,
            title: "t".into(),
            url: "u".into(),
            state: "open".into(),
            draft: false,
            head_branch: branch.into(),
            base_branch: "main".into(),
            author: None,
            updated_at: None,
            from_fork: fork,
        }
    }

    fn refs(names: &[&str]) -> HashSet<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_platform_ref_is_preferred_then_the_branch() {
        let all = refs(&[
            "refs/pull/7/head",
            "refs/heads/x",
            "refs/remotes/origin/y",
            "refs/merge-requests/3/head",
        ]);
        let gh = PlatformKind::Github;
        assert_eq!(
            head_ref(gh, &mr(7, "x", false), &all).as_deref(),
            Some("refs/pull/7/head")
        );
        assert_eq!(
            head_ref(gh, &mr(8, "x", false), &all).as_deref(),
            Some("refs/heads/x")
        );
        assert_eq!(
            head_ref(gh, &mr(8, "y", false), &all).as_deref(),
            Some("refs/remotes/origin/y")
        );
        assert_eq!(
            head_ref(gh, &mr(8, "x", true), &all),
            None,
            "a fork's branch is not ours"
        );
        let gl = PlatformKind::Gitlab;
        assert_eq!(
            head_ref(gl, &mr(3, "z", true), &all).as_deref(),
            Some("refs/merge-requests/3/head")
        );
        assert_eq!(head_ref(gl, &mr(4, "z", false), &all), None);
    }

    #[test]
    fn pages_are_read_until_a_short_one() {
        let full = format!("[{}]", vec!["{}"; PER_PAGE].join(","));
        let mut asked = Vec::new();
        let got = pages(|page| {
            asked.push(page);
            Ok(if page < 3 {
                full.clone()
            } else {
                "[{}]".to_string()
            })
        })
        .expect("reads");
        assert_eq!(asked, [1, 2, 3]);
        assert_eq!(got.len(), 3);
        let empty = pages(|_| Ok("[]".to_string())).expect("reads");
        assert_eq!(empty.len(), 1);
        assert!(pages(|_| Ok("{\"message\": \"Not Found\"}".to_string())).is_err());
    }

    #[test]
    fn several_pages_in_one_text_are_read() {
        let one = r#"[{"iid": 1, "title": "a", "web_url": "u", "state": "opened", "source_branch": "x", "target_branch": "main"}]"#;
        let mrs = map(PlatformKind::Gitlab, &format!("{one}\n{one}")).expect("maps");
        assert_eq!(mrs.len(), 2);
    }

    #[test]
    fn project_paths_are_encoded() {
        assert_eq!(encode("group/sub/my.name"), "group%2Fsub%2Fmy.name");
    }

    #[test]
    fn a_platform_without_access_says_why() {
        let platform = Platform {
            name: "corp".into(),
            kind: PlatformKind::Gitlab,
            host: Some("gitlab.example.com".into()),
            cli: false,
            token_env: Some("SHAPE_TEST_TOKEN_THAT_IS_NOT_SET".into()),
        };
        let why = read(&platform, "g/r", None).expect_err("no access");
        assert!(why.contains("SHAPE_TEST_TOKEN_THAT_IS_NOT_SET"), "{why}");
        let none = Platform {
            token_env: None,
            ..platform
        };
        assert!(read(&none, "g/r", None)
            .expect_err("no access")
            .contains("no token_env"));
    }
}
