//! Findings about what the outside world sees: entry points that appear, go or change shape,
//! and front-end requests without a back-end endpoint.

use super::words::{capitalise, capped, list, short_list};
use super::{Cls, Surface, SurfaceChanges, View};
use crate::model::Language;
use crate::model::{
    Evidence, Finding, FindingKind, Method, MethodKind, Relation, Spot, Status, TriggerKind,
};

impl<'g> View<'g> {
    /// The entry points the outside world sees, with a label.
    pub(super) fn surface(&self) -> Vec<Surface<'g>> {
        let mut found = Vec::new();
        for (ci, c) in self.classes.iter().enumerate() {
            for m in c.methods.iter().filter(|m| m.kind == MethodKind::Endpoint) {
                let label = if let Some(h) = &m.http {
                    format!("{} {}", h.verb, h.path)
                } else if let Some(t) = m.trigger.as_ref().filter(|t| t.kind == TriggerKind::Route)
                {
                    format!("the page {}", t.name)
                } else if c.lang == Language::Rust {
                    c.call(&m.name)
                } else if let Some(a) = m.annotations.iter().find(|a| {
                    matches!(
                        a.as_str(),
                        "Scheduled"
                            | "EventListener"
                            | "KafkaListener"
                            | "JmsListener"
                            | "RabbitListener"
                    )
                }) {
                    format!("{} (@{a})", c.call(&m.name))
                } else {
                    continue;
                };
                found.push(Surface {
                    class: ci,
                    method: m,
                    label,
                });
            }
        }
        found
    }

    /// Entry points the branch adds, removes, or whose parameters it changes (seen as one
    /// removed and one added method of the same name, or of the same verb and path).
    pub(super) fn surface_changes(&self) -> SurfaceChanges {
        let all = self.surface();
        let added: Vec<&Surface> = all
            .iter()
            .filter(|s| s.method.status == Status::Added)
            .collect();
        let removed: Vec<&Surface> = all
            .iter()
            .filter(|s| s.method.status == Status::Removed)
            .collect();
        let same = |a: &Surface, r: &Surface| {
            (a.class == r.class && a.method.name == r.method.name)
                || (a.method.http.is_some() && a.method.http == r.method.http)
        };
        let mut pairs: Vec<(&Surface, &Surface)> = Vec::new();
        let mut gone: Vec<&Surface> = Vec::new();
        for &r in &removed {
            match added.iter().find(|a| same(a, r)) {
                Some(a) => pairs.push((a, r)),
                None => gone.push(r),
            }
        }
        let new: Vec<&Surface> = added
            .into_iter()
            .filter(|a| !pairs.iter().any(|(p, _)| std::ptr::eq(*p, *a)))
            .collect();
        let entry = |s: &Surface, with_summary: bool| {
            let c = &self.classes[s.class];
            let mut text = s.label.clone();
            if !s.label.contains(c.name) {
                text += &format!(", {}", c.call(&s.method.name));
            }
            if with_summary && !s.method.summary.is_empty() {
                text += &format!(": {}", s.method.summary);
            }
            Evidence {
                text,
                spot: self.spot(c.id, Some(&s.method.name)),
            }
        };
        let labels = |list: &[&Surface]| list.iter().map(|s| s.label.clone()).collect::<Vec<_>>();
        let mut changes = SurfaceChanges::default();
        if let Some(first) = new.first() {
            let text = if new.len() == 1 {
                format!("A new entry point: {}.", first.label)
            } else {
                format!(
                    "{} new entry points: {}.",
                    new.len(),
                    short_list(&labels(&new))
                )
            };
            changes.added = Some(Finding {
                kind: FindingKind::EntryPoints,
                text,
                spot: entry(first, false).spot,
                evidence: capped(new.iter().map(|s| entry(s, true)).collect()),
            });
        }
        if let Some(first) = gone.first() {
            let text = if gone.len() == 1 {
                format!("{} is gone.", first.label)
            } else {
                format!(
                    "{} entry points are gone: {}.",
                    gone.len(),
                    short_list(&labels(&gone))
                )
            };
            changes.gone = Some(Finding {
                kind: FindingKind::EntryPointsGone,
                text: capitalise(&text),
                spot: Spot {
                    class: Some(self.classes[first.class].id.to_string()),
                    path: Vec::new(),
                },
                evidence: if gone.len() == 1 {
                    Vec::new()
                } else {
                    capped(gone.iter().map(|s| entry(s, false)).collect())
                },
            });
        }
        if let Some((a, _)) = pairs.first() {
            let names: Vec<String> = pairs.iter().map(|(a, _)| a.label.clone()).collect();
            let text = if pairs.len() == 1 {
                format!("{} takes different parameters.", a.label)
            } else {
                format!(
                    "{} entry points take different parameters: {}.",
                    pairs.len(),
                    short_list(&names)
                )
            };
            changes.reshaped = Some(Finding {
                kind: FindingKind::Reshaped,
                text: capitalise(&text),
                spot: entry(a, false).spot,
                evidence: capped(
                    pairs
                        .iter()
                        .map(|(a, r)| Evidence {
                            text: format!("{} → {}", r.method.signature, a.method.signature),
                            spot: entry(a, false).spot,
                        })
                        .collect(),
                ),
            });
        }
        changes
    }

    /// Whether the graph has a back end that serves HTTP requests.
    pub(super) fn has_back_end(&self) -> bool {
        self.classes
            .iter()
            .any(|c| c.methods.iter().any(|m| m.http.is_some()))
    }

    /// The front-end methods that send a request to a path of this server, with whether a
    /// back-end endpoint serves each at head.
    pub(super) fn requests(&self) -> Vec<(&Cls<'g>, &'g Method, bool)> {
        let mut found = Vec::new();
        for c in &self.classes {
            for m in c.methods.iter().filter(|m| m.status != Status::Removed) {
                let Some(r) = &m.request else { continue };
                if !r.path.starts_with('/') {
                    continue;
                }
                let served = self.depends.iter().any(|l| {
                    l.from == c.id
                        && l.relations.contains(&Relation::Requests)
                        && l.calls.iter().any(|call| {
                            call.status != Status::Removed && call.from.contains(&m.name)
                        })
                });
                found.push((c, m, served));
            }
        }
        found
    }

    /// Requests the branch leaves without an endpoint, and endpoints that lose their front-end
    /// caller.
    pub(super) fn request_mismatches(&self) -> Vec<Finding> {
        if !self.has_back_end() {
            return Vec::new();
        }
        let mut found = Vec::new();
        for (c, m, served) in self.requests() {
            let lost_handler = self.depends.iter().any(|l| {
                l.from == c.id
                    && l.relations.contains(&Relation::Requests)
                    && l.calls
                        .iter()
                        .any(|call| call.status == Status::Removed && call.from.contains(&m.name))
            });
            if served || (m.status == Status::Unchanged && !lost_handler) {
                continue;
            }
            let r = m.request.as_ref().expect("a request");
            found.push(Finding {
                kind: FindingKind::Request,
                text: format!(
                    "The front end sends {} {} from {}, and no back-end endpoint serves it.",
                    r.verb,
                    r.path,
                    c.call(&m.name)
                ),
                spot: self.spot(c.id, Some(&m.name)),
                evidence: Vec::new(),
            });
        }
        for &l in self
            .depends
            .iter()
            .filter(|l| l.relations.contains(&Relation::Requests))
        {
            let (Some(front), Some(back)) = (self.class(&l.from), self.class(&l.to)) else {
                continue;
            };
            for call in l.calls.iter().filter(|c| c.status == Status::Removed) {
                let Some(handler) = back
                    .method(&call.method)
                    .filter(|m| m.status != Status::Removed)
                else {
                    continue;
                };
                let still = self.depends.iter().any(|o| {
                    o.to == l.to
                        && o.relations.contains(&Relation::Requests)
                        && o.calls
                            .iter()
                            .any(|c| c.method == call.method && c.status != Status::Removed)
                });
                if still {
                    continue;
                }
                let what = handler.http.as_ref().map_or_else(
                    || back.call(&handler.name),
                    |h| format!("{} {}", h.verb, h.path),
                );
                let was: Vec<String> = call.from.iter().map(|f| front.call(f)).collect();
                found.push(Finding {
                    kind: FindingKind::Request,
                    text: format!(
                        "Nothing in the front end calls {what} any more; {} did.",
                        list(&was)
                    ),
                    spot: self.spot(back.id, Some(&handler.name)),
                    evidence: Vec::new(),
                });
            }
        }
        found
    }

    /// Front-end requests that no back-end endpoint serves, in a single commit.
    pub(super) fn unserved_requests(&self) -> Option<Finding> {
        if !self.has_back_end() {
            return None;
        }
        let unserved: Vec<Evidence> = self
            .requests()
            .into_iter()
            .filter(|(_, _, served)| !served)
            .map(|(c, m, _)| {
                let r = m.request.as_ref().expect("a request");
                Evidence {
                    text: format!("{} {} from {}", r.verb, r.path, c.call(&m.name)),
                    spot: self.spot(c.id, Some(&m.name)),
                }
            })
            .collect();
        let first = unserved.first()?;
        Some(Finding {
            kind: FindingKind::Request,
            text: if unserved.len() == 1 {
                format!(
                    "The front end sends {}, and no back-end endpoint serves it.",
                    first.text
                )
            } else {
                format!(
                    "{} front-end requests reach no back-end endpoint.",
                    unserved.len()
                )
            },
            spot: first.spot.clone(),
            evidence: if unserved.len() == 1 {
                Vec::new()
            } else {
                capped(unserved)
            },
        })
    }
}
