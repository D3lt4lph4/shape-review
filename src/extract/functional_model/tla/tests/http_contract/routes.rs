//! Which elements of a model have a route, at which address, and why the others have none.

use super::{
    actors_of_reading_room, http_contract_of, http_contract_with, reading_room, routes_from,
};
use crate::extract::functional_model::element_kind::ElementKind;
use crate::extract::functional_model::tla::http_contract::{
    ContractElement, ElementWithoutRoute, HttpContract, HttpMethod, HttpRoute, ReasonWithoutRoute,
};
use crate::extract::functional_model::tla::tests::{model_of, UNEXTENDED};

fn room() -> HttpContract {
    http_contract_of(&reading_room(), &actors_of_reading_room())
}

fn element(id: &str, name: &str, kind: ElementKind) -> ContractElement {
    ContractElement {
        id: id.to_string(),
        name: name.to_string(),
        kind,
    }
}

#[test]
fn a_sound_model_has_no_fault() {
    assert_eq!(room().faults, []);
}

#[test]
fn the_routes_are_in_the_order_of_their_addresses_then_of_their_methods() {
    let http_contract: HttpContract = room();
    let methods_and_addresses: Vec<(HttpMethod, &str)> = http_contract
        .routes
        .iter()
        .map(|route: &HttpRoute| (route.method, route.address.as_str()))
        .collect();
    assert_eq!(
        methods_and_addresses,
        [
            (HttpMethod::Post, "/api/book-loans"),
            (HttpMethod::Get, "/api/book-loans/{id}"),
            (HttpMethod::Get, "/api/late-loans"),
            (HttpMethod::Get, "/api/opening-hours"),
            (HttpMethod::Put, "/api/opening-hours"),
            (HttpMethod::Put, "/api/visitor-count"),
        ]
    );
}

#[test]
fn a_served_variable_of_one_aggregate_is_read_at_its_name() {
    let http_contract: HttpContract = room();
    let expected: HttpRoute = HttpRoute {
        method: HttpMethod::Get,
        address: "/api/opening-hours".to_string(),
        element: element(
            "variable:ReadingRoom/openingHours",
            "openingHours",
            ElementKind::Variable,
        ),
    };
    assert!(http_contract.routes.contains(&expected));
}

#[test]
fn a_served_collection_is_read_one_member_at_a_time() {
    assert_eq!(
        routes_from(&room(), "variable:ReadingRoom/bookLoans"),
        [(HttpMethod::Get, "/api/book-loans/{id}")]
    );
}

#[test]
fn a_served_state_function_is_read_at_its_name() {
    assert_eq!(
        routes_from(&room(), "stateFunction:ReadingRoom/LateLoans"),
        [(HttpMethod::Get, "/api/late-loans")]
    );
}

#[test]
fn a_served_state_function_without_a_body_is_read_at_its_name() {
    let http_contract: HttpContract = http_contract_with(
        "CONSTANT None\n",
        "CONSTANT None\n\n\\* What to read next.\n\\* @served\n\\* @state_function\n\\* @reads bookLoans\nCONSTANT ReadingAdvice(_)\n",
    );
    assert_eq!(http_contract.faults, []);
    assert_eq!(
        routes_from(&http_contract, "stateFunction:ReadingRoom/ReadingAdvice"),
        [(HttpMethod::Get, "/api/reading-advice")]
    );
}

#[test]
fn an_action_of_a_person_on_one_aggregate_replaces_it() {
    assert_eq!(
        routes_from(&room(), "action:ReadingRoom/ChangeHours"),
        [(HttpMethod::Put, "/api/opening-hours")]
    );
}

#[test]
fn an_action_of_a_person_and_of_the_program_on_a_collection_adds_to_it() {
    assert_eq!(
        routes_from(&room(), "action:ReadingRoom/LendBook"),
        [(HttpMethod::Post, "/api/book-loans")]
    );
}

#[test]
fn an_action_of_a_service_alone_has_a_route() {
    assert_eq!(
        routes_from(&room(), "action:ReadingRoom/CountVisitor"),
        [(HttpMethod::Put, "/api/visitor-count")]
    );
}

#[test]
fn an_action_changes_what_a_definition_it_names_changes() {
    let module: String = reading_room()
        .replace(
            "ChangeHours == openingHours' \\in OpeningHours /\\",
            "ChangeHours == HoursAreSet /\\",
        )
        .replace(
            "\\* The librarian sets the hours.",
            "HoursAreSet == openingHours' \\in OpeningHours\n\n\\* The librarian sets the hours.",
        );
    let http_contract: HttpContract = http_contract_of(&module, &actors_of_reading_room());
    assert_eq!(
        routes_from(&http_contract, "action:ReadingRoom/ChangeHours"),
        [(HttpMethod::Put, "/api/opening-hours")]
    );
}

#[test]
fn what_nobody_asks_for_has_no_route_and_says_why() {
    assert_eq!(
        room().elements_without_route,
        [
            ElementWithoutRoute {
                element: element(
                    "stateFunction:ReadingRoom/HasHours",
                    "HasHours",
                    ElementKind::StateFunction,
                ),
                reason: ReasonWithoutRoute::NotServed,
            },
            ElementWithoutRoute {
                element: element(
                    "action:ReadingRoom/ForgetLateLoans",
                    "ForgetLateLoans",
                    ElementKind::Action,
                ),
                reason: ReasonWithoutRoute::DoneByProgramOnly,
            },
        ]
    );
}

#[test]
fn a_variable_that_is_not_served_is_not_read_and_not_told() {
    let http_contract: HttpContract = room();
    let id: &str = "variable:ReadingRoom/visitorCount";
    assert_eq!(routes_from(&http_contract, id), []);
    assert!(http_contract
        .elements_without_route
        .iter()
        .all(|without_route: &ElementWithoutRoute| without_route.element.id != id));
}

#[test]
fn files_without_a_model_have_no_contract() {
    assert_eq!(model_of(&[UNEXTENDED], &[]).http_contract, None);
}
