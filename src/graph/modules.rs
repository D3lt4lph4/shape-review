//! Modules: the boxes a map is made of. Each class node says which package is its module. A
//! module is a package right below the root of its language's tree, except that a module that
//! dwarfs the rest of its project is drawn as its sub-packages instead, so that one oversized
//! module does not hide what is inside it. The rule is under "Modules" in `docs/graph-format.md`.

use crate::graph::passes::GraphPass;
use crate::model::{Graph, Node};
use std::collections::{BTreeSet, HashMap, HashSet};

/// A module is only split when it holds at least this many classes.
const SPLIT_FROM: usize = 20;

/// A sub-package becomes a module of its own only when it holds at least one class in this many
/// of the module being split; smaller ones stay in it.
const PART_OF: usize = 12;

/// A module holding between a third and half of its project is split only when it is at least
/// this many times the next largest module.
const DWARFS_BY: usize = 2;

/// How many times a module may be split into its sub-packages, one level each time.
const MAX_DEPTH: usize = 6;

/// One class on its way to a module: the packages from the root of its tree down to its own,
/// and which of them is its module for now.
struct Placed {
    /// The project of the class, or its language when the graph has no projects.
    group: String,
    chain: Vec<String>,
    level: usize,
}

/// The pass that says which module each class belongs to (see [`annotate`]).
pub struct Modules;

impl GraphPass for Modules {
    fn name(&self) -> &'static str {
        "modules"
    }

    fn apply(&self, graph: &mut Graph) {
        annotate(graph);
    }
}

/// Sets `module` on every class node.
pub fn annotate(graph: &mut Graph) {
    // Package id -> (parent, has a language).
    let packages: HashMap<String, (Option<String>, bool)> = graph
        .nodes
        .iter()
        .filter_map(|n| match n {
            Node::Package {
                id, parent, lang, ..
            } => Some((id.clone(), (parent.clone(), lang.is_some()))),
            _ => None,
        })
        .collect();
    let mut placed: Vec<Placed> = graph
        .nodes
        .iter()
        .filter_map(|n| match n {
            Node::Class {
                parent,
                project,
                lang,
                ..
            } => {
                let chain = chain_of(parent, &packages);
                Some(Placed {
                    group: if project.is_empty() {
                        lang.name().to_string()
                    } else {
                        project.clone()
                    },
                    // Right below the root, or the root itself for a class that sits in it.
                    level: usize::from(chain.len() > 1),
                    chain,
                })
            }
            _ => None,
        })
        .collect();
    split_dominant(&mut placed);
    let mut modules = placed.into_iter().map(|p| p.chain[p.level].clone());
    for node in &mut graph.nodes {
        if let Node::Class { module, .. } = node {
            *module = modules.next().unwrap_or_default();
        }
    }
}

/// The packages from the root of the language's tree down to `package`. The common top of a
/// graph with several languages (a package without a language) is not part of it.
fn chain_of(package: &str, packages: &HashMap<String, (Option<String>, bool)>) -> Vec<String> {
    let mut chain = vec![package.to_string()];
    let mut seen = HashSet::from([package.to_string()]);
    let mut at = package;
    while let Some((Some(up), _)) = packages.get(at) {
        let in_tree = matches!(packages.get(up.as_str()), Some((_, true)));
        if !in_tree || !seen.insert(up.clone()) {
            break;
        }
        chain.push(up.clone());
        at = up;
    }
    chain.reverse();
    chain
}

/// While one module is oversized, its larger sub-packages (a twelfth of its classes or more each)
/// become modules of their own; the classes directly in
/// it and its smaller sub-packages stay. A module with fewer than two such sub-packages, or
/// fewer than [`SPLIT_FROM`] classes, is left whole.
///
/// Oversized: more than half of the classes of its project, or more than a third while being at
/// least twice the next largest module.
fn split_dominant(placed: &mut [Placed]) {
    let mut totals: HashMap<String, usize> = HashMap::new();
    for p in placed.iter() {
        *totals.entry(p.group.clone()).or_default() += 1;
    }
    for _ in 0..MAX_DEPTH {
        let mut sizes: HashMap<(String, String), usize> = HashMap::new();
        let mut parts: HashMap<(String, String), HashMap<String, usize>> = HashMap::new();
        for p in placed.iter() {
            let key = (p.group.clone(), p.chain[p.level].clone());
            *sizes.entry(key.clone()).or_default() += 1;
            if let Some(sub) = p.chain.get(p.level + 1) {
                *parts
                    .entry(key)
                    .or_default()
                    .entry(sub.clone())
                    .or_default() += 1;
            }
        }
        // The sub-packages that leave each dominant module.
        let mut leaving: HashSet<(String, String)> = HashSet::new();
        for (key, size) in &sizes {
            let total = totals[&key.0];
            let next_largest = sizes
                .iter()
                .filter(|(other, _)| other.0 == key.0 && other.1 != key.1)
                .map(|(_, n)| *n)
                .max()
                .unwrap_or(0);
            let oversized =
                size * 2 > total || (size * 3 > total && *size >= DWARFS_BY * next_largest);
            if *size < SPLIT_FROM || !oversized {
                continue;
            }
            let large: BTreeSet<&String> = parts
                .get(key)
                .into_iter()
                .flatten()
                .filter(|(_, n)| *n * PART_OF >= *size)
                .map(|(sub, _)| sub)
                .collect();
            if large.len() >= 2 {
                leaving.extend(large.into_iter().map(|sub| (key.0.clone(), sub.clone())));
            }
        }
        if leaving.is_empty() {
            break;
        }
        for p in placed.iter_mut() {
            if let Some(sub) = p.chain.get(p.level + 1) {
                if leaving.contains(&(p.group.clone(), sub.clone())) {
                    p.level += 1;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(group: &str, chain: &[&str]) -> Placed {
        let chain: Vec<String> = chain.iter().map(|s| s.to_string()).collect();
        Placed {
            group: group.to_string(),
            level: usize::from(chain.len() > 1),
            chain,
        }
    }

    fn modules(mut all: Vec<Placed>) -> Vec<String> {
        split_dominant(&mut all);
        all.into_iter().map(|p| p.chain[p.level].clone()).collect()
    }

    /// `n` classes with the same chain of packages.
    fn many(n: usize, chain: &[&str]) -> Vec<Placed> {
        (0..n).map(|_| placed("p", chain)).collect()
    }

    fn count(found: &[String], module: &str) -> usize {
        found.iter().filter(|m| *m == module).count()
    }

    #[test]
    fn a_module_is_the_package_right_below_the_root() {
        let found = modules(vec![
            placed("p", &["app", "app.web", "app.web.dto"]),
            placed("p", &["app", "app.core"]),
            placed("p", &["app"]),
        ]);
        assert_eq!(found, ["app.web", "app.core", "app"]);
    }

    #[test]
    fn a_module_holding_most_of_the_project_is_split_into_its_sub_packages() {
        let mut all = many(10, &["c", "c.model"]);
        all.extend(many(5, &["c", "c.extract"]));
        all.extend(many(12, &["c", "c.extract", "c.extract.rust"]));
        all.extend(many(
            9,
            &["c", "c.extract", "c.extract.ts", "c.extract.ts.body"],
        ));
        let found = modules(all);
        assert_eq!(count(&found, "c.model"), 10);
        assert_eq!(count(&found, "c.extract"), 5, "classes right in it stay");
        assert_eq!(count(&found, "c.extract.rust"), 12);
        assert_eq!(count(&found, "c.extract.ts"), 9, "one level down, not two");
    }

    #[test]
    fn a_split_goes_on_while_one_part_still_holds_most() {
        let mut all = many(4, &["c", "c.a"]);
        all.extend(many(6, &["c", "c.big", "c.big.x"]));
        all.extend(many(15, &["c", "c.big", "c.big.y", "c.big.y.one"]));
        all.extend(many(15, &["c", "c.big", "c.big.y", "c.big.y.two"]));
        let found = modules(all);
        assert_eq!(count(&found, "c.big.x"), 6);
        assert_eq!(count(&found, "c.big.y.one"), 15);
        assert_eq!(count(&found, "c.big.y.two"), 15);
    }

    #[test]
    fn a_small_module_or_one_with_a_single_sub_package_is_left_whole() {
        let mut small = many(3, &["c", "c.a"]);
        small.extend(many(6, &["c", "c.b", "c.b.x"]));
        small.extend(many(6, &["c", "c.b", "c.b.y"]));
        assert_eq!(count(&modules(small), "c.b"), 12, "fewer than 20 classes");

        let mut single = many(5, &["c", "c.a"]);
        single.extend(many(30, &["c", "c.b", "c.b.only"]));
        assert_eq!(count(&modules(single), "c.b"), 30, "nothing to tell apart");
    }

    #[test]
    fn small_sub_packages_stay_in_the_module_that_is_split() {
        let mut all = many(10, &["c", "c.model"]);
        all.extend(many(4, &["c", "c.extract"]));
        all.extend(many(1, &["c", "c.extract", "c.extract.source"]));
        all.extend(many(2, &["c", "c.extract", "c.extract.lexer"]));
        all.extend(many(14, &["c", "c.extract", "c.extract.rust"]));
        all.extend(many(20, &["c", "c.extract", "c.extract.ts"]));
        let found = modules(all);
        assert_eq!(
            count(&found, "c.extract"),
            7,
            "its own classes and its small parts"
        );
        assert_eq!(count(&found, "c.extract.rust"), 14);
        assert_eq!(count(&found, "c.extract.ts"), 20);
        assert_eq!(count(&found, "c.extract.lexer"), 0);
    }

    #[test]
    fn a_module_under_half_is_split_when_it_dwarfs_the_others() {
        // 40 of 100, and four times the next one.
        let mut all = many(20, &["c", "c.big", "c.big.x"]);
        all.extend(many(20, &["c", "c.big", "c.big.y"]));
        for other in ["c.a", "c.b", "c.d", "c.e", "c.f", "c.g"] {
            all.extend(many(10, &["c", other]));
        }
        let found = modules(all);
        assert_eq!(count(&found, "c.big.x"), 20);
        assert_eq!(count(&found, "c.big"), 0);

        // 40 of 100 and exactly twice the next one: still split.
        let mut twice = many(20, &["c", "c.big", "c.big.x"]);
        twice.extend(many(20, &["c", "c.big", "c.big.y"]));
        twice.extend(many(20, &["c", "c.a"]));
        for other in ["c.b", "c.d", "c.e", "c.f"] {
            twice.extend(many(10, &["c", other]));
        }
        let found = modules(twice);
        assert_eq!(count(&found, "c.big.x"), 20);
        assert_eq!(count(&found, "c.big"), 0);

        // 40 of 100 beside another of 30: two large modules, neither is split.
        let mut two = many(20, &["c", "c.big", "c.big.x"]);
        two.extend(many(20, &["c", "c.big", "c.big.y"]));
        two.extend(many(15, &["c", "c.also", "c.also.x"]));
        two.extend(many(15, &["c", "c.also", "c.also.y"]));
        two.extend(many(30, &["c", "c.rest"]));
        let found = modules(two);
        assert_eq!(count(&found, "c.big"), 40);
        assert_eq!(count(&found, "c.also"), 30);
    }

    #[test]
    fn each_project_is_judged_on_its_own() {
        let mut all = many(30, &["front", "front.views", "front.views.a"]);
        all.extend(many(30, &["front", "front.views", "front.views.b"]));
        all.extend(many(10, &["front", "front.stores"]));
        // A large back end does not make the front end's biggest module look small.
        all.extend((0..500).map(|i| {
            placed(
                "back",
                &["back", if i % 2 == 0 { "back.a" } else { "back.b" }],
            )
        }));
        let found = modules(all);
        assert_eq!(count(&found, "front.views.a"), 30);
        assert_eq!(count(&found, "back.a"), 250);
    }
}
