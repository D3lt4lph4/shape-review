//! The whole of a process, on a model that the official parser accepts.

use super::super::model_of;
use super::written_step;
use crate::extract::functional_model::FunctionalModel;
use crate::model::{Process, ProcessStep};

fn repair_desk() -> FunctionalModel {
    model_of(
        &[
            (
                "RepairDesk.tla",
                include_str!("../../fixtures/repair_desk/RepairDesk.tla"),
            ),
            (
                "actors/Actors.tla",
                include_str!("../../fixtures/repair_desk/actors/Actors.tla"),
            ),
        ],
        &[],
    )
}

#[test]
fn the_desk_has_no_fault() {
    let desk: FunctionalModel = repair_desk();
    assert_eq!(desk.faults, []);
    assert_eq!(desk.http_contract.expect("the desk is a model").faults, []);
}

#[test]
fn a_status_that_actions_move_is_a_process_and_a_flag_is_not() {
    let processes: Vec<Process> = repair_desk().processes.expect("the desk is a model");
    let [process] = &processes[..] else {
        panic!("only the status of the repairs is a process: {processes:?}");
    };
    assert_eq!(process.part_id, "part:RepairDesk/Repair");
    assert_eq!(process.field_name, "status");
    assert_eq!(
        process.statuses,
        ["waiting", "in_repair", "repaired", "given_up"]
    );
    let steps: Vec<(&str, String)> = process
        .steps
        .iter()
        .map(|step: &ProcessStep| (step.action_id.as_str(), written_step(step)))
        .collect();
    let expected_steps: [(&str, &str); 5] = [
        ("action:RepairDesk/TakeInTool", "creates waiting"),
        (
            "action:RepairDesk/StartRepair",
            "moves waiting -> in_repair",
        ),
        (
            "action:RepairDesk/EndRepair",
            "moves in_repair -> repaired, given_up",
        ),
        (
            "action:RepairDesk/ReopenRepair",
            "moves repaired, given_up -> waiting",
        ),
        (
            "action:RepairDesk/GiveUpOldRepairs",
            "moves waiting -> given_up",
        ),
    ];
    assert_eq!(
        steps,
        expected_steps.map(|(action_id, step): (&str, &str)| (action_id, step.to_string()))
    );
}
