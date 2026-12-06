//! Findings about libraries: two that do the same job, and what a module starts using.

use super::words::{capped, list, number_word, plural, short_list, sorted};
use super::{Cls, View};
use crate::model::{Evidence, Finding, FindingKind, Spot, Status};
use std::collections::{BTreeMap, HashSet};

impl<'g> View<'g> {
    /// Libraries that do the same job; for a comparison, only when the branch brings one in or
    /// starts using one somewhere new.
    pub(super) fn overlaps(&self, only_changed: bool) -> Vec<Finding> {
        let mut found = Vec::new();
        for o in &self.graph.overlaps {
            let changed = o.libraries.iter().any(|lib| {
                self.libraries
                    .get(lib.as_str())
                    .is_some_and(|(_, s)| *s == Status::Added)
                    || self
                        .uses
                        .iter()
                        .any(|l| &l.to == lib && l.status == Status::Added)
            });
            if only_changed && !changed {
                continue;
            }
            let names: Vec<String> = o.libraries.iter().map(|l| self.library_name(l)).collect();
            let evidence = o
                .libraries
                .iter()
                .map(|lib| {
                    let at: Vec<String> = o
                        .used_in
                        .get(lib)
                        .into_iter()
                        .flatten()
                        .map(|p| p.trim_start_matches("pkg:").to_string())
                        .collect();
                    let user = self
                        .uses
                        .iter()
                        .find(|l| &l.to == lib && l.status != Status::Removed);
                    Evidence {
                        text: if at.is_empty() {
                            format!("{}: no class is seen to use it", self.library_name(lib))
                        } else {
                            format!("{}: used in {}", self.library_name(lib), short_list(&at))
                        },
                        spot: user.map_or_else(Spot::default, |l| self.spot(&l.from, None)),
                    }
                })
                .collect();
            found.push(Finding {
                kind: FindingKind::Overlap,
                text: format!(
                    "{} libraries do the same job ({}): {}.",
                    number_word(names.len()),
                    o.role,
                    list(&names)
                ),
                spot: Spot::default(),
                evidence,
            });
        }
        found
    }

    pub(super) fn library_name(&self, id: &str) -> String {
        self.libraries
            .get(id)
            .map_or_else(|| id.to_string(), |(n, _)| n.to_string())
    }

    /// New libraries, and modules that start using a library they did not use at base. A
    /// library that most modules of the language already used is not news.
    pub(super) fn libraries(&self) -> Option<Finding> {
        let mut lines: Vec<Evidence> = Vec::new();
        for (&lib, &(name, status)) in sorted(&self.libraries) {
            let users: Vec<&Cls> = self
                .uses
                .iter()
                .filter(|l| l.to == lib && l.status != Status::Removed)
                .filter_map(|l| self.class(&l.from))
                .collect();
            if status == Status::Added && !users.is_empty() {
                let names: Vec<String> = users.iter().map(|c| c.name.to_string()).collect();
                lines.push(Evidence {
                    text: format!("A new library, {name}, used by {}", short_list(&names)),
                    spot: self.spot(users[0].id, None),
                });
                continue;
            }
            // Modules using it at base and at head.
            let mut base: HashSet<usize> = HashSet::new();
            let mut head: BTreeMap<usize, Vec<&Cls>> = BTreeMap::new();
            for l in self.uses.iter().filter(|l| l.to == lib) {
                let Some(c) = self.class(&l.from) else {
                    continue;
                };
                if l.status != Status::Added {
                    base.insert(c.module);
                }
                if l.status != Status::Removed {
                    head.entry(c.module).or_default().push(c);
                }
            }
            for (m, users) in head {
                let module = &self.modules[m];
                if base.contains(&m) || !module.at_base {
                    continue;
                }
                let peers = self
                    .modules
                    .iter()
                    .filter(|o| o.at_base && o.lang == module.lang)
                    .count();
                if 2 * base.len() >= peers {
                    continue;
                }
                let names: Vec<String> = users.iter().map(|c| c.name.to_string()).collect();
                lines.push(Evidence {
                    text: format!(
                        "{} starts using {name}, in {}",
                        module.name,
                        short_list(&names)
                    ),
                    spot: self.spot(users[0].id, None),
                });
            }
        }
        let first = lines.first()?;
        let new = lines
            .iter()
            .filter(|e| e.text.starts_with("A new library"))
            .count();
        let starts = lines.len() - new;
        let text = match (new, starts) {
            _ if lines.len() == 1 => format!("{}.", first.text),
            (0, n) => format!("{n} modules start using a library they did not use before."),
            (n, 0) => format!("{n} new libraries."),
            (n, m) => format!(
                "{}, and {} start using a library they did not use before.",
                plural(n, "new library", "new libraries"),
                plural(m, "module", "modules")
            ),
        };
        Some(Finding {
            kind: FindingKind::Library,
            text,
            spot: first.spot.clone(),
            evidence: if lines.len() == 1 {
                Vec::new()
            } else {
                capped(lines)
            },
        })
    }
}
