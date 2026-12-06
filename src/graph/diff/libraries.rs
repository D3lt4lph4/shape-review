//! The library nodes of a comparison, and the links from classes to the libraries they use.

use crate::extract::Snapshot;
use crate::model::{Link, LinkKind, Node, Status};
use std::collections::BTreeSet;

/// The `uses` links from each class to the libraries it uses: `added` when only head has the
/// pair, `removed` when only base has it.
pub(super) fn library_links(base: &Snapshot, head: &Snapshot) -> Vec<Link> {
    let pairs: BTreeSet<&(String, String)> = base.uses.iter().chain(&head.uses).collect();
    pairs
        .into_iter()
        .map(|pair| Link {
            from: format!("cls:{}", pair.0),
            to: format!("lib:{}", pair.1),
            kind: LinkKind::Uses,
            relations: Vec::new(),
            calls: Vec::new(),
            status: match (base.uses.contains(pair), head.uses.contains(pair)) {
                (false, _) => Status::Added,
                (_, false) => Status::Removed,
                _ => Status::Unchanged,
            },
        })
        .collect()
}

pub(super) fn library_nodes(base: &Snapshot, head: &Snapshot) -> Vec<Node> {
    let all: BTreeSet<&String> = base.libraries.iter().chain(&head.libraries).collect();
    all.into_iter()
        .map(|coords| {
            let status = match (
                base.libraries.contains(coords),
                head.libraries.contains(coords),
            ) {
                (false, _) => Status::Added,
                (_, false) => Status::Removed,
                _ => Status::Unchanged,
            };
            let (group, artifact) = coords.split_once(':').unwrap_or(("", coords));
            Node::Library {
                id: format!("lib:{coords}"),
                name: artifact.to_string(),
                status,
                group: group.to_string(),
            }
        })
        .collect()
}
