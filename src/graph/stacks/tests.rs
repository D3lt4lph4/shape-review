//! Tests of the call-stack walk, and a small graph that the merge request summary tests share.

use super::*;
use crate::model::{CallInfo, LinkKind, Relation, RevInfo, Visibility};

pub(crate) fn method(name: &str, kind: MethodKind, status: Status) -> Method {
    Method {
        name: name.into(),
        signature: format!("{name}()"),
        kind,
        visibility: Visibility::Public,
        is_static: false,
        constructor: false,
        calls_self: vec![],
        calls_self_in_loop: vec![],
        complexity: Complexity::default(),
        complexity_before: None,
        summary: String::new(),
        http: None,
        trigger: None,
        request: None,
        is_abstract: false,
        annotations: vec![],
        line: 1,
        lines: 3,
        source: None,
        source_before: None,
        touched: 0,
        stack: None,
        status,
    }
}

pub(crate) fn class(
    name: &str,
    class_type: ClassType,
    status: Status,
    methods: Vec<Method>,
) -> Node {
    Node::Class {
        id: format!("cls:a.{name}"),
        name: name.into(),
        status,
        parent: "pkg:a".into(),
        file: format!("{name}.java"),
        lines: 10,
        lines_added: 0,
        lines_removed: 0,
        class_type,
        is_abstract: false,
        annotations: vec![],
        role: if name == "Api" {
            "REST controller".into()
        } else {
            "Service".into()
        },
        summary: String::new(),
        lang: crate::model::Language::Java,
        project: String::new(),
        module: String::new(),
        fields: vec![],
        methods,
    }
}

pub(crate) fn calls(
    from: &str,
    to: &str,
    relations: Vec<Relation>,
    calls: Vec<CallInfo>,
    status: Status,
) -> Link {
    Link {
        from: format!("cls:a.{from}"),
        to: format!("cls:a.{to}"),
        kind: LinkKind::Depends,
        relations,
        calls,
        status,
    }
}

pub(crate) fn call(method: &str, from: &str, status: Status) -> CallInfo {
    CallInfo {
        method: method.into(),
        from: vec![from.into()],
        in_loop: vec![],
        status,
    }
}

pub(crate) fn graph(nodes: Vec<Node>, links: Vec<Link>) -> Graph {
    Graph {
        version: crate::model::FORMAT_VERSION,
        repo: "r".into(),
        base: Some(RevInfo {
            git_ref: "a".into(),
            commit: "a".into(),
        }),
        head: RevInfo {
            git_ref: "b".into(),
            commit: "b".into(),
        },
        nodes,
        links,
        overlaps: vec![],
        findings: vec![],
        projects: vec![],
        model_refusal: None,
        actors: vec![],
        http_contract: None,
        processes: None,
        model_faults: vec![],
        matches: vec![],
        unfollowed_comparisons: vec![],
    }
}

/// `Api.list` calls `Port.find` (an interface), implemented by `Store`, whose `find` the
/// branch changes; `Api.ping` calls nothing that changed.
pub(crate) fn sample() -> Graph {
    let mut find = method("find", MethodKind::Operation, Status::Changed);
    find.complexity = Complexity {
        branches: 7,
        nesting: 2,
        loop_depth: 1,
    };
    find.complexity_before = Some(Complexity {
        branches: 3,
        nesting: 1,
        loop_depth: 1,
    });
    let mut fresh = method("sort", MethodKind::Helper, Status::Added);
    fresh.complexity = Complexity {
        branches: 9,
        nesting: 1,
        loop_depth: 0,
    };
    graph(
        vec![
            class(
                "Api",
                ClassType::Class,
                Status::Unchanged,
                vec![
                    method("list", MethodKind::Endpoint, Status::Unchanged),
                    method("ping", MethodKind::Endpoint, Status::Unchanged),
                ],
            ),
            class(
                "Port",
                ClassType::Interface,
                Status::Unchanged,
                vec![method("find", MethodKind::Operation, Status::Unchanged)],
            ),
            class(
                "Store",
                ClassType::Class,
                Status::Changed,
                vec![find, fresh],
            ),
            class("Extra", ClassType::Class, Status::Added, vec![]),
        ],
        vec![
            calls(
                "Api",
                "Port",
                vec![Relation::Holds, Relation::Calls],
                vec![call("find", "list", Status::Unchanged)],
                Status::Unchanged,
            ),
            calls(
                "Store",
                "Port",
                vec![Relation::Implements],
                vec![],
                Status::Unchanged,
            ),
            calls(
                "Extra",
                "Store",
                vec![Relation::Holds],
                vec![],
                Status::Added,
            ),
        ],
    )
}

/// The method `name` of the class `cls:a.<class>` once the graph is annotated.
fn annotated<'g>(graph: &'g Graph, class: &str, name: &str) -> &'g Method {
    graph
        .nodes
        .iter()
        .find_map(|n| match n {
            Node::Class { id, methods, .. } if id == &format!("cls:a.{class}") => {
                methods.iter().find(|m| m.name == name)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("no method {class}.{name}"))
}

#[test]
fn touched_counts_the_steps_the_branch_touches_through_an_interface() {
    let mut g = sample();
    annotate(&mut g);
    assert_eq!(annotated(&g, "Api", "list").touched, 1);
    assert_eq!(annotated(&g, "Api", "ping").touched, 0);
    assert_eq!(annotated(&g, "Store", "find").touched, 1);
    // An added call to an unchanged method is a step of its own.
    g.links[0].calls.push(call("find", "ping", Status::Added));
    if let Node::Class { methods, .. } = &mut g.nodes[2] {
        methods[0].status = Status::Unchanged;
    }
    annotate(&mut g);
    assert_eq!(annotated(&g, "Api", "ping").touched, 1);
}

#[test]
fn a_stack_says_how_far_it_reaches_and_where_it_is_heaviest() {
    let mut g = sample();
    annotate(&mut g);
    let stack = annotated(&g, "Api", "list")
        .stack
        .clone()
        .expect("an entry point");
    assert_eq!(stack.steps, 2);
    let heaviest = stack.heaviest.expect("a heaviest step");
    assert_eq!(
        (heaviest.class.as_str(), heaviest.method.as_str()),
        ("cls:a.Store", "find")
    );
    assert_eq!(heaviest.path, ["cls:a.Api#list", "cls:a.Store#find"]);
    assert_eq!(stack.rise, 4);
    assert_eq!(
        stack.most_risen,
        Some(RisenStep {
            class: "cls:a.Store".into(),
            method: "find".into(),
            by: 4
        })
    );
    // Only entry points carry a stack.
    assert!(annotated(&g, "Store", "find").stack.is_none());
    let ping = annotated(&g, "Api", "ping")
        .stack
        .clone()
        .expect("an entry point");
    assert_eq!((ping.steps, ping.rise), (1, 0));
    assert!(ping.heaviest.is_none() && ping.most_risen.is_none());
}

/// `Api.list` calls `Store.find`, `Api.ping` calls `Store.sort`; `find` and `sort` call each
/// other, and both changed.
fn recursive() -> Graph {
    let mut find = method("find", MethodKind::Operation, Status::Changed);
    find.calls_self = vec!["sort".into()];
    let mut sort = method("sort", MethodKind::Operation, Status::Changed);
    sort.calls_self = vec!["find".into()];
    graph(
        vec![
            class(
                "Api",
                ClassType::Class,
                Status::Unchanged,
                vec![
                    method("list", MethodKind::Endpoint, Status::Unchanged),
                    method("ping", MethodKind::Endpoint, Status::Unchanged),
                ],
            ),
            class("Store", ClassType::Class, Status::Changed, vec![find, sort]),
        ],
        vec![calls(
            "Api",
            "Store",
            vec![Relation::Holds, Relation::Calls],
            vec![
                call("find", "list", Status::Unchanged),
                call("sort", "ping", Status::Unchanged),
            ],
            Status::Unchanged,
        )],
    )
}

#[test]
fn a_recursive_stack_counts_the_same_from_wherever_it_is_entered() {
    let mut g = recursive();
    annotate(&mut g);
    // Each entry point reaches both changed methods once; the call back up is not walked again.
    assert_eq!(annotated(&g, "Api", "list").touched, 2);
    assert_eq!(annotated(&g, "Api", "ping").touched, 2);
    assert_eq!(annotated(&g, "Store", "find").touched, 2);
    assert_eq!(annotated(&g, "Store", "sort").touched, 2);
}

#[test]
fn getters_are_recognised() {
    assert!(is_getter("getName"));
    assert!(is_getter("isOpen"));
    assert!(!is_getter("history"));
    assert!(!is_getter("get"));
}
