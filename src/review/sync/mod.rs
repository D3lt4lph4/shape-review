//! `shape sync`: for each followed repository, fetch its mirror, read its platform's open merge
//! requests, build their graphs into the data folder (reusing those that did not move), lay out
//! their maps, and keep how it went in the database, the list the pages start from.
//!
//! One repository failing never stops the others: its last sync result says why. One sync runs
//! at a time, across programs ([`lock`]).
//!
//! The platforms' tokens are read from the database once per sync
//! (`crate::review::state::tokens`) and handed to `crate::hosting::platform::read`; one that
//! cannot be opened becomes a note of each repository on that platform, and the sync goes on
//! without it.

pub mod lock;
pub mod mirror;
pub mod repos_file;

use crate::graph::diff::SourceMode;
use crate::graph::tables::TablePaths;
use crate::hosting::db::Db;
use crate::hosting::platform::{self, Fetch, Read};
use crate::hosting::proc::{self, Failure};
use crate::hosting::secrets::{Key, Secret};
use crate::hosting::settings::resolve::{resolve, Resolved};
use crate::hosting::settings::source::Source;
use crate::hosting::settings::{Repo, Settings};
use crate::model::Language;
use crate::review::mrs::index::{self, Index, PlatformInfo, ProjectInfo, INDEX_VERSION};
use crate::review::mrs::{self, plan, BuiltWith, Outcome, Target, PROJECT_FILE};
use crate::review::state;
use anyhow::{anyhow, Context, Result};
use lock::SyncLock;
use repos_file::{PlatformRef, RepoEntry};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The data folder inside the home folder, where the pages read from.
pub const DATA: &str = "viewer/data";

/// The script that lays out the maps, relative to the home folder or the current folder.
const LAYOUT_SCRIPT: &str = "mockups/build-layouts.mjs";

/// How long laying out one repository's maps may take.
const LAYOUT_LIMIT: Duration = Duration::from_secs(15 * 60);

/// How a sync runs.
#[derive(Debug, Clone)]
pub struct Options {
    /// Lay out the maps with `node` after building.
    pub layout: bool,
    /// How long one fetch may take.
    pub fetch_limit: Duration,
    /// The platform's API JSON to read instead of asking it, per repository name (for tests).
    pub api_json: HashMap<String, PathBuf>,
    /// Where the tables are read from.
    pub tables: TablePaths,
    /// The key that opens the platforms' tokens (the service's, loaded at its start); `None`
    /// reads `<home>/secret.key` when a token is stored, and never creates it.
    pub key: Option<Arc<Key>>,
    /// How a request to a platform's API is made: `crate::hosting::platform::curl::get`, or a
    /// stand-in in tests.
    pub fetch: Fetch,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            layout: true,
            fetch_limit: Duration::from_secs(600),
            api_json: HashMap::new(),
            tables: TablePaths::default(),
            key: None,
            fetch: platform::curl::get,
        }
    }
}

/// What a sync reports as it goes (one JSON object per line with `--json`).
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum Event {
    /// The repositories about to be synced, in order.
    Start { repos: Vec<String> },
    /// A repository starts a step: `fetch`, `list`, `build`, `project` or `layout`. `build` says
    /// how many merge requests it is about to build or reuse.
    Step {
        repo: String,
        step: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        total: Option<usize>,
    },
    /// Something worth knowing about a repository, such as why there are no titles or no
    /// project graph.
    Note { repo: String, message: String },
    /// One merge request was `built`, `reused`, `removed`, `failed`, or has a `note`.
    Mr {
        repo: String,
        outcome: String,
        name: String,
        detail: String,
    },
    /// A repository is done: its last sync result.
    Done(Box<RepoEntry>),
    /// Every repository is done.
    End { ok: usize, failed: usize },
}

impl Event {
    /// The line printed without `--json`.
    pub fn text(&self) -> String {
        match self {
            Event::Start { repos } => format!("syncing {}", repos.join(", ")),
            Event::Step {
                repo,
                step,
                total: Some(total),
            } => format!("{repo}: {step} {total}"),
            Event::Step { repo, step, .. } => format!("{repo}: {step}"),
            Event::Note { repo, message } => format!("{repo}: note: {message}"),
            Event::Mr { outcome, name, detail, .. } => format!("  {outcome:<8}{name}  {detail}"),
            Event::Done(e) if e.outcome.as_deref() == Some("ok") => format!(
                "{}: ok, {} open ({} merge requests, {} branches), {} changed, {} failed, layout {}, {:.1} s",
                e.name,
                e.open,
                e.mrs,
                e.branches,
                e.changed,
                e.failed,
                e.layout.as_deref().unwrap_or("-"),
                e.seconds
            ),
            Event::Done(e) => format!("{}: failed: {}", e.name, e.error.as_deref().unwrap_or("")),
            Event::End { ok, failed } => format!("{ok} synced, {failed} failed"),
        }
    }

    /// The line printed with `--json`: the event as one JSON object.
    pub fn json_line(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// The line a command prints with `--json` when it is refused: `{"ok":false,"error":"..."}`.
pub fn refusal_line(error: &anyhow::Error) -> String {
    serde_json::json!({ "ok": false, "error": format!("{error:#}") }).to_string()
}

/// The exit code of `shape sync`: 1 when it was refused or every repository failed, else 0.
pub fn exit_code(result: &Result<(usize, usize)>) -> i32 {
    match result {
        Ok((ok, failed)) => i32::from(*failed > 0 && *ok == 0),
        Err(_) => 1,
    }
}

/// A whole `shape sync --json` holding `lock`, which it gives back when it returns: syncs
/// `names` and hands `line` each line the command line prints, the refusal line included.
/// Returns the exit code.
pub fn sync_json(
    db: &Db,
    lock: SyncLock,
    home: &Path,
    names: &[String],
    options: &Options,
    line: &mut dyn FnMut(String),
) -> i32 {
    let result = sync_locked(&lock, db, home, names, options, &mut |event| {
        line(event.json_line())
    });
    drop(lock);
    if let Err(error) = &result {
        line(refusal_line(error));
    }
    exit_code(&result)
}

/// The data folder of the home folder.
pub fn data_dir(home: &Path) -> PathBuf {
    home.join(DATA)
}

/// Syncs the repositories called `names` (every enabled one when empty), reporting through
/// `emit`, and returns how many went well and how many failed. Refused at once with
/// [`lock::ALREADY_RUNNING`] while another sync runs, here or in another program.
pub fn sync(
    db: &Db,
    home: &Path,
    names: &[String],
    options: &Options,
    emit: &mut dyn FnMut(&Event),
) -> Result<(usize, usize)> {
    let lock = SyncLock::take(db)?.ok_or_else(|| anyhow!(lock::ALREADY_RUNNING))?;
    sync_locked(&lock, db, home, names, options, emit)
}

/// [`sync`], with the lock of the sync already taken by the caller (the service takes it before
/// it answers). The settings and the last results are read from the database, and each
/// repository's result is written there as soon as it is done.
pub fn sync_locked(
    _lock: &SyncLock,
    db: &Db,
    home: &Path,
    names: &[String],
    options: &Options,
    emit: &mut dyn FnMut(&Event),
) -> Result<(usize, usize)> {
    let settings = state::settings::read(&mut *db.conn()?)?;
    let settings = &settings;
    let chosen: Vec<&Repo> = if names.is_empty() {
        settings.repos.iter().filter(|r| r.enabled).collect()
    } else {
        names
            .iter()
            .map(|n| {
                settings
                    .repo(n)
                    .with_context(|| format!("there is no repository called `{n}`"))
            })
            .collect::<Result<_>>()?
    };
    let tokens = platform_tokens(db, home, options.key.as_deref())?;
    emit(&Event::Start {
        repos: chosen.iter().map(|r| r.name.clone()).collect(),
    });
    let (mut ok, mut failed) = (0, 0);
    for repo in chosen {
        let previous = state::settings::result(&mut *db.conn()?, &repo.name)?;
        let entry = sync_one(home, settings, &tokens, repo, previous, options, emit);
        if entry.outcome.as_deref() == Some("ok") {
            ok += 1;
        } else {
            failed += 1;
        }
        emit(&Event::Done(Box::new(entry.clone())));
        state::settings::write_result(&mut *db.conn()?, &entry)?;
    }
    emit(&Event::End { ok, failed });
    Ok((ok, failed))
}

/// The token of each platform that has one stored, by platform name: opened, or the note to give
/// instead when it cannot be (the key is not the one it was sealed with, the value is damaged, or
/// there is no key).
pub type Tokens = HashMap<String, Result<Secret, String>>;

/// Reads [`Tokens`] from the database, opened with `key`, else with `<home>/secret.key` when a
/// token is stored (never created here: a new key would open nothing).
fn platform_tokens(db: &Db, home: &Path, key: Option<&Key>) -> Result<Tokens> {
    let mut conn = db.conn()?;
    let mut names: Vec<String> = state::tokens::names_set(&mut *conn)?.into_iter().collect();
    names.sort();
    if names.is_empty() {
        return Ok(Tokens::new());
    }
    let loaded;
    let key: Result<&Key, String> = match key {
        Some(key) => Ok(key),
        None => {
            loaded = Key::load(home);
            match &loaded {
                Ok(Some(key)) => Ok(key),
                Ok(None) => Err(format!(
                    "there is no key file {} in the home folder",
                    crate::hosting::secrets::KEY_FILE
                )),
                Err(e) => Err(one_line(e)),
            }
        }
    };
    let mut tokens = Tokens::new();
    for name in names {
        let why = |reason: &str| {
            format!("the stored token of platform `{name}` cannot be read: {reason}")
        };
        let token = match &key {
            Err(reason) => Err(why(reason)),
            Ok(key) => match state::tokens::read(&mut *conn, key, &name)? {
                state::tokens::Token::Set(secret) => Ok(secret),
                state::tokens::Token::Unreadable => Err(why("set it again")),
                // Removed since it was listed.
                state::tokens::Token::None => continue,
            },
        };
        tokens.insert(name, token);
    }
    Ok(tokens)
}

/// Syncs one repository; anything that goes wrong ends up in the entry, not as an error.
fn sync_one(
    home: &Path,
    settings: &Settings,
    tokens: &Tokens,
    repo: &Repo,
    previous: Option<RepoEntry>,
    options: &Options,
    emit: &mut dyn FnMut(&Event),
) -> RepoEntry {
    let started = Instant::now();
    let mut entry = previous.unwrap_or_default();
    entry.name = repo.name.clone();
    entry.folder = repo.name.clone();
    entry.enabled = repo.enabled;
    entry.last_sync = Some(repos_file::now());
    match run(home, settings, tokens, repo, options, &mut entry, emit) {
        Ok(()) => {
            entry.outcome = Some("ok".to_string());
            entry.error = None;
            entry.last_ok = entry.last_sync.clone();
        }
        Err(error) => {
            entry.outcome = Some("failed".to_string());
            entry.error = Some(one_line(&error));
            entry.changed = 0;
            entry.failed = 0;
        }
    }
    entry.seconds = (started.elapsed().as_secs_f64() * 10.0).round() / 10.0;
    entry
}

/// The steps of one sync: fetch, list, build, the project graph, lay out.
fn run(
    home: &Path,
    settings: &Settings,
    tokens: &Tokens,
    repo: &Repo,
    options: &Options,
    entry: &mut RepoEntry,
    emit: &mut dyn FnMut(&Event),
) -> Result<()> {
    let name = repo.name.clone();
    let step = |emit: &mut dyn FnMut(&Event), step: &str, total: Option<usize>| {
        emit(&Event::Step {
            repo: name.clone(),
            step: step.to_string(),
            total,
        })
    };
    let source = Source::parse(&repo.source)?;
    entry.source = source.display();
    entry.source_kind = source.kind().to_string();
    let origin = mirror::origin_of(&source);
    let resolved = resolve(settings, repo, origin.as_deref())?;
    entry.platform = resolved.platform.as_ref().map(|p| PlatformRef {
        name: p.name.clone(),
        kind: p.kind.name().to_string(),
        host: p.effective_host(),
    });
    entry.project = resolved.project.clone();
    let kind = resolved.platform.as_ref().map(|p| p.kind);

    step(emit, "fetch", None);
    let mirror = mirror::path(home, &repo.name);
    mirror::update(
        &mirror,
        &source,
        &mirror::refspecs(&source, kind),
        options.fetch_limit,
    )
    .context("fetch failed")?;
    let target_name = repo
        .target
        .clone()
        .or_else(|| mirror::default_branch(&source))
        .unwrap_or_else(|| "main".to_string());
    let target = mrs::resolve_target(&mirror, Some(&target_name))?;
    entry.target = Some(target.name.clone());

    step(emit, "list", None);
    let token = match resolved.platform.as_ref().and_then(|p| tokens.get(&p.name)) {
        Some(Ok(token)) => Some(token),
        Some(Err(note)) => {
            emit(&Event::Note {
                repo: repo.name.clone(),
                message: note.clone(),
            });
            None
        }
        None => None,
    };
    let file = options.api_json.get(&repo.name);
    let read = read_platform(&resolved, file, token, options.fetch);
    let langs = match repo.lang.as_deref().and_then(Language::from_name) {
        Some(lang) => vec![lang],
        None => crate::graph::build::detect_languages(&mirror, &target.commit)?,
    };
    let (roles, tables) = options.tables.load(&langs)?;
    let built_with = BuiltWith {
        lang: crate::extract::languages_name(&langs),
        source: SourceMode::Changed.name().to_string(),
    };

    let mut failed = 0;
    // Reports one merge request; made twice, so that the `build` step can be emitted between.
    macro_rules! reporter {
        () => {
            |outcome: Outcome, mr: &str, detail: &str| {
                failed += usize::from(outcome == Outcome::Failed);
                emit(&Event::Mr {
                    repo: repo.name.clone(),
                    outcome: outcome.word().to_string(),
                    name: mr.to_string(),
                    detail: detail.to_string(),
                });
            }
        };
    }
    let mut report = reporter!();
    let planned = match (&read, kind) {
        (Ok(read), Some(kind)) => plan::platform_plan(
            &mirror,
            &target,
            kind,
            &read.mrs,
            repo.branches,
            &mut report,
        )?,
        _ => {
            let mut planned = mrs::plan_branches(&mirror, &target, None)?;
            for p in &mut planned {
                p.fields.kind = Some(plan::KIND_BRANCH.to_string());
                p.keep_previous = false;
            }
            planned
        }
    };
    step(emit, "build", Some(planned.len()));
    let out_dir = data_dir(home).join(&repo.name);
    let old = index::read(&out_dir);
    let graph_of = |base: &str, head: &str| {
        let mut graph = crate::graph::build::diff_graph(
            &mirror,
            base,
            head,
            &langs,
            &roles,
            &tables,
            SourceMode::Changed,
        )?;
        graph.repo = repo.name.clone();
        Ok(graph)
    };
    let mut index = mrs::build_planned(
        &mirror,
        &target,
        &built_with,
        planned,
        &out_dir,
        graph_of,
        &mut reporter!(),
    )?;
    index.repo = repo.name.clone();
    index.platform = Some(platform_info(&resolved, &read));

    step(emit, "project", None);
    let project = project_graph(
        &mirror,
        &target,
        &built_with,
        old.as_ref(),
        &out_dir,
        || {
            let mut graph = crate::graph::build::snapshot_graph(
                &mirror,
                &target.commit,
                &langs,
                &roles,
                &tables,
                SourceMode::Changed,
            )?;
            graph.repo = repo.name.clone();
            graph.head.git_ref = target.name.clone();
            Ok(graph)
        },
    );
    match project {
        Ok(project) => index.project = Some(project),
        Err(error) => emit(&Event::Note {
            repo: repo.name.clone(),
            message: format!("no project graph: {}", one_line(&error)),
        }),
    }
    entry.classes = index.project.as_ref().map(|p| p.summary.classes);
    entry.modules = index.project.as_ref().map(|p| p.summary.modules);
    index::write(&out_dir, &index)?;

    entry.via = index.platform.as_ref().map(|p| p.via.clone());
    entry.note = index.platform.as_ref().and_then(|p| p.note.clone());
    if let Some(note) = &entry.note {
        emit(&Event::Note {
            repo: repo.name.clone(),
            message: format!("no merge request titles: {note}"),
        });
    }
    count(entry, old.as_ref(), &index);
    entry.failed = failed;

    step(emit, "layout", None);
    entry.layout = Some(layout(home, &out_dir, options.layout));
    Ok(())
}

/// The graph of the target's tip, `project.json` in `out_dir`, and its block of the index: reused
/// from the old index when it was made for the same commit, by the same index and graph format
/// and the same languages, and its file is still there; built with `graph_of` otherwise.
fn project_graph(
    repo: &Path,
    target: &Target,
    built_with: &BuiltWith,
    old: Option<&Index>,
    out_dir: &Path,
    graph_of: impl FnOnce() -> Result<crate::model::Graph>,
) -> Result<ProjectInfo> {
    let reusable = old
        .filter(|i| {
            i.version == INDEX_VERSION
                && i.graph_version == crate::model::FORMAT_VERSION
                && i.lang == built_with.lang
        })
        .and_then(|i| i.project.as_ref())
        .filter(|p| {
            p.commit == target.commit
                && p.graph == PROJECT_FILE
                && out_dir.join(PROJECT_FILE).is_file()
        });
    if let Some(project) = reusable {
        return Ok(project.clone());
    }
    let graph = graph_of()?;
    mrs::write_graph(&graph, &out_dir.join(PROJECT_FILE))?;
    let (summary, projects) = crate::graph::summary::summarise_project(&graph);
    Ok(ProjectInfo {
        graph: PROJECT_FILE.to_string(),
        commit: target.commit.clone(),
        date: crate::hosting::git::commit_info(repo, &target.commit)?.date,
        summary,
        projects,
    })
}

/// An error and its causes on one line.
fn one_line(error: &anyhow::Error) -> String {
    format!("{error:#}").replace(['\r', '\n'], " ")
}

/// The platform's open merge requests, or why there are none to read.
fn read_platform(
    resolved: &Resolved,
    file: Option<&PathBuf>,
    token: Option<&Secret>,
    fetch: Fetch,
) -> Result<Read, String> {
    let Some(platform) = &resolved.platform else {
        return Err("no platform (plain git, or a host that is not configured)".to_string());
    };
    let Some(project) = &resolved.project else {
        return Err(format!(
            "no project path on `{}`; set one with `shape repo set --project`",
            platform.name
        ));
    };
    platform::read(platform, project, file.map(PathBuf::as_path), token, fetch)
}

/// Where the merge requests of the index come from.
fn platform_info(resolved: &Resolved, read: &Result<Read, String>) -> PlatformInfo {
    let p = resolved.platform.as_ref();
    PlatformInfo {
        kind: p.map_or("git", |p| p.kind.name()).to_string(),
        host: p.and_then(|p| p.effective_host()),
        project: resolved.project.clone(),
        via: match read {
            Ok(read) if p.is_some() => read.via.to_string(),
            _ => "git".to_string(),
        },
        note: read.as_ref().err().cloned(),
    }
}

/// Fills in how many entries the index lists, of each kind, and how many are new or moved
/// since the old index.
fn count(entry: &mut RepoEntry, old: Option<&Index>, new: &Index) {
    let before: HashMap<&str, (&str, &str)> = old
        .map(|i| {
            i.mrs
                .iter()
                .map(|m| (m.id.as_str(), (m.base.as_str(), m.head.as_str())))
                .collect()
        })
        .unwrap_or_default();
    entry.open = new.mrs.len();
    entry.mrs = new
        .mrs
        .iter()
        .filter(|m| m.kind.as_deref() == Some(plan::KIND_MR))
        .count();
    entry.branches = entry.open - entry.mrs;
    entry.changed = new
        .mrs
        .iter()
        .filter(|m| before.get(m.id.as_str()) != Some(&(m.base.as_str(), m.head.as_str())))
        .count();
}

/// Runs the layout script on the folder: `ok`, `skipped: <why>` or `failed: <why>`.
fn layout(home: &Path, out_dir: &Path, wanted: bool) -> String {
    if !wanted {
        return "skipped: --no-layout".to_string();
    }
    let Some(script) = [home.join(LAYOUT_SCRIPT), PathBuf::from(LAYOUT_SCRIPT)]
        .into_iter()
        .find(|p| p.is_file())
    else {
        return format!("skipped: {LAYOUT_SCRIPT} not found");
    };
    let mut command = Command::new("node");
    command.arg(&script).arg(out_dir);
    match proc::run(command, None, LAYOUT_LIMIT) {
        Err(Failure::NotFound) => "skipped: node is not installed".to_string(),
        Err(failure) => format!("failed: node {failure}"),
        Ok(done) if !done.status.success() => {
            let text = String::from_utf8_lossy(&done.stderr);
            let line = text
                .lines()
                .find(|l| l.contains("Error"))
                .or_else(|| text.lines().find(|l| !l.trim().is_empty()))
                .unwrap_or("node failed");
            format!("failed: {}", line.trim())
        }
        Ok(_) => "ok".to_string(),
    }
}

/// Removes the mirror and the data folder of the repository called `name`: only
/// `repos/<name>.git` and `viewer/data/<name>/` inside the home folder.
pub fn purge(home: &Path, name: &str) -> Result<Vec<PathBuf>> {
    crate::hosting::settings::check_name(name)?;
    let mut removed = Vec::new();
    for path in [mirror::path(home, name), data_dir(home).join(name)] {
        if path.is_dir() {
            std::fs::remove_dir_all(&path)
                .with_context(|| format!("could not remove {}", path.display()))?;
            removed.push(path);
        }
    }
    Ok(removed)
}
