//! Integration test: builds a tiny Rust crate in a git repository with two commits, runs the
//! `shape` program on it and checks the graph file it writes.

mod common;

use common::{git, git_available, link_status, node, read_json, run_shape, write, TempDir};
use serde_json::{json, Value};

const CARGO: &str = "[package]\nname = \"tiny-app\"\nversion = \"0.1.0\"\n\n[dependencies]\nanyhow = \"1\"\nserde = { version = \"1\" }\n\n[dev-dependencies]\nproptest = \"1\"\n";

const CARGO_HEAD: &str = "[package]\nname = \"tiny-app\"\nversion = \"0.1.0\"\n\n[dependencies]\nanyhow = \"1\"\nreqwest = \"0.12\"\n";

const LIB: &str = r#"//! A tiny app.

pub mod store;
pub mod report;

use store::Store;

/// Counts what the store holds.
pub fn count(path: &str) -> usize {
    let store = Store::open(path);
    let mut total = 0;
    for item in store.items() {
        if item.len() > 2 && !item.is_empty() {
            total += report::weigh(item);
        }
    }
    total
}

fn unused() {}
"#;

const STORE: &str = r#"//! Where items are kept.

/// A store of items.
pub struct Store {
    items: Vec<String>,
}

/// One kept item, plain data.
#[derive(serde::Serialize)]
pub struct Entry {
    pub name: String,
}

impl Store {
    /// Opens a store.
    pub fn open(path: &str) -> Self {
        Store { items: vec![path.to_string()] }
    }

    pub fn items(&self) -> &[String] {
        &self.items
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opens() { Store::open("x"); }
}
"#;

const REPORT: &str = r#"/// How heavy an item is.
pub fn weigh(item: &str) -> usize {
    item.chars().filter(|c| c.is_uppercase()).count()
}
"#;

const REPORT_HEAD: &str = r#"use crate::store::Entry;

/// How heavy an item is.
pub fn weigh(item: &str) -> usize {
    let entry = Entry { name: item.to_string() };
    match entry.name.len() {
        0 => 0,
        n if n > 10 => n.pow(2),
        n => n,
    }
}

/// Prints the report.
pub fn print(entries: &[Entry]) {
    for e in entries {
        println!("{}", e.name);
    }
}
"#;

const MAIN: &str = r#"use tiny_app::count;

fn main() {
    let n = count("data");
    tiny_app::report::weigh("x");
    println!("{n}");
}
"#;

fn classes(graph: &Value) -> Vec<String> {
    graph["nodes"]
        .as_array()
        .expect("nodes is an array")
        .iter()
        .filter(|n| n["kind"] == "class")
        .map(|n| n["id"].as_str().expect("id").to_string())
        .collect()
}

fn method<'a>(graph: &'a Value, class: &str, name: &str) -> &'a Value {
    node(graph, class)["methods"]
        .as_array()
        .expect("methods is an array")
        .iter()
        .find(|m| m["name"] == name)
        .unwrap_or_else(|| panic!("no method {name} in {class}"))
}

fn calls<'a>(graph: &'a Value, from: &str, to: &str) -> &'a Value {
    &graph["links"]
        .as_array()
        .expect("links is an array")
        .iter()
        .find(|l| l["from"] == from && l["to"] == to)
        .unwrap_or_else(|| panic!("no link {from} -> {to}"))["calls"]
}

#[test]
fn snapshot_and_diff_of_a_tiny_rust_crate() {
    if !git_available() {
        eprintln!("SKIPPED: the `git` executable is not available");
        return;
    }
    let dir = TempDir::new("tiny-rust");
    let repo = dir.path().join("tiny-rust");
    std::fs::create_dir_all(&repo).expect("creates repo folder");
    git(&repo, &["init", "-q", "-b", "main"]);
    write(&repo, "Cargo.toml", CARGO);
    write(&repo, "src/lib.rs", LIB);
    write(&repo, "src/store.rs", STORE);
    write(&repo, "src/report.rs", REPORT);
    write(&repo, "src/main.rs", MAIN);
    write(
        &repo,
        "tests/it.rs",
        "use tiny_app::count;\n#[test]\nfn t() { count(\"x\"); }\n",
    );
    // A stray Java file adds a Java tree of its own beside the crate's.
    write(&repo, "tools/src/main/java/A.java", "class A {}\n");
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "base"]);
    git(&repo, &["branch", "base"]);
    git(&repo, &["checkout", "-q", "-b", "feature"]);
    write(&repo, "Cargo.toml", CARGO_HEAD);
    write(&repo, "src/report.rs", REPORT_HEAD);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "head"]);

    let missing = dir.path().join("none.toml");
    let missing = missing.to_str().expect("utf-8 path");
    let repo_arg = repo.to_str().expect("utf-8 path");

    // ----- a single commit, languages found from the files -----
    let snap_out = dir.path().join("snapshot.json");
    run_shape(&[
        "snapshot",
        "--repo",
        repo_arg,
        "--rev",
        "base",
        "--out",
        snap_out.to_str().expect("utf-8 path"),
        "--roles",
        missing,
    ]);
    let snap = read_json(&snap_out);
    let mut found = classes(&snap);
    found.sort();
    assert_eq!(
        found,
        [
            "cls:A",
            "cls:crate.crate",
            "cls:crate.main.main",
            "cls:crate.report.report",
            "cls:crate.store.Entry",
            "cls:crate.store.Store",
        ],
        "integration tests and test modules are left out"
    );
    assert_eq!(node(&snap, "cls:A")["lang"], "java");
    assert_eq!(node(&snap, "cls:crate.crate")["lang"], "rust");
    // Packages follow the modules; with two languages, each tree hangs on a common top.
    let root = node(&snap, "pkg:crate");
    assert_eq!(root["name"], "crate");
    assert_eq!(root["parent"], "pkg:");
    assert_eq!(root["lang"], "rust");
    assert!(node(&snap, "pkg:")["parent"].is_null());
    assert!(node(&snap, "pkg:").get("lang").is_none());
    assert_eq!(root["summary"], "A tiny app.");
    assert_eq!(node(&snap, "pkg:crate.store")["parent"], "pkg:crate");
    assert_eq!(
        node(&snap, "pkg:crate.store")["summary"],
        "Where items are kept."
    );
    assert_eq!(node(&snap, "pkg:crate.main")["parent"], "pkg:crate");

    // The module classes hold the free functions.
    let module = node(&snap, "cls:crate.crate");
    assert_eq!(module["type"], "module");
    assert_eq!(module["name"], "crate");
    assert_eq!(module["file"], "src/lib.rs");
    assert_eq!(module["summary"], "A tiny app.");
    let store = node(&snap, "cls:crate.store.Store");
    assert_eq!(store["type"], "class");
    assert_eq!(store["summary"], "A store of items.");
    assert_eq!(node(&snap, "cls:crate.store.Entry")["type"], "record");

    // Entry points: main, and the public functions of the library root.
    assert_eq!(
        method(&snap, "cls:crate.main.main", "main")["kind"],
        "endpoint"
    );
    assert_eq!(
        method(&snap, "cls:crate.crate", "count")["kind"],
        "endpoint"
    );
    assert_eq!(method(&snap, "cls:crate.crate", "unused")["kind"], "helper");
    assert_eq!(
        method(&snap, "cls:crate.store.Store", "open")["kind"],
        "factory"
    );
    assert_eq!(
        method(&snap, "cls:crate.store.Store", "items")["kind"],
        "accessor"
    );
    let count = method(&snap, "cls:crate.crate", "count");
    assert_eq!(count["signature"], "count(path: &str) -> usize");
    assert_eq!(count["summary"], "Counts what the store holds.");
    assert_eq!(
        count["complexity"],
        json!({ "branches": 3, "nesting": 2, "loopDepth": 1 })
    );
    assert_eq!(
        method(&snap, "cls:crate.report.report", "weigh")["complexity"],
        json!({ "branches": 0, "nesting": 1, "loopDepth": 1 })
    );

    // Calls connect the stack: main -> count -> Store::open, Store::items, report::weigh.
    assert_eq!(
        calls(&snap, "cls:crate.main.main", "cls:crate.crate"),
        &json!([{ "method": "count", "from": ["main"], "inLoop": [], "status": "unchanged" }])
    );
    assert_eq!(
        calls(&snap, "cls:crate.main.main", "cls:crate.report.report")[0]["method"],
        "weigh"
    );
    let to_store: Vec<&str> = calls(&snap, "cls:crate.crate", "cls:crate.store.Store")
        .as_array()
        .expect("calls")
        .iter()
        .map(|c| c["method"].as_str().expect("name"))
        .collect();
    assert_eq!(to_store, ["open", "items"]);
    assert_eq!(
        calls(&snap, "cls:crate.crate", "cls:crate.report.report"),
        &json!([{ "method": "weigh", "from": ["count"], "inLoop": ["count"], "status": "unchanged" }])
    );
    // Libraries from Cargo.toml, without dev-dependencies.
    assert_eq!(node(&snap, "lib:crates.io:anyhow")["group"], "crates.io");
    assert!(snap["nodes"]
        .as_array()
        .expect("array")
        .iter()
        .all(|n| n["id"] != "lib:crates.io:proptest"));

    // ----- two commits, language given -----
    let out = dir.path().join("diff.json");
    let summary = run_shape(&[
        "diff",
        "--repo",
        repo_arg,
        "--base",
        "base",
        "--head",
        "feature",
        "--lang",
        "rust",
        "--out",
        out.to_str().expect("utf-8 path"),
        "--roles",
        missing,
    ]);
    assert!(
        summary.contains("classes 5 (+0 -0 ~1)"),
        "summary was: {summary}"
    );
    let diff = read_json(&out);
    assert_eq!(node(&diff, "cls:crate.report.report")["status"], "changed");
    let weigh = method(&diff, "cls:crate.report.report", "weigh");
    assert_eq!(weigh["status"], "changed");
    assert_eq!(weigh["complexityBefore"]["branches"], 0);
    // Three arms that are not `_`, and a guard.
    assert_eq!(
        weigh["complexity"],
        json!({ "branches": 4, "nesting": 1, "loopDepth": 0 })
    );
    assert_eq!(
        method(&diff, "cls:crate.report.report", "print")["status"],
        "added"
    );
    assert_eq!(
        link_status(&diff, "cls:crate.report.report", "cls:crate.store.Entry"),
        Some("added")
    );
    assert_eq!(node(&diff, "lib:crates.io:reqwest")["status"], "added");
    assert_eq!(node(&diff, "lib:crates.io:serde")["status"], "removed");
    // A type is linked to the crates its code names; the link goes when the library does.
    assert_eq!(
        link_status(&diff, "cls:crate.store.Entry", "lib:crates.io:serde"),
        Some("removed")
    );
}

/// A workspace of two crates: a library `tiny-core` in `core/`, and a binary `tiny-app` in `app/`
/// that depends on it by path and calls it through `tiny_core::`.
const WORKSPACE: &[(&str, &str)] = &[
    ("Cargo.toml", "[workspace]\nmembers = [\"core\", \"app\"]\nresolver = \"2\"\n"),
    (
        "core/Cargo.toml",
        "[package]\nname = \"tiny-core\"\nversion = \"0.1.0\"\n\n[dependencies]\nserde = \"1\"\n",
    ),
    (
        "core/src/lib.rs",
        "//! The core.\n\npub mod store;\n\n/// Opens the store.\npub fn open() -> store::Store {\n    store::Store::default()\n}\n",
    ),
    (
        "core/src/store.rs",
        "/// Where things are kept.\n#[derive(Default, serde::Serialize)]\npub struct Store {\n    items: Vec<String>,\n}\n\nimpl Store {\n    /// How many things.\n    pub fn size(&self) -> usize {\n        self.items.len()\n    }\n}\n",
    ),
    (
        "app/Cargo.toml",
        "[package]\nname = \"tiny-app\"\nversion = \"0.1.0\"\n\n[dependencies]\ntiny-core = { path = \"../core\" }\nanyhow = \"1\"\n",
    ),
    (
        "app/src/main.rs",
        "use tiny_core::store::Store;\n\nfn main() -> anyhow::Result<()> {\n    let store: Store = tiny_core::open();\n    println!(\"{}\", store.size());\n    Ok(())\n}\n",
    ),
];

#[test]
fn a_workspace_of_two_crates_is_one_graph() {
    if !git_available() {
        eprintln!("SKIPPED: the `git` executable is not available");
        return;
    }
    let dir = TempDir::new("rust-workspace");
    let repo = dir.path().join("ws");
    std::fs::create_dir_all(&repo).expect("creates repo folder");
    git(&repo, &["init", "-q", "-b", "main"]);
    for (path, text) in WORKSPACE {
        write(&repo, path, text);
    }
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "workspace"]);
    let out = dir.path().join("ws.json");
    let missing = dir.path().join("none.toml");
    run_shape(&[
        "snapshot",
        "--repo",
        repo.to_str().expect("utf-8 path"),
        "--rev",
        "main",
        "--lang",
        "rust",
        "--out",
        out.to_str().expect("utf-8 path"),
        "--roles",
        missing.to_str().expect("utf-8 path"),
    ]);
    let graph = read_json(&out);
    // Each member is a package tree of its own, named after its folder, under a common top.
    assert_eq!(node(&graph, "pkg:core")["parent"], "pkg:");
    assert_eq!(node(&graph, "pkg:app")["parent"], "pkg:");
    assert_eq!(node(&graph, "pkg:core.store")["parent"], "pkg:core");
    assert_eq!(
        classes(&graph),
        ["cls:app.app", "cls:core.core", "cls:core.store.Store"]
    );
    // The binary calls the library through its crate name.
    assert_eq!(
        calls(&graph, "cls:app.app", "cls:core.core")[0]["method"],
        "open"
    );
    assert_eq!(
        calls(&graph, "cls:app.app", "cls:core.store.Store")[0]["method"],
        "size"
    );
    // The member is no library; each crate is linked to its own.
    let libraries: Vec<&str> = graph["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .filter(|n| n["kind"] == "library")
        .map(|n| n["id"].as_str().expect("id"))
        .collect();
    assert_eq!(libraries, ["lib:crates.io:anyhow", "lib:crates.io:serde"]);
    assert_eq!(
        link_status(&graph, "cls:core.store.Store", "lib:crates.io:serde"),
        Some("unchanged")
    );
    assert_eq!(
        link_status(&graph, "cls:app.app", "lib:crates.io:anyhow"),
        Some("unchanged")
    );
    // The binary's `main` and the library root's public function are the entry points.
    assert_eq!(method(&graph, "cls:app.app", "main")["kind"], "endpoint");
    assert_eq!(method(&graph, "cls:core.core", "open")["kind"], "endpoint");
    assert_eq!(
        method(&graph, "cls:core.store.Store", "size")["kind"],
        "operation"
    );
}
