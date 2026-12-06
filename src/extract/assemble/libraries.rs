//! Which libraries each class uses.
//!
//! Each reader notes the names a class reads from outside the project: for Java its file's
//! imports, for Rust the crate roots its code names (`serde_json::to_string`, or `Serialize`
//! brought in by `use serde::Serialize`), for TypeScript the packages its file imports (`vue`,
//! `@vue-flow/core`). Those names are matched here with the libraries the build files declare:
//!
//! - Java: an import's package against a hand-written table of package prefixes, which the
//!   Java reader holds, because a Maven artifact does not say which packages it holds;
//! - Rust: a crate root against the dependency keys of the `Cargo.toml` files (`-` read as `_`);
//! - TypeScript: a package name against the `package.json` files.
//!
//! A name that matches no declared library makes no link: nothing is guessed.

use super::{AssemblyRules, Declared, Snapshot};
use std::collections::{BTreeMap, BTreeSet};

/// The names each declared class reads from outside the project, before matching: its language
/// says where they are (for Java its file's imports, for the others what the reader noted).
pub(super) fn externals(
    declared: &[Declared<'_>],
    rules: &dyn AssemblyRules,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (fqn, unit, decl) in declared {
        let names = rules.external_names(unit, decl);
        if !names.is_empty() {
            found.entry(fqn.clone()).or_default().extend(names);
        }
    }
    found
}

/// Fills `snapshot.uses` from its externals: each name that matches a library declared by the
/// build files of the language. `code_names` maps the name code uses for a library to the
/// library.
pub fn link(
    snapshot: &mut Snapshot,
    rules: &dyn AssemblyRules,
    code_names: &BTreeMap<String, String>,
) {
    for (fqn, names) in &snapshot.externals {
        for name in names {
            let library = rules.library_for(name, &snapshot.libraries, code_names);
            if let Some(library) = library.filter(|l| snapshot.libraries.contains(*l)) {
                snapshot.uses.insert((fqn.clone(), library.to_string()));
            }
        }
    }
}

/// The packages whose classes use `library`, as package ids (`pkg:com.app.web`), sorted.
pub fn packages_using(snapshot: &Snapshot, library: &str) -> Vec<String> {
    let found: BTreeSet<String> = snapshot
        .uses
        .iter()
        .filter(|(_, l)| l == library)
        .filter_map(|(fqn, _)| snapshot.classes.get(fqn))
        .map(|class| format!("pkg:{}", class.package))
        .collect();
    found.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_keeps_only_declared_libraries() {
        let mut snap = Snapshot {
            libraries: ["crates.io:serde-json", "npm:vue"]
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            ..Snapshot::default()
        };
        snap.externals.insert(
            "crate.a.A".into(),
            ["serde_json", "rand"]
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        );
        let names: BTreeMap<String, String> = [
            ("serde_json".to_string(), "crates.io:serde-json".to_string()),
            ("rand".to_string(), "crates.io:rand".to_string()),
        ]
        .into();
        link(
            &mut snap,
            &crate::extract::rust::assembly::RustAssembly,
            &names,
        );
        assert_eq!(
            snap.uses.iter().cloned().collect::<Vec<_>>(),
            [("crate.a.A".to_string(), "crates.io:serde-json".to_string())]
        );
    }
}
