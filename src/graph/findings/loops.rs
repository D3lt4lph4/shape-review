//! Findings about calls made inside a loop: HTTP requests, repository calls, loops in loops.

use super::words::{capped, plural, short_list};
use super::{LoopCall, LoopKind, View, MAX_EACH};
use crate::model::{Evidence, Finding, FindingKind, MethodKind, Relation, Spot, Status};

impl<'g> View<'g> {
    /// Every call made inside a loop body that is an HTTP request, a repository call, or a call
    /// to a method that loops itself; reads of plain data are left out.
    pub(super) fn loop_calls(&self) -> Vec<LoopCall<'g>> {
        let mut found = Vec::new();
        for &l in &self.depends {
            let (a, b) = (self.by_id[l.from.as_str()], self.by_id[l.to.as_str()]);
            let (from, to) = (&self.classes[a], &self.classes[b]);
            for call in l.calls.iter().filter(|c| c.status != Status::Removed) {
                let target = to.method(&call.method);
                let kind = if l.relations.contains(&Relation::Requests)
                    || target.is_some_and(|m| m.request.is_some())
                    || to.role == "HTTP client"
                    || to.role == "API client"
                    || to.name.ends_with("Client")
                {
                    LoopKind::Request
                } else if to.role == "Repository" || to.name.ends_with("Repository") {
                    LoopKind::Repository
                } else if !to.data()
                    && target.is_some_and(|m| {
                        m.complexity.loop_depth > 0 && m.kind != MethodKind::Accessor
                    })
                {
                    LoopKind::Nested
                } else {
                    continue;
                };
                for name in &call.in_loop {
                    let Some(method) = from.method(name) else {
                        continue;
                    };
                    found.push(LoopCall {
                        from: a,
                        method,
                        to: b,
                        called: &call.method,
                        target,
                        kind,
                        new: call.status == Status::Added || method.status == Status::Added,
                    });
                }
            }
        }
        found
    }

    /// `Client.query()`, with the verb and path of a front-end request.
    pub(super) fn called(&self, c: &LoopCall) -> String {
        let to = &self.classes[c.to];
        let mut text = to.call(c.called);
        if let Some(r) = c.target.and_then(|m| m.request.as_ref()) {
            text += &format!(" ({} {})", r.verb, r.path);
        }
        text
    }

    /// The calls in loops of one kind, grouped by the method that makes them.
    pub(super) fn by_caller<'c>(
        &self,
        calls: &'c [LoopCall<'g>],
        keep: impl Fn(&LoopCall) -> bool,
    ) -> Vec<Vec<&'c LoopCall<'g>>> {
        let mut groups: Vec<Vec<&LoopCall>> = Vec::new();
        for c in calls.iter().filter(|c| keep(c)) {
            match groups
                .iter_mut()
                .find(|g| g[0].from == c.from && std::ptr::eq(g[0].method, c.method))
            {
                Some(g) => {
                    if !g.iter().any(|o| o.to == c.to && o.called == c.called) {
                        g.push(c);
                    }
                }
                None => groups.push(vec![c]),
            }
        }
        groups
    }

    /// HTTP requests and repository calls the branch puts inside a loop, one finding per method
    /// that makes them.
    pub(super) fn new_loop_requests(&self, calls: &[LoopCall]) -> Vec<Finding> {
        let groups = self.by_caller(calls, |c| c.new && c.kind != LoopKind::Nested);
        let mut found: Vec<Finding> = groups
            .iter()
            .take(MAX_EACH)
            .map(|g| {
                let from = &self.classes[g[0].from];
                let who = if g[0].method.status == Status::Added {
                    format!("The new {}", from.call(&g[0].method.name))
                } else {
                    format!("{} now", from.call(&g[0].method.name))
                };
                let what = loop_what(g.iter().any(|c| c.kind == LoopKind::Request));
                let targets: Vec<String> = g.iter().map(|c| self.called(c)).collect();
                Finding {
                    kind: FindingKind::LoopCall,
                    text: format!("{who} {what} inside a loop: {}.", short_list(&targets)),
                    spot: self.call_spot(
                        from.id,
                        &g[0].method.name,
                        self.classes[g[0].to].id,
                        g[0].called,
                    ),
                    evidence: Vec::new(),
                }
            })
            .collect();
        if groups.len() > MAX_EACH {
            let rest: Vec<Evidence> = groups[MAX_EACH..]
                .iter()
                .map(|g| self.loop_evidence(g))
                .collect();
            if let Some(last) = found.last_mut() {
                last.evidence = capped(
                    std::iter::once(Evidence {
                        text: format!("{} more methods do the same:", rest.len()),
                        spot: Spot::default(),
                    })
                    .chain(rest)
                    .collect(),
                );
            }
        }
        found
    }

    pub(super) fn loop_evidence(&self, g: &[&LoopCall]) -> Evidence {
        let from = &self.classes[g[0].from];
        let targets: Vec<String> = g.iter().map(|c| self.called(c)).collect();
        Evidence {
            text: format!(
                "{} calls {} inside a loop",
                from.call(&g[0].method.name),
                short_list(&targets)
            ),
            spot: self.call_spot(
                from.id,
                &g[0].method.name,
                self.classes[g[0].to].id,
                g[0].called,
            ),
        }
    }

    /// HTTP requests and repository calls made inside a loop, in a single commit.
    pub(super) fn standing_loop_requests(&self, calls: &[LoopCall]) -> Option<Finding> {
        let groups = self.by_caller(calls, |c| c.kind != LoopKind::Nested);
        let first = groups.first()?;
        let evidence: Vec<Evidence> = groups.iter().map(|g| self.loop_evidence(g)).collect();
        let request = groups.iter().flatten().any(|c| c.kind == LoopKind::Request);
        let repository = groups
            .iter()
            .flatten()
            .any(|c| c.kind == LoopKind::Repository);
        let what = match (request, repository) {
            (true, true) => "send HTTP requests or call a repository",
            (true, false) => "send HTTP requests",
            _ => "call a repository",
        };
        let text = if groups.len() == 1 {
            let from = &self.classes[first[0].from];
            let targets: Vec<String> = first.iter().map(|c| self.called(c)).collect();
            format!(
                "{} {} inside a loop: {}.",
                from.call(&first[0].method.name),
                loop_what(request),
                short_list(&targets)
            )
        } else {
            format!("{} methods {what} inside a loop.", groups.len())
        };
        Some(Finding {
            kind: FindingKind::LoopCall,
            text,
            spot: evidence[0].spot.clone(),
            evidence: if groups.len() == 1 {
                Vec::new()
            } else {
                capped(evidence)
            },
        })
    }

    /// Calls made inside a loop to a method that loops itself: a loop in a loop across two
    /// methods. Only the ones the branch adds, for a comparison.
    pub(super) fn loops_in_loops(&self, calls: &[LoopCall], only_new: bool) -> Option<Finding> {
        let groups = self.by_caller(calls, |c| {
            c.kind == LoopKind::Nested && (c.new || !only_new)
        });
        let first = groups.first()?;
        let text = if groups.len() == 1 && first.len() == 1 {
            let c = first[0];
            format!(
                "{} calls {} inside a loop, and {}() loops too.",
                self.classes[c.from].call(&c.method.name),
                self.classes[c.to].call(c.called),
                c.called
            )
        } else {
            let n: usize = groups.iter().map(Vec::len).sum();
            format!(
                "{} made inside a loop reach a method that loops too.",
                plural(n, "call", "calls")
            )
        };
        let evidence: Vec<Evidence> = groups.iter().map(|g| self.loop_evidence(g)).collect();
        Some(Finding {
            kind: FindingKind::LoopInLoop,
            text,
            spot: evidence[0].spot.clone(),
            evidence: if groups.len() == 1 && first.len() == 1 {
                Vec::new()
            } else {
                capped(evidence)
            },
        })
    }
}

/// "sends an HTTP request" or "calls a repository".
pub(super) fn loop_what(request: bool) -> &'static str {
    if request {
        "sends an HTTP request"
    } else {
        "calls a repository"
    }
}
