//! The links between classes, and the calls each one carries, with their status.

use crate::extract::{CallTarget, LinkInfo, Snapshot};
use crate::model::{CallInfo, Link, LinkKind, Relation, Status};
use std::collections::BTreeSet;

/// The methods called on the target: those called at head in order of first appearance, then
/// those called only at base. A method is `added` when only head calls it and `removed` when
/// only base does.
fn call_list(old: Option<&LinkInfo>, new: Option<&LinkInfo>) -> Vec<CallInfo> {
    let before: &[CallTarget] = old.map_or(&[], |info| info.calls.as_slice());
    let after: &[CallTarget] = new.map_or(&[], |info| info.calls.as_slice());
    let called = |list: &[CallTarget], method: &str| list.iter().any(|t| t.method == method);
    let at_head = after.iter().map(|target| CallInfo {
        method: target.method.clone(),
        from: target.from.clone(),
        in_loop: target.in_loop.clone(),
        status: if called(before, &target.method) {
            Status::Unchanged
        } else {
            Status::Added
        },
    });
    let only_at_base = before
        .iter()
        .filter(|target| !called(after, &target.method))
        .map(|target| CallInfo {
            method: target.method.clone(),
            from: target.from.clone(),
            in_loop: target.in_loop.clone(),
            status: Status::Removed,
        });
    at_head.chain(only_at_base).collect()
}

pub(super) fn class_links(base: &Snapshot, head: &Snapshot) -> Vec<Link> {
    let keys: BTreeSet<&(String, String)> = base.links.keys().chain(head.links.keys()).collect();
    keys.into_iter()
        .map(|pair| {
            let (old, new) = (base.links.get(pair), head.links.get(pair));
            let status = match (old, new) {
                (None, _) => Status::Added,
                (_, None) => Status::Removed,
                _ => Status::Unchanged,
            };
            // The relations at head, or at base for a removed link.
            let relations: Vec<Relation> = new
                .or(old)
                .map(|info| info.relations.iter().copied().collect())
                .unwrap_or_default();
            // The called methods are listed exactly when the relation `calls` or `requests` is.
            let calls = if relations.contains(&Relation::Calls)
                || relations.contains(&Relation::Requests)
            {
                call_list(old, new)
            } else {
                Vec::new()
            };
            Link {
                from: format!("cls:{}", pair.0),
                to: format!("cls:{}", pair.1),
                kind: LinkKind::Depends,
                relations,
                calls,
                status,
            }
        })
        .collect()
}
