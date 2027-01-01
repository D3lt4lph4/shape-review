//! Integration test: the processes that follow from the TLA+ files, from the commits of a small git
//! repository to the graph file that `shape` writes.

mod common;

use common::{commit, diff_of_new_commit, git, node, snapshot, write, TempDir};
use serde_json::{json, Value};
use std::path::PathBuf;

const REPAIR_DESK_MODULE: &str =
    include_str!("../src/extract/functional_model/tla/fixtures/repair_desk/RepairDesk.tla");
const ACTORS_OF_REPAIR_DESK: &str =
    include_str!("../src/extract/functional_model/tla/fixtures/repair_desk/actors/Actors.tla");

const REPAIR_DESK_PATH: &str = "model/tla/RepairDesk.tla";
const ACTORS_PATH: &str = "model/tla/actors/Actors.tla";

/// A repository whose one commit holds these files.
fn repository_with(folder: &TempDir, files: &[(&str, &str)]) -> PathBuf {
    let repo: PathBuf = folder.path().join("repository");
    std::fs::create_dir_all(&repo).expect("creates the repository's folder");
    git(&repo, &["init", "-q", "-b", "main"]);
    write(&repo, "Cargo.toml", "[package]\nname = \"desk\"\n");
    write(&repo, "src/lib.rs", "pub struct Desk;\n");
    for (path, text) in files {
        write(&repo, path, &text.replace("\r\n", "\n"));
    }
    commit(&repo);
    repo
}

fn repair_desk_repository(folder: &TempDir) -> PathBuf {
    repository_with(
        folder,
        &[
            (REPAIR_DESK_PATH, REPAIR_DESK_MODULE),
            (ACTORS_PATH, ACTORS_OF_REPAIR_DESK),
        ],
    )
}

#[test]
fn the_graph_has_the_process_with_its_steps() {
    let folder: TempDir = TempDir::new("tla-processes");
    let graph: Value = snapshot(&folder, &repair_desk_repository(&folder));
    assert!(graph.get("modelFaults").is_none());
    assert_eq!(
        graph["processes"],
        json!([ {
            "part": "part:RepairDesk/Repair",
            "field": "status",
            "statuses": ["waiting", "in_repair", "repaired", "given_up"],
            "steps": [
                { "action": "action:RepairDesk/TakeInTool", "kind": "creates", "from": [], "to": ["waiting"] },
                { "action": "action:RepairDesk/StartRepair", "kind": "moves", "from": ["waiting"], "to": ["in_repair"] },
                { "action": "action:RepairDesk/EndRepair", "kind": "moves", "from": ["in_repair"], "to": ["repaired", "given_up"] },
                { "action": "action:RepairDesk/ReopenRepair", "kind": "moves", "from": ["repaired", "given_up"], "to": ["waiting"] },
                { "action": "action:RepairDesk/GiveUpOldRepairs", "kind": "moves", "from": ["waiting"], "to": ["given_up"] }
            ]
        } ])
    );
}

#[test]
fn what_a_process_names_is_a_node_of_the_graph() {
    let folder: TempDir = TempDir::new("tla-processes-nodes");
    let graph: Value = snapshot(&folder, &repair_desk_repository(&folder));
    let process: &Value = &graph["processes"][0];
    let steps: &Vec<Value> = process["steps"].as_array().expect("a list");
    let named_ids = steps.iter().map(|step: &Value| &step["action"]);
    for id in named_ids.chain([&process["part"]]) {
        assert_eq!(node(&graph, id.as_str().expect("an id"))["id"], *id);
    }
}

#[test]
fn a_comparison_has_the_processes_of_the_head() {
    let folder: TempDir = TempDir::new("tla-processes-comparison");
    let repo: PathBuf = repair_desk_repository(&folder);
    let module_at_head: String = REPAIR_DESK_MODULE.replace("\r\n", "\n").replace(
        "repair.status \\in {\"repaired\", \"given_up\"}",
        "repair.status = \"repaired\"",
    );
    write(&repo, REPAIR_DESK_PATH, &module_at_head);
    let graph: Value = diff_of_new_commit(&folder, &repo);
    assert_eq!(
        graph["processes"][0]["steps"][3]["from"],
        json!(["repaired"])
    );
}

#[test]
fn a_model_whose_statuses_no_action_moves_has_an_empty_list() {
    let folder: TempDir = TempDir::new("tla-processes-empty");
    let module: String = REPAIR_DESK_MODULE
        .replace("\r\n", "\n")
        .replace("!.status", "!.tool");
    let repo: PathBuf = repository_with(
        &folder,
        &[
            (REPAIR_DESK_PATH, &module),
            (ACTORS_PATH, ACTORS_OF_REPAIR_DESK),
        ],
    );
    let graph: Value = snapshot(&folder, &repo);
    assert_eq!(graph["processes"], json!([]));
}

#[test]
fn a_repository_without_a_tla_model_has_no_list() {
    let folder: TempDir = TempDir::new("tla-processes-absent");
    let graph: Value = snapshot(&folder, &repository_with(&folder, &[]));
    assert!(graph.get("processes").is_none());
}
