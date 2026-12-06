//! Findings about work that moved: a class that now goes through a class the branch adds.

use super::words::list;
use super::View;
use crate::model::{Evidence, Finding, FindingKind, Link, Relation, Status};

impl<'g> View<'g> {
    /// A class that stops using another class itself and goes through a class the branch adds.
    pub(super) fn moved(&self) -> Vec<Finding> {
        let mut found = Vec::new();
        for x in self.classes.iter().filter(|c| c.status != Status::Added) {
            let out: Vec<&Link> = self
                .depends
                .iter()
                .copied()
                .filter(|l| l.from == x.id)
                .collect();
            for to_new in out.iter().filter(|l| l.status == Status::Added) {
                let Some(n) = self.class(&to_new.to).filter(|n| n.status == Status::Added) else {
                    continue;
                };
                let moved: Vec<String> = out
                    .iter()
                    .filter(|l| {
                        l.status == Status::Removed
                            && self.depends.iter().any(|f| {
                                f.from == n.id && f.to == l.to && f.status != Status::Removed
                            })
                    })
                    .filter_map(|l| self.class(&l.to).map(|c| c.name.to_string()))
                    .collect();
                if moved.is_empty() {
                    continue;
                }
                found.push(Finding {
                    kind: FindingKind::Moved,
                    text: format!(
                        "{} no longer uses {} itself; it goes through the new {}.",
                        x.name,
                        list(&moved),
                        n.name
                    ),
                    spot: self.spot(x.id, None),
                    evidence: if n.summary.is_empty() {
                        Vec::new()
                    } else {
                        vec![Evidence {
                            text: format!("{}: {}", n.name, n.summary),
                            spot: self.spot(n.id, None),
                        }]
                    },
                });
            }
        }
        found
    }

    /// Why one class needs another, in a few words.
    pub(super) fn link_words(&self, l: &Link) -> String {
        let a = self.class(&l.from).map_or("?", |c| c.name);
        let b = self.class(&l.to);
        let bn = b.map_or("?", |c| c.name);
        let calls: Vec<&str> = l
            .calls
            .iter()
            .filter(|c| l.status == Status::Removed || c.status != Status::Removed)
            .map(|c| c.method.as_str())
            .collect();
        if let (Some(first), Some(b)) = (calls.first(), b) {
            let verb = if l.relations.contains(&Relation::Requests) {
                "sends requests to"
            } else {
                "calls"
            };
            let more = if calls.len() > 1 {
                format!(" and {} more", calls.len() - 1)
            } else {
                String::new()
            };
            return format!("{a} {verb} {}{more}", b.call(first));
        }
        let r = &l.relations;
        if r.contains(&Relation::Extends) {
            format!("{a} extends {bn}")
        } else if r.contains(&Relation::Implements) {
            format!("{a} implements {bn}")
        } else if r.contains(&Relation::Holds) {
            format!("{a} keeps a {bn}")
        } else if r.contains(&Relation::Renders) {
            format!("{a} shows {bn}")
        } else if r.contains(&Relation::Takes) || r.contains(&Relation::Returns) {
            format!("{a} takes or returns a {bn}")
        } else if r.contains(&Relation::Creates) {
            format!("{a} creates a {bn}")
        } else if r.contains(&Relation::Throws) {
            format!("{a} throws {bn}")
        } else {
            format!("{a} refers to {bn}")
        }
    }
}
