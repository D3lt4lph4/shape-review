//! Tests of the actions written in steps, of what covers their guards and of what must happen sooner or
//! later, on a desk that sells tickets (`fixtures/desk/`).

use super::{cover, element, faults, ids_starting_with, linked_from, model_of, node};
use crate::extract::functional_model::FunctionalModel;
use crate::model::{
    Action, Assumption, CodeReference, Cover, Eventually, Guard, GuardRealisation, LinkKind,
    ModelFaultKind, Node, TestReference,
};

const DESK_FILES: [(&str, &str); 10] = [
    ("Desk.tla", include_str!("../fixtures/desk/Desk.tla")),
    (
        "actions/Actions.tla",
        include_str!("../fixtures/desk/actions/Actions.tla"),
    ),
    (
        "actions/ActionsOnDesk.tla",
        include_str!("../fixtures/desk/actions/ActionsOnDesk.tla"),
    ),
    (
        "actions/ActionsOnTickets.tla",
        include_str!("../fixtures/desk/actions/ActionsOnTickets.tla"),
    ),
    (
        "actions_in_steps/OpenInSteps.tla",
        include_str!("../fixtures/desk/actions_in_steps/OpenInSteps.tla"),
    ),
    (
        "actions_in_steps/SellInSteps.tla",
        include_str!("../fixtures/desk/actions_in_steps/SellInSteps.tla"),
    ),
    (
        "actions_in_steps/TakeBackInSteps.tla",
        include_str!("../fixtures/desk/actions_in_steps/TakeBackInSteps.tla"),
    ),
    (
        "invariants/WhatEventuallyHappens.tla",
        include_str!("../fixtures/desk/invariants/WhatEventuallyHappens.tla"),
    ),
    (
        "runs/SmallWorldOfOpenInSteps.tla",
        include_str!("../fixtures/desk/runs/SmallWorldOfOpenInSteps.tla"),
    ),
    (
        "state/Variables.tla",
        include_str!("../fixtures/desk/state/Variables.tla"),
    ),
];
const DESK_RUNS: [(&str, &str); 2] = [
    (
        "runs/OpenInSteps_desk_is_closed.cfg",
        include_str!("../fixtures/desk/runs/OpenInSteps_desk_is_closed.cfg"),
    ),
    (
        "runs/OpenInSteps_nobody_closes.cfg",
        include_str!("../fixtures/desk/runs/OpenInSteps_nobody_closes.cfg"),
    ),
];

fn desk() -> FunctionalModel {
    model_of(&DESK_FILES, &DESK_RUNS)
}

/// The desk where `written` is replaced in one of its files.
fn desk_after_replacing(path: &str, written: &str, replacement: &str) -> FunctionalModel {
    let changed_text: String = DESK_FILES
        .iter()
        .find(|(file_path, _)| *file_path == path)
        .map(|(_, text)| text.replace(written, replacement))
        .expect("a file of the desk");
    let changed_files: Vec<(&str, &str)> = DESK_FILES
        .iter()
        .map(|(file_path, text)| {
            let is_changed: bool = *file_path == path;
            (
                *file_path,
                if is_changed {
                    changed_text.as_str()
                } else {
                    *text
                },
            )
        })
        .collect();
    assert_ne!(changed_files, DESK_FILES, "{path} holds {written}");
    model_of(&changed_files, &DESK_RUNS)
}

fn action<'m>(model: &'m FunctionalModel, id: &str) -> &'m Action {
    let Node::Action(action) = node(model, id) else {
        panic!("{id} is an action");
    };
    action
}

fn only_guard<'m>(model: &'m FunctionalModel, action_id: &str) -> &'m Guard {
    let in_steps = action(model, action_id).in_steps.as_ref();
    let guards: &[Guard] = &in_steps.expect("written in steps").guards;
    assert_eq!(guards.len(), 1, "{action_id} has one guard");
    &guards[0]
}

fn assumption<'m>(model: &'m FunctionalModel, id: &str) -> &'m Assumption {
    let Node::Assumption(assumption) = node(model, id) else {
        panic!("{id} is an assumption");
    };
    assumption
}

fn desk_is_closed(model: &FunctionalModel) -> &Eventually {
    let Node::Eventually(eventually) = node(model, "eventually:WhatEventuallyHappens/DeskIsClosed")
    else {
        panic!("what must happen sooner or later");
    };
    eventually
}

fn written_code(code: &[CodeReference]) -> Vec<&str> {
    code.iter()
        .map(|reference| reference.reference.as_str())
        .collect()
}

fn written_tests(tests: &[TestReference]) -> Vec<&str> {
    tests
        .iter()
        .map(|reference| reference.reference.as_str())
        .collect()
}

#[test]
fn an_action_says_the_area_its_file_is_named_after() {
    let model: FunctionalModel = desk();
    let area = |id: &str| action(&model, id).area.clone();
    assert_eq!(area("action:ActionsOnDesk/Open").as_deref(), Some("Desk"));
    assert_eq!(
        area("action:ActionsOnTickets/Sell").as_deref(),
        Some("Tickets")
    );
}

#[test]
fn a_module_of_steps_is_no_second_model() {
    let model: FunctionalModel = desk();
    assert_eq!(ids_starting_with(&model, "model:"), ["model:Desk"]);
    assert_eq!(
        ids_starting_with(&model, "variable:"),
        [
            "variable:Variables/deskIsOpen",
            "variable:Variables/soldTickets"
        ]
    );
    let of_steps = |id: &&str| id.contains("InSteps/");
    let ids: Vec<&str> = ids_starting_with(&model, "");
    assert!(!ids.iter().any(of_steps), "{ids:?}");
}

#[test]
fn a_guard_with_code_has_its_own_mechanism() {
    let model: FunctionalModel = desk();
    let guard: &Guard = only_guard(&model, "action:ActionsOnDesk/Open");
    assert_eq!(guard.name, "OpenIsAllowed");
    assert_eq!(guard.sentence, "The desk is still shut.");
    assert_eq!(guard.definition, "~deskIsOpen");
    assert_eq!(guard.realisation, GuardRealisation::OwnMechanism);
    assert_eq!(
        written_code(&guard.code),
        [
            "migrations/0001_desk.sql::desk_one_open",
            "src/desk.rs::open"
        ]
    );
    assert_eq!(
        written_tests(&guard.tested_by),
        ["tests/desk.rs::of_two_clerks_one_opens_the_desk"]
    );
    assert_eq!(guard.covered_by, None);
}

#[test]
fn a_guard_is_covered_by_an_assumption_that_the_code_enforces() {
    let model: FunctionalModel = desk();
    let guard: &Guard = only_guard(&model, "action:ActionsOnTickets/Sell");
    assert_eq!(guard.realisation, GuardRealisation::CoveredByAssumption);
    let covered_by = guard.covered_by.as_ref().expect("an assumption");
    assert_eq!(
        covered_by.assumption_id,
        "assumption:Variables/OnlyOneClerkWorks"
    );
    // The reason goes on on the next line.
    assert_eq!(
        covered_by.reason,
        "The clerk who sells is the one who closes."
    );
}

#[test]
fn an_assumption_without_code_covers_nothing() {
    let model: FunctionalModel = desk();
    let guard: &Guard = only_guard(&model, "action:ActionsOnTickets/TakeBack");
    assert_eq!(guard.realisation, GuardRealisation::Nothing);
    assert!(guard.covered_by.is_some());
}

#[test]
fn a_guard_with_neither_code_nor_assumption_is_held_by_nothing() {
    let model: FunctionalModel = desk_after_replacing(
        "actions_in_steps/TakeBackInSteps.tla",
        "\\* @covered_by PrinterPrintsOnce Only a ticket printed twice comes back twice.\n",
        "",
    );
    let guard: &Guard = only_guard(&model, "action:ActionsOnTickets/TakeBack");
    assert_eq!(guard.realisation, GuardRealisation::Nothing);
    assert_eq!(guard.covered_by, None);
}

#[test]
fn an_action_in_one_step_says_why() {
    let model: FunctionalModel = desk();
    let close: &Action = action(&model, "action:ActionsOnDesk/Close");
    assert_eq!(
        close.one_step_reason.as_deref(),
        Some("Nobody else closes the desk, so it stays open until then.")
    );
    assert_eq!(close.in_steps, None);
}

#[test]
fn an_assumption_has_its_name_its_code_and_its_tests() {
    let model: FunctionalModel = desk();
    let one_clerk: &Assumption = assumption(&model, "assumption:Variables/OnlyOneClerkWorks");
    assert_eq!(one_clerk.name.as_deref(), Some("OnlyOneClerkWorks"));
    assert_eq!(one_clerk.sentence, "Only one clerk works at the desk.");
    assert_eq!(
        written_code(&one_clerk.code),
        ["src/clerk_lock.rs::ClerkLock"]
    );
    assert_eq!(
        written_tests(&one_clerk.tested_by),
        ["tests/clerk_lock.rs::a_second_clerk_is_refused"]
    );
}

#[test]
fn an_assumption_without_a_name_is_told_by_its_sentence() {
    let model: FunctionalModel = desk();
    let clock: &Assumption = assumption(
        &model,
        "assumption:Variables/The clock does not go backwards.",
    );
    assert_eq!(clock.name, None);
    assert_eq!(clock.code, []);
}

#[test]
fn what_must_happen_sooner_or_later_is_no_invariant() {
    let model: FunctionalModel = desk();
    assert_eq!(
        ids_starting_with(&model, "eventually:"),
        ["eventually:WhatEventuallyHappens/DeskIsClosed"]
    );
    assert_eq!(
        ids_starting_with(&model, "invariant:"),
        ["invariant:WhatEventuallyHappens/TicketsAreCounted"]
    );
    assert_eq!(
        linked_from(
            &model,
            "eventually:WhatEventuallyHappens/DeskIsClosed",
            LinkKind::Reads
        ),
        ["variable:Variables/deskIsOpen"]
    );
}

#[test]
fn what_must_happen_says_the_run_that_keeps_it_and_the_one_that_breaks_it() {
    let model: FunctionalModel = desk();
    let desk_is_closed: &Eventually = desk_is_closed(&model);
    assert_eq!(desk_is_closed.element.cover, Some(Cover::Checked));
    assert_eq!(
        desk_is_closed.kept_by_runs,
        ["model/tla/runs/OpenInSteps_desk_is_closed.cfg"]
    );
    assert_eq!(
        desk_is_closed.broken_by_runs,
        ["model/tla/runs/OpenInSteps_nobody_closes.cfg"]
    );
}

#[test]
fn what_must_happen_without_a_run_that_keeps_it_is_only_tested() {
    let model: FunctionalModel = model_of(&DESK_FILES, &DESK_RUNS[1..]);
    assert_eq!(desk_is_closed(&model).element.cover, Some(Cover::Tested));
}

#[test]
fn a_run_of_the_steps_checks_nothing_else_of_the_model() {
    let model: FunctionalModel = desk();
    for id in [
        "invariant:WhatEventuallyHappens/TicketsAreCounted",
        "action:ActionsOnDesk/Close",
        "variable:Variables/deskIsOpen",
    ] {
        assert_eq!(cover(&model, id), Some(Cover::Declared), "{id}");
    }
}

#[test]
fn a_model_with_its_actions_in_steps_has_no_fault_but_the_code_that_is_not_there() {
    // No repository is behind the fixture: every file named is missing.
    assert_eq!(
        desk()
            .faults
            .iter()
            .map(|fault| fault.text.as_str())
            .collect::<Vec<&str>>(),
        ["EveryCallerLooks: no file tests/desk.rs"]
    );
}

#[test]
fn a_module_of_steps_that_is_not_named_after_an_action_is_reported() {
    let model: FunctionalModel = desk_after_replacing(
        "actions_in_steps/SellInSteps.tla",
        "MODULE SellInSteps",
        "MODULE SellTwiceInSteps",
    );
    assert_eq!(
        faults(&model, ModelFaultKind::StepsWithoutAction),
        ["actions_in_steps/SellInSteps.tla:1 SellTwiceInSteps is not named <Action>InSteps after an action: its guards are not shown"]
    );
    assert_eq!(
        action(&model, "action:ActionsOnTickets/Sell").in_steps,
        None
    );
}

#[test]
fn a_module_of_steps_without_a_guard_is_reported() {
    let model: FunctionalModel =
        desk_after_replacing("actions_in_steps/OpenInSteps.tla", "\\* @guard\n", "");
    assert_eq!(
        faults(&model, ModelFaultKind::StepsWithoutGuard),
        ["actions_in_steps/OpenInSteps.tla:1 OpenInSteps marks no definition @guard"]
    );
}

#[test]
fn a_covering_name_that_no_assumption_has_is_reported_and_covers_nothing() {
    let model: FunctionalModel = desk_after_replacing(
        "actions_in_steps/SellInSteps.tla",
        "OnlyOneClerkWorks",
        "NobodyWorks",
    );
    assert_eq!(
        faults(&model, ModelFaultKind::WrongNameInMark),
        ["actions_in_steps/SellInSteps.tla:15 @covered_by names NobodyWorks, which is the name of no assumption"]
    );
    let guard: &Guard = only_guard(&model, "action:ActionsOnTickets/Sell");
    assert_eq!(guard.realisation, GuardRealisation::Nothing);
}

#[test]
fn a_covering_assumption_beside_code_is_reported() {
    let model: FunctionalModel = desk_after_replacing(
        "actions_in_steps/SellInSteps.tla",
        "\\* @guard\n",
        "\\* @guard\n\\* @code src/desk.rs::sell\n",
    );
    assert_eq!(
        faults(&model, ModelFaultKind::MisplacedMark),
        ["actions_in_steps/SellInSteps.tla:16 @covered_by does not fit SellIsAllowed, in a module of steps"]
    );
}

#[test]
fn a_reason_for_one_step_beside_the_steps_is_reported() {
    let model: FunctionalModel = desk_after_replacing(
        "actions/ActionsOnTickets.tla",
        "\\* The clerk sells a ticket.\n",
        "\\* The clerk sells a ticket.\n\\* @one_step Nobody else sells.\n",
    );
    assert_eq!(
        faults(&model, ModelFaultKind::MisplacedMark),
        ["actions/ActionsOnTickets.tla:6 @one_step says why Sell is not written in steps, and SellInSteps writes it"]
    );
}

#[test]
fn the_marks_of_the_steps_do_not_fit_the_model() {
    let model: FunctionalModel = desk_after_replacing(
        "invariants/WhatEventuallyHappens.tla",
        "TicketsAreCounted ==",
        "\\* @guard\n\\* @one_step It is one.\nTicketsAreCounted ==",
    );
    assert_eq!(
        faults(&model, ModelFaultKind::MisplacedMark),
        [
            "invariants/WhatEventuallyHappens.tla:11 @guard does not fit TicketsAreCounted, which is an invariant",
            "invariants/WhatEventuallyHappens.tla:12 @one_step does not fit TicketsAreCounted, which is an invariant",
        ]
    );
}

#[test]
fn what_must_happen_without_a_sign_that_says_so_is_reported() {
    let model: FunctionalModel = desk_after_replacing(
        "invariants/WhatEventuallyHappens.tla",
        "deskIsOpen ~> ~deskIsOpen",
        "deskIsOpen",
    );
    assert_eq!(
        faults(&model, ModelFaultKind::MisplacedMark),
        ["invariants/WhatEventuallyHappens.tla:6 @eventually does not fit DeskIsClosed, which has neither `~>` nor `<>`"]
    );
}

#[test]
fn a_mark_that_is_not_written_as_it_must_be_is_reported() {
    for (path, written, replacement, expected_text) in [
        (
            "state/Variables.tla",
            "@assumption PrinterPrintsOnce",
            "@assumption Printer prints",
            "what follows @assumption is a name, one word",
        ),
        (
            "actions_in_steps/TakeBackInSteps.tla",
            " Only a ticket printed twice comes back twice.",
            "",
            "@covered_by is not followed by a name and a reason",
        ),
        (
            "state/Variables.tla",
            "@code src/clerk_lock.rs::ClerkLock",
            "@cdoe src/clerk_lock.rs::ClerkLock",
            "the mark @cdoe does not exist",
        ),
        (
            "actions_in_steps/OpenInSteps.tla",
            "@guard",
            "@gaurd",
            "the mark @gaurd does not exist",
        ),
    ] {
        let model: FunctionalModel = desk_after_replacing(path, written, replacement);
        let texts: Vec<String> = faults(&model, ModelFaultKind::UnknownMark);
        assert_eq!(texts.len(), 1, "{texts:?}");
        assert!(texts[0].ends_with(expected_text), "{texts:?}");
    }
}

#[test]
fn a_mark_that_says_nothing_of_an_assumption_is_reported() {
    let model: FunctionalModel = desk_after_replacing(
        "state/Variables.tla",
        "@assumption PrinterPrintsOnce\n",
        "@assumption PrinterPrintsOnce\n\\* @guard\n",
    );
    assert_eq!(
        faults(&model, ModelFaultKind::MisplacedMark),
        ["state/Variables.tla:18 @guard says nothing of an assumption"]
    );
    assert_eq!(
        element(&model, "variable:Variables/deskIsOpen").sentence,
        "Whether the desk is open."
    );
}
