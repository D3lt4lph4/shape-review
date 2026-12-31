//! Integration test: builds a tiny git repository with two commits, runs the `shape` program on
//! it and checks the graph file it writes.

mod common;

use common::{git, git_available, link_status, node, read_json, run_shape, write, TempDir};

const POM_BASE: &str = r#"<project xmlns="http://maven.apache.org/POM/4.0.0"><dependencies>
<dependency><groupId>com.squareup.okhttp3</groupId><artifactId>okhttp</artifactId></dependency>
<dependency><groupId>org.slf4j</groupId><artifactId>slf4j-api</artifactId></dependency>
</dependencies></project>"#;

const POM_HEAD: &str = r#"<project xmlns="http://maven.apache.org/POM/4.0.0"><dependencies>
<dependency><groupId>com.squareup.okhttp3</groupId><artifactId>okhttp</artifactId></dependency>
<dependency><groupId>org.apache.httpcomponents</groupId><artifactId>httpclient</artifactId></dependency>
</dependencies></project>"#;

const CLASS_ROLES: &str = "[[rules]]\nannotation = \"Service\"\nrole = \"Service\"\n";

const ROLES: &str = r#"[roles]
"HTTP client" = ["org.apache.httpcomponents:httpclient", "com.squareup.okhttp3:okhttp"]
"#;

#[test]
fn diff_and_snapshot_of_a_tiny_repository() {
    if !git_available() {
        eprintln!("SKIPPED: the `git` executable is not available");
        return;
    }
    let dir = TempDir::new("tiny");
    let repo = dir.path().join("tiny");
    std::fs::create_dir_all(&repo).expect("creates repo folder");
    let java = "svc/src/main/java/com/acme";

    git(&repo, &["init", "-q", "-b", "main"]);
    write(&repo, "svc/pom.xml", POM_BASE);
    write(&repo, &format!("{java}/billing/domain/Invoice.java"),
        "package com.acme.billing.domain;\n// import com.acme.users.Ghost;\npublic class Invoice {\n}\n");
    write(&repo, &format!("{java}/billing/Biller.java"),
        "package com.acme.billing;\nimport com.acme.billing.domain.Invoice;\nimport com.acme.users.User;\n/** Bills customers. Not this sentence. */\n@Service\npublic class Biller {\n  Invoice i;\n  User u;\n  Invoice make(User who) { return i; }\n  void keep() { u.ping(); i.show(); }\n  void gone() { }\n}\n");
    write(
        &repo,
        &format!("{java}/users/User.java"),
        "package com.acme.users;\npublic class User {\n  String s = \"class Biller\";\n}\n",
    );
    write(
        &repo,
        &format!("{java}/users/Retired.java"),
        "package com.acme.users;\npublic class Retired {\n}\n",
    );
    write(
        &repo,
        &format!("{java}/legacy/Old.java"),
        "package com.acme.legacy;
public class Old {
}
",
    );
    write(
        &repo,
        &format!("{java}/billing/package-info.java"),
        "/** Billing things. */
package com.acme.billing;
",
    );
    write(
        &repo,
        "svc/src/test/java/com/acme/users/UserTest.java",
        "package com.acme.users;\nclass UserTest { User u; }\n",
    );
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "base"]);
    git(&repo, &["branch", "base"]);

    git(&repo, &["checkout", "-q", "-b", "feature"]);
    write(&repo, "svc/pom.xml", POM_HEAD);
    // Biller changes: it drops the User import and gains a Mailer.
    write(&repo, &format!("{java}/billing/Biller.java"),
        "package com.acme.billing;\nimport com.acme.billing.domain.Invoice;\nimport com.acme.mail.Mailer;\n/** Bills customers. Not this sentence. */\n@Service\npublic class Biller {\n  Invoice i;\n  Mailer m;\n  Invoice make(Mailer who) { return i; }\n  void keep() { m.send(); i.show(); }\n  void fresh() { }\n}\n");
    write(
        &repo,
        &format!("{java}/mail/Mailer.java"),
        "package com.acme.mail;\npublic class Mailer {\n}\n",
    );
    std::fs::remove_file(repo.join(format!("{java}/users/Retired.java"))).expect("removes file");
    std::fs::remove_file(repo.join(format!("{java}/legacy/Old.java"))).expect("removes file");
    write(
        &repo,
        &format!("{java}/billing/package-info.java"),
        "/** Billing and invoicing. More text. */
package com.acme.billing;
",
    );
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "head"]);

    let roles = dir.path().join("roles.toml");
    std::fs::write(&roles, ROLES).expect("writes roles");
    let class_roles = dir.path().join("class-roles.toml");
    std::fs::write(&class_roles, CLASS_ROLES).expect("writes class roles");
    let out = dir.path().join("out").join("graph.json");

    let summary = run_shape(&[
        "diff",
        "--repo",
        repo.to_str().expect("utf-8 path"),
        "--base",
        "base",
        "--head",
        "feature",
        "--out",
        out.to_str().expect("utf-8 path"),
        "--roles",
        roles.to_str().expect("utf-8 path"),
        "--class-roles",
        class_roles.to_str().expect("utf-8 path"),
        "--member-kinds",
        "data/member-kinds.toml",
    ]);
    assert!(
        summary.contains("classes 6 (+1 -2 ~1)"),
        "summary was: {summary}"
    );

    let graph = read_json(&out);
    assert_eq!(graph["version"], 15);
    assert_eq!(graph["repo"], "tiny");
    assert_eq!(graph["base"]["ref"], "base");
    assert_eq!(graph["head"]["ref"], "feature");

    // Classes: statuses, package, line counts.
    assert_eq!(
        node(&graph, "cls:com.acme.billing.Biller")["status"],
        "changed"
    );
    assert_eq!(
        node(&graph, "cls:com.acme.billing.Biller")["parent"],
        "pkg:com.acme.billing"
    );
    assert_eq!(node(&graph, "cls:com.acme.billing.Biller")["linesAdded"], 5);
    assert_eq!(
        node(&graph, "cls:com.acme.billing.Biller")["linesRemoved"],
        5
    );
    assert_eq!(
        node(&graph, "cls:com.acme.billing.domain.Invoice")["parent"],
        "pkg:com.acme.billing.domain"
    );
    assert!(node(&graph, "cls:com.acme.billing.domain.Invoice")
        .get("layer")
        .is_none());
    assert_eq!(
        node(&graph, "cls:com.acme.billing.domain.Invoice")["status"],
        "unchanged"
    );
    assert_eq!(node(&graph, "cls:com.acme.mail.Mailer")["status"], "added");
    assert_eq!(
        node(&graph, "cls:com.acme.users.Retired")["status"],
        "removed"
    );
    assert_eq!(
        node(&graph, "cls:com.acme.users.User")["status"],
        "unchanged"
    );
    assert!(
        graph["nodes"]
            .as_array()
            .expect("array")
            .iter()
            .all(|n| n["id"] != "cls:com.acme.users.UserTest"),
        "test sources are not read"
    );

    // The package tree: root, statuses rolled up, summaries from package-info.java.
    let root = node(&graph, "pkg:com.acme");
    assert_eq!(root["name"], "com.acme");
    assert!(root["parent"].is_null());
    assert_eq!(root["status"], "changed");
    let billing = node(&graph, "pkg:com.acme.billing");
    assert_eq!(billing["name"], "billing");
    assert_eq!(billing["parent"], "pkg:com.acme");
    assert_eq!(billing["status"], "changed");
    assert_eq!(billing["summary"], "Billing and invoicing.");
    assert_eq!(
        node(&graph, "pkg:com.acme.billing.domain")["parent"],
        "pkg:com.acme.billing"
    );
    assert_eq!(
        node(&graph, "pkg:com.acme.billing.domain")["status"],
        "unchanged"
    );
    assert_eq!(node(&graph, "pkg:com.acme.mail")["status"], "added");
    assert_eq!(node(&graph, "pkg:com.acme.users")["status"], "changed");
    assert_eq!(node(&graph, "pkg:com.acme.legacy")["status"], "removed");
    assert_eq!(node(&graph, "pkg:com.acme.legacy")["summary"], "");
    let packages = graph["nodes"]
        .as_array()
        .expect("array")
        .iter()
        .filter(|n| n["kind"] == "package")
        .count();
    assert_eq!(packages, 6, "root, billing, domain, mail, users, legacy");
    assert!(graph["nodes"]
        .as_array()
        .expect("array")
        .iter()
        .all(|n| n["id"] != "cls:com.acme.billing.package-info"));

    // Links: the string in User.java and the comment in Invoice.java create no links.
    let biller = "cls:com.acme.billing.Biller";
    assert_eq!(
        link_status(&graph, biller, "cls:com.acme.billing.domain.Invoice"),
        Some("unchanged")
    );
    assert_eq!(
        link_status(&graph, biller, "cls:com.acme.users.User"),
        Some("removed")
    );
    assert_eq!(
        link_status(&graph, biller, "cls:com.acme.mail.Mailer"),
        Some("added")
    );
    assert_eq!(link_status(&graph, "cls:com.acme.users.User", biller), None);
    assert_eq!(
        link_status(
            &graph,
            "cls:com.acme.billing.domain.Invoice",
            "cls:com.acme.users.User"
        ),
        None
    );

    // Version 2: class information.
    let b = node(&graph, biller);
    assert_eq!(b["type"], "class");
    assert_eq!(b["abstract"], false);
    assert_eq!(b["role"], "Service");
    assert_eq!(b["summary"], "Bills customers.");
    assert_eq!(b["annotations"], serde_json::json!(["Service"]));
    assert_eq!(b["fields"][1]["name"], "m");
    assert_eq!(b["fields"][1]["type"], "Mailer");
    let methods: Vec<(&str, &str)> = b["methods"]
        .as_array()
        .expect("methods is an array")
        .iter()
        .map(|m| {
            (
                m["signature"].as_str().expect("text"),
                m["status"].as_str().expect("text"),
            )
        })
        .collect();
    assert_eq!(
        methods,
        [
            ("make(Mailer who): Invoice", "added"),
            ("keep(): void", "changed"),
            ("fresh(): void", "added"),
            ("make(User who): Invoice", "removed"),
            ("gone(): void", "removed"),
        ]
    );
    // Member kinds and field statuses.
    let field_info: Vec<(String, String, String)> = b["fields"]
        .as_array()
        .expect("fields is an array")
        .iter()
        .map(|f| {
            (
                f["name"].as_str().expect("text").to_string(),
                f["kind"].as_str().expect("text").to_string(),
                f["status"].as_str().expect("text").to_string(),
            )
        })
        .collect();
    assert_eq!(
        field_info,
        [
            (
                "i".to_string(),
                "dependency".to_string(),
                "unchanged".to_string()
            ),
            (
                "m".to_string(),
                "dependency".to_string(),
                "added".to_string()
            ),
            (
                "u".to_string(),
                "dependency".to_string(),
                "removed".to_string()
            ),
        ]
    );
    assert_eq!(b["fields"][0]["visibility"], "package");
    assert_eq!(b["fields"][0]["final"], false);
    assert_eq!(b["methods"][0]["kind"], "operation");
    assert_eq!(b["methods"][0]["abstract"], false);
    assert_eq!(b["methods"][0]["callsSelf"], serde_json::json!([]));
    assert_eq!(b["methods"][0]["summary"], "");
    assert!(b["methods"][0].get("http").is_none());
    assert_eq!(b["methods"][0]["annotations"], serde_json::json!([]));
    assert_eq!(b["methods"][0]["visibility"], "package");
    assert_eq!(b["methods"][0]["constructor"], false);
    assert_eq!(b["methods"][0]["line"], 9);

    // Links carry their relations and the kind `depends`.
    let relations = |to: &str| {
        graph["links"]
            .as_array()
            .expect("links is an array")
            .iter()
            .find(|l| l["from"] == biller && l["to"] == to)
            .map(|l| (l["kind"].clone(), l["relations"].clone()))
    };
    assert_eq!(
        relations("cls:com.acme.billing.domain.Invoice"),
        Some((
            serde_json::json!("depends"),
            serde_json::json!(["holds", "returns", "calls"])
        ))
    );
    assert_eq!(
        relations("cls:com.acme.mail.Mailer"),
        Some((
            serde_json::json!("depends"),
            serde_json::json!(["holds", "takes", "calls"])
        ))
    );

    // The methods called on each target, with their status.
    let calls = |to: &str| {
        graph["links"]
            .as_array()
            .expect("links is an array")
            .iter()
            .find(|l| l["from"] == biller && l["to"] == to)
            .map(|l| l["calls"].clone())
    };
    assert_eq!(
        calls("cls:com.acme.billing.domain.Invoice"),
        Some(
            serde_json::json!([{ "method": "show", "status": "unchanged", "from": ["keep"], "inLoop": [] }])
        )
    );
    assert_eq!(
        calls("cls:com.acme.mail.Mailer"),
        Some(
            serde_json::json!([{ "method": "send", "status": "added", "from": ["keep"], "inLoop": [] }])
        )
    );
    assert_eq!(
        calls("cls:com.acme.users.User"),
        Some(
            serde_json::json!([{ "method": "ping", "status": "removed", "from": ["keep"], "inLoop": [] }])
        )
    );

    // Libraries and overlaps.
    assert_eq!(node(&graph, "lib:org.slf4j:slf4j-api")["status"], "removed");
    assert_eq!(
        node(&graph, "lib:org.apache.httpcomponents:httpclient")["status"],
        "added"
    );
    assert_eq!(
        node(&graph, "lib:com.squareup.okhttp3:okhttp")["status"],
        "unchanged"
    );
    assert_eq!(
        node(&graph, "lib:com.squareup.okhttp3:okhttp")["group"],
        "com.squareup.okhttp3"
    );
    let overlaps = graph["overlaps"].as_array().expect("array");
    assert_eq!(overlaps.len(), 1);
    assert_eq!(overlaps[0]["role"], "HTTP client");

    // A single commit: no base, everything unchanged, and a missing roles table is tolerated.
    let snap_out = dir.path().join("snapshot.json");
    let missing_roles = dir.path().join("none.toml");
    run_shape(&[
        "snapshot",
        "--repo",
        repo.to_str().expect("utf-8 path"),
        "--rev",
        "base",
        "--out",
        snap_out.to_str().expect("utf-8 path"),
        "--roles",
        missing_roles.to_str().expect("utf-8 path"),
        "--class-roles",
        missing_roles.to_str().expect("utf-8 path"),
    ]);
    let snap = read_json(&snap_out);
    assert!(snap["base"].is_null());
    assert!(snap["overlaps"].as_array().expect("array").is_empty());
    assert!(snap["nodes"]
        .as_array()
        .expect("array")
        .iter()
        .all(|n| n["status"] == "unchanged"));
    assert!(snap["links"]
        .as_array()
        .expect("array")
        .iter()
        .all(|l| l["status"] == "unchanged"));
    assert_eq!(
        snap["nodes"]
            .as_array()
            .expect("array")
            .iter()
            .filter(|n| n["kind"] == "class")
            .count(),
        5
    );
}
