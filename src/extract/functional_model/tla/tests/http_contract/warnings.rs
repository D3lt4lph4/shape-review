//! The warnings of a contract: elements that give the same method at the same address with the same
//! query.

use super::{
    actors_of_reading_room, http_contract_of, reading_room, reading_room_with, replaced,
    requests_from,
};
use crate::extract::functional_model::tla::tests::model_of;
use crate::model::{HttpContract, HttpContractWarning, HttpContractWarningKind};

const CLOSE_ROOM: &str = "\\* The librarian closes the room.\n\\* @actor librarian\nCloseRoom == openingHours' = None /\\ UNCHANGED <<bookLoans, visitorCount>>";
const TAKE_BOOK_BACK: &str = "\\* The librarian takes the books back.\n\\* @actor librarian\nTakeBooksBack == bookLoans' = {} /\\ UNCHANGED <<openingHours, visitorCount>>";
const COUNT_GROUP: &str = "\\* The gate counts a group.\n\\* @actor gate\nCountGroup == visitorCount' = visitorCount + 9 /\\ UNCHANGED <<openingHours, bookLoans>>";
const COUNT_AGAIN: &str = "\\* The librarian starts the count again.\n\\* @actor librarian\nCountAgain == visitorCount' = 0 /\\ UNCHANGED <<openingHours, bookLoans>>";

/// An action of the librarian that puts this in the place of one loan, or nothing.
fn action_on_one_loan(action_name: &str, put_back: Option<&str>) -> String {
    let next_loans: String = match put_back {
        Some(put_back) => format!("(bookLoans \\ {{bookLoan}}) \\cup {{{put_back}}}"),
        None => "bookLoans \\ {bookLoan}".to_string(),
    };
    format!(
        "\\* @actor librarian\n{action_name} ==\n    /\\ \\E bookLoan \\in bookLoans : bookLoans' = {next_loans}\n    /\\ UNCHANGED <<openingHours, visitorCount>>"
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
fn a_served_state_function_named_as_a_collection_gives_the_route_of_its_list() {
    let module: String = reading_room_with(
        &["\\* The loans, all together.\n\\* @served librarian\nBookLoans == bookLoans"],
        &[],
    );
    assert_eq!(
        warnings_of(&module),
        [shared_route(
            "GET /api/book-loans: variable bookLoans and computed BookLoans give the same route; the convention cannot tell them apart yet",
            &[
                "variable:ReadingRoom/bookLoans",
                "stateFunction:ReadingRoom/BookLoans",
            ],
        )]
    );
}

#[test]
fn actions_that_change_one_member_share_their_route_without_a_warning() {
    let module: String = reading_room_with(
        &[
            &action_on_one_loan("MarkLate", Some("[bookLoan EXCEPT !.isLate = TRUE]")),
            &action_on_one_loan("MarkOnTime", Some("[bookLoan EXCEPT !.isLate = FALSE]")),
        ],
        &["MarkLate", "MarkOnTime"],
    );
    let http_contract: HttpContract = http_contract_of(&module, &actors_of_reading_room());
    for action_id in [
        "action:ReadingRoom/MarkLate",
        "action:ReadingRoom/MarkOnTime",
    ] {
        assert_eq!(
            requests_from(&http_contract, action_id),
            ["PATCH /api/book-loans/{id}"]
        );
    }
    assert_eq!(warnings_of(&module), []);
}

#[test]
fn actions_that_remove_one_member_give_the_same_route() {
    let module: String = reading_room_with(
        &[
            &action_on_one_loan("TakeBack", None),
            &action_on_one_loan("CancelLoan", None),
        ],
        &["TakeBack", "CancelLoan"],
    );
    assert_eq!(
        warnings_of(&module),
        [shared_route(
            "DELETE /api/book-loans/{id}: action TakeBack and action CancelLoan give the same route; the convention cannot tell them apart yet",
            &["action:ReadingRoom/TakeBack", "action:ReadingRoom/CancelLoan"],
        )]
    );
}

#[test]
fn members_of_two_collections_at_one_address_cannot_be_told_apart() {
    let module: String = reading_room_with(
        &[&action_on_one_loan(
            "MarkLate",
            Some("[bookLoan EXCEPT !.isLate = TRUE]"),
        )],
        &["MarkLate"],
    );
    let other_module: String = module.replace("MODULE ReadingRoom", "MODULE SecondRoom");
    let http_contract: HttpContract = model_of(
        &[
            ("ReadingRoom.tla", &module),
            ("SecondRoom.tla", &other_module),
            ("actors/Actors.tla", &actors_of_reading_room()),
        ],
        &[],
    )
    .http_contract
    .expect("the rooms are models");
    assert!(http_contract.warnings.contains(&shared_route(
        "PATCH /api/book-loans/{id}: action MarkLate and action MarkLate give the same route; the convention cannot tell them apart yet",
        &["action:ReadingRoom/MarkLate", "action:SecondRoom/MarkLate"],
    )));
}

#[test]
fn selections_are_told_apart_by_their_query() {
    let other_selection = |name: &str| -> String {
        format!("\\* @served librarian\n{name} == {{bookLoan \\in bookLoans : bookLoan.id > 3}}")
    };
    assert_eq!(
        warnings_of(&reading_room_with(&[&other_selection("NewLoans")], &[])),
        []
    );
    assert_eq!(
        warnings_of(&reading_room_with(&[&other_selection("lateLoans")], &[])),
        [shared_route(
            "GET /api/book-loans?only=late-loans: computed LateLoans and computed lateLoans give the same route; the convention cannot tell them apart yet",
            &[
                "stateFunction:ReadingRoom/LateLoans",
                "stateFunction:ReadingRoom/lateLoans",
            ],
        )]
    );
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
