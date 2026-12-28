//! How far each element is verified, one rule at a time, on a lamp (`fixtures/Lamp.tla`).

use super::{cover, faults, model_of};
use crate::extract::functional_model::FunctionalModel;
use crate::model::{Cover, ModelFaultKind};

const LAMP: (&str, &str) = ("Lamp.tla", include_str!("../fixtures/Lamp.tla"));
const CHECKED_RUN: (&str, &str) = ("Lamp.cfg", include_str!("../fixtures/Lamp.cfg"));
const FAILING_RUN: (&str, &str) = (
    "Lamp_broken.cfg",
    include_str!("../fixtures/Lamp_broken.cfg"),
);

fn lamp() -> FunctionalModel {
    model_of(&[LAMP], &[CHECKED_RUN, FAILING_RUN])
}

fn assert_cover(model: &FunctionalModel, expected_cover: Cover, ids: &[&str]) {
    for id in ids {
        assert_eq!(cover(model, id), Some(expected_cover), "{id}");
    }
}

#[test]
fn the_lamp_has_no_fault() {
    assert_eq!(lamp().faults, []);
}

#[test]
fn an_invariant_listed_in_a_run_is_checked_and_another_is_not() {
    let model: FunctionalModel = lamp();
    assert_cover(
        &model,
        Cover::Checked,
        &["invariant:Lamp/TypeOk", "invariant:Lamp/BulbGivesLight"],
    );
}

#[test]
fn an_action_of_the_steps_a_run_takes_is_checked() {
    let model: FunctionalModel = lamp();
    assert_cover(&model, Cover::Checked, &["action:Lamp/Brighten"]);
    assert_cover(&model, Cover::Declared, &["action:Lamp/Dim"]);
}

#[test]
fn every_variable_of_a_checked_model_and_the_parts_it_holds_are_checked() {
    let model: FunctionalModel = lamp();
    assert_cover(
        &model,
        Cover::Checked,
        &[
            "variable:Lamp/bulb",
            "variable:Lamp/dimmer",
            "part:Lamp/Bulb",
            "part:Lamp/Socket",
        ],
    );
}

#[test]
fn what_a_checked_invariant_or_action_names_is_checked() {
    let model: FunctionalModel = lamp();
    assert_cover(
        &model,
        Cover::Checked,
        &[
            "stateFunction:Lamp/Watts",
            "stateFunction:Lamp/Picture",
            "stateFunction:Lamp/NextWatts",
        ],
    );
}

#[test]
fn what_is_marked_computed_only_and_what_only_it_names_are_computed() {
    let model: FunctionalModel = lamp();
    // `Shade` is named by a tested invariant too: computed comes before tested.
    assert_cover(
        &model,
        Cover::Computed,
        &["stateFunction:Lamp/Drawing", "stateFunction:Lamp/Shade"],
    );
}

#[test]
fn what_only_a_property_of_the_checker_names_is_computed() {
    assert_cover(&lamp(), Cover::Computed, &["stateFunction:Lamp/Counted"]);
}

#[test]
fn what_a_stand_in_replaces_is_neither_checked_nor_computed() {
    let model: FunctionalModel = lamp();
    assert_cover(&model, Cover::Declared, &["stateFunction:Lamp/Rounded"]);
    assert_cover(&model, Cover::Tested, &["stateFunction:Lamp/MayBrighten"]);
}

#[test]
fn what_one_run_replaces_is_checked_by_a_run_that_does_not() {
    let as_written: (&str, &str) = (
        "Lamp_as_written.cfg",
        "SPECIFICATION SpecOfBrightening\nINVARIANT BulbGivesLight\n",
    );
    let model: FunctionalModel = model_of(&[LAMP], &[CHECKED_RUN, as_written]);
    assert_cover(&model, Cover::Checked, &["stateFunction:Lamp/Rounded"]);
}

#[test]
fn a_run_that_is_expected_to_fail_gives_no_cover() {
    let model: FunctionalModel = lamp();
    assert_cover(
        &model,
        Cover::Declared,
        &[
            "invariant:Lamp/NothingIsBroken",
            "stateFunction:Lamp/Broken",
            "action:Lamp/Dim",
        ],
    );
    let alone: FunctionalModel = model_of(&[LAMP], &[FAILING_RUN]);
    assert_cover(
        &alone,
        Cover::Declared,
        &["variable:Lamp/dimmer", "action:Lamp/Brighten"],
    );
}

#[test]
fn what_no_run_reaches_is_tested_or_declared() {
    let model: FunctionalModel = lamp();
    assert_cover(
        &model,
        Cover::Tested,
        &["invariant:Lamp/LampIsTried", "stateFunction:Lamp/Tried"],
    );
    assert_cover(&model, Cover::Declared, &["stateFunction:Lamp/Idle"]);
}

#[test]
fn a_mark_of_the_cover_in_the_wrong_place_is_reported() {
    let module: String = LAMP.1.replace(
        "\\* The bulb gives light.\n",
        "\\* The bulb gives light.\n\\* @computed_only\n",
    );
    let run: &str = "\\* @computed_only\n\\* @expected_to_fall\nINVARIANTS TypeOk BulbGivesLight\n";
    let model: FunctionalModel = model_of(&[("Lamp.tla", &module)], &[("Lamp.cfg", run)]);
    assert_eq!(
        faults(&model, ModelFaultKind::MisplacedMark),
        [
            "Lamp.cfg:1 @computed_only does not fit a .cfg file",
            "Lamp.tla:78 @computed_only does not fit BulbGivesLight, which is an invariant"
        ]
    );
    assert_eq!(
        faults(&model, ModelFaultKind::UnknownMark),
        ["Lamp.cfg:2 the mark @expected_to_fall does not exist"]
    );
}
