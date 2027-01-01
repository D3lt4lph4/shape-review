//! Integration test: the HTTP contract that follows from the TLA+ files, from the commits of a small
//! git repository to the graph file that `shape` writes.

mod common;

use common::{commit, diff_of_new_commit, git, node, snapshot, write, TempDir};
use serde_json::{json, Value};
use std::path::PathBuf;

const READING_ROOM_MODULE: &str =
    include_str!("../src/extract/functional_model/tla/fixtures/reading_room/ReadingRoom.tla");
const ACTORS_OF_READING_ROOM: &str =
    include_str!("../src/extract/functional_model/tla/fixtures/reading_room/actors/Actors.tla");
const TOOL_SHED_MODULE: &str =
    include_str!("../src/extract/functional_model/tla/fixtures/tool_shed/ToolShed.tla");
const ACTORS_OF_TOOL_SHED: &str =
    include_str!("../src/extract/functional_model/tla/fixtures/tool_shed/actors/Actors.tla");

const BIKE_HIRE_MODULE: &str =
    include_str!("../src/extract/functional_model/tla/fixtures/bike_hire/BikeHire.tla");
const ACTORS_OF_BIKE_HIRE: &str =
    include_str!("../src/extract/functional_model/tla/fixtures/bike_hire/actors/Actors.tla");

const READING_ROOM_PATH: &str = "model/tla/ReadingRoom.tla";
const TOOL_SHED_PATH: &str = "model/tla/ToolShed.tla";
const BIKE_HIRE_PATH: &str = "model/tla/BikeHire.tla";
const ACTORS_PATH: &str = "model/tla/actors/Actors.tla";

/// A repository whose one commit holds these files.
fn repository_with(folder: &TempDir, files: &[(&str, &str)]) -> PathBuf {
    let repo: PathBuf = folder.path().join("repository");
    std::fs::create_dir_all(&repo).expect("creates the repository's folder");
    git(&repo, &["init", "-q", "-b", "main"]);
    write(&repo, "Cargo.toml", "[package]\nname = \"room\"\n");
    write(&repo, "src/lib.rs", "pub struct Room;\n");
    for (path, text) in files {
        write(&repo, path, &text.replace("\r\n", "\n"));
    }
    commit(&repo);
    repo
}

fn reading_room_repository(folder: &TempDir) -> PathBuf {
    repository_with(
        folder,
        &[
            (READING_ROOM_PATH, READING_ROOM_MODULE),
            (ACTORS_PATH, ACTORS_OF_READING_ROOM),
        ],
    )
}

#[test]
fn the_graph_has_the_routes_and_the_elements_without_route() {
    let folder: TempDir = TempDir::new("tla-http-contract");
    let graph: Value = snapshot(&folder, &reading_room_repository(&folder));
    assert_eq!(
        graph["httpContract"],
        json!({
            "routes": [
                { "method": "GET", "address": "/api/book-loans", "element": "variable:ReadingRoom/bookLoans" },
                { "method": "POST", "address": "/api/book-loans", "element": "action:ReadingRoom/LendBook" },
                { "method": "GET", "address": "/api/book-loans", "query": "only=late-loans", "element": "stateFunction:ReadingRoom/LateLoans" },
                { "method": "GET", "address": "/api/book-loans/{id}", "element": "variable:ReadingRoom/bookLoans" },
                { "method": "GET", "address": "/api/opening-hours", "element": "variable:ReadingRoom/openingHours" },
                { "method": "PUT", "address": "/api/opening-hours", "element": "action:ReadingRoom/ChangeHours" },
                { "method": "PUT", "address": "/api/visitor-count", "element": "action:ReadingRoom/CountVisitor" }
            ],
            "elementsWithoutRoute": [
                { "element": "stateFunction:ReadingRoom/HasHours", "reason": "notServed" },
                { "element": "action:ReadingRoom/ForgetLateLoans", "reason": "doneByProgramOnly" }
            ]
        })
    );
}

#[test]
fn the_graph_has_the_changes_of_one_member_and_what_joins_a_collection() {
    let folder: TempDir = TempDir::new("tla-http-contract-members");
    let repo: PathBuf = repository_with(
        &folder,
        &[
            (BIKE_HIRE_PATH, BIKE_HIRE_MODULE),
            (ACTORS_PATH, ACTORS_OF_BIKE_HIRE),
        ],
    );
    let graph: Value = snapshot(&folder, &repo);
    let http_contract: &Value = &graph["httpContract"];
    assert!(http_contract.get("faults").is_none());
    assert!(http_contract.get("warnings").is_none());
    let joined: Value = json!(["stateFunction:BikeHire/HireCosts"]);
    assert_eq!(
        http_contract["routes"],
        json!([
            { "method": "GET", "address": "/api/hire-price", "element": "variable:BikeHire/hirePrice" },
            { "method": "PUT", "address": "/api/hire-price", "element": "action:BikeHire/ChangeHirePrice" },
            { "method": "GET", "address": "/api/hire-price", "query": "only=price-to-pay", "element": "stateFunction:BikeHire/PriceToPay" },
            { "method": "GET", "address": "/api/hires", "element": "variable:BikeHire/hires", "joinedElements": joined },
            { "method": "POST", "address": "/api/hires", "element": "action:BikeHire/HireBike" },
            { "method": "GET", "address": "/api/hires", "query": "only=latest-running-hire", "element": "stateFunction:BikeHire/LatestRunningHire" },
            { "method": "GET", "address": "/api/hires", "query": "only=running-hires", "element": "stateFunction:BikeHire/RunningHires" },
            { "method": "GET", "address": "/api/hires-lasting", "element": "stateFunction:BikeHire/HiresLasting" },
            { "method": "DELETE", "address": "/api/hires/{id}", "element": "action:BikeHire/CancelHire" },
            { "method": "GET", "address": "/api/hires/{id}", "element": "variable:BikeHire/hires", "joinedElements": joined },
            { "method": "PATCH", "address": "/api/hires/{id}", "element": "action:BikeHire/ExtendHire" },
            { "method": "PATCH", "address": "/api/hires/{id}", "element": "action:BikeHire/EndHire" }
        ])
    );
    assert_eq!(
        http_contract["elementsWithoutRoute"],
        json!([ { "element": "action:BikeHire/ForgetEndedHires", "reason": "doneByProgramOnly" } ])
    );
}

#[test]
fn every_element_of_the_contract_is_a_node_of_the_graph() {
    let folder: TempDir = TempDir::new("tla-http-contract-nodes");
    let graph: Value = snapshot(&folder, &reading_room_repository(&folder));
    for list_name in ["routes", "elementsWithoutRoute"] {
        for told_element in graph["httpContract"][list_name].as_array().expect("a list") {
            let element_id: &str = told_element["element"].as_str().expect("an id");
            assert_eq!(node(&graph, element_id)["id"], element_id);
        }
    }
}

#[test]
fn the_graph_has_the_warnings_with_the_elements_they_are_about() {
    let folder: TempDir = TempDir::new("tla-http-contract-warnings");
    let repo: PathBuf = repository_with(
        &folder,
        &[
            (TOOL_SHED_PATH, TOOL_SHED_MODULE),
            (ACTORS_PATH, ACTORS_OF_TOOL_SHED),
        ],
    );
    let graph: Value = snapshot(&folder, &repo);
    let http_contract: &Value = &graph["httpContract"];
    assert!(http_contract.get("faults").is_none());
    assert_eq!(http_contract["routes"].as_array().map(Vec::len), Some(10));
    assert_eq!(http_contract["warnings"].as_array().map(Vec::len), Some(2));
    assert_eq!(
        http_contract["warnings"][0],
        json!({
            "kind": "sharedRoute",
            "text": "PUT /api/shed-rule: action ChangeLongestLoan and action CloseShed give the same route; the convention cannot tell them apart yet",
            "elements": ["action:ToolShed/ChangeLongestLoan", "action:ToolShed/CloseShed"]
        })
    );
}

#[test]
fn a_comparison_has_the_contract_of_the_head_with_its_faults() {
    let folder: TempDir = TempDir::new("tla-http-contract-comparison");
    let repo: PathBuf = reading_room_repository(&folder);
    let module_at_head: String = READING_ROOM_MODULE
        .replace("\r\n", "\n")
        .replace("@served librarian gate", "@served librarian")
        .replace("\\* @actor librarian\nChangeHours", "ChangeHours")
        .replace("\\* @actor gate\n", "\\* @actor door\n");
    write(&repo, READING_ROOM_PATH, &module_at_head);
    let graph: Value = diff_of_new_commit(&folder, &repo);
    let http_contract: &Value = &graph["httpContract"];
    assert_eq!(
        http_contract["faults"],
        json!([
            {
                "kind": "actionWithoutActor",
                "text": "ChangeHours has no @actor saying who does it",
                "place": { "file": READING_ROOM_PATH, "line": 36 }
            },
            {
                "kind": "undeclaredActor",
                "text": "@actor door names no declared actor: the declared actors are librarian, gate, clock",
                "place": { "file": READING_ROOM_PATH, "line": 46 }
            },
            {
                "kind": "actorWithoutAction",
                "text": "the actor gate does no action and reads nothing",
                "place": { "file": ACTORS_PATH, "line": 5 }
            }
        ])
    );
    assert_eq!(http_contract["routes"].as_array().map(Vec::len), Some(5));
}

#[test]
fn a_repository_without_a_tla_model_has_no_contract() {
    let folder: TempDir = TempDir::new("tla-http-contract-absent");
    let graph: Value = snapshot(&folder, &repository_with(&folder, &[]));
    assert!(graph.get("httpContract").is_none());
}

#[test]
fn a_branch_that_removes_the_model_has_no_contract() {
    let folder: TempDir = TempDir::new("tla-http-contract-removed");
    let repo: PathBuf = reading_room_repository(&folder);
    std::fs::remove_dir_all(repo.join("model")).expect("removes the model");
    let graph: Value = diff_of_new_commit(&folder, &repo);
    assert_eq!(
        node(&graph, "variable:ReadingRoom/bookLoans")["status"],
        "removed"
    );
    assert!(graph.get("httpContract").is_none());
}
