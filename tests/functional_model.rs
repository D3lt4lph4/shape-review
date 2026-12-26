//! Integration test: the model file of a small git repository, from the commits to the graph file
//! that `shape` writes.

mod common;

use common::{git, link_status, node, read_json, run_shape, write, TempDir};
use serde_json::Value;
use std::path::{Path, PathBuf};

const TILL_CODE: &str = "/// The till.\npub struct Till { pub amount: u32 }\npub type Payment = u32;\npub const FLOAT: u32 = 50;\npub fn pay_in(till: &mut Till, payment: Payment) { till.amount += payment; }\n";

const BALANCE_CODE: &str = "use crate::till::Till;\n/// The amount, less the float.\npub fn balance(till: &Till) -> u32 { till.amount - crate::till::FLOAT }\n";

const MODEL_FILE: &str = r#"format = 1
[[model]]
name = "till"
sentence = "A till that keeps an amount."
[[variable]]
model = "till"
name = "amount"
sentence = "What is in the till."
code = ["src/till.rs::Till", "src/till.rs::Payment"]
[[action]]
model = "till"
name = "pay in"
sentence = "A customer pays."
precondition = "The payment is above zero."
changes = ["amount"]
code = ["src/till.rs::pay_in"]
[[state_function]]
model = "till"
name = "balance"
sentence = "The amount, less the float."
reads = ["amount"]
code = ["src/balance.rs::balance", "src/till.rs::FLOAT", "src/till.rs"]
[[invariant]]
model = "till"
name = "never negative"
sentence = "The balance is never below zero."
built_from = ["balance"]
kept_by = ["pay in"]
stated_by = ["tests/till.rs::the_balance_is_never_negative"]
[[assumption]]
model = "till"
sentence = "Nobody takes money without saying so."
"#;

/// A repository with one commit on `main`, whose model file is `model_file` when there is one.
fn till_repository(folder: &TempDir, model_file: Option<&str>) -> PathBuf {
    let repo: PathBuf = folder.path().join("till");
    std::fs::create_dir_all(&repo).expect("creates the repository's folder");
    git(&repo, &["init", "-q", "-b", "main"]);
    write(&repo, "Cargo.toml", "[package]\nname = \"till\"\n");
    write(&repo, "src/lib.rs", "pub mod balance;\npub mod till;\n");
    write(&repo, "src/till.rs", TILL_CODE);
    write(&repo, "src/balance.rs", BALANCE_CODE);
    write(
        &repo,
        "tests/till.rs",
        "#[test]\nfn the_balance_is_never_negative() {}\n",
    );
    if let Some(text) = model_file {
        write(&repo, "model/model.toml", text);
    }
    commit(&repo);
    repo
}

fn commit(repo: &Path) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "a commit"]);
}

fn snapshot(folder: &TempDir, repo: &Path) -> Value {
    let graph_file: PathBuf = folder.path().join("snapshot.json");
    run_shape(&[
        "snapshot",
        "--repo",
        repo.to_str().expect("utf-8 path"),
        "--rev",
        "HEAD",
        "--out",
        graph_file.to_str().expect("utf-8 path"),
    ]);
    read_json(&graph_file)
}

/// Commits what is in the folder on a branch, and compares the branch with `main`.
fn diff_of_new_commit(folder: &TempDir, repo: &Path) -> Value {
    git(repo, &["checkout", "-q", "-b", "feature"]);
    commit(repo);
    let graph_file: PathBuf = folder.path().join("diff.json");
    run_shape(&[
        "diff",
        "--repo",
        repo.to_str().expect("utf-8 path"),
        "--base",
        "main",
        "--head",
        "feature",
        "--out",
        graph_file.to_str().expect("utf-8 path"),
    ]);
    read_json(&graph_file)
}

fn finding<'a>(graph: &'a Value, kind: &str) -> Option<&'a Value> {
    graph["findings"]
        .as_array()
        .expect("findings is an array")
        .iter()
        .find(|finding| finding["kind"] == kind)
}

fn has_model_nodes(graph: &Value) -> bool {
    graph["nodes"]
        .as_array()
        .expect("nodes is an array")
        .iter()
        .any(|node| node["kind"] == "model")
}

#[test]
fn a_repository_without_a_model_file_has_no_model() {
    let folder: TempDir = TempDir::new("model-absent");
    let repo: PathBuf = till_repository(&folder, None);
    let graph: Value = snapshot(&folder, &repo);
    assert!(!has_model_nodes(&graph));
    assert!(graph.get("modelRefusal").is_none());
    assert_eq!(node(&graph, "cls:crate.till.Till")["name"], "Till");
}

#[test]
fn every_element_of_the_model_file_is_a_node_linked_to_the_others() {
    let folder: TempDir = TempDir::new("model-links");
    let repo: PathBuf = till_repository(&folder, Some(MODEL_FILE));
    let graph: Value = snapshot(&folder, &repo);
    let model_id: &str = "model:till";
    assert_eq!(node(&graph, model_id)["kind"], "model");
    let action: &Value = node(&graph, "action:till/pay in");
    assert_eq!(action["kind"], "action");
    assert_eq!(action["model"], model_id);
    assert_eq!(action["precondition"], "The payment is above zero.");
    assert_eq!(
        node(&graph, "stateFunction:till/balance")["kind"],
        "stateFunction"
    );
    assert_eq!(
        node(
            &graph,
            "assumption:till/Nobody takes money without saying so."
        )["kind"],
        "assumption"
    );
    for (from, to) in [
        ("action:till/pay in", "variable:till/amount"),
        ("stateFunction:till/balance", "variable:till/amount"),
        (
            "invariant:till/never negative",
            "stateFunction:till/balance",
        ),
        ("invariant:till/never negative", "action:till/pay in"),
        ("variable:till/amount", "cls:crate.till.Till"),
    ] {
        assert_eq!(
            link_status(&graph, from, to),
            Some("unchanged"),
            "{from} to {to}"
        );
    }
}

#[test]
fn a_code_reference_leads_to_the_class_the_member_or_the_file_it_names() {
    let folder: TempDir = TempDir::new("model-code");
    let repo: PathBuf = till_repository(&folder, Some(MODEL_FILE));
    let graph: Value = snapshot(&folder, &repo);
    let amount_code: &Value = &node(&graph, "variable:till/amount")["code"];
    assert_eq!(amount_code[0]["match"], "class");
    assert_eq!(amount_code[0]["classes"][0], "cls:crate.till.Till");
    // The readers describe no type alias.
    assert_eq!(amount_code[1]["match"], "text");
    let balance_code: &Value = &node(&graph, "stateFunction:till/balance")["code"];
    // The file is named after its function: the function is meant, not the file's own node.
    assert_eq!(balance_code[0]["match"], "member");
    assert_eq!(balance_code[1]["match"], "member");
    assert_eq!(balance_code[2]["match"], "file");
    assert_eq!(
        balance_code[2]["classes"].as_array().map(Vec::len),
        Some(2),
        "{balance_code}"
    );
}

#[test]
fn a_class_that_a_typescript_file_is_named_after_leads_to_the_node_of_the_file() {
    let folder: TempDir = TempDir::new("model-typescript");
    let repo: PathBuf = till_repository(&folder, None);
    write(&repo, "page/package.json", "{ \"name\": \"page\" }\n");
    write(
        &repo,
        "page/src/Drawer.ts",
        "export class Drawer {\n  open(): void {}\n}\nexport function closed(): boolean { return true }\n",
    );
    write(
        &repo,
        "model/model.toml",
        &MODEL_FILE.replace("src/till.rs::Till", "page/src/Drawer.ts::Drawer"),
    );
    let graph: Value = diff_of_new_commit(&folder, &repo);
    let drawer: &Value = &node(&graph, "variable:till/amount")["code"][0];
    assert_ne!(drawer["match"], "noItem");
    let class_id: &str = drawer["classes"][0].as_str().expect("a class");
    assert_eq!(node(&graph, class_id)["file"], "page/src/Drawer.ts");
}

#[test]
fn code_that_does_not_exist_is_a_finding() {
    let folder: TempDir = TempDir::new("model-missing");
    let model_file: String = MODEL_FILE
        .replace("src/till.rs::pay_in", "src/till.rs::pay_out")
        .replace("src/balance.rs::balance", "src/gone.rs::balance");
    let repo: PathBuf = till_repository(&folder, Some(&model_file));
    let graph: Value = snapshot(&folder, &repo);
    let action: &Value = node(&graph, "action:till/pay in");
    assert_eq!(action["code"][0]["match"], "noItem");
    let missing: &Value = finding(&graph, "modelCodeMissing").expect("a finding");
    assert_eq!(missing["element"], "action:till/pay in");
    assert_eq!(
        missing["evidence"][0]["text"],
        "pay in: no pay_out in src/till.rs"
    );
    assert_eq!(
        missing["evidence"][1]["text"],
        "balance: no file src/gone.rs"
    );
}

#[test]
fn an_invariant_says_whether_the_file_of_its_test_exists() {
    let folder: TempDir = TempDir::new("model-tests");
    let repo: PathBuf = till_repository(&folder, Some(MODEL_FILE));
    let stated: Value = snapshot(&folder, &repo);
    let test_reference: &Value = &node(&stated, "invariant:till/never negative")["statedBy"][0];
    assert_eq!(test_reference["fileExists"], true);
    assert!(finding(&stated, "invariantWithoutTest").is_none());

    std::fs::remove_file(repo.join("tests/till.rs")).expect("removes the test");
    let graph: Value = diff_of_new_commit(&folder, &repo);
    let invariant: &Value = node(&graph, "invariant:till/never negative");
    assert_eq!(invariant["statedBy"][0]["fileExists"], false);
}

#[test]
fn an_invariant_that_no_test_states_is_a_finding() {
    let folder: TempDir = TempDir::new("model-untested");
    let model_file: String = MODEL_FILE.replace(
        "stated_by = [\"tests/till.rs::the_balance_is_never_negative\"]\n",
        "",
    );
    let repo: PathBuf = till_repository(&folder, Some(&model_file));
    let graph: Value = snapshot(&folder, &repo);
    let untested: &Value = finding(&graph, "invariantWithoutTest").expect("a finding");
    assert_eq!(untested["text"], "No test states 1 invariant.");

    // A branch that leaves the invariant alone is not told again.
    write(&repo, "src/other.rs", "pub fn other() {}\n");
    let comparison: Value = diff_of_new_commit(&folder, &repo);
    assert!(finding(&comparison, "invariantWithoutTest").is_none());
}

#[test]
fn a_comparison_marks_what_the_branch_does_to_the_model() {
    let folder: TempDir = TempDir::new("model-diff");
    let repo: PathBuf = till_repository(&folder, Some(MODEL_FILE));
    let model_at_head: String = MODEL_FILE
        .replace("The payment is above zero.", "The payment is ten or more.")
        .replace("name = \"balance\"", "name = \"net amount\"")
        .replace(
            "built_from = [\"balance\"]",
            "built_from = [\"net amount\"]",
        );
    write(&repo, "model/model.toml", &model_at_head);
    let graph: Value = diff_of_new_commit(&folder, &repo);
    for (id, status) in [
        ("model:till", "unchanged"),
        ("variable:till/amount", "unchanged"),
        ("action:till/pay in", "changed"),
        ("stateFunction:till/net amount", "added"),
        ("stateFunction:till/balance", "removed"),
    ] {
        assert_eq!(node(&graph, id)["status"], status, "{id}");
    }
    let invariant_id: &str = "invariant:till/never negative";
    assert_eq!(
        link_status(&graph, invariant_id, "stateFunction:till/net amount"),
        Some("added")
    );
    assert_eq!(
        link_status(&graph, invariant_id, "stateFunction:till/balance"),
        Some("removed")
    );
    assert_eq!(
        link_status(&graph, "action:till/pay in", "variable:till/amount"),
        Some("unchanged")
    );
}

#[test]
fn an_invariant_built_from_something_else_is_changed() {
    let folder: TempDir = TempDir::new("model-rebuilt");
    let repo: PathBuf = till_repository(&folder, Some(MODEL_FILE));
    write(
        &repo,
        "model/model.toml",
        &MODEL_FILE.replace("kept_by = [\"pay in\"]", "kept_by = []"),
    );
    let graph: Value = diff_of_new_commit(&folder, &repo);
    assert_eq!(
        node(&graph, "invariant:till/never negative")["status"],
        "changed"
    );
}

#[test]
fn a_model_file_that_a_branch_adds_is_all_new() {
    let folder: TempDir = TempDir::new("model-added");
    let repo: PathBuf = till_repository(&folder, None);
    write(&repo, "model/model.toml", MODEL_FILE);
    let graph: Value = diff_of_new_commit(&folder, &repo);
    assert_eq!(node(&graph, "model:till")["status"], "added");
    assert_eq!(node(&graph, "cls:crate.till.Till")["status"], "unchanged");
}

#[test]
fn a_refused_model_file_is_a_finding_and_leaves_the_rest_of_the_graph() {
    let folder: TempDir = TempDir::new("model-refused");
    let repo: PathBuf = till_repository(&folder, Some(MODEL_FILE));
    write(
        &repo,
        "model/model.toml",
        &MODEL_FILE.replace("changes = [\"amount\"]", "changes = [\"float\"]"),
    );
    let graph: Value = diff_of_new_commit(&folder, &repo);
    assert!(!has_model_nodes(&graph));
    assert_eq!(node(&graph, "cls:crate.till.Till")["status"], "unchanged");
    assert_eq!(graph["modelRefusal"]["commit"], "head");
    let refused: &Value = finding(&graph, "modelRefused").expect("a finding");
    assert_eq!(
        refused["evidence"][0]["text"],
        "`changes` of \"pay in\" names \"float\", which does not exist"
    );
}

#[test]
fn a_model_file_refused_at_the_base_marks_nothing_as_new() {
    let folder: TempDir = TempDir::new("model-repaired");
    let repo: PathBuf = till_repository(&folder, Some("format = 2\n"));
    write(&repo, "model/model.toml", MODEL_FILE);
    let graph: Value = diff_of_new_commit(&folder, &repo);
    assert_eq!(node(&graph, "action:till/pay in")["status"], "unchanged");
    assert_eq!(graph["modelRefusal"]["commit"], "base");
    assert!(finding(&graph, "modelRefused").is_some());
}
