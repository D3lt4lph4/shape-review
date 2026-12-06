//! Call stacks: the walk from a method down to what it calls, and the numbers the graph file
//! carries about it, so that every reader (the Entry points page, the merge request list) uses
//! the one rule written here rather than its own copy.
//!
//! - `touched` on a method: how many steps of the stack under it the branch touches;
//! - `stack` on an entry point: how many methods its stack reaches, its heaviest step, and how
//!   much heavier the branch made it.
//!
//! The rules are in `docs/graph-format.md`, "Call stacks".

use crate::graph::passes::GraphPass;
use crate::model::{
    ClassType, Complexity, Graph, HeaviestStep, Link, Method, MethodKind, Node, Relation,
    RisenStep, Stack, Status,
};
use std::collections::{HashMap, HashSet};

/// The pass that counts what each call stack reaches and what the branch touches in it (see [`annotate`]).
pub struct Stacks;

impl GraphPass for Stacks {
    fn name(&self) -> &'static str {
        "stacks"
    }

    fn apply(&self, graph: &mut Graph) {
        annotate(graph);
    }
}

/// Fills `touched` on every method and `stack` on every entry point of the graph.
pub fn annotate(graph: &mut Graph) {
    let found: Vec<(usize, usize, usize, Option<Stack>)> = {
        let walk = Walk::new(graph);
        let mut memo = HashMap::new();
        let mut found = Vec::new();
        for (ci, class) in walk.order.iter().enumerate() {
            for (mi, method) in class.methods.iter().enumerate() {
                let touched = walk.touched(class.id, method, &mut memo);
                let stack = walk
                    .is_entry_point(class, method)
                    .then(|| walk.stack(class.id, method));
                found.push((walk.nodes[ci], mi, touched, stack));
            }
        }
        found
    };
    for (node, mi, touched, stack) in found {
        if let Node::Class { methods, .. } = &mut graph.nodes[node] {
            methods[mi].touched = touched;
            methods[mi].stack = stack;
        }
    }
}

/// A class node, seen from the walk.
pub(crate) struct Class<'g> {
    pub id: &'g str,
    pub name: &'g str,
    pub status: Status,
    role: &'g str,
    interface: bool,
    /// Plain data: a DTO, an entity, a record or an enum. Calls on it are reads, not steps.
    data: bool,
    pub methods: &'g [Method],
}

/// One step down a call stack: a method of a class, reached by a call with a status.
struct Step<'g> {
    class: &'g str,
    /// `None` for a call to a method the graph does not list.
    method: Option<&'g Method>,
    call: Status,
}

/// The classes of a graph, indexed for walking down call stacks.
pub(crate) struct Walk<'g> {
    pub order: Vec<Class<'g>>,
    /// The index in `graph.nodes` of each class of `order`.
    nodes: Vec<usize>,
    by_id: HashMap<&'g str, usize>,
    /// The links leaving each class, towards another class, in graph order.
    out: HashMap<&'g str, Vec<&'g Link>>,
    /// The classes that extend or implement each class, at head.
    impls: HashMap<&'g str, Vec<&'g str>>,
}

/// A method of a class, as the walk names it: `<class id>#<method name>`.
pub(crate) type Key = (String, String);

/// A method the walk reached: its class id, the method, and the path of steps to it.
pub(crate) type Reached<'g> = (&'g str, &'g Method, Vec<Key>);

impl<'g> Walk<'g> {
    pub fn new(graph: &'g Graph) -> Walk<'g> {
        let (nodes, order): (Vec<usize>, Vec<Class>) = graph
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| class_of(n).map(|c| (i, c)))
            .unzip();
        let by_id: HashMap<&str, usize> =
            order.iter().enumerate().map(|(i, c)| (c.id, i)).collect();
        let mut out: HashMap<&str, Vec<&Link>> = HashMap::new();
        let mut impls: HashMap<&str, Vec<&str>> = HashMap::new();
        for link in &graph.links {
            if !by_id.contains_key(link.from.as_str()) || !by_id.contains_key(link.to.as_str()) {
                continue;
            }
            out.entry(&link.from).or_default().push(link);
            let inherits = link
                .relations
                .iter()
                .any(|r| matches!(r, Relation::Extends | Relation::Implements));
            if inherits && link.status != Status::Removed {
                impls.entry(&link.to).or_default().push(&link.from);
            }
        }
        Walk {
            order,
            nodes,
            by_id,
            out,
            impls,
        }
    }

    fn class(&self, id: &str) -> Option<&Class<'g>> {
        self.by_id.get(id).map(|&i| &self.order[i])
    }

    /// Every method of every class, in graph order.
    pub fn methods(&self) -> impl Iterator<Item = (&Class<'g>, &'g Method)> {
        self.order
            .iter()
            .flat_map(|c| c.methods.iter().map(move |m| (c, m)))
    }

    /// The entry points: methods of kind `endpoint`, leaving out a removed one that another
    /// method of the same name replaces. Each with the id of its class.
    pub fn entry_points(&self) -> Vec<(&'g str, &'g Method)> {
        self.methods()
            .filter(|(c, m)| self.is_entry_point(c, m))
            .map(|(c, m)| (c.id, m))
            .collect()
    }

    /// Whether `m` is an entry point of `c` (see [`Walk::entry_points`]).
    fn is_entry_point(&self, c: &Class<'g>, m: &Method) -> bool {
        m.kind == MethodKind::Endpoint
            && !(m.status == Status::Removed
                && c.methods
                    .iter()
                    .any(|o| o.name == m.name && o.status != Status::Removed))
    }

    /// What a method does next: its own helpers, then the methods it calls on other classes.
    /// Calls on plain data and on accessors are reads and are left out; a call on an interface
    /// goes to each class that implements the method.
    fn steps(&self, class: &Class<'g>, method: &'g Method) -> Vec<Step<'g>> {
        let mut steps = Vec::new();
        for name in &method.calls_self {
            if let Some(m) = method_named(class.methods, name) {
                steps.push(Step {
                    class: class.id,
                    method: Some(m),
                    call: Status::Unchanged,
                });
            }
        }
        let who = if method.constructor {
            class.name
        } else {
            &method.name
        };
        for link in self.out.get(class.id).into_iter().flatten() {
            let Some(target) = self.class(&link.to) else {
                continue;
            };
            for call in link
                .calls
                .iter()
                .filter(|c| c.from.iter().any(|f| f == who))
            {
                let tm = method_named(target.methods, &call.method);
                let read = target.data
                    || tm.is_some_and(|m| m.kind == MethodKind::Accessor)
                    || (target.role.is_empty() && is_getter(&call.method));
                if read {
                    continue;
                }
                let real: Vec<&Class> = self
                    .impls
                    .get(target.id)
                    .into_iter()
                    .flatten()
                    .filter_map(|id| self.class(id))
                    .filter(|i| method_named(i.methods, &call.method).is_some())
                    .collect();
                if target.interface && !real.is_empty() {
                    for i in real {
                        steps.push(Step {
                            class: i.id,
                            method: method_named(i.methods, &call.method),
                            call: call.status,
                        });
                    }
                } else {
                    steps.push(Step {
                        class: target.id,
                        method: tm,
                        call: call.status,
                    });
                }
            }
        }
        steps
    }

    /// How many steps of the stack under this method (itself included) the branch touches: the
    /// method when it is added, changed or removed, and below it each added or removed call to
    /// a method that is not itself counted, plus what each step's own stack counts. A method
    /// reached along two paths counts twice; a method already on the path above is not walked
    /// again.
    ///
    /// `memo` keeps the counts of methods whose stack meets no method twice on one path, which
    /// do not depend on the path that reaches them.
    pub fn touched(
        &self,
        class: &str,
        method: &'g Method,
        memo: &mut HashMap<Key, usize>,
    ) -> usize {
        self.touched_from(class, method, &mut HashSet::new(), memo)
            .0
    }

    /// The count, and whether the walk below met a method already on its path.
    fn touched_from(
        &self,
        class: &str,
        method: &'g Method,
        path: &mut HashSet<Key>,
        memo: &mut HashMap<Key, usize>,
    ) -> (usize, bool) {
        let key = (class.to_string(), method.name.clone());
        let Some(c) = self.class(class) else {
            return (0, false);
        };
        // Steps name methods by name; only the method a name stands for is kept in `memo` (not
        // a removed entry point with a namesake).
        let named = method_named(c.methods, &method.name).is_some_and(|m| std::ptr::eq(m, method));
        if let Some(&n) = memo.get(&key).filter(|_| named) {
            return (n, false);
        }
        if path.contains(&key) {
            return (0, true);
        }
        path.insert(key.clone());
        let mut n = usize::from(method.status != Status::Unchanged);
        let mut cut = false;
        for step in self.steps(c, method) {
            let step_changed = step.method.is_some_and(|m| m.status != Status::Unchanged);
            n += usize::from(step.call != Status::Unchanged && !step_changed);
            if let Some(m) = step.method {
                let (below, met) = self.touched_from(step.class, m, path, memo);
                n += below;
                cut |= met;
            }
        }
        path.remove(&key);
        if !cut && named {
            memo.insert(key, n);
        }
        (n, cut)
    }

    /// Every method of the stack under this one, itself included, once each, in the order a
    /// walk down the stack first meets them, with the path of steps that reaches it.
    pub(crate) fn below(&self, class: &'g str, method: &'g Method) -> Vec<Reached<'g>> {
        let mut seen = HashSet::new();
        let mut all = Vec::new();
        self.walk_below(class, method, Vec::new(), &mut seen, &mut all);
        all
    }

    fn walk_below(
        &self,
        class: &'g str,
        method: &'g Method,
        mut path: Vec<Key>,
        seen: &mut HashSet<Key>,
        all: &mut Vec<Reached<'g>>,
    ) {
        let key = (class.to_string(), method.name.clone());
        if !seen.insert(key.clone()) {
            return;
        }
        path.push(key);
        all.push((class, method, path.clone()));
        let Some(c) = self.class(class) else {
            return;
        };
        for step in self.steps(c, method) {
            if let Some(m) = step.method {
                self.walk_below(step.class, m, path.clone(), seen, all);
            }
        }
    }

    /// The numbers of the stack under an entry point.
    fn stack(&self, class: &'g str, method: &'g Method) -> Stack {
        let all = self.below(class, method);
        let mut stack = Stack {
            steps: all.len(),
            ..Stack::default()
        };
        let mut heaviest: Option<(Complexity, &Reached)> = None;
        let mut best_rise = 0;
        for entry in &all {
            let (class, m, _) = entry;
            let now = m.complexity;
            if now.branches > 0 && heaviest.is_none_or(|(h, _)| is_heavier(now, h)) {
                heaviest = Some((now, entry));
            }
            if m.status == Status::Unchanged {
                continue;
            }
            let rise = now.branches as i64 - before(m).branches as i64;
            stack.rise += rise;
            if rise > best_rise {
                best_rise = rise;
                stack.most_risen = Some(RisenStep {
                    class: class.to_string(),
                    method: m.name.clone(),
                    by: rise as usize,
                });
            }
        }
        stack.heaviest = heaviest.map(|(_, (class, m, path))| HeaviestStep {
            class: class.to_string(),
            method: m.name.clone(),
            path: path.iter().map(|(c, m)| format!("{c}#{m}")).collect(),
        });
        stack
    }
}

/// True when `a` is more complex than `b`: more branches, then deeper nesting, then deeper
/// loops.
pub(crate) fn is_heavier(a: Complexity, b: Complexity) -> bool {
    (a.branches, a.nesting, a.loop_depth) > (b.branches, b.nesting, b.loop_depth)
}

/// A method's complexity at base: none for an added one, `complexityBefore` for a changed one,
/// its own for the others.
fn before(m: &Method) -> Complexity {
    match m.status {
        Status::Added => Complexity::default(),
        _ => m.complexity_before.unwrap_or(m.complexity),
    }
}

/// The class view of a node, or `None` for packages and libraries.
fn class_of(node: &Node) -> Option<Class<'_>> {
    let Node::Class {
        id,
        name,
        status,
        role,
        class_type,
        methods,
        ..
    } = node
    else {
        return None;
    };
    Some(Class {
        id,
        name,
        status: *status,
        role,
        interface: *class_type == ClassType::Interface,
        data: role == "DTO"
            || role == "Entity"
            || matches!(class_type, ClassType::Record | ClassType::Enum),
        methods,
    })
}

/// The method called `name`: the first one still present, else the first removed one.
fn method_named<'g>(methods: &'g [Method], name: &str) -> Option<&'g Method> {
    let mut named = methods.iter().filter(|m| m.name == name);
    let first = named.clone().next();
    named.find(|m| m.status != Status::Removed).or(first)
}

/// `getX`, `isX` or `hasX`: a name that reads a value.
fn is_getter(name: &str) -> bool {
    ["get", "is", "has"].iter().any(|prefix| {
        name.strip_prefix(prefix)
            .and_then(|rest| rest.chars().next())
            .is_some_and(|c| c.is_ascii_uppercase())
    })
}

#[cfg(test)]
pub(crate) mod tests;
