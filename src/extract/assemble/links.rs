//! The links between classes, with the reasons for each.

use super::{AssemblyRules, CallTarget, ClassInfo, Declared, Index, LinkInfo};
use crate::extract::contract::Import;
use crate::model::Relation;
use std::collections::{BTreeMap, BTreeSet};

/// Finds the links between known classes, with the reasons for each.
///
/// A class links to a class when it uses its name in a specific way (see [`Relation`]), imports
/// it, or uses its name as a plain identifier. The name lookup follows the file's imports and
/// its own package. Names that match no project class make no link. Imports are per file, so all
/// types of one file share them.
///
/// `references` is what is left once the specific relations are taken out: names used in code
/// in some other way, and imports that no specific relation explains.
pub(super) fn resolve_links(
    classes: &BTreeMap<String, ClassInfo>,
    declared: &[Declared<'_>],
    rules: &dyn AssemblyRules,
) -> BTreeMap<(String, String), LinkInfo> {
    let index = Index::new(classes, rules);
    let mut links = BTreeMap::new();
    for (fqn, unit, decl) in declared {
        let mut targets: BTreeMap<&str, LinkInfo> = BTreeMap::new();
        for r in &decl.refs {
            if let Some(to) = index.resolve(&r.name, unit) {
                targets.entry(to).or_default().relations.insert(r.relation);
            }
        }
        for call in &decl.calls {
            if let Some(to) = index.resolve(&call.type_name, unit) {
                let info = targets.entry(to).or_default();
                info.relations.insert(Relation::Calls);
                match info.calls.iter_mut().find(|t| t.method == call.method) {
                    Some(target) => {
                        add_missing(&mut target.from, &call.callers);
                        add_missing(&mut target.in_loop, &call.in_loop);
                    }
                    None => info.calls.push(CallTarget {
                        method: call.method.clone(),
                        from: call.callers.clone(),
                        in_loop: call.in_loop.clone(),
                    }),
                }
            }
        }
        for name in &decl.loose {
            if let Some(to) = index.resolve(name, unit) {
                targets
                    .entry(to)
                    .or_default()
                    .relations
                    .insert(Relation::References);
            }
        }
        // A reader that resolves the names it uses itself makes no link from an import alone.
        let imports: &[Import] = if rules.imports_make_links() {
            &unit.parsed.imports
        } else {
            &[]
        };
        for import in imports {
            for to in index.import_targets(import) {
                targets.entry(to).or_insert_with(|| LinkInfo {
                    relations: BTreeSet::from([Relation::References]),
                    calls: Vec::new(),
                });
            }
        }
        targets.remove(fqn.as_str());
        for (to, info) in targets {
            // A class can come from several declarations (Rust `impl` blocks in other files).
            let link: &mut LinkInfo = links.entry((fqn.clone(), to.to_string())).or_default();
            merge_link(link, info);
        }
    }
    links
}

/// Adds the relations and calls of `more` to `link`.
fn merge_link(link: &mut LinkInfo, more: LinkInfo) {
    link.relations.extend(more.relations);
    for call in more.calls {
        match link.calls.iter_mut().find(|t| t.method == call.method) {
            Some(target) => {
                add_missing(&mut target.from, &call.from);
                add_missing(&mut target.in_loop, &call.in_loop);
            }
            None => link.calls.push(call),
        }
    }
}

/// Appends the names of `more` that `list` does not hold yet, keeping their order.
fn add_missing(list: &mut Vec<String>, more: &[String]) {
    for name in more {
        if !list.contains(name) {
            list.push(name.clone());
        }
    }
}
