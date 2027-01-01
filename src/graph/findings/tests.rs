//! Tests of the findings, on small graphs with two or three modules.

use super::modules::strongly_connected;
use super::*;
use crate::graph::stacks::tests::method;
use crate::model::Language;
use crate::model::{CallInfo, Http, Overlap, RevInfo};
use crate::model::{
    ClassType, Complexity, FindingKind, Graph, Link, LinkKind, Method, MethodKind, Node, Relation,
    Status,
};

fn pkg(id: &str, parent: Option<&str>) -> Node {
    Node::Package {
        id: format!("pkg:{id}"),
        name: id.rsplit('.').next().unwrap_or(id).to_string(),
        status: Status::Unchanged,
        parent: parent.map(|p| format!("pkg:{p}")),
        summary: String::new(),
        lang: Some(Language::Java),
    }
}

/// A class `name` in the package `app.<module>`.
fn cls(module: &str, name: &str, role: &str, status: Status, methods: Vec<Method>) -> Node {
    let mut node = crate::graph::stacks::tests::class(name, ClassType::Class, status, methods);
    if let Node::Class {
        id,
        parent,
        role: r,
        ..
    } = &mut node
    {
        *id = format!("cls:app.{module}.{name}");
        *parent = format!("pkg:app.{module}");
        *r = role.to_string();
    }
    node
}

fn link(from: &str, to: &str, calls: Vec<CallInfo>, status: Status) -> Link {
    Link {
        from: format!("cls:app.{from}"),
        to: format!("cls:app.{to}"),
        kind: LinkKind::Depends,
        relations: if calls.is_empty() {
            vec![Relation::Holds]
        } else {
            vec![Relation::Calls]
        },
        calls,
        status,
    }
}

fn call(name: &str, from: &str, status: Status) -> CallInfo {
    CallInfo {
        method: name.into(),
        from: vec![from.into()],
        in_loop: vec![],
        status,
    }
}

fn endpoint(name: &str, verb: &str, path: &str, status: Status) -> Method {
    let mut m = method(name, MethodKind::Endpoint, status);
    m.http = Some(Http {
        verb: verb.into(),
        path: path.into(),
    });
    m
}

/// Modules `web`, `core` and `audit` under `app`, with `nodes` and `links`.
fn graph(nodes: Vec<Node>, links: Vec<Link>) -> Graph {
    let mut all = vec![
        pkg("app", None),
        pkg("app.web", Some("app")),
        pkg("app.core", Some("app")),
        pkg("app.audit", Some("app")),
    ];
    all.extend(nodes);
    let mut g = Graph {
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
        nodes: all,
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
    };
    crate::graph::stacks::annotate(&mut g);
    g
}

fn texts(g: &Graph) -> Vec<String> {
    find(g).into_iter().map(|f| f.text).collect()
}

#[test]
fn a_new_loop_between_modules() {
    let g = graph(
        vec![
            cls("core", "Store", "Service", Status::Changed, vec![]),
            cls("audit", "Log", "Service", Status::Changed, vec![]),
        ],
        vec![
            link("core.Store", "audit.Log", vec![], Status::Unchanged),
            link("audit.Log", "core.Store", vec![], Status::Added),
        ],
    );
    let found = find(&g);
    assert_eq!(found[0].kind, FindingKind::Cycle);
    assert_eq!(found[0].text, "core and audit now depend on each other.");
    assert_eq!(found[0].evidence[0].text, "audit → core: Log keeps a Store");
    assert_eq!(found[0].spot.class.as_deref(), Some("cls:app.audit.Log"));
}

#[test]
fn a_loop_already_there_is_not_news_but_is_a_standing_fact() {
    let mut g = graph(
        vec![
            cls("core", "Store", "Service", Status::Unchanged, vec![]),
            cls("audit", "Log", "Service", Status::Unchanged, vec![]),
        ],
        vec![
            link("core.Store", "audit.Log", vec![], Status::Unchanged),
            link("audit.Log", "core.Store", vec![], Status::Unchanged),
        ],
    );
    assert!(find(&g).is_empty());
    g.base = None;
    assert_eq!(
        texts(&g),
        ["core and audit depend on each other."].map(String::from)
    );
}

#[test]
fn a_new_dependency_between_modules() {
    let g = graph(
        vec![
            cls("web", "Api", "REST controller", Status::Changed, vec![]),
            cls("audit", "Log", "Service", Status::Unchanged, vec![]),
        ],
        vec![link(
            "web.Api",
            "audit.Log",
            vec![call("record", "list", Status::Added)],
            Status::Added,
        )],
    );
    let found = find(&g);
    assert_eq!(found[0].kind, FindingKind::ModuleDependency);
    assert_eq!(found[0].text, "web now depends on audit.");
    assert_eq!(
        found[0].evidence[0].text,
        "web → audit: Api calls Log.record()"
    );
}

#[test]
fn an_http_request_put_inside_a_loop_with_the_stack_that_reaches_it() {
    let mut fetch = call("fetch", "sync", Status::Added);
    fetch.in_loop = vec!["sync".into()];
    let mut sync = method("sync", MethodKind::Operation, Status::Changed);
    sync.complexity.loop_depth = 1;
    let g = graph(
        vec![
            cls(
                "web",
                "Api",
                "REST controller",
                Status::Unchanged,
                vec![endpoint("go", "POST", "/go", Status::Unchanged)],
            ),
            cls("core", "Sync", "Service", Status::Changed, vec![sync]),
            cls(
                "core",
                "GitLab",
                "HTTP client",
                Status::Unchanged,
                vec![method("fetch", MethodKind::Operation, Status::Unchanged)],
            ),
        ],
        vec![
            link(
                "web.Api",
                "core.Sync",
                vec![call("sync", "go", Status::Unchanged)],
                Status::Unchanged,
            ),
            link("core.Sync", "core.GitLab", vec![fetch], Status::Added),
        ],
    );
    let found = find(&g);
    let f = found
        .iter()
        .find(|f| f.kind == FindingKind::LoopCall)
        .expect("a loop call");
    assert_eq!(
        f.text,
        "Sync.sync() now sends an HTTP request inside a loop: GitLab.fetch()."
    );
    assert_eq!(
        f.spot.path,
        [
            "cls:app.web.Api#go",
            "cls:app.core.Sync#sync",
            "cls:app.core.GitLab#fetch"
        ]
    );
}

#[test]
fn a_method_made_markedly_heavier_and_a_heavy_new_one() {
    let mut run = method("run", MethodKind::Operation, Status::Changed);
    run.complexity = Complexity {
        branches: 7,
        nesting: 2,
        loop_depth: 1,
    };
    run.complexity_before = Some(Complexity {
        branches: 3,
        nesting: 2,
        loop_depth: 1,
    });
    let mut tiny = method("tiny", MethodKind::Operation, Status::Changed);
    tiny.complexity.branches = 2;
    tiny.complexity_before = Some(Complexity {
        branches: 1,
        ..Complexity::default()
    });
    let mut sort = method("sort", MethodKind::Operation, Status::Added);
    sort.complexity = Complexity {
        branches: 9,
        nesting: 3,
        loop_depth: 2,
    };
    let g = graph(
        vec![cls(
            "core",
            "Store",
            "Service",
            Status::Changed,
            vec![run, tiny, sort],
        )],
        vec![],
    );
    assert_eq!(
        texts(&g),
        [
            "Store.run() got markedly heavier: branches 3 → 7.",
            "The new Store.sort() is heavy: 9 branches, nested 3 deep, a loop in a loop."
        ]
        .map(String::from)
    );
}

#[test]
fn entry_points_new_gone_and_reshaped() {
    let g = graph(
        vec![cls(
            "web",
            "Api",
            "REST controller",
            Status::Changed,
            vec![
                endpoint("list", "GET", "/items", Status::Removed),
                endpoint("list", "GET", "/items", Status::Added),
                endpoint("drop", "DELETE", "/items/{id}", Status::Removed),
                endpoint("add", "POST", "/items", Status::Added),
            ],
        )],
        vec![],
    );
    assert_eq!(
        texts(&g),
        [
            "DELETE /items/{id} is gone.",
            "A new entry point: POST /items.",
            "GET /items takes different parameters."
        ]
        .map(String::from)
    );
}

#[test]
fn a_front_end_request_that_no_endpoint_serves() {
    let mut save = method("save", MethodKind::Operation, Status::Added);
    save.request = Some(Http {
        verb: "PUT".into(),
        path: "/items/{id}".into(),
    });
    let mut g = graph(
        vec![
            cls(
                "web",
                "Api",
                "REST controller",
                Status::Unchanged,
                vec![endpoint("add", "POST", "/items", Status::Unchanged)],
            ),
            cls("audit", "client", "API client", Status::Changed, vec![save]),
        ],
        vec![],
    );
    assert_eq!(
        texts(&g),
        ["The front end sends PUT /items/{id} from client.save(), and no back-end endpoint serves it."]
            .map(String::from)
    );
    // Served: no finding.
    g.links.push(Link {
        relations: vec![Relation::Requests],
        ..link(
            "audit.client",
            "web.Api",
            vec![call("add", "save", Status::Added)],
            Status::Added,
        )
    });
    assert!(find(&g).iter().all(|f| f.kind != FindingKind::Request));
}

#[test]
fn a_second_library_for_the_same_job() {
    let mut g = graph(
        vec![cls("core", "Store", "Service", Status::Changed, vec![])],
        vec![Link {
            from: "cls:app.core.Store".into(),
            to: "lib:x:okhttp".into(),
            kind: LinkKind::Uses,
            relations: vec![],
            calls: vec![],
            status: Status::Added,
        }],
    );
    for (id, name, status) in [
        ("lib:x:okhttp", "okhttp", Status::Added),
        ("lib:x:httpclient", "httpclient", Status::Unchanged),
    ] {
        g.nodes.push(Node::Library {
            id: id.into(),
            name: name.into(),
            status,
            group: "x".into(),
        });
    }
    g.overlaps.push(Overlap {
        role: "HTTP client".into(),
        libraries: vec!["lib:x:httpclient".into(), "lib:x:okhttp".into()],
        used_in: [
            ("lib:x:httpclient".to_string(), vec![]),
            ("lib:x:okhttp".to_string(), vec!["pkg:app.core".to_string()]),
        ]
        .into_iter()
        .collect(),
    });
    let found = texts(&g);
    assert_eq!(
        found,
        [
            "Two libraries do the same job (HTTP client): httpclient and okhttp.",
            "A new library, okhttp, used by Store."
        ]
        .map(String::from)
    );
}

#[test]
fn nothing_notable() {
    let g = graph(
        vec![cls("core", "Store", "Service", Status::Changed, vec![])],
        vec![],
    );
    assert!(find(&g).is_empty());
}

#[test]
fn strongly_connected_sets() {
    let next = vec![vec![1], vec![2], vec![0, 3], vec![]];
    let mut sets = strongly_connected(&next);
    for s in &mut sets {
        s.sort_unstable();
    }
    sets.sort();
    assert_eq!(sets, [vec![0, 1, 2], vec![3]]);
}
