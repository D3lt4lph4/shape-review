//! Integration test: the TLA+ files of a small git repository, from the commits to the graph file
//! that `shape` writes.

mod common;

use common::{
    commit, diff_of_new_commit, finding, git, link_status, node, snapshot, write, TempDir,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const TILL_PATH: &str = "model/tla/Till.tla";

const TILL_MODULE: &str = r"---- MODULE Till ----
(* A till that keeps an amount. *)
EXTENDS Naturals

VARIABLE amount     \* What is in the till. @ is not a mark here.
VARIABLE payments   \* Every payment.

Payment == [amount : Nat, refundOf : Refund \cup {None}]
Refund == [reason : Reasons]

\* A customer pays.
\* @code src/till.rs::pay_in
PayIn(payment) == amount' = amount + payment /\ UNCHANGED payments

Next == \E payment \in 1..9 : PayIn(payment)

\* The amount is never below zero.
\* @test tests/till.rs::the_amount_is_never_negative
NeverNegative == amount >= 0

\* @invariant
TypeOk == payments \in Seq(Payment)
====
";

const ACTORS_PATH: &str = "model/tla/actors/Actors.tla";

const ACTORS_MODULE: &str = r"---- MODULE Actors ----
\* @person cashier   Takes the money of a customer.
\* @service card_terminal   Pays in what a card pays.
====
";

const ORDERS_MODULE: &str = include_str!("../src/extract/functional_model/tla/fixtures/Orders.tla");
const BOOKINGS_MODULE: &str =
    include_str!("../src/extract/functional_model/tla/fixtures/Bookings.tla");

fn till_repository(folder: &TempDir) -> PathBuf {
    let repo: PathBuf = folder.path().join("till");
    std::fs::create_dir_all(&repo).expect("creates the repository's folder");
    git(&repo, &["init", "-q", "-b", "main"]);
    write(&repo, "Cargo.toml", "[package]\nname = \"till\"\n");
    write(&repo, "src/lib.rs", "pub mod till;\n");
    write(
        &repo,
        "src/till.rs",
        "pub fn pay_in(amount: u32, payment: u32) -> u32 { amount + payment }\n",
    );
    write(
        &repo,
        "tests/till.rs",
        "#[test]\nfn the_amount_is_never_negative() {}\n",
    );
    write(&repo, TILL_PATH, TILL_MODULE);
    write(
        &repo,
        "model/tla/Till.cfg",
        "INIT Init\nNEXT Next\nINVARIANT NeverNegative\n",
    );
    commit(&repo);
    repo
}

/// The graph of a branch where `written` is replaced by `replacement` in the module.
fn diff_after_replacing(folder: &TempDir, repo: &Path, written: &str, replacement: &str) -> Value {
    assert!(TILL_MODULE.contains(written), "the module holds {written}");
    write(repo, TILL_PATH, &TILL_MODULE.replace(written, replacement));
    diff_of_new_commit(folder, repo)
}

#[test]
fn the_tla_files_become_elements_linked_to_the_code() {
    let folder: TempDir = TempDir::new("tla-elements");
    let repo: PathBuf = till_repository(&folder);
    let graph: Value = snapshot(&folder, &repo);
    let action: &Value = node(&graph, "action:Till/PayIn");
    assert_eq!(action["code"][0]["match"], "member");
    assert_eq!(action["cover"], "checked");
    assert_eq!(action["place"]["file"], TILL_PATH);
    assert_eq!(action["place"]["line"], 13);
    let class_id: &str = action["code"][0]["classes"][0].as_str().expect("a class");
    assert_eq!(
        link_status(&graph, "action:Till/PayIn", class_id),
        Some("unchanged")
    );
    assert_eq!(
        node(&graph, "invariant:Till/NeverNegative")["statedBy"][0]["match"],
        "text"
    );
    assert!(graph.get("modelFaults").is_none());
}

#[test]
fn a_variable_and_a_field_name_the_parts_they_hold_with_how_many() {
    let folder: TempDir = TempDir::new("tla-parts");
    let repo: PathBuf = till_repository(&folder);
    let graph: Value = snapshot(&folder, &repo);
    assert_eq!(
        node(&graph, "variable:Till/payments")["heldParts"],
        json!([{ "part": "part:Till/Payment", "multiplicity": "many" }])
    );
    assert_eq!(
        node(&graph, "part:Till/Payment")["fields"],
        json!([
            { "name": "amount", "set": "Nat" },
            {
                "name": "refundOf",
                "set": "Refund \\cup {None}",
                "heldParts": [{ "part": "part:Till/Refund", "multiplicity": "optional" }]
            }
        ])
    );
}

#[test]
fn a_field_names_the_part_it_refers_to_with_the_invariant_that_says_so() {
    let folder: TempDir = TempDir::new("tla-references");
    let repo: PathBuf = till_repository(&folder);
    let module: String = ORDERS_MODULE.replace(
        "Stated ==\n    TRUE\n",
        r"Stated ==
    /\ {order.customerKey : order \in Members(shop.orders)}
        \subseteq {customer.key : customer \in Members(shop.customers)} \cup {Anyone}
    /\ {order.shelfNumber : order \in Members(shop.orders)}
        = {shelf.number : shelf \in stock.shelves}
    /\ \A shelf \in stock.shelves : shelf.aisle # shop.mainCustomerKey
",
    );
    write(&repo, "model/tla/Orders.tla", &module);
    let graph: Value = diff_of_new_commit(&folder, &repo);
    let fields: &Value = &node(&graph, "part:Orders/Order")["fields"];
    assert_eq!(
        fields[1]["references"],
        json!([{
            "part": "part:Orders/Customer",
            "field": "key",
            "optional": true,
            "otherAllowedValue": "Anyone",
            "invariant": "invariant:Orders/Stated"
        }])
    );
    assert_eq!(
        fields[2]["references"],
        json!([{
            "part": "part:Orders/Shelf",
            "field": "number",
            "everyTargetUsed": true,
            "invariant": "invariant:Orders/Stated"
        }])
    );
    assert!(fields[0].get("references").is_none());
    assert_eq!(graph["modelFaults"][0]["kind"], "invariantOverTwoParts");
    let unclassified: &Value = finding(&graph, "modelUnclassified").expect("a finding");
    assert_eq!(
        unclassified["evidence"][0]["text"],
        "model/tla/Orders.tla:53: Stated is an invariant over two parts, not read as a reference: it relates Shelf.aisle to Shop.mainCustomerKey"
    );
}

/// The graph of a repository whose model of bookings computes `body`.
fn graph_of_bookings(folder: &TempDir, body: &str) -> Value {
    let repo: PathBuf = till_repository(folder);
    let module: String = BOOKINGS_MODULE.replace(
        "Computed ==\n    TRUE\n",
        &format!("Computed ==\n    {body}\n"),
    );
    write(&repo, "model/tla/Bookings.tla", &module);
    diff_of_new_commit(folder, &repo)
}

#[test]
fn two_fields_that_a_state_function_compares_are_a_match() {
    let folder: TempDir = TempDir::new("tla-matches");
    let graph: Value = graph_of_bookings(
        &folder,
        r"{room \in Members(house.rooms) : \E guest \in arrivals.guests : room.tag \in guest.wishes}",
    );
    assert_eq!(
        graph["matches"],
        json!([{
            "ends": [
                { "variable": "variable:Bookings/house", "part": "part:Bookings/Room", "field": "tag" },
                { "variable": "variable:Bookings/arrivals", "part": "part:Bookings/Guest", "field": "wishes" }
            ],
            "comparisons": [{
                "definition": "Computed",
                "place": { "file": "model/tla/Bookings.tla", "line": 47 },
                "stateFunction": "stateFunction:Bookings/Computed",
                "outermostStateFunctions": ["stateFunction:Bookings/Computed"]
            }]
        }])
    );
    assert!(graph.get("unfollowedComparisons").is_none());
}

#[test]
fn a_comparison_that_cannot_be_followed_is_told_with_its_place() {
    let folder: TempDir = TempDir::new("tla-unfollowed");
    let graph: Value = graph_of_bookings(
        &folder,
        r"{room \in Members(house.rooms) : room.tag = weather}",
    );
    assert_eq!(
        graph["unfollowedComparisons"],
        json!([{
            "kind": "untracedSide",
            "definition": "Computed",
            "place": { "file": "model/tla/Bookings.tla", "line": 47 }
        }])
    );
    assert!(graph.get("matches").is_none());
}

#[test]
fn the_model_file_is_not_read_beside_tla_files() {
    let folder: TempDir = TempDir::new("tla-first");
    let repo: PathBuf = till_repository(&folder);
    write(&repo, "model/model.toml", "format = 2\n");
    let graph: Value = diff_of_new_commit(&folder, &repo);
    assert!(graph.get("modelRefusal").is_none());
    assert_eq!(node(&graph, "model:Till")["status"], "unchanged");
}

/// Splits the model of the till over two folders, with a run beside them.
fn split_into_folders(repo: &Path) {
    let next: &str = "Next == \\E payment \\in 1..9 : PayIn(payment)\n";
    assert!(TILL_MODULE.contains(next), "the module holds its Next");
    let in_state_folder: String = TILL_MODULE
        .replace("MODULE Till ", "MODULE TillState ")
        .replace(next, "");
    git(repo, &["rm", "-q", TILL_PATH, "model/tla/Till.cfg"]);
    write(repo, "model/tla/state/TillState.tla", &in_state_folder);
    write(
        repo,
        "model/tla/actions/Actions.tla",
        &format!("---- MODULE Actions ----\nEXTENDS TillState\n{next}====\n"),
    );
    write(
        repo,
        TILL_PATH,
        "---- MODULE Till ----\n(* A till that keeps an amount. *)\nEXTENDS Actions\n====\n",
    );
    write(
        repo,
        "model/tla/runs/SmallTill.tla",
        "---- MODULE SmallTill ----\nEXTENDS Till\n\\* @checking\nStart == amount = 0\n====\n",
    );
    write(
        repo,
        "model/tla/runs/Till_small.cfg",
        "INIT Start\nNEXT Next\nINVARIANT NeverNegative\n",
    );
}

#[test]
fn a_model_split_into_folders_is_read_with_the_section_of_each_element() {
    let folder: TempDir = TempDir::new("tla-folders");
    let repo: PathBuf = till_repository(&folder);
    split_into_folders(&repo);
    let graph: Value = diff_of_new_commit(&folder, &repo);
    assert_eq!(node(&graph, "model:Till")["status"], "unchanged");
    let variable: &Value = node(&graph, "variable:TillState/amount");
    assert_eq!(variable["models"], json!(["model:Till"]));
    assert_eq!(
        variable["section"],
        json!({ "folder": "state", "file": "TillState" })
    );
    assert_eq!(
        variable["place"],
        json!({ "file": "model/tla/state/TillState.tla", "line": 5 })
    );
    let action: &Value = node(&graph, "action:TillState/PayIn");
    assert_eq!(action["cover"], "checked");
    assert!(graph.get("modelFaults").is_none());
}

#[test]
fn an_element_whose_file_only_moves_to_another_folder_is_unchanged() {
    let folder: TempDir = TempDir::new("tla-other-folder");
    let repo: PathBuf = till_repository(&folder);
    split_into_folders(&repo);
    commit(&repo);
    git(&repo, &["mv", "model/tla/state", "model/tla/what_is_kept"]);
    let graph: Value = diff_of_new_commit(&folder, &repo);
    let variable: &Value = node(&graph, "variable:TillState/amount");
    assert_eq!(variable["section"]["folder"], "what_is_kept");
    assert_eq!(variable["status"], "unchanged");
}

#[test]
fn what_tlc_writes_out_in_the_runs_is_not_a_part_of_the_model() {
    let folder: TempDir = TempDir::new("tla-answers");
    let repo: PathBuf = till_repository(&folder);
    write(&repo, "model/tla/runs/answers/two_payments.txt", "2");
    let graph: Value = diff_of_new_commit(&folder, &repo);
    assert!(graph.get("modelFaults").is_none());
}

#[test]
fn an_element_that_only_moves_in_its_file_is_unchanged() {
    let folder: TempDir = TempDir::new("tla-moved");
    let repo: PathBuf = till_repository(&folder);
    let graph: Value = diff_after_replacing(
        &folder,
        &repo,
        "EXTENDS Naturals\n",
        "\n\nEXTENDS Naturals\n",
    );
    let action: &Value = node(&graph, "action:Till/PayIn");
    assert_eq!(action["place"]["line"], 15);
    assert_eq!(action["status"], "unchanged");
}

#[test]
fn an_invariant_with_another_body_is_changed() {
    let folder: TempDir = TempDir::new("tla-body");
    let repo: PathBuf = till_repository(&folder);
    let graph: Value = diff_after_replacing(&folder, &repo, "amount >= 0", "amount >= 1");
    let invariant: &Value = node(&graph, "invariant:Till/NeverNegative");
    assert_eq!(invariant["status"], "changed");
    assert_eq!(invariant["definition"], "amount >= 1");
    assert_eq!(node(&graph, "action:Till/PayIn")["status"], "unchanged");
}

#[test]
fn a_test_that_is_not_in_its_file_is_a_finding() {
    let folder: TempDir = TempDir::new("tla-test");
    let repo: PathBuf = till_repository(&folder);
    let graph: Value =
        diff_after_replacing(&folder, &repo, "::the_amount_is_never_negative", "::gone");
    let missing: &Value = finding(&graph, "modelCodeMissing").expect("a finding");
    assert_eq!(
        missing["evidence"][0]["text"],
        "NeverNegative: no gone in tests/till.rs"
    );
}

#[test]
fn what_the_reader_does_not_classify_is_a_finding_with_its_place() {
    let folder: TempDir = TempDir::new("tla-faults");
    let repo: PathBuf = till_repository(&folder);
    let graph: Value = diff_after_replacing(&folder, &repo, "@code", "@cdoe");
    let unclassified: &Value = finding(&graph, "modelUnclassified").expect("a finding");
    assert_eq!(
        unclassified["evidence"][0]["text"],
        "model/tla/Till.tla:12: the mark @cdoe does not exist"
    );
    assert_eq!(graph["modelFaults"][0]["kind"], "unknownMark");
    assert_eq!(node(&graph, "action:Till/PayIn")["name"], "PayIn");
}

#[test]
fn a_changed_actor_or_served_mark_changes_its_element() {
    let folder: TempDir = TempDir::new("tla-marks");
    let repo: PathBuf = till_repository(&folder);
    let module: String = TILL_MODULE
        .replace(
            "\\* A customer pays.\n",
            "\\* A customer pays.\n\\* @actor cashier\n",
        )
        .replace("VARIABLE amount ", "\\* @served cashier\nVARIABLE amount ");
    write(&repo, TILL_PATH, &module);
    write(&repo, ACTORS_PATH, ACTORS_MODULE);
    let graph: Value = diff_of_new_commit(&folder, &repo);
    assert_eq!(node(&graph, "action:Till/PayIn")["status"], "changed");
    assert_eq!(
        node(&graph, "action:Till/PayIn")["actors"],
        json!(["cashier"])
    );
    assert_eq!(node(&graph, "variable:Till/amount")["status"], "changed");
    assert_eq!(node(&graph, "variable:Till/amount")["served"], true);
    assert_eq!(
        node(&graph, "variable:Till/amount")["readers"],
        json!(["cashier"])
    );
    let not_served: &Value = node(&graph, "variable:Till/payments");
    assert_eq!(not_served["status"], "unchanged");
    assert!(not_served.get("served").is_none());
    assert!(not_served.get("readers").is_none());
}

/// The module of the till whose one action is done by a card terminal and a cashier.
fn till_module_with_actors() -> String {
    TILL_MODULE.replace(
        "\\* A customer pays.\n",
        "\\* A customer pays.\n\\* @actor card_terminal\n\\* @actor cashier\n",
    )
}

#[test]
fn the_graph_lists_the_declared_actors() {
    let folder: TempDir = TempDir::new("tla-actors");
    let repo: PathBuf = till_repository(&folder);
    write(&repo, TILL_PATH, &till_module_with_actors());
    write(&repo, ACTORS_PATH, ACTORS_MODULE);
    let graph: Value = diff_of_new_commit(&folder, &repo);
    assert_eq!(
        graph["actors"],
        json!([
            {
                "name": "cashier",
                "kind": "person",
                "sentence": "Takes the money of a customer.",
                "place": { "file": ACTORS_PATH, "line": 2 }
            },
            {
                "name": "card_terminal",
                "kind": "service",
                "sentence": "Pays in what a card pays.",
                "place": { "file": ACTORS_PATH, "line": 3 }
            }
        ])
    );
    assert_eq!(
        node(&graph, "action:Till/PayIn")["actors"],
        json!(["cashier", "card_terminal"])
    );
    assert!(graph.get("modelFaults").is_none());
}

#[test]
fn an_element_whose_actors_are_only_declared_in_another_order_is_unchanged() {
    let folder: TempDir = TempDir::new("tla-actors-order");
    let repo: PathBuf = till_repository(&folder);
    let module: String = till_module_with_actors().replace(
        "VARIABLE amount ",
        "\\* @served cashier card_terminal\nVARIABLE amount ",
    );
    write(&repo, TILL_PATH, &module);
    write(&repo, ACTORS_PATH, ACTORS_MODULE);
    commit(&repo);
    let in_another_order: &str = r"---- MODULE Actors ----
\* @service card_terminal   Pays in what a card pays.
\* @person cashier   Takes the money of a customer.
====
";
    write(&repo, ACTORS_PATH, in_another_order);
    let graph: Value = diff_of_new_commit(&folder, &repo);
    let action: &Value = node(&graph, "action:Till/PayIn");
    assert_eq!(action["actors"], json!(["card_terminal", "cashier"]));
    assert_eq!(action["status"], "unchanged");
    let variable: &Value = node(&graph, "variable:Till/amount");
    assert_eq!(variable["readers"], json!(["card_terminal", "cashier"]));
    assert_eq!(variable["status"], "unchanged");
}
