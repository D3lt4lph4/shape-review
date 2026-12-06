//! The methods and fields of a class, each with its status between base and head.

use crate::extract::{ClassInfo, MethodDecl};
use crate::model::{Field, Method, Status};

/// The methods of a class with their status. Methods are matched by name and parameter types;
/// `changed` means the text differs. Methods that only exist at base are listed last, as removed.
/// A changed method also carries its complexity at base.
pub(super) fn method_list(old: Option<&ClassInfo>, new: Option<&ClassInfo>) -> Vec<Method> {
    let old_methods: &[MethodDecl] = old.map_or(&[], |c| c.methods.as_slice());
    let new_methods: &[MethodDecl] = new.map_or(&[], |c| c.methods.as_slice());
    let find = |list: &'_ [MethodDecl], key: &str| list.iter().position(|m| m.key == key);

    let mut methods: Vec<Method> = new_methods
        .iter()
        .map(|m| match find(old_methods, &m.key) {
            None => to_method(m, Status::Added),
            Some(at) if old_methods[at].text != m.text => Method {
                complexity_before: Some(old_methods[at].complexity),
                source_before: Some(old_methods[at].source.clone()),
                ..to_method(m, Status::Changed)
            },
            Some(_) => to_method(m, Status::Unchanged),
        })
        .collect();
    methods.extend(
        old_methods
            .iter()
            .filter(|m| find(new_methods, &m.key).is_none())
            .map(|m| to_method(m, Status::Removed)),
    );
    methods
}

/// The fields of a class with their status. Fields are matched by name; `changed` means the type,
/// the modifiers or the annotations differ. Fields that only exist at base are listed last, as
/// removed.
fn find_field<'a>(list: &'a [Field], name: &str) -> Option<&'a Field> {
    list.iter().find(|f| f.name == name)
}

pub(super) fn field_list(old: Option<&ClassInfo>, new: Option<&ClassInfo>) -> Vec<Field> {
    let old_fields: &[Field] = old.map_or(&[], |c| c.fields.as_slice());
    let new_fields: &[Field] = new.map_or(&[], |c| c.fields.as_slice());
    // Everything that makes a field "the same", apart from its kind (which can follow the roles).
    let same = |a: &Field, b: &Field| {
        a.type_name == b.type_name
            && a.visibility == b.visibility
            && a.is_static == b.is_static
            && a.is_final == b.is_final
            && a.annotations == b.annotations
    };

    let mut fields: Vec<Field> = new_fields
        .iter()
        .map(|f| {
            let status = match find_field(old_fields, &f.name) {
                None => Status::Added,
                Some(before) if !same(before, f) => Status::Changed,
                Some(_) => Status::Unchanged,
            };
            Field {
                status,
                ..f.clone()
            }
        })
        .collect();
    fields.extend(
        old_fields
            .iter()
            .filter(|f| find_field(new_fields, &f.name).is_none())
            .map(|f| Field {
                status: Status::Removed,
                ..f.clone()
            }),
    );
    fields
}

fn to_method(m: &MethodDecl, status: Status) -> Method {
    Method {
        name: m.name.clone(),
        signature: m.signature.clone(),
        kind: m.kind,
        visibility: m.visibility,
        is_static: m.is_static,
        constructor: m.constructor,
        calls_self: m.calls_self.clone(),
        calls_self_in_loop: m.calls_self_in_loop.clone(),
        complexity: m.complexity,
        complexity_before: None,
        summary: m.summary.clone(),
        http: m.http.clone(),
        trigger: m.trigger.clone(),
        request: m.request.clone(),
        is_abstract: m.is_abstract,
        annotations: m.annotations.clone(),
        line: m.line,
        lines: m.lines,
        source: Some(m.source.clone()),
        source_before: None,
        touched: 0,
        stack: None,
        status,
    }
}
