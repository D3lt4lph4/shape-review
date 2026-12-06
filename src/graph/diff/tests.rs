use super::*;
use crate::extract::{CallTarget, ClassInfo, LinkInfo, MethodDecl, Snapshot};
use crate::hosting::git::LineCounts;
use crate::model::{Field, Node, Relation, Status};
use std::collections::{BTreeMap, BTreeSet, HashMap};

fn class(fqn: &str, blob: &str) -> ClassInfo {
    let (package, name) = fqn.rsplit_once('.').unwrap_or(("", fqn));
    ClassInfo {
        fqn: fqn.into(),
        name: name.into(),
        package: package.into(),
        file: format!("src/main/java/{}.java", fqn.replace('.', "/")),
        blob: blob.into(),
        lines: 10,
        ..ClassInfo::default()
    }
}

fn info(relations: &[Relation], calls: &[&str]) -> LinkInfo {
    LinkInfo {
        relations: relations.iter().copied().collect(),
        calls: calls
            .iter()
            .map(|c| CallTarget {
                method: (*c).to_string(),
                from: Vec::new(),
                in_loop: Vec::new(),
            })
            .collect(),
    }
}

fn snapshot(classes: &[(&str, &str)], links: &[(&str, &str)], libs: &[&str]) -> Snapshot {
    Snapshot {
        package_summaries: BTreeMap::new(),
        classes: classes
            .iter()
            .map(|(fqn, blob)| ((*fqn).to_string(), class(fqn, blob)))
            .collect(),
        libraries: libs.iter().map(|s| (*s).to_string()).collect(),
        links: links
            .iter()
            .map(|(a, b)| {
                (
                    ((*a).to_string(), (*b).to_string()),
                    info(&[Relation::References], &[]),
                )
            })
            .collect(),
        ..Snapshot::default()
    }
}

fn status_of(comparison: &Comparison, id: &str) -> Status {
    comparison
        .nodes
        .iter()
        .find(|n| n.id() == id)
        .unwrap_or_else(|| panic!("no node {id}"))
        .status()
}

fn link_status(comparison: &Comparison, from: &str, to: &str) -> Status {
    comparison
        .links
        .iter()
        .find(|l| l.from == from && l.to == to)
        .unwrap_or_else(|| panic!("no link {from} -> {to}"))
        .status
}

#[test]
fn class_statuses() {
    let base = snapshot(&[("c.m.A", "1"), ("c.m.B", "1"), ("c.m.C", "1")], &[], &[]);
    let head = snapshot(&[("c.m.A", "1"), ("c.m.B", "2"), ("c.m.D", "1")], &[], &[]);
    let result = compare(&base, &head, &HashMap::new());
    assert_eq!(status_of(&result, "cls:c.m.A"), Status::Unchanged);
    assert_eq!(status_of(&result, "cls:c.m.B"), Status::Changed);
    assert_eq!(status_of(&result, "cls:c.m.C"), Status::Removed);
    assert_eq!(status_of(&result, "cls:c.m.D"), Status::Added);
}

#[test]
fn link_statuses() {
    let base = snapshot(
        &[("p.A", "1"), ("p.B", "1")],
        &[("p.A", "p.B"), ("p.B", "p.A")],
        &[],
    );
    let head = snapshot(
        &[("p.A", "1"), ("p.B", "1")],
        &[("p.A", "p.B"), ("p.A", "p.A2")],
        &[],
    );
    let result = compare(&base, &head, &HashMap::new());
    assert_eq!(
        link_status(&result, "cls:p.A", "cls:p.B"),
        Status::Unchanged
    );
    assert_eq!(link_status(&result, "cls:p.B", "cls:p.A"), Status::Removed);
    assert_eq!(link_status(&result, "cls:p.A", "cls:p.A2"), Status::Added);
}

/// `(name, status, parent, summary)` of a package node.
fn package(result: &Comparison, id: &str) -> (String, Status, Option<String>, String) {
    result
        .nodes
        .iter()
        .find_map(|n| match n {
            Node::Package {
                id: pid,
                name,
                status,
                parent,
                summary,
                ..
            } if pid == id => Some((name.clone(), *status, parent.clone(), summary.clone())),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no package {id}"))
}

fn package_ids(result: &Comparison) -> Vec<String> {
    result
        .nodes
        .iter()
        .filter_map(|n| match n {
            Node::Package { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect()
}

fn parent_of(result: &Comparison, class_id: &str) -> String {
    result
        .nodes
        .iter()
        .find_map(|n| match n {
            Node::Class { id, parent, .. } if id == class_id => Some(parent.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no class {class_id}"))
}

#[test]
fn tree_has_a_root_chain_and_siblings() {
    let head = snapshot(
        &[
            ("com.app.Main", "1"),
            ("com.app.web.Ctl", "1"),
            ("com.app.web.api.Dto", "1"),
            ("com.app.data.Repo", "1"),
        ],
        &[],
        &[],
    );
    let result = compare(&head, &head, &HashMap::new());
    // The root is the longest shared prefix, `com.app`, named in full.
    assert_eq!(
        package(&result, "pkg:com.app"),
        (
            "com.app".to_string(),
            Status::Unchanged,
            None,
            String::new()
        )
    );
    let web = package(&result, "pkg:com.app.web");
    assert_eq!(
        (web.0.as_str(), web.2.as_deref()),
        ("web", Some("pkg:com.app"))
    );
    let api = package(&result, "pkg:com.app.web.api");
    assert_eq!(
        (api.0.as_str(), api.2.as_deref()),
        ("api", Some("pkg:com.app.web"))
    );
    assert_eq!(package_ids(&result).len(), 4, "root, web, api, data");
    assert_eq!(parent_of(&result, "cls:com.app.Main"), "pkg:com.app");
    assert_eq!(
        parent_of(&result, "cls:com.app.web.api.Dto"),
        "pkg:com.app.web.api"
    );
}

#[test]
fn packages_with_only_sub_packages_keep_the_chain_unbroken() {
    let head = snapshot(&[("a.Top", "1"), ("a.b.c.d.Deep", "1")], &[], &[]);
    let result = compare(&head, &head, &HashMap::new());
    let ids = package_ids(&result);
    for id in ["pkg:a", "pkg:a.b", "pkg:a.b.c", "pkg:a.b.c.d"] {
        assert!(ids.contains(&id.to_string()), "missing {id}");
    }
    assert_eq!(package(&result, "pkg:a.b").2.as_deref(), Some("pkg:a"));
    assert_eq!(
        package(&result, "pkg:a.b.c.d").2.as_deref(),
        Some("pkg:a.b.c")
    );
    assert_eq!(package(&result, "pkg:a.b.c.d").0, "d");
}

#[test]
fn single_package_is_the_root_and_holds_its_classes() {
    let head = snapshot(&[("com.one.A", "1"), ("com.one.B", "1")], &[], &[]);
    let result = compare(&head, &head, &HashMap::new());
    assert_eq!(package_ids(&result), ["pkg:com.one"]);
    assert_eq!(parent_of(&result, "cls:com.one.A"), "pkg:com.one");
    assert_eq!(package(&result, "pkg:com.one").0, "com.one");
}

#[test]
fn classes_without_a_shared_prefix_hang_on_the_nameless_root() {
    let head = snapshot(&[("org.x.A", "1"), ("com.y.z.B", "1")], &[], &[]);
    let result = compare(&head, &head, &HashMap::new());
    assert_eq!(
        package(&result, "pkg:"),
        ("(root)".to_string(), Status::Unchanged, None, String::new())
    );
    assert_eq!(package(&result, "pkg:org").2.as_deref(), Some("pkg:"));
    assert_eq!(package(&result, "pkg:com.y").2.as_deref(), Some("pkg:com"));
    assert_eq!(package(&result, "pkg:com.y.z").0, "z");
}

#[test]
fn class_in_the_default_package_hangs_on_the_root() {
    let head = snapshot(&[("Main", "1"), ("util.Tool", "1")], &[], &[]);
    let result = compare(&head, &head, &HashMap::new());
    assert_eq!(parent_of(&result, "cls:Main"), "pkg:");
    assert_eq!(package(&result, "pkg:util").2.as_deref(), Some("pkg:"));
    assert_eq!(package(&result, "pkg:").0, "(root)");
}

#[test]
fn a_lone_class_in_the_default_package_is_the_root() {
    let head = snapshot(&[("Main", "1")], &[], &[]);
    let result = compare(&head, &head, &HashMap::new());
    assert_eq!(package_ids(&result), ["pkg:"]);
    assert_eq!(package(&result, "pkg:").0, "(root)");
}

#[test]
fn statuses_roll_up_through_several_levels() {
    let base = snapshot(
        &[
            ("c.same.X", "1"),
            ("c.edit.deep.er.Y", "1"),
            ("c.gone.sub.Z", "1"),
        ],
        &[],
        &[],
    );
    let head = snapshot(
        &[
            ("c.same.X", "1"),
            ("c.edit.deep.er.Y", "2"),
            ("c.fresh.infra.W", "1"),
        ],
        &[],
        &[],
    );
    let result = compare(&base, &head, &HashMap::new());
    let status = |id: &str| package(&result, id).1;
    assert_eq!(status("pkg:c.same"), Status::Unchanged);
    assert_eq!(status("pkg:c.edit.deep.er"), Status::Changed);
    assert_eq!(status("pkg:c.edit.deep"), Status::Changed);
    assert_eq!(status("pkg:c.edit"), Status::Changed);
    // Packages that exist on one side only, with their intermediate packages.
    assert_eq!(status("pkg:c.gone"), Status::Removed);
    assert_eq!(status("pkg:c.gone.sub"), Status::Removed);
    assert_eq!(status("pkg:c.fresh"), Status::Added);
    assert_eq!(status("pkg:c.fresh.infra"), Status::Added);
    // The root has unchanged, changed, added and removed classes below it.
    assert_eq!(status("pkg:c"), Status::Changed);
}

#[test]
fn package_with_added_and_unchanged_classes_is_changed() {
    let base = snapshot(&[("c.a.X", "1"), ("c.b.Y", "1")], &[], &[]);
    let head = snapshot(&[("c.a.X", "1"), ("c.a.Z", "1"), ("c.b.Y", "1")], &[], &[]);
    let result = compare(&base, &head, &HashMap::new());
    assert_eq!(package(&result, "pkg:c.a").1, Status::Changed);
    assert_eq!(package(&result, "pkg:c.b").1, Status::Unchanged);
}

#[test]
fn the_root_is_computed_over_base_and_head_together() {
    // At head alone the root would be `c.a.b`; with the base class it is `c.a`.
    let base = snapshot(&[("c.a.other.Old", "1")], &[], &[]);
    let head = snapshot(&[("c.a.b.New", "1")], &[], &[]);
    let result = compare(&base, &head, &HashMap::new());
    assert_eq!(package(&result, "pkg:c.a").2, None);
    assert_eq!(package(&result, "pkg:c.a.b").1, Status::Added);
    assert_eq!(package(&result, "pkg:c.a.other").1, Status::Removed);
    assert_eq!(package(&result, "pkg:c.a").1, Status::Changed);
}

#[test]
fn package_summary_comes_from_head_or_from_base_when_the_package_is_gone() {
    let mut base = snapshot(&[("c.keep.A", "1"), ("c.gone.B", "1")], &[], &[]);
    base.package_summaries
        .insert("c.keep".into(), "Old text.".into());
    base.package_summaries
        .insert("c.gone".into(), "Was here.".into());
    let mut head = snapshot(&[("c.keep.A", "1"), ("c.new.C", "1")], &[], &[]);
    head.package_summaries
        .insert("c.keep".into(), "New text.".into());
    let result = compare(&base, &head, &HashMap::new());
    assert_eq!(package(&result, "pkg:c.keep").3, "New text.");
    assert_eq!(package(&result, "pkg:c.gone").3, "Was here.");
    assert_eq!(package(&result, "pkg:c.new").3, "");
}

#[test]
fn a_package_info_change_alone_does_not_change_the_package() {
    let mut base = snapshot(&[("c.p.A", "1"), ("c.q.B", "1")], &[], &[]);
    base.package_summaries
        .insert("c.p".into(), "Before.".into());
    let mut head = base.clone();
    head.package_summaries.insert("c.p".into(), "After.".into());
    let result = compare(&base, &head, &HashMap::new());
    let (_, status, _, summary) = package(&result, "pkg:c.p");
    assert_eq!(status, Status::Unchanged);
    assert_eq!(summary, "After.");
}

#[test]
fn libraries_and_line_counts() {
    let base = snapshot(&[("p.A", "1")], &[], &["g:keep", "g:drop"]);
    let head = snapshot(&[("p.A", "2")], &[], &["g:keep", "g:new"]);
    let mut numstat = HashMap::new();
    numstat.insert(
        "src/main/java/p/A.java".to_string(),
        LineCounts {
            added: 4,
            removed: 2,
        },
    );
    let result = compare(&base, &head, &numstat);
    assert_eq!(status_of(&result, "lib:g:keep"), Status::Unchanged);
    assert_eq!(status_of(&result, "lib:g:drop"), Status::Removed);
    assert_eq!(status_of(&result, "lib:g:new"), Status::Added);
    let counts = result.nodes.iter().find_map(|n| match n {
        Node::Class {
            lines_added,
            lines_removed,
            ..
        } => Some((*lines_added, *lines_removed)),
        _ => None,
    });
    assert_eq!(counts, Some((4, 2)));
}

#[test]
fn comparing_a_snapshot_with_itself_changes_nothing() {
    let snap = snapshot(&[("p.A", "1"), ("p.B", "1")], &[("p.A", "p.B")], &["g:x"]);
    let result = compare(&snap, &snap, &HashMap::new());
    assert!(result.nodes.iter().all(|n| n.status() == Status::Unchanged));
    assert!(result.links.iter().all(|l| l.status == Status::Unchanged));
}

fn method(name: &str, params: &str, text: &str) -> MethodDecl {
    MethodDecl {
        name: name.into(),
        signature: format!("{name}({params})"),
        key: format!("{name}({params})"),
        text: text.into(),
        line: 3,
        lines: 2,
        ..MethodDecl::default()
    }
}

fn with_methods(mut snap: Snapshot, fqn: &str, methods: Vec<MethodDecl>) -> Snapshot {
    if let Some(class) = snap.classes.get_mut(fqn) {
        class.methods = methods;
    }
    snap
}

fn methods_of(result: &Comparison, id: &str) -> Vec<(String, Status)> {
    result
        .nodes
        .iter()
        .find_map(|n| match n {
            Node::Class {
                id: cid, methods, ..
            } if cid == id => Some(methods.iter().map(|m| (m.name.clone(), m.status)).collect()),
            _ => None,
        })
        .unwrap_or_default()
}

#[test]
fn method_statuses_match_by_name_and_parameter_types() {
    let base = with_methods(
        snapshot(&[("p.A", "1")], &[], &[]),
        "p.A",
        vec![
            method("same", "", "void same() { }"),
            method("edit", "int", "void edit(int a) { a(); }"),
            method("gone", "", "void gone() { }"),
            method("over", "int", "void over(int a) { }"),
        ],
    );
    let head = with_methods(
        snapshot(&[("p.A", "2")], &[], &[]),
        "p.A",
        vec![
            method("same", "", "void same() { }"),
            method("edit", "int", "void edit(int a) { b(); }"),
            method("fresh", "", "void fresh() { }"),
            // Same name, other parameter types: a different method.
            method("over", "String", "void over(String a) { }"),
        ],
    );
    let result = compare(&base, &head, &HashMap::new());
    assert_eq!(
        methods_of(&result, "cls:p.A"),
        [
            ("same".to_string(), Status::Unchanged),
            ("edit".to_string(), Status::Changed),
            ("fresh".to_string(), Status::Added),
            ("over".to_string(), Status::Added),
            ("gone".to_string(), Status::Removed),
            ("over".to_string(), Status::Removed),
        ]
    );
}

#[test]
fn methods_of_added_and_removed_classes() {
    let base = with_methods(
        snapshot(&[("p.Old", "1")], &[], &[]),
        "p.Old",
        vec![method("m", "", "void m() { }")],
    );
    let head = with_methods(
        snapshot(&[("p.New", "1")], &[], &[]),
        "p.New",
        vec![method("n", "", "void n() { }")],
    );
    let result = compare(&base, &head, &HashMap::new());
    assert_eq!(
        methods_of(&result, "cls:p.Old"),
        [("m".to_string(), Status::Removed)]
    );
    assert_eq!(
        methods_of(&result, "cls:p.New"),
        [("n".to_string(), Status::Added)]
    );
}

#[test]
fn link_relations_come_from_head_or_from_base_when_removed() {
    let mut base = snapshot(&[("p.A", "1"), ("p.B", "1")], &[], &[]);
    let mut head = base.clone();
    base.links.insert(
        ("p.A".into(), "p.B".into()),
        info(&[Relation::Extends], &[]),
    );
    head.links.insert(
        ("p.A".into(), "p.B".into()),
        info(&[Relation::Takes, Relation::Holds], &[]),
    );
    base.links
        .insert(("p.B".into(), "p.A".into()), info(&[Relation::Throws], &[]));
    let result = compare(&base, &head, &HashMap::new());
    let relations = |from: &str, to: &str| {
        result
            .links
            .iter()
            .find(|l| l.from == from && l.to == to)
            .map(|l| l.relations.clone())
    };
    assert_eq!(
        relations("cls:p.A", "cls:p.B"),
        Some(vec![Relation::Holds, Relation::Takes])
    );
    assert_eq!(
        relations("cls:p.B", "cls:p.A"),
        Some(vec![Relation::Throws])
    );
}

fn field(name: &str, type_name: &str) -> Field {
    Field {
        name: name.into(),
        type_name: type_name.into(),
        is_final: true,
        visibility: crate::model::Visibility::Private,
        ..Field::default()
    }
}

fn with_fields(mut snap: Snapshot, fqn: &str, fields: Vec<Field>) -> Snapshot {
    if let Some(class) = snap.classes.get_mut(fqn) {
        class.fields = fields;
    }
    snap
}

#[test]
fn field_statuses_match_by_name() {
    let mut annotated = field("note", "String");
    annotated.annotations = vec!["Value".into()];
    let mut non_final = field("mode", "int");
    non_final.is_final = false;
    let base = with_fields(
        snapshot(&[("p.A", "1")], &[], &[]),
        "p.A",
        vec![
            field("same", "String"),
            field("retyped", "int"),
            field("note", "String"),
            field("mode", "int"),
            field("gone", "String"),
        ],
    );
    let head = with_fields(
        snapshot(&[("p.A", "2")], &[], &[]),
        "p.A",
        vec![
            field("same", "String"),
            field("retyped", "long"),
            annotated,
            non_final,
            field("fresh", "String"),
        ],
    );
    let result = compare(&base, &head, &HashMap::new());
    let statuses: Vec<(String, Status)> = result
        .nodes
        .iter()
        .find_map(|n| match n {
            Node::Class { fields, .. } => {
                Some(fields.iter().map(|f| (f.name.clone(), f.status)).collect())
            }
            _ => None,
        })
        .unwrap_or_default();
    assert_eq!(
        statuses,
        [
            ("same".to_string(), Status::Unchanged),
            ("retyped".to_string(), Status::Changed),
            ("note".to_string(), Status::Changed),
            ("mode".to_string(), Status::Changed),
            ("fresh".to_string(), Status::Added),
            ("gone".to_string(), Status::Removed),
        ]
    );
}

#[test]
fn fields_of_added_and_removed_classes() {
    let base = with_fields(
        snapshot(&[("p.Old", "1")], &[], &[]),
        "p.Old",
        vec![field("a", "int")],
    );
    let head = with_fields(
        snapshot(&[("p.New", "1")], &[], &[]),
        "p.New",
        vec![field("b", "int")],
    );
    let result = compare(&base, &head, &HashMap::new());
    let status_of_first_field = |id: &str| {
        result.nodes.iter().find_map(|n| match n {
            Node::Class {
                id: cid, fields, ..
            } if cid == id => Some(fields[0].status),
            _ => None,
        })
    };
    assert_eq!(status_of_first_field("cls:p.Old"), Some(Status::Removed));
    assert_eq!(status_of_first_field("cls:p.New"), Some(Status::Added));
}

fn calls_of(result: &Comparison, from: &str, to: &str) -> Vec<(String, Status)> {
    result
        .links
        .iter()
        .find(|l| l.from == from && l.to == to)
        .map(|l| {
            l.calls
                .iter()
                .map(|c| (c.method.clone(), c.status))
                .collect()
        })
        .unwrap_or_default()
}

fn call(method: &str, status: Status) -> (String, Status) {
    (method.to_string(), status)
}

#[test]
fn call_statuses_compare_the_method_names_at_base_and_head() {
    let mut base = snapshot(&[("p.A", "1"), ("p.B", "1")], &[], &[]);
    let mut head = base.clone();
    let key = ("p.A".to_string(), "p.B".to_string());
    base.links.insert(
        key.clone(),
        info(&[Relation::Holds, Relation::Calls], &["gone", "same"]),
    );
    head.links.insert(
        key,
        info(&[Relation::Holds, Relation::Calls], &["fresh", "same"]),
    );
    let result = compare(&base, &head, &HashMap::new());
    // Head order first, then the ones only base calls.
    assert_eq!(
        calls_of(&result, "cls:p.A", "cls:p.B"),
        [
            call("fresh", Status::Added),
            call("same", Status::Unchanged),
            call("gone", Status::Removed),
        ]
    );
}

#[test]
fn calls_of_added_and_removed_links_and_links_without_calls() {
    let mut base = snapshot(&[("p.A", "1"), ("p.B", "1"), ("p.C", "1")], &[], &[]);
    let mut head = base.clone();
    base.links.insert(
        ("p.A".into(), "p.B".into()),
        info(&[Relation::Calls], &["old"]),
    );
    head.links.insert(
        ("p.A".into(), "p.C".into()),
        info(&[Relation::Calls], &["new"]),
    );
    // Calls existed at base but the relation is gone at head: no `calls` array then.
    base.links.insert(
        ("p.B".into(), "p.C".into()),
        info(&[Relation::Holds, Relation::Calls], &["used"]),
    );
    head.links
        .insert(("p.B".into(), "p.C".into()), info(&[Relation::Holds], &[]));
    let result = compare(&base, &head, &HashMap::new());
    assert_eq!(
        calls_of(&result, "cls:p.A", "cls:p.B"),
        [call("old", Status::Removed)]
    );
    assert_eq!(
        calls_of(&result, "cls:p.A", "cls:p.C"),
        [call("new", Status::Added)]
    );
    assert!(calls_of(&result, "cls:p.B", "cls:p.C").is_empty());
}

#[test]
fn calls_keep_the_callers_of_the_side_they_come_from() {
    let target = |method: &str, from: &[&str]| CallTarget {
        method: method.to_string(),
        from: from.iter().map(|f| (*f).to_string()).collect(),
        in_loop: Vec::new(),
    };
    let mut base = snapshot(&[("p.A", "1"), ("p.B", "1")], &[], &[]);
    let mut head = base.clone();
    let key = ("p.A".to_string(), "p.B".to_string());
    base.links.insert(
        key.clone(),
        LinkInfo {
            relations: BTreeSet::from([Relation::Calls]),
            calls: vec![target("gone", &["oldCaller"]), target("same", &["a", "b"])],
        },
    );
    head.links.insert(
        key,
        LinkInfo {
            relations: BTreeSet::from([Relation::Calls]),
            calls: vec![target("fresh", &["newCaller"]), target("same", &["a", "c"])],
        },
    );
    let result = compare(&base, &head, &HashMap::new());
    let link = result
        .links
        .iter()
        .find(|l| l.from == "cls:p.A")
        .expect("link");
    let listed: Vec<(&str, Status, Vec<&str>)> = link
        .calls
        .iter()
        .map(|c| {
            (
                c.method.as_str(),
                c.status,
                c.from.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("fresh", Status::Added, vec!["newCaller"]),
            // An unchanged call shows the callers at head.
            ("same", Status::Unchanged, vec!["a", "c"]),
            // A removed call shows the callers at base.
            ("gone", Status::Removed, vec!["oldCaller"]),
        ]
    );
}

#[test]
fn calls_self_comes_from_head_or_from_base_for_a_removed_method() {
    let method = |name: &str, text: &str, own: &[&str]| MethodDecl {
        name: name.into(),
        key: format!("{name}()"),
        text: text.into(),
        calls_self: own.iter().map(|o| (*o).to_string()).collect(),
        ..MethodDecl::default()
    };
    let base = with_methods(
        snapshot(&[("p.A", "1")], &[], &[]),
        "p.A",
        vec![method("run", "old", &["a"]), method("gone", "x", &["b"])],
    );
    let head = with_methods(
        snapshot(&[("p.A", "2")], &[], &[]),
        "p.A",
        vec![method("run", "new", &["c"])],
    );
    let result = compare(&base, &head, &HashMap::new());
    let listed: Vec<(String, Vec<String>)> = result
        .nodes
        .iter()
        .find_map(|n| match n {
            Node::Class { methods, .. } => Some(
                methods
                    .iter()
                    .map(|m| (m.name.clone(), m.calls_self.clone()))
                    .collect(),
            ),
            _ => None,
        })
        .unwrap_or_default();
    assert_eq!(
        listed,
        [
            ("run".to_string(), vec!["c".to_string()]),
            ("gone".to_string(), vec!["b".to_string()]),
        ]
    );
}

#[test]
fn complexity_is_carried_with_the_base_values_on_changed_methods() {
    use crate::model::Complexity;
    let with = |name: &str, text: &str, branches: usize| MethodDecl {
        complexity: Complexity {
            branches,
            nesting: 1,
            loop_depth: 0,
        },
        ..method(name, "", text)
    };
    let base = with_methods(
        snapshot(&[("p.A", "1")], &[], &[]),
        "p.A",
        vec![
            with("same", "s", 2),
            with("edit", "old", 6),
            with("gone", "g", 3),
        ],
    );
    let head = with_methods(
        snapshot(&[("p.A", "2")], &[], &[]),
        "p.A",
        vec![
            with("same", "s", 2),
            with("edit", "new", 14),
            with("fresh", "f", 1),
        ],
    );
    let result = compare(&base, &head, &HashMap::new());
    let listed: Vec<(String, usize, Option<usize>)> = result
        .nodes
        .iter()
        .find_map(|n| match n {
            Node::Class { methods, .. } => Some(
                methods
                    .iter()
                    .map(|m| {
                        (
                            m.name.clone(),
                            m.complexity.branches,
                            m.complexity_before.map(|c| c.branches),
                        )
                    })
                    .collect(),
            ),
            _ => None,
        })
        .unwrap_or_default();
    assert_eq!(
        listed,
        [
            ("same".to_string(), 2, None),
            ("edit".to_string(), 14, Some(6)),
            ("fresh".to_string(), 1, None),
            // A removed method carries its values at base.
            ("gone".to_string(), 3, None),
        ]
    );
}

#[test]
fn sources_follow_the_status_and_the_mode() {
    let with = |name: &str, text: &str, source: &str| MethodDecl {
        source: source.into(),
        ..method(name, "", text)
    };
    let base = with_methods(
        snapshot(&[("p.A", "1")], &[], &[]),
        "p.A",
        vec![
            with("same", "s", "same() {}"),
            with("edit", "old", "edit() {\n  old();\n}"),
            with("gone", "g", "gone() {}"),
        ],
    );
    let head = with_methods(
        snapshot(&[("p.A", "2")], &[], &[]),
        "p.A",
        vec![
            with("same", "s", "same() {}"),
            with("edit", "new", "edit() {\n  new();\n}"),
            with("fresh", "f", "fresh() {}"),
        ],
    );
    let sources = |mode: SourceMode| {
        let mut result = compare(&base, &head, &HashMap::new());
        keep_sources(&mut result.nodes, mode);
        result
            .nodes
            .iter()
            .find_map(|n| match n {
                Node::Class { methods, .. } => Some(
                    methods
                        .iter()
                        .map(|m| (m.name.clone(), m.source.clone(), m.source_before.clone()))
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .unwrap_or_default()
    };
    let s = |t: &str| Some(t.to_string());
    assert_eq!(
        sources(SourceMode::Changed),
        [
            ("same".to_string(), None, None),
            (
                "edit".to_string(),
                s("edit() {\n  new();\n}"),
                s("edit() {\n  old();\n}")
            ),
            ("fresh".to_string(), s("fresh() {}"), None),
            // A removed method carries its lines at base.
            ("gone".to_string(), s("gone() {}"), None),
        ]
    );
    assert_eq!(sources(SourceMode::All)[0].1, s("same() {}"));
    assert!(sources(SourceMode::None)
        .iter()
        .all(|(_, a, b)| a.is_none() && b.is_none()));
}

#[test]
fn calls_in_loops_come_from_the_side_the_call_is_described_at() {
    let target = |method: &str, from: &[&str], in_loop: &[&str]| CallTarget {
        method: method.to_string(),
        from: from.iter().map(|f| (*f).to_string()).collect(),
        in_loop: in_loop.iter().map(|f| (*f).to_string()).collect(),
    };
    let mut base = snapshot(&[("p.A", "1"), ("p.B", "1")], &[], &[]);
    let mut head = base.clone();
    let key = ("p.A".to_string(), "p.B".to_string());
    base.links.insert(
        key.clone(),
        LinkInfo {
            relations: BTreeSet::from([Relation::Calls]),
            calls: vec![target("same", &["a"], &[]), target("gone", &["b"], &["b"])],
        },
    );
    head.links.insert(
        key,
        LinkInfo {
            relations: BTreeSet::from([Relation::Calls]),
            calls: vec![target("same", &["a"], &["a"])],
        },
    );
    let result = compare(&base, &head, &HashMap::new());
    let link = result
        .links
        .iter()
        .find(|l| l.from == "cls:p.A")
        .expect("link");
    let in_loop: Vec<(&str, Vec<&str>)> = link
        .calls
        .iter()
        .map(|c| {
            (
                c.method.as_str(),
                c.in_loop.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(in_loop, [("same", vec!["a"]), ("gone", vec!["b"])]);
}
