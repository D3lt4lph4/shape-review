//! `repos.json`: the list of followed repositories that `shape sync` writes for the pages, with
//! how each last sync went. The format is described in `docs/repositories.md`.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Version of the `repos.json` format.
pub const REPOS_VERSION: u32 = 1;

/// The file name, inside the data folder.
pub const REPOS_FILE: &str = "repos.json";

/// Every followed repository.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReposFile {
    pub version: u32,
    /// When the file was last written (UTC, ISO 8601).
    pub updated: String,
    /// In the order of the settings file.
    pub repos: Vec<RepoEntry>,
}

/// One repository and its last sync.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoEntry {
    pub name: String,
    pub enabled: bool,
    /// Its platform, named or found from the URL; `null` for plain git.
    pub platform: Option<PlatformRef>,
    /// Its project path on the platform.
    pub project: Option<String>,
    /// The source, with any password or token in a URL taken out.
    pub source: String,
    /// `url` or `path`.
    pub source_kind: String,
    /// The branch merge requests go into, as last used.
    pub target: Option<String>,
    /// The folder holding its `index.json`, relative to the data folder (its name).
    pub folder: String,
    /// When it was last synced (tried), UTC; `null` when never.
    pub last_sync: Option<String>,
    /// When it last synced without error.
    pub last_ok: Option<String>,
    /// `ok` or `failed`; `null` when never synced.
    pub outcome: Option<String>,
    /// The one line saying why the last sync failed.
    pub error: Option<String>,
    /// How the merge requests were read: `gh`, `glab`, `token`, `file`, or `git` for the
    /// unmerged branches.
    pub via: Option<String>,
    /// Why there are no merge requests from the platform, when `via` is `git`.
    pub note: Option<String>,
    /// How many entries its index lists (merge requests and branches).
    pub open: usize,
    /// How many of them are merge requests read from the platform.
    pub mrs: usize,
    /// How many are unmerged branches without a merge request.
    pub branches: usize,
    /// How many are new or moved since the sync before (0 after a failed sync).
    pub changed: usize,
    /// How many merge requests could not be built in the last sync.
    pub failed: usize,
    /// Class nodes in the project graph of the target branch; left out when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classes: Option<usize>,
    /// Modules in the project graph of the target branch; left out when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modules: Option<usize>,
    /// The map layouts: `ok`, `skipped: <why>` or `failed: <why>`.
    pub layout: Option<String>,
    /// How long the last sync took, in seconds.
    pub seconds: f64,
}

/// A repository's platform, as `repos.json` shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformRef {
    /// The platform's name in the settings, or its host for the built-in github.com / gitlab.com.
    pub name: String,
    /// `github`, `gitlab` or `git`.
    pub kind: String,
    pub host: Option<String>,
}

/// Reads `repos.json` from the data folder; `None` when there is none or it cannot be read.
pub fn read(data: &Path) -> Option<ReposFile> {
    let text = std::fs::read_to_string(data.join(REPOS_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Writes `repos.json` into the data folder (through a temporary file).
pub fn write(data: &Path, file: &ReposFile) -> Result<()> {
    std::fs::create_dir_all(data)
        .with_context(|| format!("could not create {}", data.display()))?;
    let json = serde_json::to_string_pretty(file).context("could not serialise repos.json")?;
    let path = data.join(REPOS_FILE);
    let temporary = data.join(format!("{REPOS_FILE}.tmp"));
    std::fs::write(&temporary, json)
        .with_context(|| format!("could not write {}", temporary.display()))?;
    std::fs::rename(&temporary, &path)
        .with_context(|| format!("could not write {}", path.display()))
}

/// The time now, UTC, as `2026-12-04T10:15:00Z`.
pub fn now() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    utc(seconds)
}

/// Seconds since 1970 as an ISO 8601 UTC time.
fn utc(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    let (y, m, d) = civil(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// The date of a day number counted from 1970-01-01 (H. Hinnant's `civil_from_days`).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_written_in_utc() {
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(utc(1_796_386_500), "2026-12-04T12:15:00Z");
    }

    #[test]
    fn entries_read_back() {
        let file = ReposFile {
            version: REPOS_VERSION,
            updated: "2026-12-04T12:15:00Z".into(),
            repos: vec![RepoEntry {
                name: "btlr".into(),
                folder: "btlr".into(),
                ..RepoEntry::default()
            }],
        };
        let json = serde_json::to_value(&file).expect("serialises");
        assert_eq!(json["repos"][0]["sourceKind"], "");
        assert!(json["repos"][0]["lastSync"].is_null());
        assert!(json["repos"][0].get("classes").is_none());
        let back: ReposFile = serde_json::from_value(json).expect("reads");
        assert_eq!(back, file);
    }
}
