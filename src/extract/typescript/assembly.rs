//! What the assembly asks of TypeScript (see [`AssemblyRules`]): names are already resolved by
//! the reader, which also decides the kinds of fields; then the kinds of its methods, the routes
//! of its router, and the links from the front end's HTTP requests to the back end's endpoints.

use super::body::path_shape;
use crate::extract::assemble::roles::MemberKinds;
use crate::extract::assemble::rules::{AssemblyRules, Declared};
use crate::extract::assemble::{CallTarget, ClassInfo, Index, LinkInfo, Snapshot, Unit};
use crate::extract::contract::{Language, MethodDecl};
use crate::model::{
    ClassType, Field, FieldKind, MethodKind, Relation, Trigger, TriggerKind, Visibility,
};
use std::collections::{BTreeMap, BTreeSet};

/// The TypeScript implementation of [`AssemblyRules`].
pub struct TsAssembly;

impl AssemblyRules for TsAssembly {
    /// The reader resolves every name itself, to a full path joined with `::`: it is a class
    /// only when a class has exactly that name.
    fn resolve<'a>(&self, index: &Index<'a>, name: &str, _unit: &Unit) -> Option<&'a str> {
        index.class_named(name.replace("::", ".").as_str())
    }

    fn method_kind(
        &self,
        method: &MethodDecl,
        class: &ClassInfo,
        _member_kinds: &MemberKinds,
    ) -> MethodKind {
        method_kind(method, class)
    }

    /// The reader decides the kinds of its fields itself (props, stores, refs).
    fn field_kind(
        &self,
        field: &Field,
        _class: &ClassInfo,
        _index: &Index<'_>,
        _unit: &Unit,
        _member_kinds: &MemberKinds,
    ) -> FieldKind {
        field.kind
    }

    fn after_kinds(
        &self,
        classes: &mut BTreeMap<String, ClassInfo>,
        _declared: &[Declared<'_>],
        units: &[Unit],
    ) {
        apply_routes(classes, units);
    }

    /// A front end's requests are linked to the back-end endpoints that serve them.
    fn link_across(&self, whole: &mut Snapshot) {
        link_requests(whole);
    }
}

/// The kind of a TypeScript method, first match wins: what the reader decided (`endpoint` for
/// entry points, `constructor` for a class constructor or a component's `setup`, `accessor` for
/// getters and computed values, `override`), then `factory` for a static method of a class that
/// returns the class, `helper` for a private one, and `operation` for the rest.
fn method_kind(method: &MethodDecl, class: &ClassInfo) -> MethodKind {
    match method.kind {
        MethodKind::Endpoint
        | MethodKind::Constructor
        | MethodKind::Accessor
        | MethodKind::Override => return method.kind,
        _ => {}
    }
    let returns_class = method
        .return_type
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|w| w == class.name);
    if class.kind == ClassType::Class && method.is_static && returns_class {
        MethodKind::Factory
    } else if method.visibility == Visibility::Private {
        MethodKind::Helper
    } else {
        MethodKind::Operation
    }
}

/// Marks the component each route shows: its `setup` is an entry point set off by the route
/// (the paths of every route that shows it, joined with `, `), and it gets the role `Page` when
/// it has no role. A module whose methods send HTTP requests gets the role `API client`.
fn apply_routes(classes: &mut BTreeMap<String, ClassInfo>, units: &[Unit]) {
    let mut paths: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for unit in units
        .iter()
        .filter(|u| u.parsed.language == Language::TypeScript)
    {
        for route in &unit.parsed.routes {
            let list = paths.entry(route.component.replace("::", ".")).or_default();
            if !list.contains(&route.path) {
                list.push(route.path.clone());
            }
        }
    }
    for (fqn, list) in paths {
        let Some(class) = classes.get_mut(&fqn) else {
            continue;
        };
        if let Some(setup) = class.methods.iter_mut().find(|m| m.name == "setup") {
            setup.kind = MethodKind::Endpoint;
            setup.trigger = Some(Trigger {
                kind: TriggerKind::Route,
                name: list.join(", "),
            });
        }
        if class.role.is_empty() {
            class.role = "Page".to_string();
        }
    }
    for class in classes.values_mut() {
        let sends = class.methods.iter().any(|m| m.request.is_some());
        if class.language == Language::TypeScript
            && class.kind == ClassType::Module
            && sends
            && class.role.is_empty()
        {
            class.role = "API client".to_string();
        }
    }
}

/// Links each front-end method that sends an HTTP request to the back-end method that serves
/// it: same verb (or a back-end `ANY`) and the same path once path variables are made alike
/// (`/api/actions/{id}` and `/api/actions/${id}` both give `/api/actions/{}`). The link has the
/// relation `requests`, and the served method is listed in its `calls` with the front-end
/// method in `from`, so that a call stack can go on into the back end. A request that several
/// endpoints could serve is left unlinked.
pub fn link_requests(snapshot: &mut Snapshot) {
    let mut endpoints: BTreeMap<String, Vec<(String, String, String)>> = BTreeMap::new();
    for class in snapshot
        .classes
        .values()
        .filter(|c| c.language != Language::TypeScript)
    {
        for method in &class.methods {
            if let Some(http) = &method.http {
                endpoints.entry(path_shape(&http.path)).or_default().push((
                    http.verb.clone(),
                    class.fqn.clone(),
                    method.name.clone(),
                ));
            }
        }
    }
    if endpoints.is_empty() {
        return;
    }
    let mut found: Vec<(String, String, String, String)> = Vec::new();
    for class in snapshot
        .classes
        .values()
        .filter(|c| c.language == Language::TypeScript)
    {
        for method in &class.methods {
            let Some(request) = &method.request else {
                continue;
            };
            let Some(candidates) = endpoints.get(&path_shape(&request.path)) else {
                continue;
            };
            let exact: Vec<_> = candidates
                .iter()
                .filter(|(verb, _, _)| *verb == request.verb)
                .collect();
            let any: Vec<_> = candidates
                .iter()
                .filter(|(verb, _, _)| verb == "ANY")
                .collect();
            let chosen = if exact.len() == 1 {
                exact[0]
            } else if exact.is_empty() && any.len() == 1 {
                any[0]
            } else {
                continue;
            };
            found.push((
                class.fqn.clone(),
                chosen.1.clone(),
                chosen.2.clone(),
                method.name.clone(),
            ));
        }
    }
    for (from, to, served, caller) in found {
        let link: &mut LinkInfo = snapshot
            .links
            .entry((from, to))
            .or_insert_with(|| LinkInfo {
                relations: BTreeSet::new(),
                calls: Vec::new(),
            });
        link.relations.insert(Relation::Requests);
        match link.calls.iter_mut().find(|c| c.method == served) {
            Some(call) => {
                if !call.from.contains(&caller) {
                    call.from.push(caller);
                }
            }
            None => link.calls.push(CallTarget {
                method: served,
                from: vec![caller],
                in_loop: Vec::new(),
            }),
        }
    }
}
