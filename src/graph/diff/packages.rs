//! The class nodes of a comparison and the tree of packages that holds them, each package
//! with a status rolled up from what it holds.

use super::members::{field_list, method_list};
use crate::extract::{ClassInfo, Snapshot};
use crate::hosting::git::LineCounts;
use crate::model::Language;
use crate::model::{Node, Status};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The package nodes of every language. One language makes one tree, whose root is the longest
/// package prefix of its classes. Several languages each make their own tree, and the roots of
/// those trees hang on a common top, `pkg:` named `(root)`.
///
/// The roots are computed over both sides, so that base and head agree on the tree.
pub(super) fn package_tree(class_nodes: &[Node], base: &Snapshot, head: &Snapshot) -> Vec<Node> {
    let mut by_lang: BTreeMap<Language, Vec<&Node>> = BTreeMap::new();
    for node in class_nodes {
        if let Node::Class { lang, .. } = node {
            by_lang.entry(*lang).or_default().push(node);
        }
    }
    if by_lang.len() <= 1 {
        let lang = by_lang.keys().next().copied();
        let root = common_prefix(class_nodes.iter().filter_map(package_of));
        return package_nodes(class_nodes.iter(), &root, None, lang, base, head);
    }
    let mut nodes = Vec::new();
    let mut statuses = Vec::new();
    for (lang, classes) in &by_lang {
        let root = common_prefix(classes.iter().copied().filter_map(package_of));
        let tree = package_nodes(
            classes.iter().copied(),
            &root,
            Some("pkg:"),
            Some(*lang),
            base,
            head,
        );
        // A language whose classes share no prefix hangs on the top itself.
        nodes.extend(tree.into_iter().filter(|n| n.id() != "pkg:"));
        statuses.extend(classes.iter().map(|n| n.status()));
    }
    nodes.push(Node::Package {
        id: "pkg:".to_string(),
        name: "(root)".to_string(),
        status: rolled_up(&statuses),
        parent: None,
        summary: String::new(),
        lang: None,
    });
    nodes
}

/// The package a class node sits in, without the `pkg:` prefix.
fn package_of(node: &Node) -> Option<&str> {
    match node {
        Node::Class { parent, .. } => Some(parent.strip_prefix("pkg:").unwrap_or(parent)),
        _ => None,
    }
}

/// The package segments that all the packages share (empty when they share none).
fn common_prefix<'a>(packages: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut shared: Option<Vec<&str>> = None;
    for package in packages {
        let segments: Vec<&str> = package.split('.').filter(|s| !s.is_empty()).collect();
        shared = Some(match shared {
            None => segments,
            Some(prefix) => prefix
                .into_iter()
                .zip(segments)
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| a)
                .collect(),
        });
    }
    shared.unwrap_or_default()
}

pub(super) fn class_nodes(
    base: &Snapshot,
    head: &Snapshot,
    numstat: &HashMap<String, LineCounts>,
) -> Vec<Node> {
    // Every fully qualified name from either side, once and sorted.
    let names: BTreeSet<&String> = base.classes.keys().chain(head.classes.keys()).collect();
    names
        .into_iter()
        .filter_map(|fqn| {
            let (old, new) = (base.classes.get(fqn), head.classes.get(fqn));
            // `new.or(old)`: describe the class as it is at head, or at base if it was removed.
            let class: &ClassInfo = new.or(old)?;
            let status = match (old, new) {
                (None, _) => Status::Added,
                (_, None) => Status::Removed,
                (Some(a), Some(b)) if a.blob != b.blob => Status::Changed,
                _ => Status::Unchanged,
            };
            let counts = numstat.get(&class.file).copied().unwrap_or_default();
            Some(Node::Class {
                id: format!("cls:{fqn}"),
                name: class.name.clone(),
                status,
                parent: format!("pkg:{}", class.package),
                file: class.file.clone(),
                lines: class.lines,
                lines_added: counts.added,
                lines_removed: counts.removed,
                class_type: class.kind,
                is_abstract: class.is_abstract,
                annotations: class.annotations.clone(),
                role: class.role.clone(),
                summary: class.summary.clone(),
                lang: class.language,
                project: String::new(),
                module: String::new(),
                fields: field_list(old, new),
                methods: method_list(old, new),
            })
        })
        .collect()
}

/// What is known about one package while the tree is built.
#[derive(Default)]
struct PackageAcc {
    /// The status of every class below the package, at any depth.
    statuses: Vec<Status>,
    /// Whether some class below it exists at head.
    at_head: bool,
}

/// One node per package on the way from the root down to each class, so the chain of parents is
/// never broken. A package's status and summary come from the classes below it. The root's
/// parent is `top`, and every node is marked with `lang`.
fn package_nodes<'n>(
    class_nodes: impl Iterator<Item = &'n Node>,
    root: &[&str],
    top: Option<&str>,
    lang: Option<Language>,
    base: &Snapshot,
    head: &Snapshot,
) -> Vec<Node> {
    let mut packages: BTreeMap<String, PackageAcc> = BTreeMap::new();
    for node in class_nodes {
        let Node::Class { parent, status, .. } = node else {
            continue;
        };
        let package = parent.strip_prefix("pkg:").unwrap_or(parent);
        let segments: Vec<&str> = package.split('.').filter(|s| !s.is_empty()).collect();
        // The class's own package and each package above it, down to the root.
        for depth in root.len()..=segments.len() {
            let acc = packages.entry(segments[..depth].join(".")).or_default();
            acc.statuses.push(*status);
            acc.at_head |= *status != Status::Removed;
        }
    }
    let root_name = root.join(".");
    packages
        .into_iter()
        .map(|(name, acc)| {
            let is_root = name == root_name;
            // The summary describes the package at head, or at base when it is gone at head.
            let source = if acc.at_head { head } else { base };
            Node::Package {
                id: format!("pkg:{name}"),
                name: match (is_root, name.rsplit('.').next()) {
                    (true, _) if name.is_empty() => "(root)".to_string(),
                    (true, _) => name.clone(),
                    (false, last) => last.unwrap_or_default().to_string(),
                },
                status: rolled_up(&acc.statuses),
                parent: if is_root {
                    top.map(str::to_string)
                } else {
                    let above = name.rsplit_once('.').map_or("", |(above, _)| above);
                    Some(format!("pkg:{above}"))
                },
                summary: source
                    .package_summaries
                    .get(&name)
                    .cloned()
                    .unwrap_or_default(),
                lang,
            }
        })
        .collect()
}

/// `added` when all are added, `removed` when all are removed, `unchanged` when all are
/// unchanged, and `changed` otherwise.
fn rolled_up(statuses: &[Status]) -> Status {
    let all = |wanted: Status| statuses.iter().all(|s| *s == wanted);
    if all(Status::Added) {
        Status::Added
    } else if all(Status::Removed) {
        Status::Removed
    } else if all(Status::Unchanged) {
        Status::Unchanged
    } else {
        Status::Changed
    }
}
