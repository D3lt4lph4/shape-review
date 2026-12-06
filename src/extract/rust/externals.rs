//! The other crates a Rust class's code names, for linking it to the libraries it uses (see
//! [`crate::extract::assemble::libraries`]).

use super::paths::{ModuleScope, STANDARD_CRATES};
use super::reader::RustReader;
use crate::extract::syntax::cursor::TokenCursor;
use std::collections::BTreeSet;

/// The other crates each owner names, for owners given as `(module node, token spans)`, in
/// order (see [`crates_named`]). A crate a module's `use` imports from that none of the module's
/// owners names, such as a trait brought in only for its methods (`use heck::ToSnakeCase`), counts
/// for every owner of the module.
pub(super) fn by_owner<'s>(
    reader: &RustReader<'_>,
    scopes: &[&ModuleScope],
    owners: impl Iterator<Item = (usize, &'s [(usize, usize)])>,
) -> Vec<BTreeSet<String>> {
    let owners: Vec<(usize, &[(usize, usize)])> = owners.collect();
    let mut found: Vec<BTreeSet<String>> = owners
        .iter()
        .map(|&(n, spans)| crates_named(reader, scopes[n], spans))
        .collect();
    for (n, scope) in scopes.iter().enumerate() {
        let named: BTreeSet<&String> = owners
            .iter()
            .zip(&found)
            .filter(|((m, _), _)| *m == n)
            .flat_map(|(_, crates)| crates)
            .collect();
        let unnamed: Vec<String> = scope
            .external_uses
            .values()
            .filter(|root| !named.contains(root))
            .cloned()
            .collect();
        for ((m, _), crates) in owners.iter().zip(found.iter_mut()) {
            if *m == n {
                crates.extend(unnamed.iter().cloned());
            }
        }
    }
    found
}

/// The roots of other crates named in the tokens of `spans`, as written: a path that starts with
/// a name the module does not declare or import (`serde_json::to_string`), or a name a `use`
/// brought in from another crate (`Serialize` after `use serde::Serialize`). A crate the module
/// imports with `::*` counts for every class of the module. Names that are no crate (a generic
/// parameter in `T::default()`) are dropped later, when nothing matches them.
pub(super) fn crates_named(
    reader: &RustReader<'_>,
    scope: &ModuleScope,
    spans: &[(usize, usize)],
) -> BTreeSet<String> {
    let mut found: BTreeSet<String> = scope.external_globs.iter().cloned().collect();
    for &(from, to) in spans {
        for i in from..to {
            let Some(word) = reader.ident(i) else {
                continue;
            };
            if reader.after_path_sep(i) {
                continue;
            }
            if let Some(root) = scope.external_uses.get(word) {
                found.insert(root.clone());
            } else if reader.is_path_sep(i + 1) && starts_outside(scope, word) {
                found.insert(word.to_string());
            }
        }
    }
    found
}

/// Whether a path starting with `word` leads outside the project and the standard crates.
fn starts_outside(scope: &ModuleScope, word: &str) -> bool {
    !matches!(word, "crate" | "self" | "super" | "Self")
        && !STANDARD_CRATES.contains(&word)
        && !scope.uses.contains_key(word)
        && !scope.modules.contains(word)
        && !scope.types.contains(word)
        && !scope.functions.contains(word)
        && !scope.values.contains(word)
        && !scope.crates.contains_key(word)
}
