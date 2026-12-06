//! Findings about the weight of methods: made heavier, new and heavy, the heaviest.

use super::words::{capped, plural};
use super::{Cls, View, MAX_EACH};
use crate::graph::stacks::is_heavier;
use crate::model::{Complexity, Evidence, Finding, FindingKind, Method, Status};

impl<'g> View<'g> {
    /// Changed methods made markedly heavier: three branches more, a loop level more, or two
    /// levels of nesting more. The ones whose branches rose most first.
    pub(super) fn heavier(&self) -> Vec<Finding> {
        let mut found: Vec<(i64, Finding)> = Vec::new();
        for c in &self.classes {
            for m in c.methods.iter().filter(|m| m.status == Status::Changed) {
                let Some(b) = m.complexity_before else {
                    continue;
                };
                let a = m.complexity;
                let rise = a.branches as i64 - b.branches as i64;
                let deeper = a.loop_depth > b.loop_depth;
                if !(rise >= 3 || deeper || a.nesting >= b.nesting + 2) {
                    continue;
                }
                let mut parts = Vec::new();
                if a.branches != b.branches {
                    parts.push(format!("branches {} → {}", b.branches, a.branches));
                }
                if a.nesting != b.nesting {
                    parts.push(format!("nested {} → {}", b.nesting, a.nesting));
                }
                if a.loop_depth != b.loop_depth {
                    parts.push(format!("loop depth {} → {}", b.loop_depth, a.loop_depth));
                }
                let name = c.call(&m.name);
                let text = if deeper && b.loop_depth == 0 {
                    format!("{name} now runs a loop ({}).", parts.join(", "))
                } else if deeper {
                    format!(
                        "{name} now runs a loop inside a loop ({}).",
                        parts.join(", ")
                    )
                } else {
                    format!("{name} got markedly heavier: {}.", parts.join(", "))
                };
                found.push((
                    rise + 10 * i64::from(deeper),
                    Finding {
                        kind: FindingKind::Heavier,
                        text,
                        spot: self.spot(c.id, Some(&m.name)),
                        evidence: Vec::new(),
                    },
                ));
            }
        }
        found.sort_by_key(|(rise, _)| std::cmp::Reverse(*rise));
        found.into_iter().take(MAX_EACH).map(|(_, f)| f).collect()
    }

    /// Methods the branch adds that are heavy from the start: eight branches or more, nested
    /// four deep, or a loop in a loop. Heaviest first.
    pub(super) fn new_heavy(&self) -> Option<Finding> {
        let mut heavy: Vec<(&Cls, &Method)> = Vec::new();
        for c in &self.classes {
            for m in c.methods.iter().filter(|m| m.status == Status::Added) {
                let x = m.complexity;
                if x.branches >= 8 || x.nesting >= 4 || x.loop_depth >= 2 {
                    heavy.push((c, m));
                }
            }
        }
        heavy.sort_by(|a, b| order_heavier(b.1.complexity, a.1.complexity));
        let &(c, m) = heavy.first()?;
        let text = if heavy.len() == 1 {
            format!(
                "The new {} is heavy: {}.",
                c.call(&m.name),
                weight(m.complexity)
            )
        } else {
            format!(
                "{} new methods are heavy; the heaviest, {}, has {}.",
                heavy.len(),
                c.call(&m.name),
                weight(m.complexity)
            )
        };
        let evidence = if heavy.len() == 1 {
            Vec::new()
        } else {
            capped(
                heavy
                    .iter()
                    .skip(1)
                    .map(|(c, m)| Evidence {
                        text: format!("{}: {}", c.call(&m.name), weight(m.complexity)),
                        spot: self.spot(c.id, Some(&m.name)),
                    })
                    .collect(),
            )
        };
        Some(Finding {
            kind: FindingKind::NewHeavy,
            text,
            spot: self.spot(c.id, Some(&m.name)),
            evidence,
        })
    }

    /// The heaviest methods of a single commit (eight branches or more), up to three.
    pub(super) fn heaviest(&self) -> Option<Finding> {
        let mut all: Vec<(&Cls, &Method)> = self
            .classes
            .iter()
            .flat_map(|c| c.methods.iter().map(move |m| (c, m)))
            .filter(|(_, m)| m.complexity.branches >= 8)
            .collect();
        all.sort_by(|a, b| order_heavier(b.1.complexity, a.1.complexity));
        let &(c, m) = all.first()?;
        let evidence = all
            .iter()
            .skip(1)
            .take(2)
            .map(|(c, m)| Evidence {
                text: format!("{}: {}", c.call(&m.name), weight(m.complexity)),
                spot: self.spot(c.id, Some(&m.name)),
            })
            .collect();
        Some(Finding {
            kind: FindingKind::Heaviest,
            text: format!(
                "The heaviest method is {}: {}.",
                c.call(&m.name),
                weight(m.complexity)
            ),
            spot: self.spot(c.id, Some(&m.name)),
            evidence,
        })
    }
}

/// How heavy a method is, in words: "10 branches, nested 4 deep, a loop in a loop".
pub(super) fn weight(c: Complexity) -> String {
    let mut parts = vec![plural(c.branches, "branch", "branches")];
    if c.nesting >= 2 {
        parts.push(format!("nested {} deep", c.nesting));
    }
    match c.loop_depth {
        0 | 1 => {}
        2 => parts.push("a loop in a loop".into()),
        n => parts.push(format!("loops {n} deep")),
    }
    parts.join(", ")
}

/// Heavier first, for sorting.
pub(super) fn order_heavier(a: Complexity, b: Complexity) -> std::cmp::Ordering {
    if is_heavier(a, b) {
        std::cmp::Ordering::Greater
    } else if is_heavier(b, a) {
        std::cmp::Ordering::Less
    } else {
        std::cmp::Ordering::Equal
    }
}
