//! Looking a name up among the classes of the project.

use super::{AssemblyRules, ClassInfo, Unit};
use crate::extract::contract::Import;
use std::collections::{BTreeMap, HashMap};

/// The classes of the project, indexed for looking names up the way their language does.
pub struct Index<'a> {
    pub(super) classes: &'a BTreeMap<String, ClassInfo>,
    by_package: HashMap<&'a str, Vec<&'a ClassInfo>>,
    rules: &'a dyn AssemblyRules,
}

impl<'a> Index<'a> {
    pub fn new(classes: &'a BTreeMap<String, ClassInfo>, rules: &'a dyn AssemblyRules) -> Self {
        let mut by_package: HashMap<&str, Vec<&ClassInfo>> = HashMap::new();
        for class in classes.values() {
            by_package.entry(&class.package).or_default().push(class);
        }
        Index {
            classes,
            by_package,
            rules,
        }
    }

    /// The classes declared in `package`.
    pub fn in_package(&self, package: &str) -> &[&'a ClassInfo] {
        self.by_package.get(package).map_or(&[], Vec::as_slice)
    }

    /// Finds the known class that owns `path`, by dropping trailing segments one at a time:
    /// `a.b.Outer.Inner` and `a.b.Outer.CONSTANT` both belong to `a.b.Outer`.
    pub fn owning_class(&self, path: &str) -> Option<&'a str> {
        let mut candidate = path;
        loop {
            if let Some((fqn, _)) = self.classes.get_key_value(candidate) {
                return Some(fqn);
            }
            candidate = candidate.rsplit_once('.')?.0;
        }
    }

    /// The class whose full name is exactly `fqn`.
    pub fn class_named(&self, fqn: &str) -> Option<&'a str> {
        self.classes.get_key_value(fqn).map(|(fqn, _)| fqn.as_str())
    }

    /// The project class that `name`, written in `unit`, stands for: its language says how.
    pub fn resolve(&self, name: &str, unit: &Unit) -> Option<&'a str> {
        self.rules.resolve(self, name, unit)
    }

    /// The classes an import points at: the owner of a plain or static import; for a non-static
    /// wildcard, every class of the package.
    pub(super) fn import_targets(&self, import: &Import) -> Vec<&'a str> {
        if import.wildcard && !import.is_static {
            let in_package = self.in_package(&import.path);
            if !in_package.is_empty() {
                return in_package.iter().map(|c| c.fqn.as_str()).collect();
            }
            // `import a.B.*;` can also name the members of a class.
        }
        self.owning_class(&import.path).into_iter().collect()
    }
}
