//! The members that an action adds to a variable.

use super::steps_of_tried_action;

#[test]
fn a_new_member_has_the_statuses_that_the_conditions_leave() {
    for (condition, statuses) in [
        (r#"newTool.state = "new""#, "new"),
        (r#""new" = newTool.state"#, "new"),
        (r#"newTool.state \in {"used", "new"}"#, "new, used"),
        (r"newTool.state \in WorkingStates", "new, used"),
        (r#"newTool.state # "broken""#, "new, used"),
        ("newTool.id = 1", "new, used, broken"),
    ] {
        let steps: Vec<String> = steps_of_tried_action(&format!(
            r"    \E newTool \in Tool : /\ {condition}
                          /\ tools' = tools \cup {{newTool}}"
        ));
        assert_eq!(steps, [format!("creates {statuses}")], "{condition}");
    }
}

#[test]
fn a_condition_counts_wherever_it_stands_beside_the_change() {
    let steps: Vec<String> = steps_of_tried_action(
        r#"    \E newTool \in Tool : /\ tools' = tools \cup {newTool}
                          /\ newTool.state = "new""#,
    );
    assert_eq!(steps, ["creates new"]);
}

#[test]
fn a_record_written_in_place_is_a_new_member() {
    let steps: Vec<String> = steps_of_tried_action(
        r#"    \E id \in Nat : tools' = tools \cup {[id |-> id, state |-> "new"]}"#,
    );
    assert_eq!(steps, ["creates new"]);
}

#[test]
fn a_new_member_may_be_changed_before_it_is_added() {
    let steps: Vec<String> = steps_of_tried_action(
        r#"    \E tool \in Tool : tools' = tools \cup {[tool EXCEPT !.state = "used"]}"#,
    );
    assert_eq!(steps, ["creates used"]);
}

#[test]
fn a_member_held_by_a_new_one_is_new() {
    let steps: Vec<String> =
        steps_of_tried_action(r"    \E newBox \in Box : boxes' = boxes \cup {newBox}");
    assert_eq!(steps, ["creates new, used, broken"]);
}

#[test]
fn a_member_of_a_variable_that_is_put_in_another_is_not_new() {
    let steps: Vec<String> = steps_of_tried_action(
        r"    \E tool \in tools, place \in Nat : toolByPlace' = [toolByPlace EXCEPT ![place] = tool]",
    );
    assert_eq!(steps, Vec::<String>::new());
}

#[test]
fn what_is_looked_at_and_put_nowhere_is_no_step() {
    let steps: Vec<String> = steps_of_tried_action(
        r#"    /\ \E tool \in tools : [tool EXCEPT !.state = "used"] \in tools
    /\ tools' = {}"#,
    );
    assert_eq!(steps, Vec::<String>::new());
}
