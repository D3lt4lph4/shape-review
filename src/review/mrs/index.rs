//! `index.json`: the list of merge requests that `shape mrs` writes next to their graph files.
//!
//! The format is described in `docs/mr-index.md`.

use crate::graph::summary::{ProjectCounts, ProjectSummary, Summary};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Version of the index format that this program writes.
pub const INDEX_VERSION: u32 = 4;

/// The file name of the index inside the output folder.
pub const INDEX_FILE: &str = "index.json";

/// The list of merge requests of one repository against one target branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Index {
    pub version: u32,
    pub repo: String,
    /// The language the graphs were read as (`java`, `rust`).
    pub lang: String,
    /// The version of the graph file format of every graph listed.
    #[serde(rename = "graphVersion")]
    pub graph_version: u32,
    /// Which methods carry their source in the graphs (`all`, `changed`, `none`). An index
    /// written before graphs carried any source reads as `none`.
    #[serde(default = "no_source")]
    pub source: String,
    pub target: Target,
    /// Written by `shape sync` only: where the merge requests were read from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<PlatformInfo>,
    /// Written by `shape sync` only: the graph of the target's tip, with nothing compared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectInfo>,
    /// Newest head commit first.
    pub mrs: Vec<Mr>,
}

/// The branch the merge requests would be merged into, and its tip when the index was built.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    #[serde(rename = "ref")]
    pub git_ref: String,
    pub commit: String,
}

/// Where the merge requests of an index come from (written by `shape sync`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformInfo {
    /// `github`, `gitlab` or `git`.
    pub kind: String,
    /// The platform's host, when there is a platform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// The project path on the platform (`owner/name`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// How the merge requests were read: `gh`, `glab`, `token`, `file`, or `git` when they are
    /// the unmerged branches.
    pub via: String,
    /// Why there are no merge requests from the platform, when `via` is `git`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// The graph of the target branch's tip (written by `shape sync`): the project as it is, with
/// nothing compared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectInfo {
    /// The graph file, relative to the index: `project.json`.
    pub graph: String,
    /// The full hash of the target's tip.
    pub commit: String,
    /// Committer date of that commit, ISO 8601.
    pub date: String,
    pub summary: ProjectSummary,
    /// The projects of the graph, sorted by id, with their own counts.
    pub projects: Vec<ProjectCounts>,
}

/// One merge request: a branch not yet merged into the target.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Mr {
    /// A name safe in a file name and a URL, unique in the index.
    pub id: String,
    pub branch: String,
    /// The graph file, relative to the index.
    pub graph: String,
    /// The full hash of the merge base of the target and the branch: what the graph compares from.
    pub base: String,
    /// The full hash of the branch tip: what the graph compares to.
    pub head: String,
    /// First line of the head commit's message.
    pub subject: String,
    /// Author of the head commit.
    pub author: String,
    /// Committer date of the head commit, ISO 8601.
    pub date: String,
    /// Commits on the branch that the target does not have.
    pub ahead: usize,
    pub summary: Summary,
    /// From the merge request's pull request, when `gh` could read them (see
    /// [`crate::hosting::platform::gh_pulls`]); kept as they are when the index is rebuilt without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// `open`, `closed` or `merged`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// The pull request's number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u64>,
    /// True for a draft pull request.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub draft: bool,
    /// The branch the pull request would merge into, which the graph compares against.
    #[serde(rename = "baseRef", default, skip_serializing_if = "Option::is_none")]
    pub base_ref: Option<String>,
    /// Written by `shape sync` only: `mr` for a merge request read from the platform, `branch`
    /// for an unmerged branch without one (see `docs/repositories.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The ref the head was read from when it is not the branch itself, such as
    /// `refs/pull/7/head` or `refs/merge-requests/12/head`.
    #[serde(rename = "headRef", default, skip_serializing_if = "Option::is_none")]
    pub head_ref: Option<String>,
    /// Who opened the merge request on the platform.
    #[serde(rename = "openedBy", default, skip_serializing_if = "Option::is_none")]
    pub opened_by: Option<String>,
    /// When the merge request last changed on the platform.
    #[serde(rename = "updatedAt", default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

fn no_source() -> String {
    "none".to_string()
}

/// Reads the index in `dir`, or `None` when there is none or it cannot be read as one (it is
/// then rebuilt from scratch).
pub fn read(dir: &Path) -> Option<Index> {
    let text = std::fs::read_to_string(dir.join(INDEX_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Writes the index into `dir`.
pub fn write(dir: &Path, index: &Index) -> Result<()> {
    let path = dir.join(INDEX_FILE);
    let json = serde_json::to_string_pretty(index).context("could not serialise the index")?;
    std::fs::write(&path, json).with_context(|| format!("could not write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_fields_are_left_out_and_read_back() {
        let mr = Mr {
            id: "epic-8".into(),
            branch: "epic-8".into(),
            graph: "epic-8.json".into(),
            base: "a".repeat(40),
            head: "b".repeat(40),
            subject: "Add it".into(),
            author: "Ann".into(),
            date: "2026-11-28T10:04:00+01:00".into(),
            ahead: 3,
            summary: Summary::default(),
            ..Mr::default()
        };
        let json = serde_json::to_value(&mr).expect("serialises");
        assert!(json.get("title").is_none());
        assert_eq!(json["summary"]["entryPoints"]["touched"], 0);
        let mut later = json.clone();
        later["title"] = "Front end of epic 8".into();
        let read: Mr = serde_json::from_value(later).expect("reads");
        assert_eq!(read.title.as_deref(), Some("Front end of epic 8"));
    }
}
