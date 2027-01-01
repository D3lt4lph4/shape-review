//! What is served and who reads it (`@served`), on a desk that lends books (`fixtures/loan_desk/`).

use super::super::super::FunctionalModel;
use super::{actors_of_loan_desk, faults, loan_desk, loan_desk_of, loan_desk_with, node};
use crate::model::{ModelFaultKind, Node};

const LOAN_COUNT: &str = "stateFunction:LoanDesk/LoanCount";

fn is_served(model: &FunctionalModel, id: &str) -> bool {
    match node(model, id) {
        Node::Variable(variable) => variable.is_served,
        Node::StateFunction(state_function) => state_function.is_served,
        _ => panic!("{id} is neither a variable nor a state function"),
    }
}

fn reader_names(model: &FunctionalModel, id: &str) -> Vec<String> {
    match node(model, id) {
        Node::Variable(variable) => variable.reader_names.clone(),
        Node::StateFunction(state_function) => state_function.reader_names.clone(),
        _ => panic!("{id} is neither a variable nor a state function"),
    }
}

/// The desk with these comment lines above `LoanCount` in place of its `@served`, on line 15.
fn loan_desk_with_marks_of_loan_count(marks: &str) -> FunctionalModel {
    loan_desk_with(
        "\\* @served self_checkout\nLoanCount",
        &format!("{marks}\nLoanCount"),
    )
}

#[test]
fn a_marked_variable_or_state_function_is_served() {
    let model: FunctionalModel = loan_desk_of(&loan_desk(), &actors_of_loan_desk());
    assert_eq!(model.faults, []);
    assert!(is_served(&model, "variable:LoanDesk/loans"));
    assert!(!is_served(&model, "variable:LoanDesk/forgotten"));
    assert!(is_served(&model, LOAN_COUNT));
    assert!(is_served(&model, "stateFunction:LoanDesk/LateLoans"));
    assert!(!is_served(&model, "stateFunction:LoanDesk/IsEmpty"));
}

#[test]
fn what_is_served_has_its_readers_in_the_order_they_are_declared() {
    let model: FunctionalModel = loan_desk_of(&loan_desk(), &actors_of_loan_desk());
    assert_eq!(
        reader_names(&model, "variable:LoanDesk/loans"),
        ["librarian", "self_checkout"]
    );
    assert_eq!(reader_names(&model, LOAN_COUNT), ["self_checkout"]);
    assert_eq!(
        reader_names(&model, "stateFunction:LoanDesk/LateLoans"),
        ["librarian"]
    );
    assert_eq!(
        reader_names(&model, "variable:LoanDesk/forgotten"),
        [] as [&str; 0]
    );
}

#[test]
fn any_space_stands_between_two_readers() {
    let model: FunctionalModel =
        loan_desk_with_marks_of_loan_count("\\* @served\tself_checkout \t librarian");
    assert_eq!(model.faults, []);
    assert_eq!(
        reader_names(&model, LOAN_COUNT),
        ["librarian", "self_checkout"]
    );
}

#[test]
fn two_marks_on_one_element_give_the_readers_of_both() {
    let model: FunctionalModel = loan_desk_with_marks_of_loan_count(
        "\\* @served self_checkout\n\\* @served librarian self_checkout",
    );
    assert_eq!(model.faults, []);
    assert_eq!(
        reader_names(&model, LOAN_COUNT),
        ["librarian", "self_checkout"]
    );
}

#[test]
fn served_on_an_action_or_an_invariant_is_misplaced() {
    let model: FunctionalModel = loan_desk_with("Forget ==", "\\* @served librarian\nForget ==");
    assert_eq!(
        faults(&model, ModelFaultKind::MisplacedMark),
        ["LoanDesk.tla:40 @served does not fit Forget, which is an action"]
    );
    assert_eq!(model.faults.len(), 1);
    let model: FunctionalModel = loan_desk_with(
        "TypeOk ==",
        "\\* @invariant\n\\* @served librarian\nTypeOk ==",
    );
    assert_eq!(faults(&model, ModelFaultKind::MisplacedMark).len(), 1);
    assert_eq!(model.faults.len(), 1);
}

#[test]
fn served_without_a_reader_is_reported() {
    let model: FunctionalModel = loan_desk_with_marks_of_loan_count("\\* @served");
    assert_eq!(
        faults(&model, ModelFaultKind::ServedWithoutReader),
        ["LoanDesk.tla:15 LoanCount has a @served that does not say who reads it: the declared actors are librarian, self_checkout, clock"]
    );
    assert_eq!(model.faults.len(), 1);
    assert_eq!(reader_names(&model, LOAN_COUNT), [] as [&str; 0]);
}

#[test]
fn a_reader_that_is_not_declared_is_reported_and_left_out() {
    // An address and a name with a comma are no names of actors either.
    for name in ["reader", "/api/loans", "librarian,"] {
        let model: FunctionalModel =
            loan_desk_with_marks_of_loan_count(&format!("\\* @served {name} self_checkout"));
        assert_eq!(
            faults(&model, ModelFaultKind::UndeclaredActor),
            [format!("LoanDesk.tla:15 @served {name} names no declared actor: the declared actors are librarian, self_checkout, clock")]
        );
        assert_eq!(model.faults.len(), 1);
        assert_eq!(reader_names(&model, LOAN_COUNT), ["self_checkout"]);
    }
}

#[test]
fn the_program_as_a_reader_is_reported_and_left_out() {
    let model: FunctionalModel =
        loan_desk_with_marks_of_loan_count("\\* @served clock self_checkout");
    assert_eq!(
        faults(&model, ModelFaultKind::ProgramAsReader),
        ["LoanDesk.tla:15 @served names the program actor clock: the program reads its own state without a route"]
    );
    assert_eq!(model.faults.len(), 1);
    assert_eq!(reader_names(&model, LOAN_COUNT), ["self_checkout"]);
}

#[test]
fn a_reader_named_twice_by_one_mark_is_reported_once() {
    let model: FunctionalModel =
        loan_desk_with_marks_of_loan_count("\\* @served self_checkout self_checkout");
    assert_eq!(
        faults(&model, ModelFaultKind::ReaderNamedTwice),
        ["LoanDesk.tla:15 @served names the actor self_checkout 2 times"]
    );
    assert_eq!(model.faults.len(), 1);
    assert_eq!(reader_names(&model, LOAN_COUNT), ["self_checkout"]);
}

#[test]
fn a_wrong_reader_named_twice_has_each_fault_once() {
    for (name, kind) in [
        ("reader", ModelFaultKind::UndeclaredActor),
        ("clock", ModelFaultKind::ProgramAsReader),
    ] {
        let model: FunctionalModel =
            loan_desk_with_marks_of_loan_count(&format!("\\* @served {name} {name}"));
        assert_eq!(faults(&model, ModelFaultKind::ReaderNamedTwice).len(), 1);
        assert_eq!(faults(&model, kind).len(), 1);
        assert_eq!(model.faults.len(), 2);
    }
}
