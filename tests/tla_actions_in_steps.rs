//! Integration test: the actions written in steps and what holds their guards, from the commits of a
//! small git repository to the graph file that `shape` writes.

mod common;

use common::{commit, diff_of_new_commit, finding, git, node, snapshot, write, TempDir};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const DESK_FOLDER: &str = "src/extract/functional_model/tla/fixtures/desk";
const OPEN_IN_STEPS_PATH: &str = "model/tla/actions_in_steps/OpenInSteps.tla";
const MIGRATION_PATH: &str = "migrations/0001_desk.sql";

fn copy_folder(repo: &Path, from: &Path, to: &str) {
    for entry in std::fs::read_dir(from).expect("the folder of the fixture") {
        let path: PathBuf = entry.expect("a file of the fixture").path();
        let name: &str = path
            .file_name()
            .and_then(|name| name.to_str())
            .expect("a name");
        let copied_path: String = format!("{to}/{name}");
        if path.is_dir() {
            copy_folder(repo, &path, &copied_path);
        } else {
            let text: String = std::fs::read_to_string(&path).expect("a text");
            write(repo, &copied_path, &text);
        }
    }
}

fn desk_repository(folder: &TempDir) -> PathBuf {
    let repo: PathBuf = folder.path().join("desk");
    std::fs::create_dir_all(&repo).expect("creates the repository's folder");
    git(&repo, &["init", "-q", "-b", "main"]);
    let desk_folder: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join(DESK_FOLDER);
    copy_folder(&repo, &desk_folder, "model/tla");
    write(&repo, "Cargo.toml", "[package]\nname = \"desk\"\n");
    write(&repo, "src/lib.rs", "pub mod clerk_lock;\npub mod desk;\n");
    write(&repo, "src/clerk_lock.rs", "pub struct ClerkLock;\n");
    write(&repo, "src/desk.rs", "pub fn open() {}\n");
    write(
        &repo,
        MIGRATION_PATH,
        "CREATE TABLE desk (is_open BOOLEAN);\nCREATE UNIQUE INDEX desk_one_open ON desk (is_open);\n",
    );
    write(
        &repo,
        "tests/clerk_lock.rs",
        "#[test]\nfn a_second_clerk_is_refused() {}\n",
    );
    write(
        &repo,
        "tests/desk.rs",
        "fn of_two_clerks_one_opens_the_desk() {}\nfn nobody_acts_before_it_looked() {}\nfn the_desk_is_closed_at_night() {}\n",
    );
    commit(&repo);
    repo
}

#[test]
fn a_guard_is_written_with_the_action_and_what_holds_it() {
    let folder: TempDir = TempDir::new("steps-guard");
    let repo: PathBuf = desk_repository(&folder);
    let graph: Value = snapshot(&folder, &repo);
    let open: &Value = node(&graph, "action:ActionsOnDesk/Open");
    assert_eq!(open["area"], "Desk");
    let guard: &Value = &open["inSteps"]["guards"][0];
    assert_eq!(guard["realisation"], "ownMechanism");
    assert_eq!(guard["code"][0]["match"], "text");
    assert_eq!(guard["code"][1]["match"], "member");
    assert_eq!(guard["testedBy"][0]["match"], "text");
    assert_eq!(
        node(&graph, "action:ActionsOnTickets/Sell")["inSteps"]["guards"][0]["coveredBy"],
        json!({
            "assumption": "assumption:Variables/OnlyOneClerkWorks",
            "reason": "The clerk who sells is the one who closes."
        })
    );
    assert!(graph.get("modelFaults").is_none());
}

#[test]
fn a_guard_that_nothing_holds_is_a_finding_that_leads_to_its_action() {
    let folder: TempDir = TempDir::new("steps-finding");
    let repo: PathBuf = desk_repository(&folder);
    let graph: Value = snapshot(&folder, &repo);
    let held_by_nothing: &Value = finding(&graph, "guardWithoutMechanism").expect("the finding");
    assert_eq!(
        held_by_nothing["text"],
        "Nothing in the code holds 1 guard of an action."
    );
    assert_eq!(
        held_by_nothing["evidence"],
        json!([{
            "text": "TakeBack: TakeBackIsAllowed: A ticket is still sold.",
            "element": "action:ActionsOnTickets/TakeBack"
        }])
    );
}

#[test]
fn an_index_that_the_sql_file_only_mentions_is_missing_code_of_the_guard() {
    let folder: TempDir = TempDir::new("steps-sql");
    let repo: PathBuf = desk_repository(&folder);
    write(&repo, MIGRATION_PATH, "-- desk_one_open comes later.\n");
    let graph: Value = diff_of_new_commit(&folder, &repo);
    let missing: &Value = finding(&graph, "modelCodeMissing").expect("the finding");
    assert_eq!(
        missing["evidence"],
        json!([{
            "text": "Open: no desk_one_open in migrations/0001_desk.sql",
            "element": "action:ActionsOnDesk/Open"
        }])
    );
}

#[test]
fn an_action_whose_guard_changes_is_changed() {
    let folder: TempDir = TempDir::new("steps-changed");
    let repo: PathBuf = desk_repository(&folder);
    let steps: String = std::fs::read_to_string(repo.join(OPEN_IN_STEPS_PATH)).expect("the steps");
    write(
        &repo,
        OPEN_IN_STEPS_PATH,
        &steps.replace("The desk is still shut.", "Nobody opened the desk."),
    );
    let graph: Value = diff_of_new_commit(&folder, &repo);
    assert_eq!(
        node(&graph, "action:ActionsOnDesk/Open")["status"],
        "changed"
    );
    assert_eq!(
        node(&graph, "action:ActionsOnTickets/Sell")["status"],
        "unchanged"
    );
}

#[test]
fn an_action_whose_guard_only_moves_in_its_file_is_unchanged() {
    let folder: TempDir = TempDir::new("steps-moved");
    let repo: PathBuf = desk_repository(&folder);
    let steps: String = std::fs::read_to_string(repo.join(OPEN_IN_STEPS_PATH)).expect("the steps");
    write(
        &repo,
        OPEN_IN_STEPS_PATH,
        &steps.replace("EXTENDS Desk\n", "EXTENDS Desk\n\n\n"),
    );
    let graph: Value = diff_of_new_commit(&folder, &repo);
    assert_eq!(
        node(&graph, "action:ActionsOnDesk/Open")["status"],
        "unchanged"
    );
}
