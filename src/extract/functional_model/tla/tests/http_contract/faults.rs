//! What keeps a contract from being told: each fault, and those of the model that say nothing of it.

use super::{
    actors_of_reading_room, http_contract_of, http_contract_with, reading_room, replaced,
    routes_from, written_faults,
};
use crate::extract::functional_model::tla::tests::model_of;
use crate::extract::functional_model::FunctionalModel;
use crate::model::{ElementWithoutRoute, HttpContract, HttpContractFaultKind, ModelFaultKind};

/// Checks that the contract has one fault, this one.
fn assert_only_fault(http_contract: &HttpContract, kind: HttpContractFaultKind, written: &str) {
    assert_eq!(written_faults(http_contract), [written]);
    assert_eq!(http_contract.faults[0].kind, kind);
}

/// The contract of the room with `written` replaced by `replacement` in the module of the actors.
fn http_contract_with_actors(written: &str, replacement: &str) -> HttpContract {
    http_contract_of(
        &reading_room(),
        &replaced(&actors_of_reading_room(), written, replacement),
    )
}

#[test]
fn an_action_of_a_person_on_two_variables_has_no_address() {
    let http_contract: HttpContract = http_contract_with(
        "UNCHANGED <<bookLoans, visitorCount>>",
        "bookLoans' = {} /\\ UNCHANGED visitorCount",
    );
    assert_only_fault(
        &http_contract,
        HttpContractFaultKind::ActionNotOnOneVariable,
        "ReadingRoom.tla:37 ChangeHours changes 2 variables (openingHours, bookLoans): an action of a person or a service has an address when it changes one",
    );
    assert_eq!(
        routes_from(&http_contract, "action:ReadingRoom/ChangeHours"),
        []
    );
}

#[test]
fn an_action_of_a_service_on_no_variable_has_no_address() {
    assert_only_fault(
        &http_contract_with(
            "CountVisitor == visitorCount' = visitorCount + 1 /\\ UNCHANGED <<openingHours, bookLoans>>",
            "CountVisitor == UNCHANGED <<openingHours, bookLoans, visitorCount>>",
        ),
        HttpContractFaultKind::ActionNotOnOneVariable,
        "ReadingRoom.tla:48 CountVisitor changes no variable: an action of a person or a service has an address when it changes one",
    );
}

#[test]
fn an_action_of_the_program_on_two_variables_is_no_fault() {
    let module: String = reading_room().replace(
        "    /\\ bookLoans' = bookLoans \\ LateLoans\n    /\\ UNCHANGED <<openingHours, visitorCount>>",
        "    /\\ bookLoans' = bookLoans \\ LateLoans\n    /\\ visitorCount' = 0\n    /\\ UNCHANGED openingHours",
    );
    assert_ne!(module, reading_room());
    assert_eq!(
        http_contract_of(&module, &actors_of_reading_room()).faults,
        []
    );
}

#[test]
fn an_action_without_actor_is_told_once() {
    let module: String = replaced(
        &reading_room(),
        "\\* @actor clock\nForgetLateLoans",
        "ForgetLateLoans",
    );
    assert_only_fault(
        &http_contract_of(&module, &actors_of_reading_room()),
        HttpContractFaultKind::ActionWithoutActor,
        "ReadingRoom.tla:51 ForgetLateLoans has no @actor saying who does it",
    );
}

#[test]
fn an_actor_that_does_nothing_and_reads_nothing_is_a_fault_of_the_contract() {
    let module: String = replaced(&reading_room(), "@actor gate", "@actor clock");
    assert_eq!(
        http_contract_of(&module, &actors_of_reading_room()).faults,
        []
    );
    assert_only_fault(
        &http_contract_of(
            &replaced(&module, "@served librarian gate", "@served librarian"),
            &actors_of_reading_room(),
        ),
        HttpContractFaultKind::FaultOfModel(ModelFaultKind::ActorWithoutAction),
        "actors/Actors.tla:5 the actor gate does no action and reads nothing",
    );
}

#[test]
fn a_model_that_says_nothing_of_actors_has_no_contract_though_it_has_no_fault() {
    let module: String = reading_room()
        .replace("    \\* @served librarian gate\n", "")
        .replace("    \\* @served librarian\n", "")
        .replace("\\* @served librarian\n", "")
        .replace("\\* @actor librarian\n", "")
        .replace("\\* @actor clock\n", "")
        .replace("\\* @actor gate\n", "")
        .replace("EXTENDS Actors, Naturals", "EXTENDS Naturals");
    let model: FunctionalModel = model_of(&[("ReadingRoom.tla", &module)], &[]);
    assert_eq!(model.faults, []);
    let http_contract: HttpContract = model.http_contract.expect("the room is a model");
    assert_eq!(
        written_faults(&http_contract),
        [
            "ReadingRoom.tla:33 ChangeHours has no @actor saying who does it",
            "ReadingRoom.tla:36 LendBook has no @actor saying who does it",
            "ReadingRoom.tla:41 CountVisitor has no @actor saying who does it",
            "ReadingRoom.tla:44 ForgetLateLoans has no @actor saying who does it",
        ]
    );
}

#[test]
fn an_actor_that_is_not_declared_is_a_fault_of_the_contract() {
    let http_contract: HttpContract = http_contract_with(
        "\\* @actor clock\nForgetLateLoans",
        "\\* @actor cleaner\nForgetLateLoans",
    );
    assert_only_fault(
        &http_contract,
        HttpContractFaultKind::FaultOfModel(ModelFaultKind::UndeclaredActor),
        "ReadingRoom.tla:51 @actor cleaner names no declared actor: the declared actors are librarian, gate, clock",
    );
    assert!(http_contract.elements_without_route.iter().all(
        |without_route: &ElementWithoutRoute| {
            without_route.element_id != "action:ReadingRoom/ForgetLateLoans"
        }
    ));
}

#[test]
fn the_other_faults_of_the_declared_actors_are_faults_of_the_contract() {
    for (written, replacement, kind) in [
        (
            "\\* @program clock ",
            "\\* @service gate   Another one.\n\\* @program clock ",
            ModelFaultKind::ActorDeclaredTwice,
        ),
        (
            "@program clock   Lends the reserved books and drops the late loans.",
            "@program clock",
            ModelFaultKind::ActorWithoutSentence,
        ),
        (
            "\\* @program clock ",
            "\\* @person front-desk Greets.\n\\* @program clock ",
            ModelFaultKind::UnknownMark,
        ),
    ] {
        let http_contract: HttpContract = http_contract_with_actors(written, replacement);
        assert_eq!(http_contract.faults.len(), 1, "{replacement}");
        assert_eq!(
            http_contract.faults[0].kind,
            HttpContractFaultKind::FaultOfModel(kind)
        );
    }
}

#[test]
fn actors_without_the_module_that_declares_them_are_a_fault_of_the_contract() {
    let model: FunctionalModel = model_of(&[("ReadingRoom.tla", &reading_room())], &[]);
    assert_only_fault(
        &model.http_contract.expect("the room is a model"),
        HttpContractFaultKind::FaultOfModel(ModelFaultKind::NoActorsModule),
        "ReadingRoom.tla:9 @served names an actor, and there is no module model/tla/actors/Actors.tla to declare it",
    );
}

#[test]
fn a_misplaced_mark_of_the_contract_is_a_fault_of_the_contract() {
    for (written, replacement) in [
        ("ChangeHours ==", "\\* @served\nChangeHours =="),
        ("HasHours ==", "\\* @actor librarian\nHasHours =="),
        ("HasHours ==", "\\* @person reader Reads.\nHasHours =="),
        ("Next ==", "\\* @served\n\nNext =="),
    ] {
        let http_contract: HttpContract = http_contract_with(written, replacement);
        assert_eq!(http_contract.faults.len(), 1, "{replacement}");
        assert_eq!(
            http_contract.faults[0].kind,
            HttpContractFaultKind::FaultOfModel(ModelFaultKind::MisplacedMark)
        );
    }
}

#[test]
fn what_nobody_may_read_is_a_fault_and_has_no_route() {
    for (mark, kind, fault_text) in [
        (
            "@served",
            ModelFaultKind::ServedWithoutReader,
            "LateLoans has a @served that does not say who reads it: the declared actors are librarian, gate, clock",
        ),
        (
            "@served clock",
            ModelFaultKind::ProgramAsReader,
            "@served names the program actor clock: the program reads its own state without a route",
        ),
        (
            "@served /api/late",
            ModelFaultKind::UndeclaredActor,
            "@served /api/late names no declared actor: the declared actors are librarian, gate, clock",
        ),
    ] {
        let http_contract: HttpContract = http_contract_with(
            "\\* @served librarian\nLateLoans",
            &format!("\\* {mark}\nLateLoans"),
        );
        assert_only_fault(
            &http_contract,
            HttpContractFaultKind::FaultOfModel(kind),
            &format!("ReadingRoom.tla:24 {fault_text}"),
        );
        let id: &str = "stateFunction:ReadingRoom/LateLoans";
        assert_eq!(routes_from(&http_contract, id), []);
        assert!(http_contract
            .elements_without_route
            .iter()
            .all(|without_route: &ElementWithoutRoute| without_route.element_id != id));
    }
}

#[test]
fn a_reader_named_twice_is_a_fault_of_the_contract() {
    assert_only_fault(
        &http_contract_with(
            "\\* @served librarian\nLateLoans",
            "\\* @served librarian librarian\nLateLoans",
        ),
        HttpContractFaultKind::FaultOfModel(ModelFaultKind::ReaderNamedTwice),
        "ReadingRoom.tla:24 @served names the actor librarian 2 times",
    );
}

#[test]
fn a_mark_of_the_contract_in_a_module_of_no_model_is_a_fault() {
    let runs_module: &str = "---- MODULE SmallWorld ----\nEXTENDS ReadingRoom\n\n\\* @checking\n\\* @served\nFewBooks == {}\n====\n";
    let model: FunctionalModel = model_of(
        &[
            ("ReadingRoom.tla", &reading_room()),
            ("actors/Actors.tla", &actors_of_reading_room()),
            ("runs/SmallWorld.tla", runs_module),
        ],
        &[],
    );
    assert_eq!(model.faults, []);
    assert_only_fault(
        &model.http_contract.expect("the room is a model"),
        HttpContractFaultKind::MarkOutsideModels,
        "runs/SmallWorld.tla:5 @served does not fit FewBooks, which is in no model",
    );
}

#[test]
fn a_fault_of_the_model_that_says_nothing_of_the_routes_leaves_the_contract() {
    let module: String = replaced(
        &reading_room(),
        "HasHours ==",
        "\\* @computed\n\\* @one_step Nothing comes between.\nHasHours ==",
    );
    let model: FunctionalModel = model_of(
        &[
            ("ReadingRoom.tla", &module),
            ("actors/Actors.tla", &actors_of_reading_room()),
        ],
        &[],
    );
    assert_eq!(model.faults.len(), 2);
    assert_eq!(model.http_contract.expect("the room is a model").faults, []);
}
