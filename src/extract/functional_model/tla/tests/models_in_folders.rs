//! Tests of a model written in one folder for each kind of thing, with the runs of TLC beside it.

use super::{
    cover, element, faults, ids_starting_with, linked_from, model_of, node, parts_held_by_variable,
};
use crate::extract::functional_model::FunctionalModel;
use crate::model::{
    Cover, HeldPart, LinkKind, ModelFaultKind, ModelSection, Node, Part, PartField, PartReference,
};

/// The modules of the kiosk, in the order git gives them.
const KIOSK_FILES: [(&str, &str); 9] = [
    ("Kiosk.tla", include_str!("../fixtures/kiosk/Kiosk.tla")),
    (
        "actions/Actions.tla",
        include_str!("../fixtures/kiosk/actions/Actions.tla"),
    ),
    (
        "computed/WantedNewspapers.tla",
        include_str!("../fixtures/kiosk/computed/WantedNewspapers.tla"),
    ),
    (
        "computed/Wishes.tla",
        include_str!("../fixtures/kiosk/computed/Wishes.tla"),
    ),
    (
        "invariants/InvariantsOfStock.tla",
        include_str!("../fixtures/kiosk/invariants/InvariantsOfStock.tla"),
    ),
    (
        "runs/AnswersOfWishes.tla",
        include_str!("../fixtures/kiosk/runs/AnswersOfWishes.tla"),
    ),
    (
        "runs/SmallWorld.tla",
        include_str!("../fixtures/kiosk/runs/SmallWorld.tla"),
    ),
    (
        "state/PartsOfKiosk.tla",
        include_str!("../fixtures/kiosk/state/PartsOfKiosk.tla"),
    ),
    (
        "state/Variables.tla",
        include_str!("../fixtures/kiosk/state/Variables.tla"),
    ),
];
const SMALL_WORLD_INDEX: usize = 6;
const KIOSK_RUNS: [(&str, &str); 2] = [
    (
        "runs/AnswersOfWishes_two_titles.cfg",
        include_str!("../fixtures/kiosk/runs/AnswersOfWishes_two_titles.cfg"),
    ),
    (
        "runs/Kiosk_sales.cfg",
        include_str!("../fixtures/kiosk/runs/Kiosk_sales.cfg"),
    ),
];

fn kiosk() -> FunctionalModel {
    model_of(&KIOSK_FILES, &KIOSK_RUNS)
}

/// The kiosk with another module that TLC starts on.
fn kiosk_with_small_world(small_world: &str) -> FunctionalModel {
    let mut module_files: [(&str, &str); 9] = KIOSK_FILES;
    module_files[SMALL_WORLD_INDEX].1 = small_world;
    model_of(&module_files, &KIOSK_RUNS)
}

fn section(folder: Option<&str>, file: &str) -> Option<ModelSection> {
    Some(ModelSection {
        folder: folder.map(str::to_string),
        file: file.to_string(),
    })
}

#[test]
fn only_the_module_beside_the_folders_is_a_model() {
    assert_eq!(ids_starting_with(&kiosk(), "model:"), ["model:Kiosk"]);
}

#[test]
fn a_model_split_into_folders_has_no_fault() {
    assert_eq!(kiosk().faults, []);
}

#[test]
fn every_element_belongs_to_the_model_that_reaches_its_folder() {
    let model: FunctionalModel = kiosk();
    for id in [
        "variable:Variables/stock",
        "part:PartsOfKiosk/Newspaper",
        "stateFunction:Wishes/IsWantedBy",
        "action:Actions/Sell",
        "invariant:InvariantsOfStock/TypeOk",
    ] {
        assert_eq!(element(&model, id).models, ["model:Kiosk"], "{id}");
    }
    let assumptions: Vec<&str> = ids_starting_with(&model, "assumption:");
    assert_eq!(
        assumptions,
        ["assumption:Variables/Nobody leaves the queue without a newspaper."]
    );
}

#[test]
fn the_section_of_an_element_is_its_folder_and_its_file() {
    let model: FunctionalModel = kiosk();
    assert_eq!(
        element(&model, "stateFunction:Wishes/IsWantedBy").section,
        section(Some("computed"), "Wishes")
    );
    let Node::Assumption(assumption) = node(
        &model,
        "assumption:Variables/Nobody leaves the queue without a newspaper.",
    ) else {
        panic!("an assumption");
    };
    assert_eq!(assumption.section, section(Some("state"), "Variables"));
}

#[test]
fn an_element_beside_the_folders_has_a_section_without_folder() {
    let model: FunctionalModel = super::till();
    assert_eq!(
        element(&model, "variable:Till/amount").section,
        section(None, "Till")
    );
}

#[test]
fn an_element_says_the_path_of_its_file_with_the_folder() {
    let model: FunctionalModel = kiosk();
    let place: Option<&str> = element(&model, "part:PartsOfKiosk/Shelf")
        .place
        .as_ref()
        .map(|place| place.file.as_str());
    assert_eq!(place, Some("model/tla/state/PartsOfKiosk.tla"));
}

#[test]
fn nothing_of_the_runs_is_in_the_model() {
    let model: FunctionalModel = kiosk();
    for name in [
        "SmallWorld",
        "AnswersOfWishes",
        "TriedTexts",
        "SpecOfSales",
        "EveryAnswerIsFound",
        "WrittenCustomers",
    ] {
        assert!(
            !model.nodes.iter().any(|node| node.name() == name),
            "{name}"
        );
    }
}

#[test]
fn a_definition_of_the_runs_without_its_mark_is_reported_and_not_shown() {
    let small_world: String = KIOSK_FILES[SMALL_WORLD_INDEX]
        .1
        .replace("\\* @checking\nTriedTexts", "TriedTexts");
    let model: FunctionalModel = kiosk_with_small_world(&small_world);
    assert_eq!(
        faults(&model, ModelFaultKind::NoModel),
        ["runs/SmallWorld.tla:1 SmallWorld is in the folder of the runs, which is in no model: what it defines without @checking (1) is not shown"]
    );
    assert!(!model.nodes.iter().any(|node| node.name() == "TriedTexts"));
}

#[test]
fn the_alternatives_of_a_next_in_another_module_are_the_actions() {
    let model: FunctionalModel = kiosk();
    assert_eq!(
        ids_starting_with(&model, "action:"),
        ["action:Actions/Sell", "action:Actions/Deliver"]
    );
    assert_eq!(
        linked_from(&model, "action:Actions/Deliver", LinkKind::Changes),
        ["variable:Variables/stock"]
    );
}

#[test]
fn a_run_checks_the_model_its_file_is_named_after() {
    let model: FunctionalModel = kiosk();
    for id in [
        "invariant:InvariantsOfStock/TypeOk",
        "variable:Variables/stock",
        "part:PartsOfKiosk/Newspaper",
    ] {
        assert_eq!(cover(&model, id), Some(Cover::Checked), "{id}");
    }
    assert_eq!(
        cover(&model, "invariant:InvariantsOfStock/NewspapersLieOnShelves"),
        Some(Cover::Tested)
    );
}

#[test]
fn a_run_may_name_what_the_module_tlc_starts_on_defines() {
    let model: FunctionalModel = kiosk();
    // Through `EveryAnswerIsFound`, which names it.
    assert_eq!(
        cover(&model, "stateFunction:WantedNewspapers/WantedNewspapers"),
        Some(Cover::Checked)
    );
    // Through `SpecOfSales`, which takes only one of the two actions.
    assert_eq!(cover(&model, "action:Actions/Sell"), Some(Cover::Checked));
    assert_eq!(
        cover(&model, "action:Actions/Deliver"),
        Some(Cover::Declared)
    );
}

#[test]
fn a_reference_is_read_from_an_invariant_in_another_folder_than_the_parts() {
    let model: FunctionalModel = kiosk();
    let Node::Part(Part { fields, .. }) = node(&model, "part:PartsOfKiosk/Newspaper") else {
        panic!("a part");
    };
    let shelf_label: &PartField = &fields[1];
    let targets: Vec<(&str, &str)> = shelf_label
        .references
        .iter()
        .map(|reference: &PartReference| {
            (reference.part_id.as_str(), reference.invariant_id.as_str())
        })
        .collect();
    assert_eq!(
        targets,
        [(
            "part:PartsOfKiosk/Shelf",
            "invariant:InvariantsOfStock/NewspapersLieOnShelves"
        )]
    );
}

#[test]
fn a_variable_holds_the_part_that_an_invariant_in_another_folder_says() {
    let model: FunctionalModel = kiosk();
    let held_part_ids: Vec<&str> = parts_held_by_variable(&model, "variable:Variables/queue")
        .iter()
        .map(|held_part: &HeldPart| held_part.part_id.as_str())
        .collect();
    assert_eq!(held_part_ids, ["part:PartsOfKiosk/Queue"]);
}

#[test]
fn a_match_is_followed_through_a_call_to_another_module() {
    let model: FunctionalModel = kiosk();
    assert_eq!(model.matches.len(), 1);
    let field_names: [&str; 2] = [
        model.matches[0].ends[0].field_name.as_str(),
        model.matches[0].ends[1].field_name.as_str(),
    ];
    assert_eq!(field_names, ["title", "wantedTitles"]);
    let comparison = &model.matches[0].comparisons[0];
    assert_eq!(comparison.definition_name, "IsWantedBy");
    assert_eq!(comparison.place.file, "model/tla/computed/Wishes.tla");
    assert_eq!(
        comparison.outermost_state_function_ids,
        ["stateFunction:WantedNewspapers/WantedNewspapers"]
    );
    assert_eq!(model.unfollowed_comparisons, []);
}

#[test]
fn two_modules_of_one_name_in_two_folders_are_reported() {
    let repeated: [(&str, &str); 1] = [("runs/Wishes.tla", KIOSK_FILES[3].1)];
    let model: FunctionalModel =
        model_of(&[KIOSK_FILES.as_slice(), &repeated].concat(), &KIOSK_RUNS);
    assert_eq!(
        faults(&model, ModelFaultKind::UnreadText),
        ["runs/Wishes.tla:1 another file holds a module Wishes: this one is not read"]
    );
}
