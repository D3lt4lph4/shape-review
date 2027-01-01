//! The contract is the one that `tools/model-file/http_contract.py` of the project code-maintainability
//! prints: the `http_contract.txt` of each fixture is what the tool printed for it.
//! `fixtures/lending_library/` is the model of the starter of that project, `fixtures/tool_shed/` has
//! the warnings, `fixtures/repair_desk/` the actions that share one `PATCH`, and `fixtures/bike_hire/`
//! every kind of route.

use crate::extract::functional_model::tla::tests::{model_of, node};
use crate::extract::functional_model::FunctionalModel;
use crate::model::{
    ElementWithoutRoute, HttpContract, HttpContractWarning, HttpRoute, Node, ReasonWithoutRoute,
};

/// The modules of the lending library, in the order git gives them.
const LENDING_LIBRARY_FILES: [(&str, &str); 13] = [
    (
        "LendingLibrary.tla",
        include_str!("../../fixtures/lending_library/LendingLibrary.tla"),
    ),
    (
        "actions/Actions.tla",
        include_str!("../../fixtures/lending_library/actions/Actions.tla"),
    ),
    (
        "actions/ActionsOnLendingRule.tla",
        include_str!("../../fixtures/lending_library/actions/ActionsOnLendingRule.tla"),
    ),
    (
        "actions/ActionsOnLoans.tla",
        include_str!("../../fixtures/lending_library/actions/ActionsOnLoans.tla"),
    ),
    (
        "actions_in_steps/LendBookInSteps.tla",
        include_str!("../../fixtures/lending_library/actions_in_steps/LendBookInSteps.tla"),
    ),
    (
        "actors/Actors.tla",
        include_str!("../../fixtures/lending_library/actors/Actors.tla"),
    ),
    (
        "computed/LoanDueDays.tla",
        include_str!("../../fixtures/lending_library/computed/LoanDueDays.tla"),
    ),
    (
        "invariants/InvariantsOfLoans.tla",
        include_str!("../../fixtures/lending_library/invariants/InvariantsOfLoans.tla"),
    ),
    (
        "invariants/InvariantsOfShape.tla",
        include_str!("../../fixtures/lending_library/invariants/InvariantsOfShape.tla"),
    ),
    (
        "runs/SmallWorld.tla",
        include_str!("../../fixtures/lending_library/runs/SmallWorld.tla"),
    ),
    (
        "runs/SmallWorldOfLendBookInSteps.tla",
        include_str!("../../fixtures/lending_library/runs/SmallWorldOfLendBookInSteps.tla"),
    ),
    (
        "state/PartsOfLending.tla",
        include_str!("../../fixtures/lending_library/state/PartsOfLending.tla"),
    ),
    (
        "state/Variables.tla",
        include_str!("../../fixtures/lending_library/state/Variables.tla"),
    ),
];
const LENDING_LIBRARY_RUNS: [(&str, &str); 3] = [
    (
        "runs/LendBookInSteps_with_guard.cfg",
        include_str!("../../fixtures/lending_library/runs/LendBookInSteps_with_guard.cfg"),
    ),
    (
        "runs/LendBookInSteps_without_guard.cfg",
        include_str!("../../fixtures/lending_library/runs/LendBookInSteps_without_guard.cfg"),
    ),
    (
        "runs/LendingLibrary_every_action.cfg",
        include_str!("../../fixtures/lending_library/runs/LendingLibrary_every_action.cfg"),
    ),
];
const CONTRACT_OF_LENDING_LIBRARY: &str =
    include_str!("../../fixtures/lending_library/http_contract.txt");

const TOOL_SHED_FILES: [(&str, &str); 2] = [
    (
        "ToolShed.tla",
        include_str!("../../fixtures/tool_shed/ToolShed.tla"),
    ),
    (
        "actors/Actors.tla",
        include_str!("../../fixtures/tool_shed/actors/Actors.tla"),
    ),
];
const CONTRACT_OF_TOOL_SHED: &str = include_str!("../../fixtures/tool_shed/http_contract.txt");

const REPAIR_DESK_FILES: [(&str, &str); 2] = [
    (
        "RepairDesk.tla",
        include_str!("../../fixtures/repair_desk/RepairDesk.tla"),
    ),
    (
        "actors/Actors.tla",
        include_str!("../../fixtures/repair_desk/actors/Actors.tla"),
    ),
];
const CONTRACT_OF_REPAIR_DESK: &str = include_str!("../../fixtures/repair_desk/http_contract.txt");

const BIKE_HIRE_FILES: [(&str, &str); 2] = [
    (
        "BikeHire.tla",
        include_str!("../../fixtures/bike_hire/BikeHire.tla"),
    ),
    (
        "actors/Actors.tla",
        include_str!("../../fixtures/bike_hire/actors/Actors.tla"),
    ),
];
const CONTRACT_OF_BIKE_HIRE: &str = include_str!("../../fixtures/bike_hire/http_contract.txt");

/// The kind and the name of an element, which its node has.
fn printed_element(model: &FunctionalModel, element_id: &str) -> String {
    match node(model, element_id) {
        Node::Variable(variable) => format!("variable {}", variable.element.name),
        Node::Action(action) => format!("action {}", action.element.name),
        Node::StateFunction(state_function) => format!("computed {}", state_function.element.name),
        _ => panic!("the contract names no element of the kind of {element_id}"),
    }
}

fn printed_reason(reason: ReasonWithoutRoute) -> &'static str {
    match reason {
        ReasonWithoutRoute::NotServed => "not served",
        ReasonWithoutRoute::DoneByProgramOnly => "of the program only",
    }
}

/// The element of a route, with those that join it.
fn printed_elements(model: &FunctionalModel, route: &HttpRoute) -> String {
    let element: String = printed_element(model, &route.element_id);
    if route.joined_element_ids.is_empty() {
        return element;
    }
    let joined_elements: Vec<String> = route
        .joined_element_ids
        .iter()
        .map(|element_id: &String| printed_element(model, element_id))
        .collect();
    format!("{element}, joined by {}", joined_elements.join(", "))
}

fn printed_address(route: &HttpRoute) -> String {
    match &route.query {
        Some(query) => format!("{}?{query}", route.address),
        None => route.address.clone(),
    }
}

/// The contract of a model without fault, in the form in which the Python tool prints it.
fn printed_contract(model: &FunctionalModel) -> String {
    let http_contract: &HttpContract = model.http_contract.as_ref().expect("there is a model");
    assert_eq!(http_contract.faults, []);
    let method_width: usize = http_contract
        .routes
        .iter()
        .map(|route: &HttpRoute| route.method.written().len())
        .max()
        .unwrap_or_default();
    let address_width: usize = http_contract
        .routes
        .iter()
        .map(|route: &HttpRoute| printed_address(route).chars().count())
        .max()
        .unwrap_or_default();
    let mut lines: Vec<String> = http_contract
        .routes
        .iter()
        .map(|route: &HttpRoute| {
            format!(
                "{:<method_width$} {:<address_width$}  {}",
                route.method.written(),
                printed_address(route),
                printed_elements(model, route)
            )
        })
        .collect();
    lines.push(String::new());
    lines.push("no route".to_string());
    lines.extend(http_contract.elements_without_route.iter().map(
        |without_route: &ElementWithoutRoute| {
            format!(
                "  {}: {}",
                printed_element(model, &without_route.element_id),
                printed_reason(without_route.reason)
            )
        },
    ));
    if !http_contract.warnings.is_empty() {
        lines.push(String::new());
        lines.push("warnings".to_string());
        lines.extend(
            http_contract
                .warnings
                .iter()
                .map(|warning: &HttpContractWarning| format!("  {}", warning.text)),
        );
    }
    lines.join("\n") + "\n"
}

#[test]
fn the_contract_of_the_lending_library_is_the_one_the_python_tool_prints() {
    let model: FunctionalModel = model_of(&LENDING_LIBRARY_FILES, &LENDING_LIBRARY_RUNS);
    assert_eq!(
        printed_contract(&model),
        CONTRACT_OF_LENDING_LIBRARY.replace("\r\n", "\n")
    );
}

#[test]
fn the_warnings_are_printed_after_the_elements_without_route() {
    let model: FunctionalModel = model_of(&TOOL_SHED_FILES, &[]);
    assert_eq!(model.faults, []);
    assert_eq!(
        printed_contract(&model),
        CONTRACT_OF_TOOL_SHED.replace("\r\n", "\n")
    );
}

#[test]
fn actions_that_share_one_patch_are_printed_without_a_warning() {
    let model: FunctionalModel = model_of(&REPAIR_DESK_FILES, &[]);
    assert_eq!(model.faults, []);
    assert_eq!(
        printed_contract(&model),
        CONTRACT_OF_REPAIR_DESK.replace("\r\n", "\n")
    );
}

#[test]
fn queries_and_joined_elements_are_printed_with_their_routes() {
    let model: FunctionalModel = model_of(&BIKE_HIRE_FILES, &[]);
    assert_eq!(model.faults, []);
    assert_eq!(
        printed_contract(&model),
        CONTRACT_OF_BIKE_HIRE.replace("\r\n", "\n")
    );
}
