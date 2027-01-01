//! The steps that are written in a definition the action names, in a `LET` or in what `Next` passes.

use super::{steps_of_called_action, steps_of_tried_action};

#[test]
fn a_definition_with_parameters_is_followed() {
    let steps: Vec<String> = steps_of_tried_action(
        r#"    \E tool \in NewTools : tools' = (tools \ {tool}) \cup {InState(tool, "used")}"#,
    );
    assert_eq!(steps, ["moves new -> used"]);
}

#[test]
fn a_let_is_followed() {
    let steps: Vec<String> = steps_of_tried_action(
        r#"    \E tool \in tools :
        /\ tool.state = "new"
        /\ LET wornTool == [tool EXCEPT !.state = "used"]
               with(added) == (tools \ {tool}) \cup {added}
           IN  tools' = with(wornTool)"#,
    );
    assert_eq!(steps, ["moves new -> used"]);
}

#[test]
fn the_argument_that_next_passes_is_followed() {
    let steps: Vec<String> = steps_of_called_action(
        "tool",
        r#"    tools' = (tools \ {tool}) \cup {[tool EXCEPT !.state = "used"]}"#,
        r"\E tool \in NewTools : TriedAction(tool)",
    );
    assert_eq!(steps, ["moves new -> used"]);
    let steps: Vec<String> = steps_of_called_action(
        "tool",
        r#"    tool.state = "new" /\ tools' = tools \cup {tool}"#,
        r"\E tool \in Tool : TriedAction(tool)",
    );
    assert_eq!(steps, ["creates new"]);
}
