//! Every merge request of a repository: the branches not yet merged into a target branch, each
//! compared with the target and written as a graph file, plus an index that lists them.
//!
//! A merge request here is a local or remote-tracking branch with commits the target does not
//! have. It is compared from its merge base with the target, not from the target's tip, so that
//! work merged into the target after the branch started does not show up as removed.
//!
//! The repository is only read: nothing is fetched, checked out or written in it.

pub mod index;
pub mod plan;

use crate::hosting::git::{self, Branch};
use crate::hosting::platform::gh_pulls::{self, PullRequest};
use crate::model::Graph;
use anyhow::{bail, Context, Result};
use index::{Index, Mr, INDEX_FILE, INDEX_VERSION};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// The branch merge requests would be merged into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The name as given, or found: `main`.
    pub name: String,
    /// The full hash of its tip.
    pub commit: String,
}

/// Finds the target branch: `name` when given, else the repository's default branch (the one
/// `origin/HEAD` points to), else `main`. A name that is not a local branch is looked up as
/// `origin/<name>`.
pub fn resolve_target(repo: &Path, name: Option<&str>) -> Result<Target> {
    let name = match name {
        Some(name) => name.to_string(),
        None => git::default_branch(repo).unwrap_or_else(|| "main".to_string()),
    };
    let commit = git::resolve_commit(repo, &name)
        .or_else(|| git::resolve_commit(repo, &format!("origin/{name}")));
    match commit {
        Some(commit) => Ok(Target { name, commit }),
        None => bail!("`{name}` is not a branch of this repository; pick one with --target"),
    }
}

/// A branch with commits the target does not have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub branch: String,
    /// The branch name without its remote (`epic-8` for `origin/epic-8`).
    pub local: String,
    /// The branch it is compared against: the target, or the base of its pull request.
    pub onto: String,
    /// Full hash of the branch tip.
    pub head: String,
    /// Full hash of the merge base with the target.
    pub base: String,
    /// Commits on the branch that the target does not have.
    pub ahead: usize,
}

/// The branches of `repo` not yet merged into `target`.
pub fn find(repo: &Path, target: &Target) -> Result<Vec<Candidate>> {
    let mut found = Vec::new();
    for branch in open_branches(git::branches(repo)?, &target.name) {
        let ahead = git::count_ahead(repo, &target.commit, &branch.commit)?;
        if ahead == 0 {
            continue; // merged, or not moved since it was cut
        }
        // Branches that share no history with the target have nothing to compare from.
        let Some(base) = git::merge_base(repo, &target.commit, &branch.commit) else {
            continue;
        };
        found.push(Candidate {
            local: branch.local_name().to_string(),
            onto: target.name.clone(),
            branch: branch.name,
            head: branch.commit,
            base,
            ahead,
        });
    }
    Ok(found)
}

/// Compares a merge request with the base branch `onto` of its pull request rather than with
/// the target, when that branch is known here (locally, or as `origin/<name>`) and shares
/// history with the branch. Returns why not otherwise.
pub fn retarget(repo: &Path, candidate: &mut Candidate, onto: &str) -> Result<(), String> {
    if onto == candidate.onto {
        return Ok(());
    }
    let commit = git::resolve_commit(repo, onto)
        .or_else(|| git::resolve_commit(repo, &format!("origin/{onto}")))
        .ok_or_else(|| format!("its base branch `{onto}` is not known here"))?;
    let base = git::merge_base(repo, &commit, &candidate.head)
        .ok_or_else(|| format!("it shares no history with `{onto}`"))?;
    candidate.ahead =
        git::count_ahead(repo, &commit, &candidate.head).map_err(|e| e.to_string())?;
    candidate.base = base;
    candidate.onto = onto.to_string();
    Ok(())
}

/// Leaves out the target itself (local or on any remote), and a remote-tracking branch whose
/// local branch of the same name points at the same commit.
fn open_branches(branches: Vec<Branch>, target: &str) -> Vec<Branch> {
    let local: HashSet<(String, String)> = branches
        .iter()
        .filter(|b| b.remote.is_none())
        .map(|b| (b.name.clone(), b.commit.clone()))
        .collect();
    branches
        .into_iter()
        .filter(|b| b.local_name() != target)
        .filter(|b| {
            b.remote.is_none() || !local.contains(&(b.local_name().to_string(), b.commit.clone()))
        })
        .collect()
}

/// File names that the index folder keeps for itself.
const RESERVED: [&str; 7] = ["index", "review", "project", "con", "prn", "aux", "nul"];

/// A name for each branch that is safe as a file name and in a URL, and unique even on a file
/// system that ignores case. Characters other than letters, digits, `.`, `_` and `-` become `-`
/// (`feat/x` is `feat-x`); names that would still clash, or that are reserved, get a short hash
/// of the branch name.
pub fn slugs(branches: &[&str]) -> Vec<String> {
    let plain: Vec<String> = branches.iter().map(|b| sanitise(b)).collect();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for slug in &plain {
        *seen.entry(slug.to_lowercase()).or_default() += 1;
    }
    plain
        .into_iter()
        .zip(branches)
        .map(|(slug, branch)| {
            let key = slug.to_lowercase();
            if seen[&key] > 1 || RESERVED.contains(&key.as_str()) {
                format!("{slug}-{:08x}", fnv1a(branch))
            } else {
                slug
            }
        })
        .collect()
}

fn sanitise(branch: &str) -> String {
    let slug: String = branch
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect();
    // No leading dot (a hidden file) and no trailing dot (dropped by Windows).
    let slug = slug.trim_matches('.');
    if slug.is_empty() {
        "branch".to_string()
    } else {
        slug.to_string()
    }
}

/// The 32-bit FNV-1a hash: short, stable across runs and platforms.
fn fnv1a(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}

/// What happened to one merge request during a build, for the line printed about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Built,
    Reused,
    Removed,
    Failed,
    /// Something worth saying about a merge request before it is built.
    Note,
}

impl Outcome {
    /// The word printed at the start of the line.
    pub fn word(self) -> &'static str {
        match self {
            Outcome::Built => "built",
            Outcome::Reused => "reused",
            Outcome::Removed => "removed",
            Outcome::Failed => "failed",
            Outcome::Note => "note",
        }
    }
}

/// What the graphs of an index are built with, beside the format version: a graph built
/// otherwise is rebuilt rather than reused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltWith {
    /// The languages read, as [`crate::extract::languages_name`] writes them.
    pub lang: String,
    /// Which methods carry their source (`all`, `changed`, `none`).
    pub source: String,
}

/// One merge request about to be built: what it compares, the name its id is made from, and
/// what is already known about it.
#[derive(Debug, Clone)]
pub struct Planned {
    pub candidate: Candidate,
    /// The name its `id` is made from (see [`slugs`]): the branch, or `mr-<number>`.
    pub seed: String,
    /// The optional fields it starts with (title, link, kind, ...); the rest is filled in when
    /// it is built.
    pub fields: Mr,
    /// Its pull request could not be looked up this time: keep what the old index said.
    pub keep_previous: bool,
    /// A line to print just before it is built.
    pub note: Option<String>,
}

/// Builds the graph of every merge request into `out_dir` and writes `index.json` there.
///
/// `prs` are the open pull requests of the repository, when they could be read (`None` when
/// not): a merge request with one takes its title, link and state, and is compared with its
/// base branch. Without them, titles already in the index are kept.
///
/// `graph_of(base, head)` builds one comparison graph. A merge request already in the index with
/// the same base and head, built with the same languages, source and graph format, and whose
/// graph file is still there, is reused as it is. Graph files of merge requests that are gone
/// are removed. `report` is told about each merge request as it is handled, with a line of
/// detail.
pub fn build(
    repo: &Path,
    target: &Target,
    built_with: &BuiltWith,
    prs: Option<&[PullRequest]>,
    out_dir: &Path,
    graph_of: impl Fn(&str, &str) -> Result<Graph>,
    report: impl FnMut(Outcome, &str, &str),
) -> Result<Index> {
    let planned = plan_branches(repo, target, prs)?;
    let index = build_planned(repo, target, built_with, planned, out_dir, graph_of, report)?;
    index::write(out_dir, &index)?;
    Ok(index)
}

/// Every branch not yet merged into `target`, matched with its pull request when `prs` were
/// read, as merge requests to build.
pub fn plan_branches(
    repo: &Path,
    target: &Target,
    prs: Option<&[PullRequest]>,
) -> Result<Vec<Planned>> {
    let mut planned = Vec::new();
    for mut candidate in find(repo, target)? {
        let pr = prs.and_then(|list| gh_pulls::for_branch(list, &candidate.local));
        let mut note = None;
        if let Some(pr) = pr {
            if let Err(why) = retarget(repo, &mut candidate, &pr.base_ref_name) {
                note = Some(format!("compared with {} because {why}", target.name));
            }
        }
        let fields = pr.map_or_else(Mr::default, |pr| pull_request_fields(pr, &candidate.onto));
        planned.push(Planned {
            seed: candidate.branch.clone(),
            candidate,
            fields,
            keep_previous: prs.is_none(),
            note,
        });
    }
    Ok(planned)
}

/// Builds (or reuses) every planned merge request into `out_dir`, removes the graph files of
/// merge requests that are gone, and returns the index, not yet written. See [`build`].
pub fn build_planned(
    repo: &Path,
    target: &Target,
    built_with: &BuiltWith,
    planned: Vec<Planned>,
    out_dir: &Path,
    graph_of: impl Fn(&str, &str) -> Result<Graph>,
    mut report: impl FnMut(Outcome, &str, &str),
) -> Result<Index> {
    std::fs::create_dir_all(out_dir)
        .with_context(|| format!("could not create {}", out_dir.display()))?;
    let old = index::read(out_dir);
    // Graphs of another format, language or source are rebuilt, but the old list still says
    // which files to remove and which titles to keep.
    let reusable = old.as_ref().is_some_and(|i| {
        i.version == INDEX_VERSION
            && i.graph_version == crate::model::FORMAT_VERSION
            && i.lang == built_with.lang
            && i.source == built_with.source
    });
    let old_mrs: HashMap<&str, &Mr> = old
        .as_ref()
        .map(|i| i.mrs.iter().map(|m| (m.id.as_str(), m)).collect())
        .unwrap_or_default();

    let seeds: Vec<&str> = planned.iter().map(|p| p.seed.as_str()).collect();
    let ids = slugs(&seeds);
    let mut mrs = Vec::new();
    for (plan, id) in planned.iter().zip(ids) {
        let previous = old_mrs.get(id.as_str()).copied();
        if let Some(note) = &plan.note {
            report(Outcome::Note, &plan.candidate.branch, note);
        }
        let mut fields = plan.fields.clone();
        if let (true, Some(p)) = (plan.keep_previous, previous) {
            keep_pull_request_fields(&mut fields, p);
        }
        let known = Known { fields, previous };
        let built = build_one(
            repo,
            &plan.candidate,
            &id,
            known,
            reusable,
            out_dir,
            &graph_of,
        );
        match built {
            Ok((mr, outcome, timestamp)) => {
                report(outcome, &mr.branch, &describe(&mr));
                mrs.push((timestamp, mr));
            }
            Err(error) => report(
                Outcome::Failed,
                &plan.candidate.branch,
                &format!("{error:#}"),
            ),
        }
    }

    let kept: HashSet<&str> = mrs.iter().map(|(_, m)| m.id.as_str()).collect();
    for gone in old_mrs.values().filter(|m| !kept.contains(m.id.as_str())) {
        if is_graph_file_name(&gone.graph) {
            let _ = std::fs::remove_file(out_dir.join(&gone.graph));
        }
        report(Outcome::Removed, &gone.branch, &gone.graph);
    }

    mrs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.branch.cmp(&b.1.branch)));
    Ok(Index {
        version: INDEX_VERSION,
        repo: crate::graph::build::repo_name(repo),
        lang: built_with.lang.clone(),
        graph_version: crate::model::FORMAT_VERSION,
        source: built_with.source.clone(),
        target: index::Target {
            git_ref: target.name.clone(),
            commit: target.commit.clone(),
        },
        platform: None,
        project: None,
        mrs: mrs.into_iter().map(|(_, m)| m).collect(),
    })
}

/// What is already known about a merge request before it is built.
struct Known<'a> {
    /// The optional fields it starts with.
    fields: Mr,
    /// The entry of the old index with the same id.
    previous: Option<&'a Mr>,
}

/// Reuses (when `reusable` allows it) or builds one merge request; returns it with what was
/// done and its commit time.
fn build_one(
    repo: &Path,
    candidate: &Candidate,
    id: &str,
    known: Known,
    reusable: bool,
    out_dir: &Path,
    graph_of: &impl Fn(&str, &str) -> Result<Graph>,
) -> Result<(Mr, Outcome, i64)> {
    let info = git::commit_info(repo, &candidate.head)?;
    let file = format!("{id}.json");
    let reusable = known.previous.filter(|p| {
        reusable
            && p.base == candidate.base
            && p.head == candidate.head
            && p.graph == file
            && out_dir.join(&p.graph).is_file()
    });
    let (summary, outcome) = match reusable {
        Some(p) => (p.summary.clone(), Outcome::Reused),
        None => {
            let mut graph = graph_of(&candidate.base, &candidate.head)?;
            name_sides(&mut graph, &candidate.onto, &candidate.branch);
            write_graph(&graph, &out_dir.join(&file))?;
            (crate::graph::summary::summarise(&graph), Outcome::Built)
        }
    };
    let mr = Mr {
        id: id.to_string(),
        branch: candidate.branch.clone(),
        graph: file,
        base: candidate.base.clone(),
        head: candidate.head.clone(),
        subject: info.subject,
        author: info.author,
        date: info.date,
        ahead: candidate.ahead,
        summary,
        ..known.fields
    };
    Ok((mr, outcome, info.timestamp))
}

/// The fields a pull request gives a merge request compared against `onto`.
fn pull_request_fields(pr: &PullRequest, onto: &str) -> Mr {
    Mr {
        title: Some(pr.title.clone()),
        url: Some(pr.url.clone()),
        state: Some(pr.state.to_lowercase()),
        number: Some(pr.number),
        draft: pr.is_draft,
        base_ref: Some(onto.to_string()),
        ..Mr::default()
    }
}

/// Takes the pull request fields of the old index entry, when they could not be read again.
fn keep_pull_request_fields(mr: &mut Mr, previous: &Mr) {
    mr.title = previous.title.clone();
    mr.url = previous.url.clone();
    mr.state = previous.state.clone();
    mr.number = previous.number;
    mr.draft = previous.draft;
    mr.base_ref = previous.base_ref.clone();
}

/// Names the two sides of a merge request's graph: the head by its branch, the base as the
/// merge base with the branch it is compared against (`merge-base main`), rather than by raw
/// hashes.
fn name_sides(graph: &mut Graph, onto: &str, branch: &str) {
    graph.head.git_ref = branch.to_string();
    if let Some(base) = &mut graph.base {
        base.git_ref = format!("merge-base {onto}");
    }
}

/// The graph file of the target's tip that `shape sync` writes beside the index.
pub const PROJECT_FILE: &str = "project.json";

pub(crate) fn write_graph(graph: &Graph, path: &Path) -> Result<()> {
    let json = serde_json::to_string_pretty(graph).context("could not serialise the graph")?;
    std::fs::write(path, json).with_context(|| format!("could not write {}", path.display()))
}

/// True for a plain `<name>.json` that is not the index, the review state or the project graph:
/// the only kind of file a build removes.
fn is_graph_file_name(name: &str) -> bool {
    name.ends_with(".json")
        && name != INDEX_FILE
        && name != "review.json"
        && name != PROJECT_FILE
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':'])
}

/// The detail printed after a merge request's name: how far ahead it is and what it changes.
fn describe(mr: &Mr) -> String {
    let s = &mr.summary;
    let pr = mr.number.map(|n| format!("#{n}, ")).unwrap_or_default();
    format!(
        "{pr}{} ahead, classes +{} ~{} -{}, links +{} -{}, entry points {}/{}",
        mr.ahead,
        s.classes.added,
        s.classes.changed,
        s.classes.removed,
        s.links.added,
        s.links.removed,
        s.entry_points.touched,
        s.entry_points.total,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(name: &str, commit: &str) -> Branch {
        let remote = name
            .split_once('/')
            .filter(|(r, _)| *r == "origin")
            .map(|(r, _)| r.to_string());
        Branch {
            name: name.into(),
            remote,
            commit: commit.into(),
        }
    }

    #[test]
    fn target_and_duplicate_remote_branches_are_left_out() {
        let all = vec![
            branch("main", "m"),
            branch("epic-8", "a"),
            branch("stale", "s"),
            branch("origin/main", "m2"),
            branch("origin/epic-8", "a"),
            branch("origin/stale", "s2"),
            branch("origin/only-remote", "r"),
        ];
        let names: Vec<String> = open_branches(all, "main")
            .into_iter()
            .map(|b| b.name)
            .collect();
        assert_eq!(
            names,
            ["epic-8", "stale", "origin/stale", "origin/only-remote"]
        );
    }

    #[test]
    fn slugs_are_safe_and_unique() {
        let slugs = slugs(&[
            "epic-8", "feat/x", "feat-x", "Feat-X2", "feat-x2", "index", ".hidden", "Project",
        ]);
        assert_eq!(slugs[0], "epic-8");
        assert!(slugs[1].starts_with("feat-x-") && slugs[2].starts_with("feat-x-"));
        assert_ne!(slugs[1], slugs[2]);
        assert_ne!(slugs[3].to_lowercase(), slugs[4].to_lowercase());
        assert!(slugs[5].starts_with("index-"));
        assert_eq!(slugs[6], "hidden");
        assert!(slugs[7].starts_with("Project-"));
        // The same names always give the same slugs.
        assert_eq!(
            slugs,
            super::slugs(&[
                "epic-8", "feat/x", "feat-x", "Feat-X2", "feat-x2", "index", ".hidden", "Project"
            ])
        );
    }

    #[test]
    fn only_plain_graph_files_are_removed() {
        assert!(is_graph_file_name("epic-8.json"));
        assert!(!is_graph_file_name("index.json"));
        assert!(!is_graph_file_name("review.json"));
        assert!(!is_graph_file_name("project.json"));
        assert!(!is_graph_file_name("../x.json"));
        assert!(!is_graph_file_name("a\\b.json"));
        assert!(!is_graph_file_name("notes.txt"));
    }
}
