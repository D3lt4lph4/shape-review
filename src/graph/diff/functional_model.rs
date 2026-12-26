//! The functional model of a comparison: every element of either commit, with its status.

use crate::extract::model_file::{FunctionalModel, ModelFile};
use crate::model::{Link, ModelRefusal, Node, RefusedCommit, Status};

/// The part of a comparison that comes from the model files of the two commits.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct FunctionalModelComparison {
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    pub refusal: Option<ModelRefusal>,
}

/// Compares the model files of two commits. A refused file cannot be compared: refused at head,
/// the graph holds no model; refused at base, it holds the model of the head with nothing marked.
pub(super) fn compare_model_files(base: &ModelFile, head: &ModelFile) -> FunctionalModelComparison {
    let no_model: FunctionalModel = FunctionalModel::default();
    let refused_at = |commit: RefusedCommit, reasons: &[String]| {
        Some(ModelRefusal {
            commit,
            reasons: reasons.to_vec(),
        })
    };
    match (base, head) {
        (_, ModelFile::Refused(reasons)) => FunctionalModelComparison {
            refusal: refused_at(RefusedCommit::Head, reasons),
            ..FunctionalModelComparison::default()
        },
        (ModelFile::Refused(reasons), ModelFile::Accepted(model)) => FunctionalModelComparison {
            refusal: refused_at(RefusedCommit::Base, reasons),
            ..compare_models(model, model)
        },
        (ModelFile::Accepted(base), ModelFile::Accepted(head)) => compare_models(base, head),
        (ModelFile::Accepted(base), ModelFile::Absent) => compare_models(base, &no_model),
        (ModelFile::Absent, ModelFile::Accepted(head)) => compare_models(&no_model, head),
        (ModelFile::Absent | ModelFile::Refused(_), ModelFile::Absent) => {
            FunctionalModelComparison::default()
        }
    }
}

/// What the model file says `node` changes, reads, is built from, is kept by or is implemented by.
fn links_of<'a>(model: &'a FunctionalModel, node: &Node) -> Vec<&'a Link> {
    model
        .links
        .iter()
        .filter(|link| link.from == node.id())
        .collect()
}

/// The nodes and links of the head in its order, then those that only the base has.
fn compare_models(base: &FunctionalModel, head: &FunctionalModel) -> FunctionalModelComparison {
    let mut nodes: Vec<Node> = Vec::new();
    for node in &head.nodes {
        let node_at_base: Option<&Node> = base.nodes.iter().find(|other| other.id() == node.id());
        let status: Status = match node_at_base {
            None => Status::Added,
            Some(node_at_base)
                if node_at_base == node && links_of(base, node) == links_of(head, node) =>
            {
                Status::Unchanged
            }
            Some(_) => Status::Changed,
        };
        nodes.push(node.clone().with_status(status));
    }
    for node in &base.nodes {
        if !head.nodes.iter().any(|other| other.id() == node.id()) {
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
    }
}
