//! Findings: the few things a reviewer of architecture and algorithms should look at first,
//! picked out of a graph by fixed rules, each as one plain sentence with the evidence behind it
//! and where to look (a class on the map, a step of a call stack).
//!
//! A comparison graph gets what the branch changes: modules that start depending on each
//! other in a loop, front-end requests that lose their back-end endpoint, HTTP requests and
//! repository calls newly made inside a loop, methods made markedly heavier, entry points that
//! appear or go, new dependencies between modules, libraries a module starts using. A graph of a
//! single commit gets the standing facts instead: loops between modules, the heaviest methods,
//! requests and repository calls made inside loops, libraries that do the same job.
//!
//! The rules are in `docs/graph-format.md`, "Findings". Every reader shows these, so that the
//! review page, a text report or a CI check never keep their own copy of a rule.

mod complexity;
mod functional_model;
mod libraries;
mod loops;
mod modules;
mod moved;
mod surface;
mod words;

use crate::graph::passes::GraphPass;
use crate::graph::stacks::Walk;
use crate::model::Language;
use crate::model::{
    ClassType, Finding, Graph, Link, LinkKind, Method, Node, Spot, Status, TriggerKind,
};
use std::collections::HashMap;

/// No more findings than this: the list is meant to be read first, not searched.
const MAX_FINDINGS: usize = 10;
/// No more evidence lines under one finding than this; the rest are counted in a last line.
const MAX_EVIDENCE: usize = 4;
/// No more separate findings of one kind (loop calls, heavier methods) than this.
const MAX_EACH: usize = 3;

/// The pass that picks out what a reviewer should look at first (see [`annotate`]).
pub struct Findings;

impl GraphPass for Findings {
    fn name(&self) -> &'static str {
        "findings"
    }

    fn apply(&self, graph: &mut Graph) {
        annotate(graph);
    }
}

/// Fills `findings` on the graph.
pub fn annotate(graph: &mut Graph) {
    graph.findings = find(graph);
}

/// The findings of a graph, most important first.
pub fn find(graph: &Graph) -> Vec<Finding> {
    let v = View::new(graph);
    let mut found = if graph.base.is_none() {
        v.standing()
    } else {
        v.changes()
    };
    found.truncate(MAX_FINDINGS);
    found
}

/// A class, as the rules see it.
struct Cls<'g> {
    id: &'g str,
    name: &'g str,
    status: Status,
    role: &'g str,
    class_type: ClassType,
    lang: Language,
    summary: &'g str,
    methods: &'g [Method],
    /// Index in [`View::modules`].
    module: usize,
}

impl<'g> Cls<'g> {
    /// Plain data: a DTO, an entity, a record or an enum.
    fn data(&self) -> bool {
        self.role == "DTO"
            || self.role == "Entity"
            || matches!(self.class_type, ClassType::Record | ClassType::Enum)
    }

    /// `Name.method()`, or `Name::method()` in Rust.
    fn call(&self, method: &str) -> String {
        let sep = self.lang.member_separator();
        format!("{}{sep}{method}()", self.name)
    }

    /// The method called `name`: the first one still present, else the first removed one.
    fn method(&self, name: &str) -> Option<&'g Method> {
        let mut named = self.methods.iter().filter(|m| m.name == name);
        let first = named.clone().next();
        named.find(|m| m.status != Status::Removed).or(first)
    }
}

/// A module: the package right below the root of a language's tree (or that root, for the
/// classes declared in it).
struct Module {
    name: String,
    lang: Option<Language>,
    /// Some class of it exists at base (not added), at head (not removed).
    at_base: bool,
    at_head: bool,
}

/// The class links between two modules, at base and at head.
#[derive(Default)]
struct Edge<'g> {
    base: usize,
    head: usize,
    /// Every link between them, added ones first.
    links: Vec<&'g Link>,
}

/// What kind of call a call made inside a loop is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LoopKind {
    Request,
    Repository,
    /// A call to a method that loops itself.
    Nested,
}

/// A call made inside a loop body.
struct LoopCall<'g> {
    from: usize,
    method: &'g Method,
    to: usize,
    called: &'g str,
    target: Option<&'g Method>,
    kind: LoopKind,
    /// The branch adds the call, or the method that makes it.
    new: bool,
}

/// An entry point that the outside world sees: an HTTP endpoint, a page, a Rust entry point,
/// a scheduled job or an event listener (not the handlers inside a page).
struct Surface<'g> {
    class: usize,
    method: &'g Method,
    label: String,
}

/// The graph, indexed for the rules.
struct View<'g> {
    graph: &'g Graph,
    classes: Vec<Cls<'g>>,
    by_id: HashMap<&'g str, usize>,
    modules: Vec<Module>,
    /// Links between two classes.
    depends: Vec<&'g Link>,
    /// Links from a class to a library.
    uses: Vec<&'g Link>,
    libraries: HashMap<&'g str, (&'g str, Status)>,
    /// For each method an entry point reaches, the path of steps that best reaches it.
    paths: HashMap<(String, String), Vec<String>>,
}

impl<'g> View<'g> {
    fn new(graph: &'g Graph) -> View<'g> {
        struct Pkg<'g> {
            name: &'g str,
            parent: Option<&'g str>,
            lang: Option<Language>,
        }
        let mut packages: HashMap<&str, Pkg> = HashMap::new();
        let mut libraries = HashMap::new();
        for node in &graph.nodes {
            match node {
                Node::Package {
                    id,
                    name,
                    parent,
                    lang,
                    ..
                } => {
                    packages.insert(
                        id,
                        Pkg {
                            name,
                            parent: parent.as_deref(),
                            lang: *lang,
                        },
                    );
                }
                Node::Library {
                    id, name, status, ..
                } => {
                    libraries.insert(id.as_str(), (name.as_str(), *status));
                }
                _ => {}
            }
        }
        // The module of a class: below the topmost package of its chain that has a language.
        let mut module_ids: Vec<&str> = Vec::new();
        let mut module_roots: Vec<String> = Vec::new();
        let mut module_of_pkg: HashMap<&str, usize> = HashMap::new();
        let mut classes = Vec::new();
        for node in &graph.nodes {
            let Node::Class {
                id,
                name,
                status,
                parent,
                class_type,
                role,
                summary,
                lang,
                methods,
                ..
            } = node
            else {
                continue;
            };
            let mut chain = vec![parent.as_str()];
            while let Some(up) = packages
                .get(chain[chain.len() - 1])
                .and_then(|p| p.parent)
                .filter(|up| packages.contains_key(up) && !chain.contains(up))
            {
                chain.push(up);
            }
            let root = chain
                .iter()
                .rposition(|p| packages.get(p).is_some_and(|p| p.lang.is_some()))
                .unwrap_or(chain.len() - 1);
            let module = chain[root.saturating_sub(1)];
            let root_name = packages
                .get(chain[root])
                .map_or(String::new(), |p| p.name.to_string());
            let index = *module_of_pkg.entry(module).or_insert_with(|| {
                module_ids.push(module);
                module_roots.push(root_name);
                module_ids.len() - 1
            });
            classes.push(Cls {
                id,
                name,
                status: *status,
                role,
                class_type: *class_type,
                lang: *lang,
                summary,
                methods,
                module: index,
            });
        }
        let mut modules: Vec<Module> = module_ids
            .iter()
            .map(|id| {
                let p = packages.get(id);
                Module {
                    name: p
                        .map_or(id.trim_start_matches("pkg:"), |p| p.name)
                        .to_string(),
                    lang: p.and_then(|p| p.lang),
                    at_base: false,
                    at_head: false,
                }
            })
            .collect();
        for c in &classes {
            modules[c.module].at_base |= c.status != Status::Added;
            modules[c.module].at_head |= c.status != Status::Removed;
        }
        // Two modules of the same name in two languages: each is named after its language's
        // root too (`btlr.auth`, `frontend.auth`).
        let mut seen: HashMap<String, usize> = HashMap::new();
        for m in &modules {
            *seen.entry(m.name.clone()).or_default() += 1;
        }
        for (m, root) in modules.iter_mut().zip(&module_roots) {
            if seen[&m.name] > 1 && root != &m.name {
                let short = root.rsplit('.').next().unwrap_or(root);
                m.name = format!("{short}.{}", m.name);
            }
        }
        let by_id: HashMap<&str, usize> =
            classes.iter().enumerate().map(|(i, c)| (c.id, i)).collect();
        let depends = graph
            .links
            .iter()
            .filter(|l| {
                l.kind == LinkKind::Depends
                    && l.from != l.to
                    && by_id.contains_key(l.from.as_str())
                    && by_id.contains_key(l.to.as_str())
            })
            .collect();
        let uses = graph
            .links
            .iter()
            .filter(|l| {
                l.kind == LinkKind::Uses
                    && by_id.contains_key(l.from.as_str())
                    && libraries.contains_key(l.to.as_str())
            })
            .collect();
        let mut view = View {
            graph,
            classes,
            by_id,
            modules,
            depends,
            uses,
            libraries,
            paths: HashMap::new(),
        };
        view.paths = view.best_paths();
        view
    }

    fn class(&self, id: &str) -> Option<&Cls<'g>> {
        self.by_id.get(id).map(|&i| &self.classes[i])
    }

    /// For each method some entry point reaches, the path from the entry point that suits a
    /// reviewer best: from an entry point the branch touches, then from a request or a page,
    /// then the shortest.
    fn best_paths(&self) -> HashMap<(String, String), Vec<String>> {
        let walk = Walk::new(self.graph);
        let mut best: HashMap<(String, String), Ranked> = HashMap::new();
        for (class, method) in walk.entry_points() {
            let lang = self.class(class).map_or(Language::Java, |c| c.lang);
            let kind = if method.http.is_some()
                || lang == Language::Rust
                || method
                    .trigger
                    .as_ref()
                    .is_some_and(|t| t.kind == TriggerKind::Route)
            {
                0
            } else if method
                .trigger
                .as_ref()
                .is_some_and(|t| t.kind == TriggerKind::Event)
            {
                1
            } else {
                2
            };
            for (c, m, path) in walk.below(class, method) {
                let rank = (method.touched == 0, kind, path.len());
                let key = (c.to_string(), m.name.clone());
                if best.get(&key).is_none_or(|(r, _)| rank < *r) {
                    let steps = path.iter().map(|(c, m)| format!("{c}#{m}")).collect();
                    best.insert(key, (rank, steps));
                }
            }
        }
        best.into_iter().map(|(k, (_, p))| (k, p)).collect()
    }

    /// Where to look at a class, and at one of its methods in a call stack.
    fn spot(&self, class: &str, method: Option<&str>) -> Spot {
        Spot {
            class: Some(class.to_string()),
            path: method
                .and_then(|m| self.paths.get(&(class.to_string(), m.to_string())))
                .cloned()
                .unwrap_or_default(),
            element: None,
        }
    }

    /// Where to look at a call: the step that makes it, then the step it reaches.
    fn call_spot(&self, from: &str, method: &str, to: &str, called: &str) -> Spot {
        let mut spot = self.spot(from, Some(method));
        if !spot.path.is_empty() {
            spot.path.push(format!("{to}#{called}"));
        }
        spot
    }

    // ---------------------------------------------------------------- the two lists

    /// What the branch changes, most important first.
    fn changes(&self) -> Vec<Finding> {
        let mut found = self.functional_model();
        let cycles = self.new_cycles();
        let in_cycle: Vec<Vec<usize>> = cycles.iter().map(|(set, _)| set.clone()).collect();
        found.extend(cycles.into_iter().map(|(_, f)| f));
        found.extend(self.request_mismatches());
        let calls = self.loop_calls();
        found.extend(self.new_loop_requests(&calls));
        found.extend(self.heavier());
        found.extend(self.new_heavy());
        let surface = self.surface_changes();
        found.extend(surface.gone);
        found.extend(self.new_modules());
        found.extend(self.new_module_dependencies(&in_cycle));
        found.extend(self.overlaps(true));
        found.extend(self.libraries());
        found.extend(surface.added);
        found.extend(surface.reshaped);
        found.extend(self.loops_in_loops(&calls, true));
        found.extend(self.moved());
        found
    }

    /// What is wrong with the functional model, or with its place in the code.
    fn functional_model(&self) -> Vec<Finding> {
        self.refused_model_file()
            .into_iter()
            .chain(self.unclassified_model())
            .chain(self.missing_code())
            .chain(self.guards_without_mechanism())
            .chain(self.invariants_without_test())
            .collect()
    }

    /// What stands out in a single commit, most important first.
    fn standing(&self) -> Vec<Finding> {
        let mut found = self.functional_model();
        found.extend(self.standing_cycles());
        let calls = self.loop_calls();
        found.extend(self.standing_loop_requests(&calls));
        found.extend(self.heaviest());
        found.extend(self.overlaps(false));
        found.extend(self.unserved_requests());
        found.extend(self.loops_in_loops(&calls, false));
        found
    }
}

/// A path of steps, with how well it suits a reviewer (lower is better).
type Ranked = ((bool, u8, usize), Vec<String>);

/// The entry point findings of a comparison.
#[derive(Default)]
struct SurfaceChanges {
    added: Option<Finding>,
    gone: Option<Finding>,
    reshaped: Option<Finding>,
}

#[cfg(test)]
mod tests;
