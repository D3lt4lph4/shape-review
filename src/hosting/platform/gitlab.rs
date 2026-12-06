//! GitLab merge requests, from the REST API's JSON (`glab api` prints the same JSON as `curl`).

use super::{encode, MergeRequest, PER_PAGE};
use serde::Deserialize;

/// The API of a GitLab host (gitlab.com or self-hosted).
pub fn api_base(host: &str) -> String {
    format!("https://{host}/api/v4")
}

/// The open merge requests of a project, relative to the API, with its query started.
pub fn endpoint(project: &str) -> String {
    format!(
        "projects/{}/merge_requests?state=opened&per_page={PER_PAGE}",
        encode(project)
    )
}

/// One merge request as the API returns it (only what is read).
#[derive(Debug, Deserialize)]
pub struct Mr {
    iid: u64,
    title: String,
    web_url: String,
    state: String,
    #[serde(default)]
    draft: bool,
    /// The older name of `draft`.
    #[serde(default)]
    work_in_progress: bool,
    source_branch: String,
    target_branch: String,
    #[serde(default)]
    author: Option<Author>,
    #[serde(default)]
    updated_at: Option<String>,
    #[serde(default)]
    source_project_id: Option<u64>,
    #[serde(default)]
    target_project_id: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct Author {
    name: String,
}

impl Mr {
    /// The GitLab merge request as a merge request of this tool.
    pub fn into_mr(self) -> MergeRequest {
        let from_fork = matches!(
            (self.source_project_id, self.target_project_id),
            (Some(s), Some(t)) if s != t
        );
        let state = if self.state == "opened" {
            "open".to_string()
        } else {
            self.state
        };
        MergeRequest {
            number: self.iid,
            title: self.title,
            url: self.web_url,
            state,
            draft: self.draft || self.work_in_progress,
            head_branch: self.source_branch,
            base_branch: self.target_branch,
            author: self.author.map(|a| a.name),
            updated_at: self.updated_at,
            from_fork,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::hosting::platform::map;
    use crate::hosting::settings::PlatformKind;

    /// Trimmed from what `GET /projects/:id/merge_requests` returns.
    const MRS: &str = r#"[
      {"id": 901, "iid": 12, "project_id": 5, "title": "Draft: Billing export",
       "web_url": "https://gitlab.example.com/team/back/billing/-/merge_requests/12",
       "state": "opened", "draft": true, "work_in_progress": true,
       "source_branch": "feat/export", "target_branch": "develop",
       "source_project_id": 5, "target_project_id": 5,
       "author": {"id": 1, "username": "ann", "name": "Ann Smith"},
       "updated_at": "2026-12-02T09:00:00.000Z"},
      {"id": 902, "iid": 13, "title": "Fix from a fork", "web_url": "https://gitlab.example.com/x/-/merge_requests/13",
       "state": "opened", "work_in_progress": true, "source_branch": "main", "target_branch": "main",
       "source_project_id": 77, "target_project_id": 5, "author": null}
    ]"#;

    #[test]
    fn merge_requests_are_mapped() {
        let mrs = map(PlatformKind::Gitlab, MRS).expect("maps");
        let first = &mrs[0];
        assert_eq!(first.number, 12);
        assert_eq!(first.state, "open");
        assert!(first.draft && !first.from_fork);
        assert_eq!(
            (first.head_branch.as_str(), first.base_branch.as_str()),
            ("feat/export", "develop")
        );
        assert_eq!(first.author.as_deref(), Some("Ann Smith"));
        assert_eq!(
            first.updated_at.as_deref(),
            Some("2026-12-02T09:00:00.000Z")
        );
        let fork = &mrs[1];
        assert!(fork.draft, "work_in_progress counts as draft");
        assert!(fork.from_fork);
        assert!(fork.author.is_none());
    }

    #[test]
    fn hosts_and_endpoints() {
        assert_eq!(
            super::api_base("gitlab.example.com:8443"),
            "https://gitlab.example.com:8443/api/v4"
        );
        assert_eq!(
            super::endpoint("team/back/billing"),
            "projects/team%2Fback%2Fbilling/merge_requests?state=opened&per_page=100"
        );
    }
}
