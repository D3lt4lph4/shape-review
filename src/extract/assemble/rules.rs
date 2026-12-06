//! What the assembly asks of a language. The steps that make classes and links out of parsed
//! files are the same for every language; where a language has its own answer (how a name finds
//! its class, what kind a method is) or its own step (Rust's `impl` blocks, a front end's routes),
//! it gives it here. Each reader implements this once, in its `assembly` module.

use super::{ClassInfo, Index, Snapshot, Unit};
use crate::extract::assemble::roles::{ClassRoles, MemberKinds};
use crate::extract::contract::{MethodDecl, Project, TypeDecl};
use crate::model::{Field, FieldKind, MethodKind};
use std::collections::{BTreeMap, BTreeSet};

/// One declared type: its full name, the file it came from and its declaration.
pub type Declared<'u> = (String, &'u Unit, &'u TypeDecl);

/// The answers and steps of one language in the assembly.
pub trait AssemblyRules: Sync {
    /// The project class that `name`, written in `unit`, stands for.
    fn resolve<'a>(&self, index: &Index<'a>, name: &str, unit: &Unit) -> Option<&'a str>;

    /// The kind of a method, once its class is complete.
    fn method_kind(
        &self,
        method: &MethodDecl,
        class: &ClassInfo,
        member_kinds: &MemberKinds,
    ) -> MethodKind;

    /// The kind of a field: constant, dependency, record component or state, from its type and
    /// annotations. A reader that decides the kinds of its fields itself gives them back.
    fn field_kind(
        &self,
        field: &Field,
        class: &ClassInfo,
        index: &Index<'_>,
        unit: &Unit,
        member_kinds: &MemberKinds,
    ) -> FieldKind {
        super::field_kind(field, class.kind, index, unit, member_kinds)
    }

    /// Whether an import alone links a class to what it imports. False for a reader that
    /// resolves the names it uses itself.
    fn imports_make_links(&self) -> bool {
        false
    }

    /// The names a class reads from outside the project, before they are matched with
    /// libraries: by default what its reader noted on the declaration.
    fn external_names(&self, _unit: &Unit, decl: &TypeDecl) -> Vec<String> {
        decl.externals.iter().cloned().collect()
    }

    /// The library an outside name comes from: by default the one the build files declare under
    /// that name in code.
    fn library_for<'l>(
        &'l self,
        name: &str,
        _present: &BTreeSet<String>,
        code_names: &'l BTreeMap<String, String>,
    ) -> Option<&'l str> {
        code_names.get(name).map(String::as_str)
    }

    /// Whether a library the build files declare is a library, and not a part of the project
    /// itself.
    fn keep_library(&self, _library: &str, _project: &Project) -> bool {
        true
    }

    /// The language's own step once every class is made and before kinds are given. It returns
    /// the declarations it attached to classes declared elsewhere, whose relations and calls are
    /// then resolved like the others.
    fn before_kinds<'u>(
        &self,
        _classes: &mut BTreeMap<String, ClassInfo>,
        _declared: &[Declared<'u>],
        _extensions: &[(&'u Unit, &'u TypeDecl)],
        _class_roles: &ClassRoles,
    ) -> Vec<Declared<'u>> {
        Vec::new()
    }

    /// The language's own step once kinds are given.
    fn after_kinds(
        &self,
        _classes: &mut BTreeMap<String, ClassInfo>,
        _declared: &[Declared<'_>],
        _units: &[Unit],
    ) {
    }

    /// The language's own step on the snapshot of every language together.
    fn link_across(&self, _whole: &mut Snapshot) {}
}
