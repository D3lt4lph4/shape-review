//! Tests of the rules of the model file format, on the text of a file alone.

use super::declaration::ModelFileDeclaration;
use super::parse;

/// A till that keeps an amount: one element of each kind.
const TILL: &str = r#"
format = 1

[[model]]
name = "till"
sentence = "A till that keeps an amount."

[[variable]]
model = "till"
name = "amount"
sentence = "What is in the till."
code = ["src/till.rs::Till"]

[[action]]
model = "till"
name = "pay in"
sentence = "A customer pays."
precondition = "The payment is above zero."
changes = ["amount"]
code = ["src/till.rs::pay_in"]

[[state_function]]
model = "till"
name = "balance"
sentence = "The amount, less the float."
reads = ["amount"]
code = ["src/till.rs::balance"]

[[invariant]]
model = "till"
name = "never negative"
sentence = "The balance is never below zero."
built_from = ["balance"]
kept_by = ["pay in"]
stated_by = ["tests/till.rs::the_balance_is_never_negative"]
tla = "model/tla/Till.tla::NeverNegative"

[[assumption]]
model = "till"
sentence = "Nobody takes money without saying so."
"#;

/// The reasons for refusing the till's file once `written` is replaced by `replacement`.
fn reasons_after_replacing(written: &str, replacement: &str) -> Vec<String> {
    assert!(TILL.contains(written), "the till's file holds {written}");
    parse(&TILL.replace(written, replacement)).expect_err("the file is refused")
}

#[test]
fn a_file_that_follows_the_format_is_accepted() {
    let declaration: ModelFileDeclaration = parse(TILL).expect("the file is accepted");
    assert_eq!(declaration.models.len(), 1);
    assert_eq!(declaration.named_elements().len(), 4);
    assert_eq!(declaration.assumptions.len(), 1);
}

#[test]
fn the_precondition_the_tests_and_the_tla_operator_may_be_absent() {
    let text: String = TILL
        .lines()
        .filter(|line| {
            !["precondition", "stated_by", "tla ="]
                .iter()
                .any(|key| line.starts_with(key))
        })
        .collect::<Vec<&str>>()
        .join("\n");
    let declaration: ModelFileDeclaration = parse(&text).expect("the file is accepted");
    assert_eq!(declaration.actions[0].precondition, None);
    assert!(declaration.invariants[0].stated_by.is_empty());
    assert_eq!(declaration.invariants[0].tla, None);
}

#[test]
fn another_format_is_refused() {
    assert_eq!(
        reasons_after_replacing("format = 1", "format = 2"),
        ["`format` is 2, and only 1 is known"]
    );
}

#[test]
fn a_file_without_a_format_is_refused() {
    assert_eq!(
        reasons_after_replacing("format = 1", ""),
        ["`format` is missing"]
    );
}

#[test]
fn an_unknown_key_is_refused_with_its_line() {
    let reasons: Vec<String> = reasons_after_replacing("changes = [", "modifies = [");
    assert_eq!(reasons.len(), 1);
    assert!(
        reasons[0].starts_with("line 19: unknown field `modifies`"),
        "{reasons:?}"
    );
}

#[test]
fn an_unknown_table_is_refused() {
    let reasons: Vec<String> = reasons_after_replacing("[[assumption]]", "[[hypothesis]]");
    assert!(
        reasons[0].contains("unknown field `hypothesis`"),
        "{reasons:?}"
    );
}

#[test]
fn a_text_that_is_not_toml_is_refused() {
    let reasons: Vec<String> = parse("format = ").expect_err("the file is refused");
    assert!(reasons[0].starts_with("line 1: "), "{reasons:?}");
}

#[test]
fn an_element_of_a_model_that_does_not_exist_is_refused() {
    assert_eq!(
        reasons_after_replacing(
            "model = \"till\"\nsentence = \"Nobody",
            "model = \"safe\"\nsentence = \"Nobody"
        ),
        ["the assumption \"Nobody takes money without saying so.\" is in the model \"safe\", which does not exist"]
    );
}

#[test]
fn a_change_to_a_variable_that_does_not_exist_is_refused() {
    assert_eq!(
        reasons_after_replacing("changes = [\"amount\"]", "changes = [\"float\"]"),
        ["`changes` of \"pay in\" names \"float\", which does not exist"]
    );
}

#[test]
fn a_state_function_that_reads_an_action_is_refused() {
    assert_eq!(
        reasons_after_replacing("reads = [\"amount\"]", "reads = [\"pay in\"]"),
        ["`reads` of \"balance\" names \"pay in\", which is an action, not a variable"]
    );
}

#[test]
fn an_invariant_built_from_a_variable_is_refused() {
    assert_eq!(
        reasons_after_replacing("built_from = [\"balance\"]", "built_from = [\"amount\"]"),
        ["`built_from` of \"never negative\" names \"amount\", which is a variable, not a state function"]
    );
}

#[test]
fn an_invariant_kept_by_an_action_that_does_not_exist_is_refused() {
    assert_eq!(
        reasons_after_replacing("kept_by = [\"pay in\"]", "kept_by = [\"pay out\"]"),
        ["`kept_by` of \"never negative\" names \"pay out\", which does not exist"]
    );
}

#[test]
fn two_elements_of_one_model_with_the_same_name_are_refused() {
    assert_eq!(
        reasons_after_replacing("name = \"never negative\"", "name = \"balance\""),
        ["two elements of the model \"till\" are named \"balance\""]
    );
}

#[test]
fn two_models_may_each_have_an_element_of_the_same_name() {
    let second_till: String = TILL.replace("\"till\"", "\"second till\"");
    let both: String = format!("{TILL}{}", second_till.replace("format = 1", ""));
    let declaration: ModelFileDeclaration = parse(&both).expect("the file is accepted");
    assert_eq!(declaration.models.len(), 2);
}

#[test]
fn two_models_with_the_same_name_are_refused() {
    let model_again: &str = "[[model]]\nname = \"till\"\nsentence = \"Another.\"\n";
    let reasons: Vec<String> =
        parse(&format!("{TILL}{model_again}")).expect_err("the file is refused");
    assert_eq!(reasons, ["two models are named \"till\""]);
}
