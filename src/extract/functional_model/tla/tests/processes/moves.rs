//! The members whose status an action changes.

use super::steps_of_tried_action;

#[test]
fn one_member_is_moved() {
    let steps: Vec<String> = steps_of_tried_action(
        r#"    \E tool \in tools :
        /\ tool.state = "new"
        /\ tools' = (tools \ {tool}) \cup {[tool EXCEPT !.state = "used"]}"#,
    );
    assert_eq!(steps, ["moves new -> used"]);
}

#[test]
fn each_member_of_a_set_is_moved() {
    for set in [
        "NewTools",
        r#"{tool \in tools : tool.state = "new"}"#,
        r#"{tool \in tools : tool.id > 3 /\ tool.state = "new"}"#,
        r"{tool \in NewTools : tool.id > 3}",
    ] {
        let steps: Vec<String> = steps_of_tried_action(&format!(
            r#"    tools' = (tools \ NewTools) \cup {{[tool EXCEPT !.state = "used"] : tool \in {set}}}"#
        ));
        assert_eq!(steps, ["moves new -> used"], "{set}");
    }
}

#[test]
fn a_name_bound_over_texts_moves_to_each_of_them() {
    for set in [
        r#"{"new", "used"}"#,
        "WorkingStates",
        r#"{state \in WorkingStates : TRUE}"#,
    ] {
        let steps: Vec<String> = steps_of_tried_action(&format!(
            r"    \E tool \in tools, endState \in {set} :
        tools' = (tools \ {{tool}}) \cup {{[tool EXCEPT !.state = endState]}}"
        ));
        assert_eq!(steps, ["moves new, used, broken -> new, used"], "{set}");
    }
}

#[test]
fn several_moves_of_one_action_are_one_step() {
    let steps: Vec<String> = steps_of_tried_action(
        r#"    \E tool \in tools :
        \/ /\ tool.state = "new"
           /\ tools' = (tools \ {tool}) \cup {[tool EXCEPT !.state = "used"]}
        \/ /\ tool.state = "used"
           /\ tools' = (tools \ {tool}) \cup {[tool EXCEPT !.state = "broken"]}"#,
    );
    assert_eq!(steps, ["moves new, used -> used, broken"]);
}

#[test]
fn a_creation_comes_before_a_move_of_the_same_action() {
    let steps: Vec<String> = steps_of_tried_action(
        r#"    \E tool \in NewTools, newTool \in Tool :
        tools' = (tools \ {tool}) \cup {[tool EXCEPT !.state = "used"], newTool}"#,
    );
    assert_eq!(steps, ["creates new, used, broken", "moves new -> used"]);
}

#[test]
fn a_member_found_by_its_key_is_moved() {
    for change in [
        r#"[toolByPlace EXCEPT ![place].state = "used"]"#,
        r#"[toolByPlace EXCEPT ![place] = [@ EXCEPT !.state = "used"]]"#,
        r#"[toolByPlace EXCEPT ![place] = [toolByPlace[place] EXCEPT !.state = "used"]]"#,
    ] {
        let steps: Vec<String> = steps_of_tried_action(&format!(
            r#"    \E place \in Nat :
        /\ toolByPlace[place].state = "new"
        /\ toolByPlace' = {change}"#
        ));
        assert_eq!(steps, ["moves new -> used"], "{change}");
    }
}

#[test]
fn a_member_held_by_another_is_moved() {
    for change in [
        r#"[box EXCEPT !.heldTool.state = "used"]"#,
        r#"[box EXCEPT !.heldTool = [@ EXCEPT !.state = "used"]]"#,
        r#"[name |-> box.name, heldTool |-> [box.heldTool EXCEPT !.state = "used"]]"#,
    ] {
        let steps: Vec<String> = steps_of_tried_action(&format!(
            r#"    \E box \in boxes :
        /\ box.heldTool.state = "new"
        /\ boxes' = (boxes \ {{box}}) \cup {{{change}}}"#
        ));
        assert_eq!(steps, ["moves new -> used"], "{change}");
    }
}

#[test]
fn a_change_of_another_field_moves_nothing() {
    let steps: Vec<String> = steps_of_tried_action(
        r"    \E tool \in tools : tools' = (tools \ {tool}) \cup {[tool EXCEPT !.id = 3]}",
    );
    assert_eq!(steps, Vec::<String>::new());
}

#[test]
fn a_move_from_a_status_that_the_conditions_exclude_is_no_step() {
    let steps: Vec<String> = steps_of_tried_action(
        r#"    \E tool \in NewTools :
        /\ tool.state = "used"
        /\ tools' = (tools \ {tool}) \cup {[tool EXCEPT !.state = "broken"]}"#,
    );
    assert_eq!(steps, Vec::<String>::new());
}
