//! A few numbers that say what a merge request does, worked out from its graph, so that a list
//! of merge requests can show them without loading every graph.
//!
//! Whether an entry point's stack is touched follows [`crate::graph::stacks`], the one rule the graph
//! file's `touched` numbers come from.

use crate::graph::stacks::{is_heavier, Class, Walk};
use crate::model::Language;
use crate::model::{Complexity, Graph, LinkKind, Method, Node, Status};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// What one merge request changes, in numbers.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Summary {
    pub classes: ClassCounts,
    pub links: LinkCounts,
    #[serde(rename = "entryPoints")]
    pub entry_points: EntryPoints,
    pub heavier: Heavier,
    /// The heaviest added or changed method; `None` when none has a branch.
    pub heaviest: Option<Heaviest>,
    /// How many findings the graph lists (see [`crate::graph::findings`]).
    #[serde(default)]
    pub findings: usize,
}

/// Class nodes by status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ClassCounts {
    pub added: usize,
    pub changed: usize,
    pub removed: usize,
}

/// Links between classes (`depends`) by status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LinkCounts {
    pub added: usize,
    pub removed: usize,
}

/// How many entry points there are, and how many of their call stacks the branch touches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EntryPoints {
    pub total: usize,
    pub touched: usize,
}

/// Changed methods that got more complex.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Heavier {
    pub count: usize,
    /// The one whose branches rose the most.
    pub largest: Option<Rise>,
}

/// One method whose branches went from `before` to `after`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rise {
    pub class: String,
    pub method: String,
    pub before: usize,
    pub after: usize,
}

/// The most complex method among those the branch adds or changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heaviest {
    pub class: String,
    pub method: String,
    pub status: Status,
    pub complexity: Complexity,
}

/// Works out the summary of a comparison graph.
pub fn summarise(graph: &Graph) -> Summary {
    let walk = Walk::new(graph);
    let entry_points = walk.entry_points();
    Summary {
        classes: class_counts(&walk),
        links: link_counts(graph),
        entry_points: EntryPoints {
            total: entry_points.len(),
            touched: {
                let mut memo = HashMap::new();
                entry_points
                    .iter()
                    .filter(|(c, m)| walk.touched(c, m, &mut memo) > 0)
                    .count()
            },
        },
        heavier: heavier(&walk),
        heaviest: heaviest(&walk),
        findings: graph.findings.len(),
    }
}

fn class_counts(walk: &Walk) -> ClassCounts {
    let count = |s: Status| walk.order.iter().filter(|c| c.status == s).count();
    ClassCounts {
        added: count(Status::Added),
        changed: count(Status::Changed),
        removed: count(Status::Removed),
    }
}

fn link_counts(graph: &Graph) -> LinkCounts {
    let count = |s: Status| {
        graph
            .links
            .iter()
            .filter(|l| l.kind == LinkKind::Depends && l.status == s)
            .count()
    };
    LinkCounts {
        added: count(Status::Added),
        removed: count(Status::Removed),
    }
}

fn heavier(walk: &Walk) -> Heavier {
    let mut result = Heavier::default();
    let mut best_rise = 0;
    for (class, method) in walk.methods() {
        let Some(before) = method.complexity_before else {
            continue;
        };
        if method.status != Status::Changed || !is_heavier(method.complexity, before) {
            continue;
        }
        result.count += 1;
        let rise = method.complexity.branches.saturating_sub(before.branches);
        if result.largest.is_none() || rise > best_rise {
            best_rise = rise;
            result.largest = Some(Rise {
                class: class.name.to_string(),
                method: method.name.clone(),
                before: before.branches,
                after: method.complexity.branches,
            });
        }
    }
    result
}

fn heaviest(walk: &Walk) -> Option<Heaviest> {
    let mut best: Option<(&Class, &Method)> = None;
    for (class, method) in walk.methods() {
        let new = matches!(method.status, Status::Added | Status::Changed);
        if !new || method.complexity.branches == 0 {
            continue;
        }
        if best.is_none_or(|(_, b)| is_heavier(method.complexity, b.complexity)) {
            best = Some((class, method));
        }
    }
    best.map(|(class, method)| Heaviest {
        class: class.name.to_string(),
        method: method.name.clone(),
        status: method.status,
        complexity: method.complexity,
    })
}

/// How big the code of one commit is, for the project graph of `shape sync`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProjectSummary {
    /// Modules that hold at least one class (see [`crate::graph::modules`]).
    pub modules: usize,
    pub classes: usize,
    /// Links between classes (`depends`).
    pub links: usize,
    #[serde(rename = "entryPoints")]
    pub entry_points: usize,
    pub libraries: usize,
}

/// The same numbers for one project of the graph (see [`crate::graph::projects`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectCounts {
    pub id: String,
    pub path: String,
    pub lang: Language,
    /// Modules that hold at least one class of the project.
    pub modules: usize,
    pub classes: usize,
    #[serde(rename = "entryPoints")]
    pub entry_points: usize,
}

/// Works out how big a single-commit graph is, in all and per project (in the order of
/// `graph.projects`).
pub fn summarise_project(graph: &Graph) -> (ProjectSummary, Vec<ProjectCounts>) {
    let walk = Walk::new(graph);
    let entry_points = walk.entry_points();
    let mut project_of: HashMap<&str, &str> = HashMap::new();
    let mut module_pairs: HashSet<(&str, &str)> = HashSet::new();
    let mut classes = 0;
    for node in &graph.nodes {
        let Node::Class {
            id,
            project,
            module,
            ..
        } = node
        else {
            continue;
        };
        classes += 1;
        project_of.insert(id, project);
        module_pairs.insert((project, module));
    }
    let modules = module_pairs
        .iter()
        .map(|(_, module)| *module)
        .collect::<HashSet<_>>()
        .len();
    let summary = ProjectSummary {
        modules,
        classes,
        links: graph
            .links
            .iter()
            .filter(|l| l.kind == LinkKind::Depends)
            .count(),
        entry_points: entry_points.len(),
        libraries: graph
            .nodes
            .iter()
            .filter(|n| matches!(n, Node::Library { .. }))
            .count(),
    };
    let per_project = graph
        .projects
        .iter()
        .map(|p| ProjectCounts {
            id: p.id.clone(),
            path: p.path.clone(),
            lang: p.lang,
            modules: module_pairs.iter().filter(|(id, _)| *id == p.id).count(),
            classes: p.classes,
            entry_points: entry_points
                .iter()
                .filter(|(c, _)| project_of.get(c).is_some_and(|id| *id == p.id))
                .count(),
        })
        .collect();
    (summary, per_project)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::stacks::tests::{call, sample};
    use crate::model::{ClassType, Node};

    #[test]
    fn counts_classes_and_links() {
        let s = summarise(&sample());
        assert_eq!(
            s.classes,
            ClassCounts {
                added: 1,
                changed: 1,
                removed: 0
            }
        );
        assert_eq!(
            s.links,
            LinkCounts {
                added: 1,
                removed: 0
            }
        );
    }

    #[test]
    fn a_stack_is_touched_through_an_interface() {
        let s = summarise(&sample());
        assert_eq!(
            s.entry_points,
            EntryPoints {
                total: 2,
                touched: 1
            }
        );
    }

    #[test]
    fn an_added_call_touches_a_stack() {
        let mut g = sample();
        g.links[0].calls.push(call("find", "ping", Status::Added));
        // `find` also changed, but the added call alone would be enough.
        assert_eq!(summarise(&g).entry_points.touched, 2);
    }

    #[test]
    fn reads_on_plain_data_are_not_steps() {
        let mut g = sample();
        if let Node::Class { class_type, .. } = &mut g.nodes[1] {
            *class_type = ClassType::Record;
        }
        assert_eq!(summarise(&g).entry_points.touched, 0);
    }

    #[test]
    fn heavier_and_heaviest_methods() {
        let s = summarise(&sample());
        assert_eq!(s.heavier.count, 1);
        assert_eq!(
            s.heavier.largest,
            Some(Rise {
                class: "Store".into(),
                method: "find".into(),
                before: 3,
                after: 7
            })
        );
        let heaviest = s.heaviest.expect("has a heaviest method");
        assert_eq!(
            (heaviest.method.as_str(), heaviest.status),
            ("sort", Status::Added)
        );
        assert_eq!(heaviest.complexity.branches, 9);
    }
}
