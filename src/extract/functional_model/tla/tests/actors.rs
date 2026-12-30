//! Who does each action (`@actor`), on a desk that lends books (`fixtures/LoanDesk.tla`).

use super::super::super::FunctionalModel;
use super::{faults, loan_desk, loan_desk_with, model_of, node};
use crate::model::{Actor, ModelFaultKind, Node};

fn actors(model: &FunctionalModel, id: &str) -> Vec<Actor> {
    let Node::Action(action) = node(model, id) else {
        panic!("{id} is an action");
    };
    action.actors.clone()
}

#[test]
fn an_action_has_the_actors_of_its_marks_each_once() {
    let model: FunctionalModel = loan_desk_with(
        "\\* @actor owner\n",
        "\\* @actor owner\n\\* @actor program\n",
    );
    assert_eq!(model.faults, []);
    assert_eq!(
        actors(&model, "action:LoanDesk/Lend"),
        [Actor::Owner, Actor::Program]
    );
    assert_eq!(actors(&model, "action:LoanDesk/Forget"), [Actor::Program]);
}

#[test]
fn an_action_without_actor_is_reported_where_others_have_one() {
    let model: FunctionalModel = loan_desk_with("\\* @actor program\nForget ==", "Forget ==");
    assert_eq!(
        faults(&model, ModelFaultKind::ActionWithoutActor),
        ["LoanDesk.tla:39 Forget has no @actor saying who does it: `@actor owner` or `@actor program`"]
    );
    assert_eq!(actors(&model, "action:LoanDesk/Forget"), []);
}

#[test]
fn a_model_without_any_actor_is_asked_for_none() {
    let module: String = loan_desk()
        .replace("\\* @actor program\n", "")
        .replace("\\* @actor owner\n", "");
    let model: FunctionalModel = model_of(&[("LoanDesk.tla", &module)], &[]);
    assert_eq!(model.faults, []);
}

#[test]
fn an_unknown_actor_is_reported_once_even_alone() {
    let model: FunctionalModel = loan_desk_with(
        "\\* @actor program\nForget ==",
        "\\* @actor reader\nForget ==",
    );
    assert_eq!(
        faults(&model, ModelFaultKind::UnknownMark),
        ["LoanDesk.tla:39 @actor reader names no actor: `@actor owner` or `@actor program`"]
    );
    assert_eq!(model.faults.len(), 1);
}

#[test]
fn an_actor_on_what_is_no_action_is_misplaced() {
    let model: FunctionalModel = loan_desk_with("IsEmpty ==", "\\* @actor owner\nIsEmpty ==");
    assert_eq!(
        faults(&model, ModelFaultKind::MisplacedMark),
        ["LoanDesk.tla:19 @actor does not fit IsEmpty, which is a state function"]
    );
    assert_eq!(model.faults.len(), 1);
}
