//! What the assembly asks of Rust (see [`AssemblyRules`]): how a name finds its class, the kind
//! of a method, and the steps only Rust needs, because a Rust type can be spread over several
//! `impl` blocks and files, and its methods call each other through `self`.

use crate::extract::assemble::roles::{ClassRoles, MemberKinds};
use crate::extract::assemble::rules::{AssemblyRules, Declared};
use crate::extract::assemble::{ClassInfo, Index, Unit};
use crate::extract::contract::{Language, MethodDecl, Project, TypeDecl};
use crate::model::{ClassType, MethodKind, Visibility};
use std::collections::BTreeMap;

/// The Rust implementation of [`AssemblyRules`].
pub struct RustAssembly;

impl AssemblyRules for RustAssembly {
    /// The reader resolves what it can itself and writes it as a path joined with `::`, which
    /// is looked up directly (an enum variant or an associated item belongs to its type). A bare
    /// name is looked up through the file's `use` declarations, then in its own module, then in
    /// the modules it imports with `::*`.
    fn resolve<'a>(&self, index: &Index<'a>, name: &str, unit: &Unit) -> Option<&'a str> {
        if name.contains("::") {
            return index.owning_class(&name.replace("::", "."));
        }
        let imports = &unit.parsed.imports;
        if let Some(import) = imports
            .iter()
            .find(|import| !import.wildcard && import.path.rsplit('.').next() == Some(name))
        {
            return index.owning_class(&import.path);
        }
        // Module classes are always named by their full path, never by a bare name.
        let in_module = |package: &str| {
            index
                .in_package(package)
                .iter()
                .find(|c| c.name == name && c.kind != ClassType::Module)
                .map(|c| c.fqn.as_str())
        };
        in_module(&unit.parsed.package).or_else(|| {
            imports
                .iter()
                .filter(|import| import.wildcard)
                .find_map(|import| in_module(&import.path))
        })
    }

    fn method_kind(
        &self,
        method: &MethodDecl,
        class: &ClassInfo,
        _member_kinds: &MemberKinds,
    ) -> MethodKind {
        method_kind(method, class)
    }

    /// A path dependency on another crate of the project (a workspace member) is no library.
    fn keep_library(&self, library: &str, project: &Project) -> bool {
        !library
            .strip_prefix("path:")
            .is_some_and(|name| project.crates.contains_key(&name.replace('-', "_")))
    }

    /// `impl` blocks join the type they are for, and a struct with fields and no methods becomes
    /// a record.
    fn before_kinds<'u>(
        &self,
        classes: &mut BTreeMap<String, ClassInfo>,
        declared: &[Declared<'u>],
        extensions: &[(&'u Unit, &'u TypeDecl)],
        class_roles: &ClassRoles,
    ) -> Vec<Declared<'u>> {
        let attached = attach_extensions(classes, declared, extensions, class_roles);
        mark_records(classes, declared);
        attached
    }

    fn after_kinds(
        &self,
        classes: &mut BTreeMap<String, ClassInfo>,
        declared: &[Declared<'_>],
        _units: &[Unit],
    ) {
        fold_self_calls(classes, declared);
    }
}

/// Adds the methods and constants of each block of methods to the class it is for, found by
/// name like any other type. Blocks for a type outside the project are dropped. Returns the
/// blocks that found their class, so their relations and calls are resolved too.
///
/// A class's content id then covers its blocks too, so that a change in any of them marks the
/// class `changed`. Its role is worked out again when a block implements a trait.
fn attach_extensions<'u>(
    classes: &mut BTreeMap<String, ClassInfo>,
    declared: &[Declared<'u>],
    extensions: &[(&'u Unit, &'u TypeDecl)],
    class_roles: &ClassRoles,
) -> Vec<Declared<'u>> {
    if extensions.is_empty() {
        return Vec::new();
    }
    let targets: Vec<Option<String>> = {
        let index = Index::new(classes, &RustAssembly);
        extensions
            .iter()
            .map(|(unit, decl)| {
                let target = decl.target.as_deref()?;
                index.resolve(target, unit).map(str::to_string)
            })
            .collect()
    };
    let mut attached = Vec::new();
    let mut traits: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for ((unit, decl), target) in extensions.iter().zip(targets) {
        let Some(class) = target.as_ref().and_then(|fqn| classes.get_mut(fqn)) else {
            continue;
        };
        for method in &decl.methods {
            if !class.methods.iter().any(|m| m.key == method.key) {
                class.methods.push(method.clone());
            }
        }
        for field in &decl.fields {
            if !class.fields.iter().any(|f| f.name == field.name) {
                class.fields.push(field.clone());
            }
        }
        class.lines += decl.lines;
        let content = if decl.digest.is_empty() {
            &unit.blob
        } else {
            &decl.digest
        };
        class.blob = format!("{}+{content}", class.blob);
        let fqn = class.fqn.clone();
        if !decl.supertypes.is_empty() {
            traits
                .entry(fqn.clone())
                .or_default()
                .extend(decl.supertypes.iter().cloned());
        }
        attached.push((fqn, *unit, *decl));
    }
    for (fqn, more) in traits {
        let Some((_, _, primary)) = declared.iter().find(|(f, _, _)| *f == fqn) else {
            continue;
        };
        let view = TypeDecl {
            name: primary.name.clone(),
            annotations: primary.annotations.clone(),
            supertypes: primary.supertypes.iter().cloned().chain(more).collect(),
            ..TypeDecl::default()
        };
        if let Some(class) = classes.get_mut(&fqn) {
            class.role = class_roles.role_for(&view);
        }
    }
    attached
}

/// A Rust struct with fields and no methods is plain data: it becomes a `record`.
fn mark_records(classes: &mut BTreeMap<String, ClassInfo>, declared: &[Declared<'_>]) {
    for (fqn, unit, decl) in declared {
        if unit.parsed.language != Language::Rust || decl.kind != ClassType::Class {
            continue;
        }
        if let Some(class) = classes.get_mut(fqn) {
            if class.methods.is_empty() && !class.fields.is_empty() {
                class.kind = ClassType::Record;
            }
        }
    }
}

/// Turns the calls a Rust class makes on itself into `calls_self`: `self.method()` where the
/// method is declared in another file, or a call through a trait the class implements there.
/// A call on itself that names no method of the class is dropped, as a self-link would be.
fn fold_self_calls(classes: &mut BTreeMap<String, ClassInfo>, declared: &[Declared<'_>]) {
    let planned: Vec<(String, String, String, bool)> = {
        let index = Index::new(classes, &RustAssembly);
        declared
            .iter()
            .filter(|(_, unit, _)| unit.parsed.language == Language::Rust)
            .flat_map(|(fqn, unit, decl)| {
                let index = &index;
                decl.calls
                    .iter()
                    .filter(move |call| index.resolve(&call.type_name, unit) == Some(fqn.as_str()))
                    .flat_map(move |call| {
                        call.callers.iter().map(move |caller| {
                            (
                                fqn.clone(),
                                caller.clone(),
                                call.method.clone(),
                                call.in_loop.contains(caller),
                            )
                        })
                    })
            })
            .collect()
    };
    for (fqn, caller, method, looping) in planned {
        let Some(class) = classes.get_mut(&fqn) else {
            continue;
        };
        if caller == method || !class.methods.iter().any(|m| m.name == method) {
            continue;
        }
        for m in class.methods.iter_mut().filter(|m| m.name == caller) {
            if !m.calls_self.contains(&method) {
                m.calls_self.push(method.clone());
            }
            if looping && !m.calls_self_in_loop.contains(&method) {
                m.calls_self_in_loop.push(method.clone());
            }
        }
    }
}

/// The kind of a Rust method, first match wins: entry point and constructor (set by the
/// reader), accessor, override and factory (set by the reader), helper (private), operation.
fn method_kind(method: &MethodDecl, class: &ClassInfo) -> MethodKind {
    if matches!(method.kind, MethodKind::Endpoint | MethodKind::Constructor) {
        return method.kind;
    }
    if is_accessor(method, class) {
        MethodKind::Accessor
    } else if method.kind != MethodKind::Operation {
        method.kind
    } else if method.visibility == Visibility::Private {
        MethodKind::Helper
    } else {
        MethodKind::Operation
    }
}

/// A method on `self` without other parameters named like a field `x` (or `x_mut`, `get_x`,
/// `is_x`), or `set_x` for a field `x`.
fn is_accessor(method: &MethodDecl, class: &ClassInfo) -> bool {
    if method.is_static || class.kind == ClassType::Module {
        return false;
    }
    let has_field = |name: &str| class.fields.iter().any(|f| !f.is_static && f.name == name);
    let name = method.name.as_str();
    if let Some(field) = name.strip_prefix("set_") {
        return has_field(field);
    }
    let no_params = method.key.ends_with("()");
    let field = name
        .strip_suffix("_mut")
        .or_else(|| name.strip_prefix("get_"))
        .or_else(|| name.strip_prefix("is_"))
        .unwrap_or(name);
    no_params && (has_field(name) || has_field(field))
}
