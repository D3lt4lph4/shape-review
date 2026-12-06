//! What the assembly asks of Java (see [`AssemblyRules`]): how a name finds its class through
//! the imports, the kind of a method, and that an import alone links a class to what it imports.

use super::libraries::JavaLibraries;
use crate::extract::assemble::roles::MemberKinds;
use crate::extract::assemble::rules::AssemblyRules;
use crate::extract::assemble::{ClassInfo, Index, Unit};
use crate::extract::contract::{MethodDecl, TypeDecl};
use crate::model::{ClassType, MethodKind, Visibility};
use std::collections::{BTreeMap, BTreeSet};

/// A table that knows no library.
static NO_LIBRARIES: JavaLibraries = JavaLibraries {
    prefixes: BTreeMap::new(),
};

/// The Java implementation of [`AssemblyRules`]. It holds the table that says which Maven
/// library each import package comes from.
pub struct JavaAssembly<'t> {
    libraries: &'t JavaLibraries,
}

impl<'t> JavaAssembly<'t> {
    pub fn new(libraries: &'t JavaLibraries) -> Self {
        JavaAssembly { libraries }
    }
}

impl JavaAssembly<'static> {
    /// The rules with an empty table: no import is linked to a library.
    pub fn without_libraries() -> Self {
        JavaAssembly::new(&NO_LIBRARIES)
    }
}

impl AssemblyRules for JavaAssembly<'_> {
    /// A simple type name resolves the way Java does: a single-type import first, then the
    /// file's own package, then wildcard imports.
    fn resolve<'a>(&self, index: &Index<'a>, name: &str, unit: &Unit) -> Option<&'a str> {
        let explicit = unit.parsed.imports.iter().find(|import| {
            !import.wildcard && !import.is_static && import.path.rsplit('.').next() == Some(name)
        });
        if let Some(import) = explicit {
            return index.owning_class(&import.path);
        }
        if let Some(class) = index
            .in_package(&unit.parsed.package)
            .iter()
            .find(|c| c.name == name)
        {
            return Some(&class.fqn);
        }
        unit.parsed
            .imports
            .iter()
            .filter(|import| import.wildcard && !import.is_static)
            .find_map(|import| {
                index
                    .in_package(&import.path)
                    .iter()
                    .find(|c| c.name == name)
                    .map(|c| c.fqn.as_str())
            })
    }

    fn method_kind(
        &self,
        method: &MethodDecl,
        class: &ClassInfo,
        member_kinds: &MemberKinds,
    ) -> MethodKind {
        method_kind(method, class, member_kinds)
    }

    fn imports_make_links(&self) -> bool {
        true
    }

    /// The imports of the file: a Java class says what it reads from outside there.
    fn external_names(&self, unit: &Unit, _decl: &TypeDecl) -> Vec<String> {
        unit.parsed.imports.iter().map(|i| i.path.clone()).collect()
    }

    /// Through the table of package prefixes: a Maven artifact does not say which packages it
    /// holds.
    fn library_for<'l>(
        &'l self,
        name: &str,
        present: &BTreeSet<String>,
        _code_names: &'l BTreeMap<String, String>,
    ) -> Option<&'l str> {
        self.libraries.library_for(name, present)
    }
}

/// The kind of a method, first match wins: constructor, endpoint, accessor, override, factory,
/// helper, operation.
fn method_kind(method: &MethodDecl, class: &ClassInfo, member_kinds: &MemberKinds) -> MethodKind {
    if method.constructor {
        MethodKind::Constructor
    } else if member_kinds.is_entry_point(&method.annotations) {
        MethodKind::Endpoint
    } else if is_accessor(method, class) {
        MethodKind::Accessor
    } else if method.annotations.iter().any(|a| a == "Override") {
        MethodKind::Override
    } else if method.is_static && return_class(&method.return_type) == class.name {
        MethodKind::Factory
    } else if method.visibility == Visibility::Private {
        MethodKind::Helper
    } else {
        MethodKind::Operation
    }
}

/// `getX`, `isX` or `setX` for a field `x` of the class, or a method of a record named like
/// one of its components. Lombok accessors are not in the source and are not invented.
fn is_accessor(method: &MethodDecl, class: &ClassInfo) -> bool {
    let has_field = |name: &str| class.fields.iter().any(|f| !f.is_static && f.name == name);
    if class.kind == ClassType::Record && has_field(&method.name) {
        return true;
    }
    ["get", "is", "set"].iter().any(|prefix| {
        let Some(rest) = method.name.strip_prefix(prefix) else {
            return false;
        };
        let mut chars = rest.chars();
        let Some(first) = chars.next().filter(|c| c.is_uppercase()) else {
            return false;
        };
        let property: String = first.to_lowercase().chain(chars).collect();
        // A boolean field is sometimes named `isX` itself.
        has_field(&property) || (*prefix == "is" && has_field(&method.name))
    })
}

/// The class name a return type text stands for: `Foo<T>` and `a.b.Foo` both give `Foo`.
fn return_class(return_type: &str) -> &str {
    let without_generics = return_type.split('<').next().unwrap_or("").trim();
    without_generics.rsplit('.').next().unwrap_or("")
}
