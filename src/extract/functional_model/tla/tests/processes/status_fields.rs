//! Which fields hold a status, and which of them are a process.

use super::super::model_of;
use crate::extract::functional_model::FunctionalModel;
use crate::model::Process;

/// The processes of a cupboard whose lamps have a field from this set, which one action switches off.
fn processes_with_set(set: &str) -> Vec<Process> {
    processes_of_cupboard(
        set,
        r#"lamps' = {[lamp EXCEPT !.light = "off"] : lamp \in lamps}"#,
    )
}

fn processes_of_cupboard(set: &str, action: &str) -> Vec<Process> {
    let module: String = format!(
        r#"------------------------------- MODULE Cupboard -------------------------------
(* A cupboard of lamps. *)
EXTENDS Naturals
CONSTANT None
VARIABLE lamps
Lights == {{"on", "off"}}
SameLights == Lights
LightsOrNone == {{"on", "off", None}}
Lamp == [id : Nat, light : {set}]
Init == lamps = {{}}
Change == {action}
Next == Change
\* @invariant
TypeOk == lamps \subseteq Lamp
===============================================================================
"#
    );
    let model: FunctionalModel = model_of(&[("Cupboard.tla", &module)], &[]);
    model.processes.expect("the cupboard is a model")
}

#[test]
fn a_status_is_from_an_enumeration_of_texts_written_in_place_or_named() {
    for set in [r#"{"on", "off"}"#, "Lights", "SameLights"] {
        let processes: Vec<Process> = processes_with_set(set);
        assert_eq!(processes.len(), 1, "{set}");
        assert_eq!(processes[0].statuses, ["on", "off"], "{set}");
    }
}

#[test]
fn the_statuses_are_in_the_order_they_are_written() {
    let processes: Vec<Process> = processes_with_set(r#"{"weak", "on", "off", "burnt"}"#);
    assert_eq!(processes[0].statuses, ["weak", "on", "off", "burnt"]);
    assert_eq!(
        processes[0].steps[0].from_statuses,
        ["weak", "on", "off", "burnt"]
    );
}

#[test]
fn another_set_has_no_status() {
    for set in [
        r#"{"on", "off", None}"#,
        "LightsOrNone",
        r#"{"on", "off"} \cup {None}"#,
        r#"SUBSET {"on", "off"}"#,
        r#"{"off"}"#,
        r#"{"off", 1}"#,
        "{1, 2}",
        "Nat",
        "Unwritten",
    ] {
        assert_eq!(processes_with_set(set), [], "{set}");
    }
}

#[test]
fn a_field_that_is_only_created_is_no_process() {
    let action: &str = r"\E lamp \in Lamp : lamps' = lamps \cup {lamp}";
    assert_eq!(processes_of_cupboard("Lights", action), []);
}

#[test]
fn a_field_that_no_action_touches_is_no_process() {
    let action: &str = r"lamps' = {[lamp EXCEPT !.id = @ + 1] : lamp \in lamps}";
    assert_eq!(processes_of_cupboard("Lights", action), []);
}

#[test]
fn the_one_value_of_a_variable_that_is_no_collection_has_no_process() {
    let module: &str = r#"--------------------------------- MODULE Door ---------------------------------
(* A door. *)
VARIABLE door
Door == [state : {"open", "closed"}]
Init == door \in Door
Close == door' = [door EXCEPT !.state = "closed"]
Next == Close
===============================================================================
"#;
    let model: FunctionalModel =
        model_of(&[("Room.tla", &module.replace("E Door", "E Room"))], &[]);
    assert_eq!(model.processes, Some(vec![]));
}

#[test]
fn files_without_a_model_have_no_list_of_processes() {
    let module: &str = "---- MODULE Shared ----\n(* Shared. *)\n====\n";
    let model: FunctionalModel = model_of(&[("Shared.tla", module)], &[]);
    assert_eq!(model.processes, None);
}
