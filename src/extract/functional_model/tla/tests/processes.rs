//! The processes that follow from a model, on a repair desk (`fixtures/repair_desk/`) and on a shelf
//! of tools whose one action each test writes.

mod conditions;
mod creations;
mod definitions;
mod fallbacks;
mod moves;
mod repair_desk;
mod status_fields;

use super::super::super::FunctionalModel;
use super::model_of;
use crate::model::{Process, ProcessStep, ProcessStepKind};

/// The shelf keeps tools and boxes. `BreakTool` moves a tool, so that there is always a process.
const SHELF: &str = r#"-------------------------------- MODULE Shelf ---------------------------------
(* A shelf of tools. *)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS Unknown(_), Label

VARIABLES
    \* The tools on the shelf.
    tools,
    \* The tools by their place.
    toolByPlace,
    \* The boxes, each with its tools.
    boxes

\* A tool.
Tool == [id : Nat, state : {"new", "used", "broken"}]

\* A box of tools.
Box == [name : Nat, heldTool : Tool]

\* The states of a tool that works.
WorkingStates == {"new", "used"}

\* The tools never used.
NewTools == {tool \in tools : tool.state = "new"}

\* The same tool in another state.
\* @checking
InState(tool, state) == [tool EXCEPT !.state = state]

\* Whether the tool works.
\* @checking
Works(tool) == tool.state \in WorkingStates

Init ==
    /\ tools = {}
    /\ toolByPlace = <<>>
    /\ boxes = {}

\* A tool breaks.
BreakTool ==
    /\ \E tool \in tools : tools' = (tools \ {tool}) \cup {[tool EXCEPT !.state = "broken"]}
    /\ UNCHANGED <<toolByPlace, boxes>>

\* What the test tries.
TriedAction ==
<tried action>

Next ==
    \/ BreakTool
    \/ <call of tried action>

\* What is kept has its shape.
\* @invariant
TypeOk ==
    /\ tools \subseteq Tool
    /\ toolByPlace \in [Nat -> Tool]
    /\ boxes \subseteq Box
================================================================================
"#;

/// The steps of an action of the shelf whose body is this, each as `moves new, used -> broken`.
fn steps_of_tried_action(body: &str) -> Vec<String> {
    steps_on_shelf(
        &SHELF
            .replace("<tried action>", body)
            .replace("<call of tried action>", "TriedAction"),
    )
}

/// The steps of an action of the shelf that has a parameter, as `Next` calls it.
fn steps_of_called_action(parameter_name: &str, body: &str, call: &str) -> Vec<String> {
    steps_on_shelf(
        &SHELF
            .replace(
                "TriedAction ==\n<tried action>",
                &format!("TriedAction({parameter_name}) ==\n{body}"),
            )
            .replace("<call of tried action>", call),
    )
}

fn steps_on_shelf(shelf: &str) -> Vec<String> {
    let model: FunctionalModel = model_of(&[("Shelf.tla", shelf)], &[]);
    let processes: Vec<Process> = model.processes.expect("the shelf is a model");
    let [process] = &processes[..] else {
        panic!("only the state of the tools is a process: {processes:?}");
    };
    process
        .steps
        .iter()
        .filter(|step: &&ProcessStep| step.action_id == "action:Shelf/TriedAction")
        .map(written_step)
        .collect()
}

fn written_step(step: &ProcessStep) -> String {
    let to_statuses: String = step.to_statuses.join(", ");
    match step.kind {
        ProcessStepKind::Creates => {
            assert!(step.from_statuses.is_empty());
            format!("creates {to_statuses}")
        }
        ProcessStepKind::Moves => {
            format!("moves {} -> {to_statuses}", step.from_statuses.join(", "))
        }
    }
}
