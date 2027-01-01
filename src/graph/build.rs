//! Builds a graph: reads the code at one commit or two, compares, then runs the passes that
//! add what a reader of the graph needs (projects, modules, call stacks, findings).

use super::diff::{self, SourceMode};
use super::library_roles::Roles;
use super::passes;
use crate::extract::{self, Tables};
use crate::hosting::git;
use crate::model::{Graph, Language, RevInfo, FORMAT_VERSION};
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::Path;

/// The languages of the code at `rev`: every language with at least one source file, in the
/// order of [`Language::ALL`]. Java alone when there is no source at all.
pub fn detect_languages(repo: &Path, rev: &str) -> Result<Vec<Language>> {
    let files = git::list_files(repo, rev)
        .with_context(|| format!("could not list the files at `{rev}`"))?;
    let found: Vec<Language> = Language::ALL
        .into_iter()
        .filter(|lang| {
            let extractor = extract::extractor(*lang);
            files.iter().any(|f| extractor.is_source_file(&f.path))
        })
        .collect();
    Ok(if found.is_empty() {
        vec![Language::Java]
    } else {
        found
    })
}

/// Builds the graph that compares `base` with `head` in the repository at `repo`.
pub fn diff_graph(
    repo: &Path,
    base: &str,
    head: &str,
    langs: &[Language],
    roles: &Roles,
    tables: &Tables,
    source: SourceMode,
) -> Result<Graph> {
    let base_snapshot = extract::read_snapshot(repo, base, langs, tables)
        .with_context(|| format!("could not read the code at `{base}`"))?;
    let head_snapshot = extract::read_snapshot(repo, head, langs, tables)
        .with_context(|| format!("could not read the code at `{head}`"))?;
    let numstat = git::numstat(repo, base, head)?;
    let mut comparison = diff::compare(&base_snapshot, &head_snapshot, &numstat);
    diff::keep_sources(&mut comparison.nodes, source);
    let mut graph = Graph {
        version: FORMAT_VERSION,
        repo: repo_name(repo),
        base: Some(rev_info(repo, base)?),
        head: rev_info(repo, head)?,
        nodes: comparison.nodes,
        links: comparison.links,
        overlaps: roles.overlaps_in(&head_snapshot),
        findings: vec![],
        projects: vec![],
        model_refusal: comparison.model_refusal,
        actors: comparison.actors,
        http_contract: comparison.http_contract,
        processes: comparison.processes,
        model_faults: comparison.model_faults,
        matches: comparison.matches,
        unfollowed_comparisons: comparison.unfollowed_comparisons,
    };
    passes::run(&mut graph);
    Ok(graph)
}

/// Builds the graph of a single commit: `base` is `None` and every status is `unchanged`.
pub fn snapshot_graph(
    repo: &Path,
    rev: &str,
    langs: &[Language],
    roles: &Roles,
    tables: &Tables,
    source: SourceMode,
) -> Result<Graph> {
    let snapshot = extract::read_snapshot(repo, rev, langs, tables)
        .with_context(|| format!("could not read the code at `{rev}`"))?;
    // Comparing a snapshot with itself marks everything `unchanged`.
    let mut comparison = diff::compare(&snapshot, &snapshot, &HashMap::new());
    diff::keep_sources(&mut comparison.nodes, source);
    let mut graph = Graph {
        version: FORMAT_VERSION,
        repo: repo_name(repo),
        base: None,
        head: rev_info(repo, rev)?,
        nodes: comparison.nodes,
        links: comparison.links,
        overlaps: roles.overlaps_in(&snapshot),
        findings: vec![],
        projects: vec![],
        model_refusal: comparison.model_refusal,
        actors: comparison.actors,
        http_contract: comparison.http_contract,
        processes: comparison.processes,
        model_faults: comparison.model_faults,
        matches: comparison.matches,
        unfollowed_comparisons: comparison.unfollowed_comparisons,
    };
    passes::run(&mut graph);
    Ok(graph)
}

fn rev_info(repo: &Path, git_ref: &str) -> Result<RevInfo> {
    Ok(RevInfo {
        git_ref: git_ref.to_string(),
        commit: git::short_commit(repo, git_ref)?,
    })
}

/// The name of the repository: the last part of its folder path.
pub(crate) fn repo_name(repo: &Path) -> String {
    // `canonicalize` makes paths such as `.` or `..` usable; if it fails, use the path as given.
    let resolved = repo.canonicalize().unwrap_or_else(|_| repo.to_path_buf());
    resolved
        .file_name()
        .map_or_else(|| "repo".to_string(), |n| n.to_string_lossy().into_owned())
}
