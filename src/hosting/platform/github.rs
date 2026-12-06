//! GitHub pull requests, from the REST API's JSON (`gh api` prints the same JSON as `curl`).

use super::{encode, MergeRequest, PER_PAGE};
use serde::Deserialize;

/// The API of a GitHub host: `api.github.com`, or `/api/v3` on GitHub Enterprise.
pub fn api_base(host: &str) -> String {
    if host.eq_ignore_ascii_case("github.com") {
        "https://api.github.com".to_string()
    } else {
        format!("https://{host}/api/v3")
    }
}

/// The open pull requests of `owner/name`, relative to the API, with its query started.
pub fn endpoint(project: &str) -> String {
    let path: Vec<String> = project.split('/').map(encode).collect();
    format!(
        "repos/{}/pulls?state=open&per_page={PER_PAGE}",
        path.join("/")
    )
}

/// One pull request as the API returns it (only what is read).
#[derive(Debug, Deserialize)]
pub struct Pull {
    number: u64,
    title: String,
    html_url: String,
    state: String,
    #[serde(default)]
    draft: bool,
    head: Side,
    base: Side,
    #[serde(default)]
    user: Option<User>,
    #[serde(default)]
    updated_at: Option<String>,
}

/// One end of a pull request: its branch and the repository holding it.
#[derive(Debug, Deserialize)]
struct Side {
    #[serde(rename = "ref")]
    branch: String,
    /// `null` when the fork was deleted.
    #[serde(default)]
    repo: Option<RepoName>,
}

#[derive(Debug, Deserialize)]
struct RepoName {
    full_name: String,
}

#[derive(Debug, Deserialize)]
struct User {
    login: String,
}

impl Pull {
    /// The pull request as a merge request.
    pub fn into_mr(self) -> MergeRequest {
        let from_fork = match (&self.head.repo, &self.base.repo) {
            (Some(head), Some(base)) => !head.full_name.eq_ignore_ascii_case(&base.full_name),
            _ => true,
        };
        MergeRequest {
            number: self.number,
            title: self.title,
            url: self.html_url,
            state: self.state.to_lowercase(),
            draft: self.draft,
            head_branch: self.head.branch,
            base_branch: self.base.branch,
            author: self.user.map(|u| u.login),
            updated_at: self.updated_at,
            from_fork,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::hosting::platform::map;
    use crate::hosting::settings::PlatformKind;

    /// Trimmed from what `GET /repos/{owner}/{repo}/pulls` returns.
    const PULLS: &str = r#"[
      {"number": 2, "title": "Front end", "html_url": "https://github.com/o/r/pull/2",
       "state": "open", "draft": true, "updated_at": "2026-12-01T10:00:00Z",
       "user": {"login": "ann"},
       "head": {"ref": "epic-8", "sha": "aaa", "repo": {"full_name": "o/r"}},
       "base": {"ref": "main", "sha": "bbb", "repo": {"full_name": "o/r"}}},
      {"number": 1, "title": "From a fork", "html_url": "https://github.com/o/r/pull/1",
       "state": "open", "user": null,
       "head": {"ref": "main", "repo": {"full_name": "bob/r"}},
       "base": {"ref": "develop", "repo": {"full_name": "o/r"}}},
      {"number": 3, "title": "Fork gone", "html_url": "https://github.com/o/r/pull/3",
       "state": "open", "head": {"ref": "x", "repo": null}, "base": {"ref": "main", "repo": {"full_name": "o/r"}}}
    ]"#;

    #[test]
    fn pulls_are_mapped() {
        let mrs = map(PlatformKind::Github, PULLS).expect("maps");
        assert_eq!(mrs.len(), 3);
        let first = &mrs[0];
        assert_eq!(
            (first.number, first.draft, first.from_fork),
            (2, true, false)
        );
        assert_eq!(first.head_branch, "epic-8");
        assert_eq!(first.base_branch, "main");
        assert_eq!(first.author.as_deref(), Some("ann"));
        assert_eq!(first.state, "open");
        assert_eq!(first.url, "https://github.com/o/r/pull/2");
        assert!(mrs[1].from_fork && mrs[1].author.is_none());
        assert_eq!(mrs[1].base_branch, "develop");
        assert!(mrs[2].from_fork);
        assert!(map(PlatformKind::Github, r#"{"message": "Bad credentials"}"#).is_err());
    }

    #[test]
    fn hosts_and_endpoints() {
        assert_eq!(super::api_base("github.com"), "https://api.github.com");
        assert_eq!(
            super::api_base("ghe.example.com"),
            "https://ghe.example.com/api/v3"
        );
        assert_eq!(
            super::endpoint("o/r.js"),
            "repos/o/r.js/pulls?state=open&per_page=100"
        );
    }
}
