//! The contract is the one that `tools/model-file/http_contract.py` of the project code-maintainability
//! prints. `fixtures/lending_library/` is the model of the starter of that project, and its
//! `http_contract.txt` what the tool printed for it.

use crate::extract::functional_model::element_kind::ElementKind;
use crate::extract::functional_model::tla::http_contract::{
    ElementWithoutRoute, HttpContract, HttpMethod, HttpRoute, ReasonWithoutRoute,
};
use crate::extract::functional_model::tla::tests::model_of;
use crate::extract::functional_model::FunctionalModel;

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
const PRINTED_BY_PYTHON_TOOL: &str =
    include_str!("../../fixtures/lending_library/http_contract.txt");

fn printed_method(method: HttpMethod) -> &'static str {
    match method {
        HttpMethod::Get => "GET",
        HttpMethod::Post => "POST",
        HttpMethod::Put => "PUT",
    }
}

fn printed_kind(kind: ElementKind) -> &'static str {
    match kind {
        ElementKind::Variable => "variable",
        ElementKind::Action => "action",
        ElementKind::StateFunction => "computed",
        ElementKind::Part | ElementKind::Invariant | ElementKind::Eventually => {
            panic!("the contract names no element of the kind {kind:?}")
        }
    }
}

fn printed_reason(reason: ReasonWithoutRoute) -> &'static str {
    match reason {
        ReasonWithoutRoute::NotServed => "not served",
        ReasonWithoutRoute::DoneByProgramOnly => "of the program only",
    }
}

/// The contract in the form in which the Python tool prints it.
fn printed_contract(http_contract: &HttpContract) -> String {
    let address_width: usize = http_contract
        .routes
        .iter()
        .map(|route: &HttpRoute| route.address.chars().count())
        .max()
        .unwrap_or_default();
    let mut lines: Vec<String> = http_contract
        .routes
        .iter()
        .map(|route: &HttpRoute| {
            format!(
                "{:<4} {:<address_width$}  {} {}",
                printed_method(route.method),
                route.address,
                printed_kind(route.element.kind),
                route.element.name
            )
        })
        .collect();
    lines.push(String::new());
    lines.push("no route".to_string());
    lines.extend(http_contract.elements_without_route.iter().map(
        |without_route: &ElementWithoutRoute| {
            format!(
                "  {} {}: {}",
                printed_kind(without_route.element.kind),
                without_route.element.name,
                printed_reason(without_route.reason)
            )
        },
    ));
    lines.join("\n") + "\n"
}

#[test]
fn the_contract_of_the_lending_library_is_the_one_the_python_tool_prints() {
    let model: FunctionalModel = model_of(&LENDING_LIBRARY_FILES, &LENDING_LIBRARY_RUNS);
    let http_contract: HttpContract = model.http_contract.expect("the library is a model");
    assert_eq!(http_contract.faults, []);
    assert_eq!(
        printed_contract(&http_contract),
        PRINTED_BY_PYTHON_TOOL.replace("\r\n", "\n")
    );
}
