//! The declared actors (`@person`, `@service`, `@program`) and who does each action (`@actor`), on a
//! desk that lends books (`fixtures/loan_desk/`).

use super::super::super::FunctionalModel;
use super::{actors_of_loan_desk, faults, loan_desk, loan_desk_of, loan_desk_with, model_of, node};
use crate::model::{Actor, ActorKind, ModelFaultKind, Node, TlaPlace};

const LEND: &str = "action:LoanDesk/Lend";
const FORGET: &str = "action:LoanDesk/Forget";

fn actor_names(model: &FunctionalModel, id: &str) -> Vec<String> {
    let Node::Action(action) = node(model, id) else {
        panic!("{id} is an action");
    };
    action.actor_names.clone()
}

/// The names of the declared actors.
fn declared_names(model: &FunctionalModel) -> Vec<&str> {
    model
        .actors
        .iter()
        .map(|actor: &Actor| actor.name.as_str())
        .collect()
}

/// The desk with `written` replaced by `replacement` in the module of the actors.
fn loan_desk_with_actors(written: &str, replacement: &str) -> FunctionalModel {
    let actors_module: String = actors_of_loan_desk();
    assert!(
        actors_module.contains(written),
        "the module holds {written}"
    );
    loan_desk_of(&loan_desk(), &actors_module.replace(written, replacement))
}

/// The desk without the module of the actors.
fn loan_desk_without_actors(module: &str) -> FunctionalModel {
    model_of(&[("LoanDesk.tla", module)], &[])
}

/// The module of the desk without its `@actor` marks.
fn loan_desk_without_marks() -> String {
    loan_desk()
        .replace("\\* @actor self_checkout\n", "")
        .replace("\\* @actor librarian\n", "")
        .replace("\\* @actor clock\n", "")
}

/// The module of the desk where the librarian lends nothing: what she read, the kiosk reads.
fn loan_desk_without_librarian() -> String {
    loan_desk()
        .replace("\\* @actor librarian\n", "")
        .replace(
            "@served self_checkout librarian\n",
            "@served self_checkout\n",
        )
        .replace("@served librarian\n", "@served self_checkout\n")
}

#[test]
fn the_declared_actors_have_a_kind_a_sentence_and_a_place() {
    let model: FunctionalModel = loan_desk_of(&loan_desk(), &actors_of_loan_desk());
    assert_eq!(model.faults, []);
    let actor = |name: &str, kind: ActorKind, sentence: &str, line: usize| -> Actor {
        Actor {
            name: name.to_string(),
            kind,
            sentence: sentence.to_string(),
            place: TlaPlace {
                file: "model/tla/actors/Actors.tla".to_string(),
                line,
            },
        }
    };
    assert_eq!(
        model.actors,
        [
            actor(
                "librarian",
                ActorKind::Person,
                "Lends books and sets the lending rule.",
                4
            ),
            actor(
                "self_checkout",
                ActorKind::Service,
                "The kiosk that lends a book when nobody is at the desk.",
                5
            ),
            actor("clock", ActorKind::Program, "Ends old loans each day.", 7),
        ]
    );
}

#[test]
fn an_action_has_the_actors_of_its_marks_each_once_in_the_order_they_are_declared() {
    let model: FunctionalModel = loan_desk_with(
        "\\* @actor librarian\n",
        "\\* @actor librarian\n\\* @actor librarian\n",
    );
    assert_eq!(model.faults, []);
    assert_eq!(actor_names(&model, LEND), ["librarian", "self_checkout"]);
    assert_eq!(actor_names(&model, FORGET), ["clock"]);
}

#[test]
fn a_service_can_be_the_only_actor_of_an_action() {
    let module: String = loan_desk_without_librarian();
    let actors_module: String = actors_of_loan_desk().replace(
        "\\* @person librarian   Lends books and sets the lending rule.\n",
        "",
    );
    let model: FunctionalModel = loan_desk_of(&module, &actors_module);
    assert_eq!(model.faults, []);
    assert_eq!(actor_names(&model, LEND), ["self_checkout"]);
}

#[test]
fn an_actor_that_is_not_declared_is_reported_once_with_those_that_are() {
    let model: FunctionalModel = loan_desk_with(
        "\\* @actor clock\nForget ==",
        "\\* @actor clock\n\\* @actor reader\nForget ==",
    );
    assert_eq!(
        faults(&model, ModelFaultKind::UndeclaredActor),
        ["LoanDesk.tla:40 @actor reader names no declared actor: the declared actors are librarian, self_checkout, clock"]
    );
    assert_eq!(model.faults.len(), 1);
    assert_eq!(actor_names(&model, FORGET), ["clock"]);
}

#[test]
fn a_declared_actor_that_no_mark_names_is_reported() {
    let model: FunctionalModel =
        loan_desk_of(&loan_desk_without_librarian(), &actors_of_loan_desk());
    assert_eq!(
        faults(&model, ModelFaultKind::ActorWithoutAction),
        ["actors/Actors.tla:4 the actor librarian does no action and reads nothing"]
    );
    assert_eq!(model.faults.len(), 1);
}

#[test]
fn an_actor_that_only_reads_is_no_fault() {
    let model: FunctionalModel = loan_desk_with("\\* @actor librarian\n", "");
    assert_eq!(model.faults, []);
}

#[test]
fn an_actor_declared_twice_is_reported_and_the_first_is_kept() {
    let model: FunctionalModel = loan_desk_with_actors(
        "\\* @program clock ",
        "\\* @service librarian   Another one.\n\\* @program clock ",
    );
    assert_eq!(
        faults(&model, ModelFaultKind::ActorDeclaredTwice),
        ["actors/Actors.tla:7 the actor librarian is declared twice; the first one is kept"]
    );
    assert_eq!(model.faults.len(), 1);
    assert_eq!(
        declared_names(&model),
        ["librarian", "self_checkout", "clock"]
    );
    assert_eq!(model.actors[0].kind, ActorKind::Person);
}

#[test]
fn an_actor_without_a_sentence_is_reported_and_stays_declared() {
    let model: FunctionalModel = loan_desk_with_actors(
        "@program clock   Ends old loans each day.",
        "@program clock",
    );
    assert_eq!(
        faults(&model, ModelFaultKind::ActorWithoutSentence),
        ["actors/Actors.tla:7 the actor clock is declared without a sentence saying what it is"]
    );
    assert_eq!(model.faults.len(), 1);
    assert_eq!(actor_names(&model, FORGET), ["clock"]);
}

#[test]
fn a_declaration_without_the_name_of_an_actor_is_reported() {
    let without_name: FunctionalModel =
        loan_desk_with_actors("\\* @program clock ", "\\* @person\n\\* @program clock ");
    let with_dash: FunctionalModel = loan_desk_with_actors(
        "\\* @program clock ",
        "\\* @person front-desk Greets.\n\\* @program clock ",
    );
    for model in [without_name, with_dash] {
        assert_eq!(
            faults(&model, ModelFaultKind::UnknownMark),
            ["actors/Actors.tla:7 @person is not followed by the name of an actor, one word of letters, digits and _"]
        );
        assert_eq!(model.faults.len(), 1);
    }
}

#[test]
fn an_action_without_actor_is_reported_where_actors_are_declared() {
    let model: FunctionalModel = loan_desk_of(&loan_desk_without_marks(), &actors_of_loan_desk());
    assert_eq!(
        faults(&model, ModelFaultKind::ActionWithoutActor),
        [
            "LoanDesk.tla:32 Lend has no @actor saying who does it: the declared actors are librarian, self_checkout, clock",
            "LoanDesk.tla:37 Forget has no @actor saying who does it: the declared actors are librarian, self_checkout, clock",
        ]
    );
    assert_eq!(actor_names(&model, FORGET), [] as [&str; 0]);
}

#[test]
fn an_action_without_actor_is_reported_where_another_has_one() {
    let module: String = loan_desk().replace("\\* @actor clock\n", "");
    let model: FunctionalModel = loan_desk_without_actors(&module);
    assert_eq!(
        faults(&model, ModelFaultKind::ActionWithoutActor),
        ["LoanDesk.tla:39 Forget has no @actor saying who does it"]
    );
}

#[test]
fn actors_without_the_module_that_declares_them_are_reported_once() {
    let model: FunctionalModel = loan_desk_without_actors(&loan_desk());
    assert_eq!(
        faults(&model, ModelFaultKind::NoActorsModule),
        ["LoanDesk.tla:7 @served names an actor, and there is no module model/tla/actors/Actors.tla to declare it"]
    );
    assert_eq!(model.faults.len(), 1);
    assert_eq!(model.actors, []);
    assert_eq!(actor_names(&model, LEND), [] as [&str; 0]);
}

#[test]
fn an_actor_declared_outside_the_module_of_the_actors_is_misplaced() {
    for mark in ["@person", "@service", "@program"] {
        let model: FunctionalModel = loan_desk_with(
            "\\* @actor clock\nForget ==",
            &format!("\\* {mark} reader Reads books.\n\\* @actor clock\nForget =="),
        );
        assert_eq!(
            faults(&model, ModelFaultKind::MisplacedMark),
            [format!(
                "LoanDesk.tla:39 {mark} declares an actor, which only model/tla/actors/Actors.tla does"
            )]
        );
        assert_eq!(model.faults.len(), 1);
        assert_eq!(model.actors.len(), 3);
        let Node::Action(action) = node(&model, FORGET) else {
            panic!("an action");
        };
        assert_eq!(action.element.sentence, "Every loan is dropped.");
    }
}

#[test]
fn a_model_without_any_actor_is_asked_for_none() {
    let module: String = loan_desk_without_marks()
        .replace("    \\* @served self_checkout librarian\n", "")
        .replace("\\* @served self_checkout\n", "")
        .replace("\\* @served librarian\n", "");
    let model: FunctionalModel = loan_desk_without_actors(&module);
    assert_eq!(model.faults, []);
    assert_eq!(model.actors, []);
}

#[test]
fn an_actor_on_what_is_no_action_is_misplaced() {
    let model: FunctionalModel = loan_desk_with("IsEmpty ==", "\\* @actor librarian\nIsEmpty ==");
    assert_eq!(
        faults(&model, ModelFaultKind::MisplacedMark),
        ["LoanDesk.tla:19 @actor does not fit IsEmpty, which is a state function"]
    );
    assert_eq!(model.faults.len(), 1);
}
