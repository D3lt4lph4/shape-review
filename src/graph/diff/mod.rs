//! Compares two snapshots and fills in the status of every node and link.

mod functional_model;
mod libraries;
mod links;
mod members;
mod packages;
mod sources;
#[cfg(test)]
mod tests;

use self::functional_model::{compare_stated_models, FunctionalModelComparison};
use self::libraries::{library_links, library_nodes};
use self::links::class_links;
use self::packages::{class_nodes, package_tree};
pub use self::sources::{keep_sources, SourceMode};
use crate::extract::Snapshot;
use crate::hosting::git::LineCounts;
use crate::model::{
    Actor, HttpContract, Link, ModelFault, ModelRefusal, Node, PartMatch, Process,
    UnfollowedComparison,
};
use std::collections::HashMap;

/// The nodes and links of the comparison, ready to go into a graph file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    /// Why the model file is refused, when it is.
    pub model_refusal: Option<ModelRefusal>,
    /// The actors that the model declares at head.
    pub actors: Vec<Actor>,
    /// The routes that follow from the TLA+ model at head.
    pub http_contract: Option<HttpContract>,
    /// The processes of the TLA+ model at head.
    pub processes: Option<Vec<Process>>,
    /// What the reader of the TLA+ model does not classify at head.
    pub model_faults: Vec<ModelFault>,
    /// The fields of parts that the state functions of the model compare, at head.
    pub matches: Vec<PartMatch>,
    /// What may hold more of them and could not be followed, at head.
    pub unfollowed_comparisons: Vec<UnfollowedComparison>,
}

/// Compares `base` with `head`. `numstat` gives the changed line counts per file path.
///
/// To describe a single commit, pass the same snapshot twice and an empty `numstat`: every
/// status then comes out `unchanged`.
pub fn compare(
    base: &Snapshot,
    head: &Snapshot,
    numstat: &HashMap<String, LineCounts>,
) -> Comparison {
    let mut nodes = class_nodes(base, head, numstat);
    let package_nodes = package_tree(&nodes, base, head);
    nodes.extend(package_nodes);
    nodes.extend(library_nodes(base, head));
    let mut links = class_links(base, head);
    links.extend(library_links(base, head));
    let functional_model: FunctionalModelComparison =
        compare_stated_models(&base.stated_model, &head.stated_model);
    nodes.extend(functional_model.nodes);
    links.extend(functional_model.links);
    Comparison {
        nodes,
        links,
        model_refusal: functional_model.refusal,
        actors: functional_model.actors,
        http_contract: functional_model.http_contract,
        processes: functional_model.processes,
        model_faults: functional_model.faults,
        matches: functional_model.matches,
        unfollowed_comparisons: functional_model.unfollowed_comparisons,
    }
}
