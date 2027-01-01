//! The warnings of a contract: elements that give the same method at the same address.

use super::{actors_of_reading_room, http_contract_of, reading_room, replaced};
use crate::model::{HttpContract, HttpContractWarning, HttpContractWarningKind};

const CLOSE_ROOM: &str = "\\* The librarian closes the room.\n\\* @actor librarian\nCloseRoom == openingHours' = None /\\ UNCHANGED <<bookLoans, visitorCount>>";
const TAKE_BOOK_BACK: &str = "\\* The librarian takes the books back.\n\\* @actor librarian\nTakeBooksBack == bookLoans' = {} /\\ UNCHANGED <<openingHours, visitorCount>>";
const COUNT_GROUP: &str = "\\* The gate counts a group.\n\\* @actor gate\nCountGroup == visitorCount' = visitorCount + 9 /\\ UNCHANGED <<openingHours, bookLoans>>";
const COUNT_AGAIN: &str = "\\* The librarian starts the count again.\n\\* @actor librarian\nCountAgain == visitorCount' = 0 /\\ UNCHANGED <<openingHours, bookLoans>>";

/// The room with these definitions before `Next`, which also names `action_names`.
fn reading_room_with(definitions: &[&str], action_names: &[&str]) -> String {
    let more_alternatives: String = action_names
        .iter()
        .map(|action_name: &&str| format!("{action_name} \\/ "))
        .collect();
    replaced(
        &reading_room(),
        "Next == ChangeHours",
        &format!(
            "{}\n\nNext == {more_alternatives}ChangeHours",
            definitions.join("\n\n")
        ),
    )
}

/// The warnings of a room whose contract holds: it has no fault.
fn warnings_of(module: &str) -> Vec<HttpContractWarning> {
    let http_contract: HttpContract = http_contract_of(module, &actors_of_reading_room());
    assert_eq!(http_contract.faults, []);
    http_contract.warnings
}

fn shared_route(text: &str, element_ids: &[&str]) -> HttpContractWarning {
    HttpContractWarning {
        kind: HttpContractWarningKind::SharedRoute,
        text: text.to_string(),
        element_ids: element_ids
            .iter()
            .map(|element_id: &&str| element_id.to_string())
            .collect(),
    }
}

#[test]
fn routes_that_all_differ_give_no_warning() {
    assert_eq!(warnings_of(&reading_room()), []);
}

#[test]
fn two_actions_on_one_aggregate_give_the_same_route() {
    assert_eq!(
        warnings_of(&reading_room_with(&[CLOSE_ROOM], &["CloseRoom"])),
        [shared_route(
            "PUT /api/opening-hours: action ChangeHours and action CloseRoom give the same route; the convention cannot tell them apart yet",
            &["action:ReadingRoom/ChangeHours", "action:ReadingRoom/CloseRoom"],
        )]
    );
}

#[test]
fn two_actions_on_a_collection_give_the_same_route() {
    assert_eq!(
        warnings_of(&reading_room_with(&[TAKE_BOOK_BACK], &["TakeBooksBack"])),
        [shared_route(
            "POST /api/book-loans: action LendBook and action TakeBooksBack give the same route; the convention cannot tell them apart yet",
            &["action:ReadingRoom/LendBook", "action:ReadingRoom/TakeBooksBack"],
        )]
    );
}

#[test]
fn three_actions_on_one_variable_give_one_warning() {
    assert_eq!(
        warnings_of(&reading_room_with(
            &[COUNT_GROUP, COUNT_AGAIN],
            &["CountGroup", "CountAgain"],
        )),
        [shared_route(
            "PUT /api/visitor-count: action CountVisitor, action CountGroup and action CountAgain give the same route; the convention cannot tell them apart yet",
            &[
                "action:ReadingRoom/CountVisitor",
                "action:ReadingRoom/CountGroup",
                "action:ReadingRoom/CountAgain",
            ],
        )]
    );
}

#[test]
fn a_served_state_function_named_as_a_served_variable_gives_the_same_route() {
    let module: String = replaced(
        &reading_room_with(
            &["\\* The visitors, with the librarian.\n\\* @served librarian\nVisitorCount == visitorCount + 1"],
            &[],
        ),
        "    \\* How many visitors came.\n",
        "    \\* How many visitors came.\n    \\* @served librarian\n",
    );
    assert_eq!(
        warnings_of(&module),
        [shared_route(
            "GET /api/visitor-count: variable visitorCount and computed VisitorCount give the same route; the convention cannot tell them apart yet",
            &[
                "variable:ReadingRoom/visitorCount",
                "stateFunction:ReadingRoom/VisitorCount",
            ],
        )]
    );
}

#[test]
fn a_served_state_function_named_as_a_collection_has_a_route_of_its_own() {
    let module: String = reading_room_with(
        &["\\* The loans, all together.\n\\* @served librarian\nBookLoans == bookLoans"],
        &[],
    );
    assert_eq!(warnings_of(&module), []);
}

#[test]
fn each_shared_route_has_its_warning_in_the_order_of_the_routes() {
    let warnings: Vec<HttpContractWarning> = warnings_of(&reading_room_with(
        &[COUNT_GROUP, CLOSE_ROOM, TAKE_BOOK_BACK],
        &["CountGroup", "CloseRoom", "TakeBooksBack"],
    ));
    let first_element_ids: Vec<&str> = warnings
        .iter()
        .map(|warning: &HttpContractWarning| warning.element_ids[0].as_str())
        .collect();
    assert_eq!(
        first_element_ids,
        [
            "action:ReadingRoom/LendBook",
            "action:ReadingRoom/ChangeHours",
            "action:ReadingRoom/CountVisitor",
        ]
    );
}
