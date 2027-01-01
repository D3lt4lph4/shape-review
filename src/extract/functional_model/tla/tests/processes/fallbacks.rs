//! What cannot be followed leaves every status possible, and breaks nothing.

use super::steps_of_tried_action;

#[test]
fn a_new_status_that_cannot_be_told_is_every_status() {
    for new_status in [
        "Label",
        "Unknown(tool)",
        r#"IF tool.id = 1 THEN "used" ELSE Label"#,
        r#""unheard_of""#,
        r#"CHOOSE state \in {"used", Label} : TRUE"#,
    ] {
        let steps: Vec<String> = steps_of_tried_action(&format!(
            r"    \E tool \in NewTools :
        tools' = (tools \ {{tool}}) \cup {{[tool EXCEPT !.state = {new_status}]}}"
        ));
        assert_eq!(steps, ["moves new -> new, used, broken"], "{new_status}");
    }
}

#[test]
fn a_member_from_a_set_that_cannot_be_followed_may_have_every_status() {
    for set in ["Unknown(NewTools)", r"NewTools \cup Unknown(3)", "Label"] {
        let steps: Vec<String> = steps_of_tried_action(&format!(
            r#"    tools' = {{[tool EXCEPT !.state = "used"] : tool \in {set}}}"#
        ));
        assert_eq!(steps, ["moves new, used, broken -> used"], "{set}");
    }
}

#[test]
fn a_condition_counts_for_a_member_from_a_set_that_cannot_be_followed() {
    let steps: Vec<String> = steps_of_tried_action(
        r#"    \E tool \in Label :
        /\ tool.state = "new"
        /\ tools' = tools \cup {[tool EXCEPT !.state = "used"]}"#,
    );
    assert_eq!(steps, ["moves new -> used"]);
}

#[test]
fn a_condition_says_nothing_of_the_next_state() {
    let steps: Vec<String> = steps_of_tried_action(
        r#"    \E place \in Nat :
        /\ toolByPlace[place].state = "new"
        /\ tools' = {[(toolByPlace[place])' EXCEPT !.state = "used"]}"#,
    );
    assert_eq!(steps, ["moves new, used, broken -> used"]);
}

#[test]
fn a_definition_that_names_itself_ends() {
    let steps: Vec<String> = steps_of_tried_action(
        r"    LET again[count \in Nat] == IF count = 0 THEN tools ELSE again[count - 1]
    IN  tools' = again[3]",
    );
    assert_eq!(steps, Vec::<String>::new());
}

#[test]
fn a_body_that_is_not_read_has_no_step() {
    let steps: Vec<String> = steps_of_tried_action(r"    tools' = ) (");
    assert_eq!(steps, Vec::<String>::new());
}
