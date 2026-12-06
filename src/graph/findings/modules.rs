//! Findings about modules: loops of dependencies between them, new dependencies, new modules.

use super::words::{capped, list, plural, short_list};
use super::{Cls, Edge, View};
use crate::model::{Evidence, Finding, FindingKind, Status};
use std::collections::{BTreeMap, HashMap};

impl<'g> View<'g> {
    /// The class links between modules of the same language, by pair of modules.
    pub(super) fn module_edges(&self) -> BTreeMap<(usize, usize), Edge<'g>> {
        let mut edges: BTreeMap<(usize, usize), Edge> = BTreeMap::new();
        for &l in &self.depends {
            let (a, b) = (self.by_id[l.from.as_str()], self.by_id[l.to.as_str()]);
            let (ma, mb) = (self.classes[a].module, self.classes[b].module);
            if ma == mb || self.modules[ma].lang != self.modules[mb].lang {
                continue;
            }
            let e = edges.entry((ma, mb)).or_default();
            e.base += usize::from(l.status != Status::Added);
            e.head += usize::from(l.status != Status::Removed);
            e.links.push(l);
        }
        for e in edges.values_mut() {
            e.links
                .sort_by_key(|l| (l.status != Status::Added, l.calls.is_empty()));
        }
        edges
    }

    /// The modules that depend on each other in a loop, at base or at head: each strongly
    /// connected set of two or more modules, in order of their first module.
    pub(super) fn module_loops(
        &self,
        edges: &BTreeMap<(usize, usize), Edge>,
        head: bool,
    ) -> Vec<Vec<usize>> {
        let mut next: Vec<Vec<usize>> = vec![Vec::new(); self.modules.len()];
        for (&(a, b), e) in edges {
            if (if head { e.head } else { e.base }) > 0 {
                next[a].push(b);
            }
        }
        let mut loops = strongly_connected(&next);
        loops.retain(|set| set.len() > 1);
        for set in &mut loops {
            set.sort_unstable();
        }
        loops.sort();
        loops
    }

    pub(super) fn module_names(&self, set: &[usize]) -> Vec<String> {
        set.iter().map(|&m| self.modules[m].name.clone()).collect()
    }

    /// One line about the class links behind an arrow between two modules.
    pub(super) fn edge_evidence(&self, a: usize, b: usize, e: &Edge, count: bool) -> Evidence {
        let l = e.links[0];
        let mut text = format!("{} → {}", self.modules[a].name, self.modules[b].name);
        if count {
            text += &format!(", {}", plural(e.head, "link", "links"));
        }
        text += &format!(": {}", self.link_words(l));
        Evidence {
            text,
            spot: self.spot(&l.from, None),
        }
    }

    /// Modules that depend on each other in a loop at head and did not at base (or in a smaller
    /// loop), with the set of modules of each.
    pub(super) fn new_cycles(&self) -> Vec<(Vec<usize>, Finding)> {
        let edges = self.module_edges();
        let before = self.module_loops(&edges, false);
        let mut found = Vec::new();
        for set in self.module_loops(&edges, true) {
            let was = before
                .iter()
                .map(|b| {
                    b.iter()
                        .copied()
                        .filter(|m| set.contains(m))
                        .collect::<Vec<_>>()
                })
                .max_by_key(Vec::len)
                .unwrap_or_default();
            if was.len() == set.len() {
                continue;
            }
            let names = self.module_names(&set);
            let now = if set.len() == 2 {
                "now depend on each other"
            } else {
                "now depend on each other in a loop"
            };
            let text = if was.len() > 1 {
                format!(
                    "{} {now}; before, only {} did.",
                    list(&names),
                    list(&self.module_names(&was))
                )
            } else {
                format!("{} {now}.", list(&names))
            };
            let fresh: Vec<Evidence> = edges
                .iter()
                .filter(|(&(a, b), e)| {
                    set.contains(&a) && set.contains(&b) && e.head > 0 && e.base == 0
                })
                .map(|(&(a, b), e)| self.edge_evidence(a, b, e, false))
                .collect();
            let spot = fresh.first().map(|e| e.spot.clone()).unwrap_or_default();
            found.push((
                set,
                Finding {
                    kind: FindingKind::Cycle,
                    text,
                    spot,
                    evidence: capped(fresh),
                },
            ));
        }
        found
    }

    /// Loops between modules in a single commit, with the lightest arrows of each first: the
    /// ones where the loop is easiest to cut.
    pub(super) fn standing_cycles(&self) -> Vec<Finding> {
        let edges = self.module_edges();
        self.module_loops(&edges, true)
            .into_iter()
            .map(|set| {
                let names = self.module_names(&set);
                let mut inside: Vec<(usize, usize, &Edge)> = edges
                    .iter()
                    .filter(|(&(a, b), e)| set.contains(&a) && set.contains(&b) && e.head > 0)
                    .map(|(&(a, b), e)| (a, b, e))
                    .collect();
                inside.sort_by_key(|(_, _, e)| e.head);
                let evidence: Vec<Evidence> = inside
                    .iter()
                    .map(|&(a, b, e)| self.edge_evidence(a, b, e, true))
                    .collect();
                let text = if set.len() == 2 {
                    format!("{} depend on each other.", list(&names))
                } else {
                    format!("{} depend on each other in a loop.", list(&names))
                };
                Finding {
                    kind: FindingKind::Cycle,
                    text,
                    spot: evidence.first().map(|e| e.spot.clone()).unwrap_or_default(),
                    evidence: capped(evidence),
                }
            })
            .collect()
    }

    /// Pairs of modules that existed at base with no link between them, and are linked at head.
    pub(super) fn new_module_dependencies(&self, in_cycle: &[Vec<usize>]) -> Option<Finding> {
        let edges = self.module_edges();
        let fresh: Vec<Evidence> = edges
            .iter()
            .filter(|(&(a, b), e)| {
                e.head > 0
                    && e.base == 0
                    && self.modules[a].at_base
                    && self.modules[b].at_base
                    && !in_cycle.iter().any(|s| s.contains(&a) && s.contains(&b))
            })
            .map(|(&(a, b), e)| self.edge_evidence(a, b, e, false))
            .collect();
        if fresh.is_empty() {
            return None;
        }
        let arrows: Vec<String> = fresh
            .iter()
            .map(|e| e.text.split(':').next().unwrap_or_default().to_string())
            .collect();
        let text = if arrows.len() == 1 {
            let (a, b) = arrows[0].split_once(" → ").unwrap_or_default();
            format!("{a} now depends on {b}.")
        } else {
            format!("New dependencies between modules: {}.", short_list(&arrows))
        };
        Some(Finding {
            kind: FindingKind::ModuleDependency,
            text,
            spot: fresh[0].spot.clone(),
            evidence: capped(fresh),
        })
    }

    /// Modules whose every class the branch adds.
    pub(super) fn new_modules(&self) -> Vec<Finding> {
        let mut found = Vec::new();
        for (mi, m) in self.modules.iter().enumerate() {
            if m.at_base || !m.at_head {
                continue;
            }
            let mine: Vec<&Cls> = self.classes.iter().filter(|c| c.module == mi).collect();
            // Who uses each class of it, from other modules.
            let mut used: HashMap<usize, usize> = HashMap::new();
            let mut callers: Vec<String> = Vec::new();
            for &l in &self.depends {
                let (a, b) = (self.by_id[l.from.as_str()], self.by_id[l.to.as_str()]);
                if self.classes[b].module != mi || self.classes[a].module == mi {
                    continue;
                }
                *used.entry(b).or_default() += 1;
                let name = &self.modules[self.classes[a].module].name;
                if !callers.contains(name) {
                    callers.push(name.clone());
                }
            }
            let mut text = format!(
                "A new module, {}, with {}.",
                m.name,
                plural(mine.len(), "class", "classes")
            );
            if !callers.is_empty() {
                text += &format!(" Used from {}.", list(&callers));
            }
            let mut top: Vec<&Cls> = mine.clone();
            top.sort_by_key(|c| std::cmp::Reverse(used.get(&self.by_id[c.id]).copied()));
            let evidence: Vec<Evidence> = top
                .iter()
                .take(3)
                .map(|c| Evidence {
                    text: if c.summary.is_empty() {
                        c.name.to_string()
                    } else {
                        format!("{}: {}", c.name, c.summary)
                    },
                    spot: self.spot(c.id, None),
                })
                .collect();
            found.push(Finding {
                kind: FindingKind::NewModule,
                text,
                spot: evidence.first().map(|e| e.spot.clone()).unwrap_or_default(),
                evidence,
            });
        }
        found
    }
}

/// The strongly connected sets of a directed graph given by its successors (Tarjan's
/// algorithm), each set once.
pub(super) fn strongly_connected(next: &[Vec<usize>]) -> Vec<Vec<usize>> {
    struct State<'a> {
        next: &'a [Vec<usize>],
        index: Vec<Option<usize>>,
        low: Vec<usize>,
        on_stack: Vec<bool>,
        stack: Vec<usize>,
        counter: usize,
        sets: Vec<Vec<usize>>,
    }
    fn visit(s: &mut State, v: usize) {
        s.index[v] = Some(s.counter);
        s.low[v] = s.counter;
        s.counter += 1;
        s.stack.push(v);
        s.on_stack[v] = true;
        for i in 0..s.next[v].len() {
            let w = s.next[v][i];
            match s.index[w] {
                None => {
                    visit(s, w);
                    s.low[v] = s.low[v].min(s.low[w]);
                }
                Some(iw) if s.on_stack[w] => s.low[v] = s.low[v].min(iw),
                Some(_) => {}
            }
        }
        if Some(s.low[v]) == s.index[v] {
            let mut set = Vec::new();
            while let Some(w) = s.stack.pop() {
                s.on_stack[w] = false;
                set.push(w);
                if w == v {
                    break;
                }
            }
            s.sets.push(set);
        }
    }
    let n = next.len();
    let mut s = State {
        next,
        index: vec![None; n],
        low: vec![0; n],
        on_stack: vec![false; n],
        stack: Vec::new(),
        counter: 0,
        sets: Vec::new(),
    };
    for v in 0..n {
        if s.index[v].is_none() {
            visit(&mut s, v);
        }
    }
    s.sets
}
