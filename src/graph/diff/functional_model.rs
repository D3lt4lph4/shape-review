//! The functional model of a comparison: every element of either commit, with its status.

use crate::extract::functional_model::{FunctionalModel, StatedModel};
use crate::model::{
    Actor, HttpContract, Link, ModelFault, ModelRefusal, Node, PartMatch, Process, RefusedCommit,
    Status, UnfollowedComparison,
};

/// The part of a comparison that comes from the models the two commits state.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct FunctionalModelComparison {
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    pub refusal: Option<ModelRefusal>,
    /// Those that the head declares.
    pub actors: Vec<Actor>,
    /// The one that follows from the head.
    pub http_contract: Option<HttpContract>,
    /// Those of the head.
    pub processes: Option<Vec<Process>>,
    /// Those of the head, whichever commit brought them.
    pub faults: Vec<ModelFault>,
    /// Those of the head: a match says nothing by itself that its state function does not.
    pub matches: Vec<PartMatch>,
    pub unfollowed_comparisons: Vec<UnfollowedComparison>,
}

/// Compares the models of two commits. A refused model file cannot be compared: refused at head,
/// the graph holds no model; refused at base, it holds the model of the head with nothing marked.
pub(super) fn compare_stated_models(
    base: &StatedModel,
    head: &StatedModel,
) -> FunctionalModelComparison {
    let no_model: FunctionalModel = FunctionalModel::default();
    let refused_at = |commit: RefusedCommit, reasons: &[String]| -> Option<ModelRefusal> {
        Some(ModelRefusal {
            commit,
            reasons: reasons.to_vec(),
        })
    };
    match (base, head) {
        (_, StatedModel::Refused(reasons)) => FunctionalModelComparison {
            refusal: refused_at(RefusedCommit::Head, reasons),
            ..FunctionalModelComparison::default()
        },
        (StatedModel::Refused(reasons), StatedModel::Accepted(model)) => {
            FunctionalModelComparison {
                refusal: refused_at(RefusedCommit::Base, reasons),
                ..compare_models(model, model)
            }
        }
        (StatedModel::Accepted(base), StatedModel::Accepted(head)) => compare_models(base, head),
        (StatedModel::Accepted(base), StatedModel::Absent) => compare_models(base, &no_model),
        (StatedModel::Absent, StatedModel::Accepted(head)) => compare_models(&no_model, head),
        (StatedModel::Absent | StatedModel::Refused(_), StatedModel::Absent) => {
            FunctionalModelComparison::default()
        }
    }
}

/// What the model says `node` changes, reads, holds, is built from, is kept by or is implemented by.
fn links_of<'a>(model: &'a FunctionalModel, node: &Node) -> Vec<&'a Link> {
    model
        .links
        .iter()
        .filter(|link: &&Link| link.from == node.id())
        .collect()
}

/// The nodes and links of the head in its order, then those that only the base has.
fn compare_models(base: &FunctionalModel, head: &FunctionalModel) -> FunctionalModelComparison {
    let mut nodes: Vec<Node> = Vec::new();
    for node in &head.nodes {
        let node_at_base: Option<&Node> = base
            .nodes
            .iter()
            .find(|other: &&Node| other.id() == node.id());
        let status: Status = match node_at_base {
            None => Status::Added,
            Some(node_at_base)
                if node_at_base.clone().without_place() == node.clone().without_place()
                    && links_of(base, node) == links_of(head, node) =>
            {
                Status::Unchanged
            }
            Some(_) => Status::Changed,
        };
        nodes.push(node.clone().with_status(status));
    }
    for node in &base.nodes {
        if !head
            .nodes
            .iter()
            .any(|other: &Node| other.id() == node.id())
        {
            nodes.push(node.clone().with_status(Status::Removed));
        }
    }

    let mut links: Vec<Link> = Vec::new();
    for link in &head.links {
        let status: Status = if base.links.contains(link) {
            Status::Unchanged
        } else {
            Status::Added
        };
        links.push(Link {
            status,
            ..link.clone()
        });
    }
    for link in &base.links {
        if !head.links.contains(link) {
            links.push(Link {
                status: Status::Removed,
                ..link.clone()
            });
        }
    }
    FunctionalModelComparison {
        nodes,
        links,
        refusal: None,
        actors: head.actors.clone(),
        http_contract: head.http_contract.clone(),
        processes: head.processes.clone(),
        faults: head.faults.clone(),
        matches: head.matches.clone(),
        unfollowed_comparisons: head.unfollowed_comparisons.clone(),
    }
}
