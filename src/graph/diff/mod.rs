//! Compares two snapshots and fills in the status of every node and link.

mod libraries;
mod links;
mod members;
mod packages;
mod sources;
#[cfg(test)]
mod tests;

use self::libraries::{library_links, library_nodes};
use self::links::class_links;
use self::packages::{class_nodes, package_tree};
pub use self::sources::{keep_sources, SourceMode};
use crate::extract::Snapshot;
use crate::hosting::git::LineCounts;
use crate::model::{Link, Node};
use std::collections::HashMap;

/// The nodes and links of the comparison, ready to go into a graph file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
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
    Comparison { nodes, links }
}
