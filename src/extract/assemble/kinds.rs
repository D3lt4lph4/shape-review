//! The kind of every field and method, given once all classes and their roles are known.

use super::{AssemblyRules, ClassInfo, Declared, Index, Unit};
use crate::extract::assemble::roles::MemberKinds;
use crate::model::{ClassType, Field, FieldKind, MethodKind};
use std::collections::BTreeMap;

/// Gives every field and method its kind. This runs after all classes and their roles are known,
/// because a field is a `dependency` when its type names a project class that is not plain data.
pub(super) fn assign_kinds(
    classes: &mut BTreeMap<String, ClassInfo>,
    declared: &[Declared<'_>],
    member_kinds: &MemberKinds,
    rules: &dyn AssemblyRules,
) {
    // First decide everything with shared borrows, then write the answers back.
    let planned: Vec<(String, Vec<FieldKind>, Vec<MethodKind>)> = {
        let index = Index::new(classes, rules);
        declared
            .iter()
            .map(|(fqn, unit, _)| {
                let class = &classes[fqn];
                let fields = class
                    .fields
                    .iter()
                    .map(|f| rules.field_kind(f, class, &index, unit, member_kinds))
                    .collect();
                let methods = class
                    .methods
                    .iter()
                    .map(|m| rules.method_kind(m, class, member_kinds))
                    .collect();
                (fqn.clone(), fields, methods)
            })
            .collect()
    };
    for (fqn, field_kinds, method_kinds) in planned {
        if let Some(class) = classes.get_mut(&fqn) {
            for (field, kind) in class.fields.iter_mut().zip(field_kinds) {
                field.kind = kind;
            }
            for (method, kind) in class.methods.iter_mut().zip(method_kinds) {
                method.kind = kind;
            }
        }
    }
}

/// The kind of a field: `constant`, `dependency`, `component` or `state`, first match wins.
pub fn field_kind(
    field: &Field,
    class_kind: ClassType,
    index: &Index<'_>,
    unit: &Unit,
    member_kinds: &MemberKinds,
) -> FieldKind {
    if field.is_static && field.is_final {
        return FieldKind::Constant;
    }
    let injected = member_kinds.is_injection(&field.annotations);
    if injected || (!field.is_static && names_behaviour_class(&field.type_name, index, unit)) {
        return FieldKind::Dependency;
    }
    if class_kind == ClassType::Record && !field.is_static {
        return FieldKind::Component;
    }
    FieldKind::State
}

/// Whether the type text names a project class that is not a plain data class. A plain data class
/// has the role DTO or Entity, or no role and is a record or an enum. `List<ActionExecutor>`
/// counts as naming `ActionExecutor`.
fn names_behaviour_class(type_text: &str, index: &Index<'_>, unit: &Unit) -> bool {
    simple_names(type_text)
        .filter_map(|name| index.resolve(name, unit))
        .filter_map(|fqn| index.classes.get(fqn))
        .any(|class| {
            let plain_data = class.role == "DTO"
                || class.role == "Entity"
                || (class.role.is_empty()
                    && matches!(class.kind, ClassType::Record | ClassType::Enum));
            !plain_data
        })
}

/// The names in a type text such as `Map<String, a.b.Foo>`, leaving out names that follow a dot.
fn simple_names(type_text: &str) -> impl Iterator<Item = &str> {
    type_text
        .split(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '$' | '.')))
        .filter(|word| {
            !word.is_empty() && !word.contains('.') && !word.starts_with(char::is_numeric)
        })
}
