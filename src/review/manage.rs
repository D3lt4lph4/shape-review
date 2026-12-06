//! Adding, changing, removing and listing the platforms and the repositories in the settings,
//! which the database keeps. Each change is one transaction of
//! `crate::review::state::settings::change`, so that changes made together by the service and
//! the command line are all kept. Each operation returns a [`Reply`], the result as plain text and
//! as JSON (described in `docs/repositories.md`), and leaves the printing to its caller.

use crate::hosting::db::Db;
use crate::hosting::proc;
use crate::hosting::secrets::Key;
use crate::hosting::settings::resolve::resolve;
use crate::hosting::settings::source::Source;
use crate::hosting::settings::{Platform, Repo, Settings};
use crate::review::state;
use crate::review::sync::{self, mirror};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

/// What an operation did: as plain text, and as JSON.
pub struct Reply {
    /// The fields of the JSON answer.
    pub json: Value,
    /// The line or lines to show a reader.
    pub text: String,
}

/// The fields of a repository to set; a field left out keeps its value.
#[derive(Debug, Clone, Default)]
pub struct RepoFields {
    /// A clone URL (ssh://..., git@host:path, https://...) or the path of a clone on this
    /// computer.
    pub source: Option<String>,
    /// The name of its platform.
    pub platform: Option<String>,
    /// Its path on the platform, `owner/name` or `group/subgroup/name`.
    pub project: Option<String>,
    /// The branch merge requests go into.
    pub target: Option<String>,
    /// The only language to read.
    pub lang: Option<String>,
    /// Whether unmerged branches without a merge request are listed too.
    pub branches: Option<bool>,
    /// Whether `shape sync` without names syncs it.
    pub enabled: Option<bool>,
}

/// A field of a repository that can go back to its default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clearable {
    /// The platform, found again from the source's host.
    Platform,
    /// The project, found again from the source's path.
    Project,
    /// The target, the source's default branch again.
    Target,
    /// The language, every language found again.
    Lang,
}

impl Clearable {
    /// Reads a field as typed: `platform`, `project`, `target` or `lang`.
    pub fn from_name(name: &str) -> Option<Clearable> {
        match name {
            "platform" => Some(Clearable::Platform),
            "project" => Some(Clearable::Project),
            "target" => Some(Clearable::Target),
            "lang" => Some(Clearable::Lang),
            _ => None,
        }
    }
}

/// Adds a platform, or replaces the one with the same name when `replace` is set. A token
/// belongs to the host it was issued for: replacing a platform by one of another kind or host
/// removes its token, and the reply says so (`tokenCleared`). A token kept is checked against
/// `key` (see [`platform_json`]).
pub fn add_platform(
    db: &Db,
    key: Option<&Key>,
    platform: Platform,
    replace: bool,
) -> Result<Reply> {
    let (_, put) = state::settings::put_platform(db, platform.clone(), replace)?;
    let mut text = format!("platform {} saved", platform.name);
    if put.cleared {
        text.push_str("; its token was removed, as it was set for another kind or host");
    }
    let readable = !put.token_set
        || !state::tokens::unreadable(&mut *db.conn()?, key)?.contains(&platform.name);
    Ok(Reply {
        text,
        json: json!({
            "platform": platform_json(&platform, put.token_set, readable, false),
            "tokenCleared": put.cleared,
        }),
    })
}

/// Removes a platform that no repository names, and its token with it.
pub fn remove_platform(db: &Db, name: &str) -> Result<Reply> {
    let mut removed = None;
    edit(db, |s| {
        removed = Some(s.remove_platform(name)?);
        Ok(())
    })
    .and_then(|_| removed.context("just removed"))
    .map(|p| Reply {
        text: format!("platform {} removed", p.name),
        json: json!({ "platform": platform_json(&p, false, true, false) }),
    })
}

/// Lists the platforms, with whether each one's command-line tool is installed, whether it has
/// a token, and whether that token opens with `key` (see [`platform_json`]).
pub fn list_platforms(db: &Db, key: Option<&Key>) -> Result<Reply> {
    let mut conn = db.conn()?;
    let settings = state::settings::read(&mut *conn)?;
    let set = state::tokens::names_set(&mut *conn)?;
    let unreadable = state::tokens::unreadable(&mut *conn, key)?;
    drop(conn);
    let items: Vec<Value> = settings
        .platforms
        .iter()
        .map(|p| {
            let readable = !unreadable.contains(&p.name);
            platform_json(p, set.contains(&p.name), readable, true)
        })
        .collect();
    let text = settings
        .platforms
        .iter()
        .zip(&items)
        .map(|(p, j)| {
            format!(
                "{}  {} {}  cli: {}  token: {}",
                p.name,
                p.kind.name(),
                p.effective_host().unwrap_or_default(),
                if !p.cli {
                    "off"
                } else if j["cliInstalled"] == true {
                    "installed"
                } else {
                    "not installed"
                },
                match (&j["tokenSet"], &j["tokenReadable"]) {
                    (Value::Bool(true), Value::Bool(false)) => "set, unreadable",
                    (Value::Bool(true), _) => "set",
                    _ => "none",
                }
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Reply {
        text: if text.is_empty() {
            "no platforms".to_string()
        } else {
            text
        },
        json: json!({ "platforms": items }),
    })
}

/// Seals `value` with `key` as the token of the platform called `name`
/// (`crate::review::state::tokens::set`), and replies with the platform as the listing shows it.
pub fn set_token(db: &Db, key: &Key, name: &str, value: &str) -> Result<Reply> {
    state::tokens::set(db, key, name, value)?;
    Ok(Reply {
        text: format!("token of platform {name} set"),
        json: json!({ "platform": listed_platform(db, Some(key), name)? }),
    })
}

/// Removes the token of the platform called `name`, and replies with the platform as the listing
/// shows it.
pub fn remove_token(db: &Db, name: &str) -> Result<Reply> {
    let removed = state::tokens::remove(db, name)?;
    Ok(Reply {
        text: if removed {
            format!("token of platform {name} removed")
        } else {
            format!("platform {name} had no token")
        },
        json: json!({ "platform": listed_platform(db, None, name)? }),
    })
}

/// The platform called `name` as [`list_platforms`] shows it, its token checked against `key`.
fn listed_platform(db: &Db, key: Option<&Key>, name: &str) -> Result<Value> {
    let mut conn = db.conn()?;
    let settings = state::settings::read(&mut *conn)?;
    let platform = settings
        .platform(name)
        .with_context(|| format!("there is no platform called `{name}`"))?;
    let set = state::tokens::is_set(&mut *conn, name)?;
    let readable = !set || !state::tokens::unreadable(&mut *conn, key)?.contains(name);
    drop(conn);
    Ok(platform_json(platform, set, readable, true))
}

/// A platform as JSON, with whether it has a token stored (`tokenSet`; the token itself is never
/// read out). When one is stored but cannot be opened with the key at hand (`token_readable`
/// false: the key was lost and a new one made, or there is none), also `"tokenReadable": false`;
/// the field is left out otherwise. With `probe`, also whether its command-line tool is
/// installed.
pub fn platform_json(p: &Platform, token_set: bool, token_readable: bool, probe: bool) -> Value {
    let mut value = json!({
        "name": p.name,
        "kind": p.kind.name(),
        "host": p.effective_host(),
        "cli": p.cli,
        "tokenSet": token_set,
    });
    if token_set && !token_readable {
        value["tokenReadable"] = json!(false);
    }
    if probe {
        value["cliInstalled"] = json!(p.kind.cli().is_some_and(cli_installed));
    }
    value
}

/// True when `<cli> --version` runs.
fn cli_installed(cli: &str) -> bool {
    let mut command = Command::new(cli);
    command.arg("--version");
    proc::run(command, None, Duration::from_secs(10)).is_ok_and(|d| d.status.success())
}

/// Adds a repository to follow; `fields` must give its source.
pub fn add_repo(
    db: &Db,
    home: &Path,
    name: String,
    fields: RepoFields,
    enabled: bool,
) -> Result<Reply> {
    let Some(source) = fields.source.clone() else {
        bail!("--source is needed: a clone URL or the path of a local clone");
    };
    let mut repo = Repo {
        name,
        source,
        platform: None,
        project: None,
        target: None,
        lang: None,
        branches: true,
        enabled,
    };
    apply(&mut repo, fields, &[])?;
    let settings = edit(db, |s| s.add_repo(repo.clone()))?;
    Ok(Reply {
        text: format!("repository {} added", repo.name),
        json: json!({ "repo": repo_json(home, &settings, &repo) }),
    })
}

/// Changes a repository: sets the fields given, then puts those in `clear` back to their
/// default.
pub fn set_repo(
    db: &Db,
    home: &Path,
    name: &str,
    fields: RepoFields,
    clear: &[Clearable],
) -> Result<Reply> {
    edit_repo(db, home, name, |r| apply(r, fields, clear), "changed")
}

/// Enables a repository (synced by `shape sync` without names) or disables it.
pub fn set_enabled(db: &Db, home: &Path, name: &str, enabled: bool) -> Result<Reply> {
    edit_repo(
        db,
        home,
        name,
        |r| {
            r.enabled = enabled;
            Ok(())
        },
        if enabled { "enabled" } else { "disabled" },
    )
}

/// Sets the fields given (and clears those named) on a repository, checking the source.
pub fn apply(repo: &mut Repo, fields: RepoFields, clear: &[Clearable]) -> Result<()> {
    if let Some(source) = fields.source {
        repo.source = local_or_url(&source)?;
    }
    if let Some(platform) = fields.platform {
        repo.platform = Some(platform);
    }
    if let Some(project) = fields.project {
        repo.project = Some(project);
    }
    if let Some(target) = fields.target {
        repo.target = Some(target);
    }
    if let Some(lang) = fields.lang {
        repo.lang = Some(lang);
    }
    if let Some(branches) = fields.branches {
        repo.branches = branches;
    }
    if let Some(enabled) = fields.enabled {
        repo.enabled = enabled;
    }
    for field in clear {
        match field {
            Clearable::Platform => repo.platform = None,
            Clearable::Project => repo.project = None,
            Clearable::Target => repo.target = None,
            Clearable::Lang => repo.lang = None,
        }
    }
    Ok(())
}

/// A source as given: a URL as it is; a folder made absolute, which must exist.
pub fn local_or_url(text: &str) -> Result<String> {
    source_check(text)?;
    let as_path = Path::new(text);
    if !text.contains("://") && !text.contains('@') && as_path.is_dir() {
        let absolute = std::path::absolute(as_path).context("could not make the path absolute")?;
        return Ok(absolute.display().to_string());
    }
    if let Source::Path(path) = Source::parse(text)? {
        if !path.is_dir() {
            bail!("the folder {} does not exist", path.display());
        }
    }
    Ok(text.to_string())
}

/// The checks every source passes before anything else (no option, no control character).
pub fn source_check(text: &str) -> Result<()> {
    crate::hosting::settings::source::check_plain(text, "source")
}

/// Changes one repository with `change` and answers with `repository <name> <done>`.
fn edit_repo(
    db: &Db,
    home: &Path,
    name: &str,
    change: impl FnOnce(&mut Repo) -> Result<()>,
    done: &str,
) -> Result<Reply> {
    let mut change = Some(change);
    let settings = edit(db, |s| {
        let repo = s.repo_mut(name)?;
        let mut copy = repo.clone();
        (change.take().expect("called once"))(&mut copy)?;
        *repo = copy;
        Ok(())
    })?;
    let repo = settings.repo(name).context("just changed")?;
    Ok(Reply {
        text: format!("repository {name} {done}"),
        json: json!({ "repo": repo_json(home, &settings, repo) }),
    })
}

/// Stops following a repository; with `purge`, also deletes its mirror, its data folder and the
/// reader's marks of it (`crate::review::state::marks`), which are kept otherwise.
pub fn remove_repo(db: &Db, home: &Path, name: &str, purge: bool) -> Result<Reply> {
    let mut removed_repo = None;
    let settings = edit(db, |s| {
        removed_repo = Some(s.remove_repo(name)?);
        Ok(())
    })?;
    let repo = removed_repo.context("just removed")?;
    let removed: Vec<String> = if purge {
        state::marks::remove_repo(&mut *db.conn()?, name)?;
        sync::purge(home, name)?
            .iter()
            .map(|p| p.display().to_string())
            .collect()
    } else {
        Vec::new()
    };
    let kept = if purge {
        String::new()
    } else {
        format!(
            "; its mirror {} and data {} are kept (--purge deletes them)",
            mirror::path(home, name).display(),
            sync::data_dir(home).join(name).display()
        )
    };
    Ok(Reply {
        text: format!("repository {name} removed{kept}"),
        json: json!({ "repo": repo_json(home, &settings, &repo), "removed": removed }),
    })
}

/// Lists the repositories, with their platform and project worked out.
pub fn list_repos(db: &Db, home: &Path) -> Result<Reply> {
    let settings = state::settings::read(&mut *db.conn()?)?;
    let items: Vec<Value> = settings
        .repos
        .iter()
        .map(|r| repo_json(home, &settings, r))
        .collect();
    let text = items
        .iter()
        .map(|r| {
            format!(
                "{}{}  {}  platform: {}  project: {}  target: {}",
                r["name"].as_str().unwrap_or(""),
                if r["enabled"] == true {
                    ""
                } else {
                    " (disabled)"
                },
                r["source"].as_str().unwrap_or(""),
                r["resolved"]["platform"]["name"]
                    .as_str()
                    .unwrap_or("none (git)"),
                r["resolved"]["project"].as_str().unwrap_or("-"),
                r["target"].as_str().unwrap_or("default"),
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Reply {
        text: if text.is_empty() {
            "no repositories".to_string()
        } else {
            text
        },
        json: json!({ "home": absolute(home), "repos": items }),
    })
}

/// A repository as JSON: its settings, then what they resolve to, and where its files are.
pub fn repo_json(home: &Path, settings: &Settings, repo: &Repo) -> Value {
    let source = Source::parse(&repo.source).ok();
    let origin = source.as_ref().and_then(mirror::origin_of);
    let resolved = resolve(settings, repo, origin.as_deref()).ok();
    let mirror = mirror::path(home, &repo.name);
    json!({
        "name": repo.name,
        "source": source.as_ref().map_or_else(|| repo.source.clone(), Source::display),
        "sourceKind": source.as_ref().map(Source::kind),
        "platform": repo.platform,
        "project": repo.project,
        "target": repo.target,
        "lang": repo.lang,
        "branches": repo.branches,
        "enabled": repo.enabled,
        "resolved": {
            "platform": resolved.as_ref().and_then(|r| r.platform.as_ref()).map(|p| json!({
                "name": p.name, "kind": p.kind.name(), "host": p.effective_host(),
            })),
            "platformInferred": resolved.as_ref().is_some_and(|r| r.platform_inferred),
            "project": resolved.as_ref().and_then(|r| r.project.clone()),
        },
        "mirror": format!("{}/{}.git", mirror::MIRRORS, repo.name),
        "mirrorExists": mirror.join("HEAD").is_file(),
        "folder": repo.name,
    })
}

/// Changes the settings in one transaction: takes the settings lock, reads them, applies
/// `change`, checks them and writes them back (`crate::review::state::settings::change`).
/// Returns the settings as written; nothing is written when the change is refused.
pub fn edit<T>(db: &Db, change: impl FnOnce(&mut Settings) -> Result<T>) -> Result<Settings> {
    state::settings::change(db, change).map(|(settings, _)| settings)
}

/// The home folder as an absolute path, for showing.
fn absolute(home: &Path) -> String {
    std::path::absolute(home)
        .unwrap_or_else(|_| home.to_path_buf())
        .display()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> Repo {
        Repo {
            name: "alpha".to_string(),
            source: "https://example.com/a.git".to_string(),
            platform: Some("lab".to_string()),
            project: Some("team/alpha".to_string()),
            target: Some("main".to_string()),
            lang: Some("rust".to_string()),
            branches: true,
            enabled: true,
        }
    }

    #[test]
    fn apply_sets_then_clears() {
        let mut r = repo();
        let fields = RepoFields {
            target: Some("dev".to_string()),
            branches: Some(false),
            ..RepoFields::default()
        };
        apply(&mut r, fields, &[Clearable::Target, Clearable::Lang]).expect("applies");
        assert_eq!(r.target, None);
        assert_eq!(r.lang, None);
        assert_eq!(r.project.as_deref(), Some("team/alpha"));
        assert!(!r.branches);
    }

    #[test]
    fn a_source_that_looks_like_an_option_is_refused() {
        assert!(local_or_url("-uhelp").is_err());
        assert_eq!(
            local_or_url("https://example.com/a.git").expect("a URL"),
            "https://example.com/a.git"
        );
    }

    #[test]
    fn clearable_fields_read_as_typed() {
        assert_eq!(Clearable::from_name("lang"), Some(Clearable::Lang));
        assert_eq!(Clearable::from_name("source"), None);
    }
}
