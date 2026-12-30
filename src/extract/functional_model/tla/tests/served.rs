//! What a page may read (`@served`), on a desk that lends books (`fixtures/loan_desk/`).

use super::super::super::FunctionalModel;
use super::{actors_of_loan_desk, faults, loan_desk, loan_desk_of, loan_desk_with, node};
use crate::model::{ModelFaultKind, Node};

fn is_served(model: &FunctionalModel, id: &str) -> bool {
    match node(model, id) {
        Node::Variable(variable) => variable.is_served,
        Node::StateFunction(state_function) => state_function.is_served,
        _ => panic!("{id} is neither a variable nor a state function"),
    }
}

#[test]
fn a_marked_variable_or_state_function_is_served() {
    let model: FunctionalModel = loan_desk_of(&loan_desk(), &actors_of_loan_desk());
    assert_eq!(model.faults, []);
    assert!(is_served(&model, "variable:LoanDesk/loans"));
    assert!(!is_served(&model, "variable:LoanDesk/forgotten"));
    assert!(is_served(&model, "stateFunction:LoanDesk/LoanCount"));
    assert!(is_served(&model, "stateFunction:LoanDesk/LateLoans"));
    assert!(!is_served(&model, "stateFunction:LoanDesk/IsEmpty"));
}

#[test]
fn served_on_an_action_or_an_invariant_is_misplaced() {
    let model: FunctionalModel = loan_desk_with("Forget ==", "\\* @served\nForget ==");
    assert_eq!(
        faults(&model, ModelFaultKind::MisplacedMark),
        ["LoanDesk.tla:40 @served does not fit Forget, which is an action"]
    );
    let model: FunctionalModel =
        loan_desk_with("TypeOk ==", "\\* @invariant\n\\* @served\nTypeOk ==");
    assert_eq!(faults(&model, ModelFaultKind::MisplacedMark).len(), 1);
}

#[test]
fn an_address_after_served_is_reported_and_serves_nothing() {
    let model: FunctionalModel = loan_desk_with(
        "\\* @served\nLoanCount",
        "\\* @served /api/loans\nLoanCount",
    );
    assert_eq!(
        faults(&model, ModelFaultKind::UnknownMark),
        ["LoanDesk.tla:15 @served is followed by \"/api/loans\", and nothing may follow it"]
    );
    assert!(!is_served(&model, "stateFunction:LoanDesk/LoanCount"));
}
