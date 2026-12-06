//! The merge requests of a repository whose platform could be read: each open merge request,
//! compared from the merge base with its own target branch, and (when asked) the unmerged
//! branches that have no merge request, as a quieter kind.

use super::index::Mr;
use super::{find, retarget, Candidate, Outcome, Planned, Target};
use crate::hosting::git;
use crate::hosting::platform::{self, MergeRequest};
use crate::hosting::settings::PlatformKind;
use anyhow::Result;
use std::collections::HashSet;
use std::path::Path;

/// `kind` of a merge request read from the platform.
pub const KIND_MR: &str = "mr";

/// `kind` of an unmerged branch without a merge request.
pub const KIND_BRANCH: &str = "branch";

/// Plans the open merge requests `mrs` of the platform `kind`, then (when `branches` is true)
/// every unmerged branch that is not the head of one of them. A merge request whose head is
/// not in the repository is reported as failed and left out.
pub fn platform_plan(
    repo: &Path,
    target: &Target,
    kind: PlatformKind,
    mrs: &[MergeRequest],
    branches: bool,
    mut report: impl FnMut(Outcome, &str, &str),
) -> Result<Vec<Planned>> {
    let refs: HashSet<String> = git::ref_names(repo)?.into_iter().collect();
    let mut planned = Vec::new();
    let mut heads = HashSet::new();
    let mut names = HashSet::new();
    for mr in mrs {
        let label = format!("{}{}", sign(kind), mr.number);
        match plan_one(repo, target, kind, mr, &refs) {
            Ok(plan) => {
                heads.insert(plan.candidate.head.clone());
                if !mr.from_fork {
                    names.insert(mr.head_branch.clone());
                }
                planned.push(plan);
            }
            Err(why) => report(Outcome::Failed, &label, &why),
        }
    }
    if branches {
        for candidate in find(repo, target)? {
            if heads.contains(&candidate.head) || names.contains(&candidate.local) {
                continue;
            }
            planned.push(Planned {
                seed: candidate.branch.clone(),
                candidate,
                fields: Mr {
                    kind: Some(KIND_BRANCH.to_string()),
                    ..Mr::default()
                },
                keep_previous: false,
                note: None,
            });
        }
    }
    Ok(planned)
}

/// `#` for a GitHub pull request, `!` for a GitLab merge request, as each platform writes them.
fn sign(kind: PlatformKind) -> &'static str {
    match kind {
        PlatformKind::Gitlab => "!",
        _ => "#",
    }
}

/// One merge request: its head ref (see [`platform::head_ref`]), compared from the merge base
/// with its own target branch, or with the repository's target when that branch is not known.
fn plan_one(
    repo: &Path,
    target: &Target,
    kind: PlatformKind,
    mr: &MergeRequest,
    refs: &HashSet<String>,
) -> Result<Planned, String> {
    let head_ref = platform::head_ref(kind, mr, refs).ok_or_else(|| {
        format!(
            "its head (branch `{}`{}) was not fetched",
            mr.head_branch,
            if mr.from_fork { ", in a fork" } else { "" }
        )
    })?;
    let head = git::resolve_commit(repo, &head_ref)
        .ok_or_else(|| format!("`{head_ref}` names no commit"))?;
    let base = git::merge_base(repo, &target.commit, &head);
    let ahead = git::count_ahead(repo, &target.commit, &head).map_err(|e| format!("{e:#}"))?;
    let mut candidate = Candidate {
        branch: mr.head_branch.clone(),
        local: mr.head_branch.clone(),
        onto: target.name.clone(),
        head,
        base: base.unwrap_or_default(),
        ahead,
    };
    let mut note = None;
    if let Err(why) = retarget(repo, &mut candidate, &mr.base_branch) {
        if candidate.base.is_empty() {
            return Err(format!("{why}, nor with `{}`", target.name));
        }
        note = Some(format!("compared with {} because {why}", target.name));
    }
    if candidate.base.is_empty() {
        return Err(format!("it shares no history with `{}`", candidate.onto));
    }
    let own_ref = platform::platform_ref(kind, mr.number).is_some_and(|r| r == head_ref);
    let fields = Mr {
        title: Some(mr.title.clone()),
        url: Some(mr.url.clone()),
        state: Some(mr.state.clone()),
        number: Some(mr.number),
        draft: mr.draft,
        base_ref: Some(candidate.onto.clone()),
        kind: Some(KIND_MR.to_string()),
        head_ref: own_ref.then_some(head_ref),
        opened_by: mr.author.clone(),
        updated_at: mr.updated_at.clone(),
        ..Mr::default()
    };
    Ok(Planned {
        seed: format!("mr-{}", mr.number),
        candidate,
        fields,
        keep_previous: false,
        note,
    })
}
