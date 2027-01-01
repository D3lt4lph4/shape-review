//! The served state functions that give values of one variable unchanged: each is read at the address
//! of the variable, with a query of its own. Every written form, and what comes close to one.

use super::{
    actors_of_reading_room, http_contract_of, http_contract_with, reading_room, reading_room_with,
    replaced, requests_from,
};
use crate::model::HttpContract;

const SHOWN: &str = "stateFunction:ReadingRoom/Shown";
const SELECTION_OF_LOANS: &str = "GET /api/book-loans?only=shown";
const SELECTION_OF_HOURS: &str = "GET /api/opening-hours?only=shown";
const ITS_OWN_ADDRESS: &str = "GET /api/shown";
/// The newest loan.
const LATEST_LOAN: &str =
    "CHOOSE bookLoan \\in bookLoans : \\A other \\in bookLoans : other.id <= bookLoan.id";

/// The one request that reads `Shown`, whose body this is, in the room with these definitions too.
fn request_of_shown_beside(other_definitions: &str, body: &str) -> String {
    let shown: String = format!(
        "{other_definitions}\n\n\\* What is tried.\n\\* @served librarian\nShown == {body}"
    );
    request_of_shown(&reading_room_with(&[&shown], &[]))
}

fn request_of_shown(module: &str) -> String {
    let http_contract: HttpContract = http_contract_of(module, &actors_of_reading_room());
    assert_eq!(http_contract.faults, [], "{module}");
    let requests: Vec<String> = requests_from(&http_contract, SHOWN);
    assert_eq!(requests.len(), 1, "one route reads Shown");
    requests[0].clone()
}

fn assert_requests(expected: &str, bodies: &[&str]) {
    for body in bodies {
        assert_eq!(request_of_shown_beside("", body), expected, "{body}");
    }
}

#[test]
fn some_members_of_a_collection_are_a_selection() {
    assert_requests(
        SELECTION_OF_LOANS,
        &[
            "{bookLoan \\in bookLoans : bookLoan.isLate}",
            "{bookLoan \\in bookLoans :\n    /\\ bookLoan.isLate\n    /\\ bookLoan.id > 3}",
        ],
    );
}

#[test]
fn some_members_of_a_selection_are_a_selection() {
    assert_requests(
        SELECTION_OF_LOANS,
        &[
            "{bookLoan \\in LateLoans : bookLoan.id > 3}",
            "{bookLoan \\in {other \\in bookLoans : other.isLate} : bookLoan.id > 3}",
        ],
    );
}

#[test]
fn one_member_of_a_collection_or_of_a_selection_is_a_selection() {
    assert_requests(
        SELECTION_OF_LOANS,
        &[
            LATEST_LOAN,
            "CHOOSE bookLoan \\in LateLoans : TRUE",
            "CHOOSE bookLoan \\in {other \\in bookLoans : other.id > 3} : bookLoan.isLate",
            "CHOOSE bookLoan \\in (IF HasHours THEN bookLoans ELSE None) : TRUE",
        ],
    );
}

#[test]
fn the_parentheses_around_a_selection_are_passed_over() {
    assert_requests(
        SELECTION_OF_LOANS,
        &[
            "({bookLoan \\in bookLoans : bookLoan.isLate})",
            "((LateLoans))",
            "IF HasHours THEN (bookLoans) ELSE (None)",
            "CHOOSE bookLoan \\in (bookLoans) : TRUE",
        ],
    );
}

#[test]
fn a_selection_or_none_is_a_selection_in_both_orders_of_the_branches() {
    assert_requests(
        SELECTION_OF_LOANS,
        &[
            &format!("IF bookLoans = {{}} THEN None ELSE {LATEST_LOAN}"),
            &format!("IF bookLoans # {{}} THEN {LATEST_LOAN} ELSE None"),
            "IF HasHours THEN LateLoans ELSE None",
            "IF HasHours THEN None ELSE LateLoans",
        ],
    );
}

#[test]
fn the_whole_value_or_none_is_a_selection_in_both_orders_of_the_branches() {
    assert_requests(
        SELECTION_OF_HOURS,
        &[
            "IF HasHours THEN openingHours ELSE None",
            "IF HasHours THEN None ELSE openingHours",
        ],
    );
    assert_requests(
        SELECTION_OF_LOANS,
        &["IF HasHours THEN bookLoans ELSE None"],
    );
}

#[test]
fn an_if_inside_a_branch_is_followed() {
    assert_requests(
        SELECTION_OF_LOANS,
        &[
            "IF HasHours THEN (IF bookLoans = {} THEN None ELSE LateLoans) ELSE None",
            "IF HasHours THEN None ELSE IF visitorCount = 0 THEN bookLoans ELSE None",
        ],
    );
}

#[test]
fn the_names_of_definitions_without_parameters_are_followed_as_far_as_they_go() {
    let definitions: String = format!(
        "LoansToShow == LateLoans\n\nLatestLoan == {LATEST_LOAN}\n\nLatestLateLoan == CHOOSE bookLoan \\in LoansToShow : TRUE"
    );
    for body in [
        "LateLoans",
        "LoansToShow",
        "LatestLoan",
        "LatestLateLoan",
        "IF LoansToShow = {} THEN None ELSE LatestLateLoan",
    ] {
        assert_eq!(
            request_of_shown_beside(&definitions, body),
            SELECTION_OF_LOANS,
            "{body}"
        );
    }
}

#[test]
fn a_variable_that_is_not_served_can_be_selected() {
    let module: String = replaced(
        &reading_room(),
        "    \\* @served librarian\n    bookLoans",
        "    bookLoans",
    );
    let http_contract: HttpContract = http_contract_of(&module, &actors_of_reading_room());
    assert_eq!(http_contract.faults, []);
    assert_eq!(
        requests_from(&http_contract, "stateFunction:ReadingRoom/LateLoans"),
        ["GET /api/book-loans?only=late-loans"]
    );
    assert!(requests_from(&http_contract, "variable:ReadingRoom/bookLoans").is_empty());
}

#[test]
fn the_bare_variable_has_its_own_address() {
    assert_requests(ITS_OWN_ADDRESS, &["openingHours", "bookLoans"]);
}

#[test]
fn an_if_without_none_in_one_branch_alone_has_its_own_address() {
    assert_requests(
        ITS_OWN_ADDRESS,
        &[
            "IF HasHours THEN bookLoans ELSE LateLoans",
            "IF HasHours THEN None ELSE None",
            "IF HasHours THEN visitorCount + 1 ELSE None",
        ],
    );
}

#[test]
fn a_let_around_or_inside_what_is_selected_has_its_own_address() {
    assert_requests(
        ITS_OWN_ADDRESS,
        &[
            "LET late == LateLoans IN late",
            "LET late == LateLoans IN {bookLoan \\in bookLoans : bookLoan \\in late}",
            "IF HasHours THEN (LET late == LateLoans IN late) ELSE None",
            "CHOOSE bookLoan \\in (LET late == LateLoans IN late) : TRUE",
        ],
    );
}

#[test]
fn what_is_not_written_as_a_selection_has_its_own_address() {
    assert_requests(
        ITS_OWN_ADDRESS,
        &[
            "{bookLoan \\in BookLoan : bookLoan \\in bookLoans}",
            "LateLoans \\cup {bookLoan \\in bookLoans : bookLoan.id > 3}",
            "bookLoans \\ LateLoans",
            "{bookLoan.id : bookLoan \\in bookLoans}",
            "openingHours.opensAt",
            "[late |-> LateLoans, hours |-> openingHours]",
            "CASE HasHours -> LateLoans [] OTHER -> None",
            // One member of the collection is no set of members.
            "CHOOSE part \\in (CHOOSE bookLoan \\in bookLoans : TRUE) : TRUE",
        ],
    );
}

#[test]
fn a_definition_with_a_parameter_or_a_key_selects_nothing() {
    let module: String = reading_room_with(
        &["\\* @served librarian\nShown == {bookLoan \\in bookLoans : bookLoan.isLate}"],
        &[],
    );
    for with_parameter in ["Shown(day) == ", "Shown[day \\in Nat] == "] {
        assert_eq!(
            request_of_shown(&replaced(&module, "Shown == ", with_parameter)),
            ITS_OWN_ADDRESS
        );
    }
    assert_eq!(
        request_of_shown_beside(
            "LoansAfter(id) == {bookLoan \\in bookLoans : bookLoan.id > id}",
            "CHOOSE bookLoan \\in LoansAfter(3) : TRUE"
        ),
        ITS_OWN_ADDRESS
    );
}

#[test]
fn definitions_that_name_each_other_select_nothing() {
    assert_eq!(
        request_of_shown_beside(
            "SameLoans == OtherLoans\n\nOtherLoans == SameLoans",
            "SameLoans"
        ),
        ITS_OWN_ADDRESS
    );
}

#[test]
fn a_selection_of_a_variable_whose_aggregates_cannot_be_told_keeps_its_own_address() {
    let http_contract: HttpContract =
        http_contract_with("bookLoans \\subseteq BookLoan\n", "visitorCount >= 0\n");
    assert_eq!(http_contract.faults.len(), 1);
    assert_eq!(
        requests_from(&http_contract, "stateFunction:ReadingRoom/LateLoans"),
        ["GET /api/late-loans"]
    );
}
