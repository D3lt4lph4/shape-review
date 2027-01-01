//! What the conditions leave of the statuses a member is moved from.

use super::steps_of_tried_action;

/// The statuses that a move to `broken` starts from when this condition holds of the tool.
fn statuses_left_by(condition: &str) -> String {
    let steps: Vec<String> = steps_of_tried_action(&format!(
        r#"    \E tool \in tools :
        /\ {condition}
        /\ tools' = (tools \ {{tool}}) \cup {{[tool EXCEPT !.state = "broken"]}}"#
    ));
    let [step] = &steps[..] else {
        panic!("{condition}: {steps:?}");
    };
    step.trim_start_matches("moves ")
        .trim_end_matches(" -> broken")
        .to_string()
}

#[test]
fn a_condition_on_the_status_leaves_some() {
    for (condition, statuses) in [
        (r#"tool.state = "new""#, "new"),
        (r#"tool.state /= "new""#, "used, broken"),
        (r#"tool.state \in {"new", "used"}"#, "new, used"),
        (r"tool.state \notin WorkingStates", "broken"),
        (r#"~(tool.state = "new")"#, "used, broken"),
        (
            r#"(tool.state = "new" \/ tool.state = "used")"#,
            "new, used",
        ),
        (
            r#"(tool.state = "new" => tool.state = "used")"#,
            "used, broken",
        ),
        (r#"(tool.state # "new" /\ tool.id = 2)"#, "used, broken"),
        (r"tool \in NewTools", "new"),
        ("Works(tool)", "new, used"),
        ("~Works(tool)", "broken"),
    ] {
        assert_eq!(statuses_left_by(condition), statuses, "{condition}");
    }
}

#[test]
fn another_condition_leaves_every_status() {
    for condition in [
        "tool.id = 3",
        r#"(tool.state = "new" \/ tool.id = 3)"#,
        r"\E other \in tools : tool.state = other.state",
        r#"\A other \in tools : other.state = "new""#,
        "tool.state = Label",
        r"tool.state \in Unknown(3)",
        r#"Unknown(tool.state = "new")"#,
    ] {
        assert_eq!(
            statuses_left_by(condition),
            "new, used, broken",
            "{condition}"
        );
    }
}

#[test]
fn each_value_of_an_if_is_taken_under_its_condition() {
    let steps: Vec<String> = steps_of_tried_action(
        r#"    tools' = {IF tool.state = "new" THEN [tool EXCEPT !.state = "used"] ELSE tool : tool \in tools}"#,
    );
    assert_eq!(steps, ["moves new -> used"]);
    let steps: Vec<String> = steps_of_tried_action(
        r#"    tools' = {IF tool.state = "new" THEN tool ELSE [tool EXCEPT !.state = "broken"] : tool \in tools}"#,
    );
    assert_eq!(steps, ["moves used, broken -> broken"]);
}
