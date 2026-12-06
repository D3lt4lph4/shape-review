//! The classes, interfaces, object type aliases and enums of a `.ts` file, each a class of its
//! own, with their fields and methods.

use super::build::{alias_is_enum, alias_object, digest, File};
use super::script::{self, Decl, Member, MemberKind, Range, Stmt};
use crate::extract::contract::TypeDecl;
use crate::extract::syntax::cursor::TokenCursor;
use crate::model::{ClassType, Field, FieldKind, MethodKind, Relation, Visibility};

impl<'r> File<'r> {
    /// A class, an interface, an object type alias or an enum of a `.ts` file.
    pub(super) fn type_decl(&mut self, stmt: &Stmt) {
        let r = self.r;
        let mut decl = TypeDecl {
            summary: self.doc(stmt.doc),
            lines: self.line_span(stmt.start, stmt.end).1,
            digest: digest(&r.text(stmt.start, stmt.end)),
            package: None,
            ..TypeDecl::default()
        };
        let owner = self.types.len() + 1;
        let mut members: Vec<Member> = Vec::new();
        let mut supers: Vec<(Range, Relation)> = Vec::new();
        match &stmt.decl {
            Decl::Class {
                name,
                is_abstract,
                extends,
                implements,
                members: m,
                decorators,
            } => {
                decl.name = name.clone();
                decl.kind = ClassType::Class;
                decl.is_abstract = *is_abstract;
                decl.annotations = decorators.clone();
                members = m.clone();
                supers.extend(extends.map(|e| (e, Relation::Extends)));
                supers.extend(implements.map(|i| (i, Relation::Implements)));
                decl.superclass = extends.and_then(|(a, _)| r.ident(a)).map(str::to_string);
            }
            Decl::Interface {
                name,
                extends,
                members: m,
            } => {
                decl.name = name.clone();
                decl.kind = ClassType::Interface;
                members = m.clone();
                supers.extend(extends.map(|e| (e, Relation::Extends)));
            }
            Decl::TypeAlias { name, value } => {
                decl.name = name.clone();
                if let Some(open) = alias_object(r, *value) {
                    decl.kind = ClassType::Interface;
                    members = script::members(
                        r,
                        open + 1,
                        r.skip_balanced(open, '{', '}').saturating_sub(1),
                    );
                } else if alias_is_enum(r, *value) {
                    decl.kind = ClassType::Enum;
                } else {
                    return;
                }
            }
            Decl::Enum { name } => {
                decl.name = name.clone();
                decl.kind = ClassType::Enum;
            }
            _ => return,
        }
        let Some(fqn) = self.own.map(|o| o.types.get(&decl.name)) else {
            return;
        };
        let Some(fqn) = fqn else {
            return;
        };
        if *fqn != format!("{}.{}", self.place.package, decl.name) {
            decl.id = Some(fqn.clone());
        }
        for &((a, b), _) in &supers {
            decl.supertypes.extend(
                r.split_commas(a, b, true)
                    .into_iter()
                    .filter_map(|(x, _)| r.ident(x).map(str::to_string)),
            );
        }
        self.types.push(decl);
        for (range, relation) in supers {
            self.type_refs(owner, range, relation);
        }
        self.members(owner, &members);
    }

    /// The fields and methods of a class or an interface.
    fn members(&mut self, owner: usize, members: &[Member]) {
        let r = self.r;
        let class_name = self.types[owner - 1].name.clone();
        for m in members {
            let visibility = m.visibility.unwrap_or(Visibility::Public);
            match &m.kind {
                MemberKind::Property { ty, .. } => {
                    if let Some(range) = ty {
                        self.type_refs(owner, *range, Relation::Holds);
                    }
                    let constant = m.is_static && m.readonly;
                    self.types[owner - 1].fields.push(Field {
                        name: m.name.clone(),
                        type_name: ty.map(|(a, b)| r.text(a, b)).unwrap_or_default(),
                        kind: if constant {
                            FieldKind::Constant
                        } else {
                            FieldKind::State
                        },
                        visibility,
                        is_static: m.is_static,
                        is_final: m.readonly,
                        annotations: m.decorators.clone(),
                        ..Field::default()
                    });
                }
                MemberKind::Constructor(func) => {
                    // Parameter properties (`public status: number`) are fields.
                    for (a, b) in r.split_commas(func.params.0, func.params.1, true) {
                        let vis = match r.ident(a) {
                            Some("public") => Some(Visibility::Public),
                            Some("private") => Some(Visibility::Private),
                            Some("protected") => Some(Visibility::Protected),
                            Some("readonly") => Some(Visibility::Public),
                            _ => None,
                        };
                        let Some(vis) = vis else { continue };
                        let mut k = a + 1;
                        if r.is_word(k, "readonly") {
                            k += 1;
                        }
                        let Some(name) = r.ident(k) else { continue };
                        let colon = (k..b).find(|&j| r.is_sym(j, ':'));
                        let eq = r.find_assign(k, b).unwrap_or(b);
                        self.types[owner - 1].fields.push(Field {
                            name: name.to_string(),
                            type_name: colon.map(|c| r.text(c + 1, eq)).unwrap_or_default(),
                            visibility: vis,
                            ..Field::default()
                        });
                    }
                    let doc = self.doc(r.doc_before(m.start, self.docs));
                    let index = self.function(
                        owner,
                        &class_name,
                        func,
                        (m.start, m.end),
                        doc,
                        visibility,
                        None,
                    );
                    let method = &mut self.types[owner - 1].methods[index];
                    method.constructor = true;
                    method.kind = MethodKind::Constructor;
                    method.is_static = false;
                }
                MemberKind::Method {
                    func,
                    has_body,
                    accessor,
                } => {
                    if m.name.is_empty() {
                        continue;
                    }
                    let doc = self.doc(r.doc_before(m.start, self.docs));
                    let index = self.function(
                        owner,
                        &m.name,
                        func,
                        (m.start, m.end),
                        doc,
                        visibility,
                        None,
                    );
                    let method = &mut self.types[owner - 1].methods[index];
                    method.is_static = m.is_static;
                    method.is_abstract = !has_body;
                    if !has_body {
                        // An interface method has no body to read.
                        self.plans.pop();
                    }
                    if *accessor {
                        method.kind = MethodKind::Accessor;
                    } else if m.is_override {
                        method.kind = MethodKind::Override;
                    }
                }
            }
        }
    }
}
