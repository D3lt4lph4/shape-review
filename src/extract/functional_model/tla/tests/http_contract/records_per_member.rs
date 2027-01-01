//! The served state functions that give one record per member of a collection: they have no route, and
//! the two that read the collection name them.

use super::{
    actors_of_reading_room, http_contract_of, reading_room_with, replaced, requests_from,
    written_faults,
};
use crate::extract::functional_model::tla::tests::model_of;
use crate::extract::functional_model::FunctionalModel;
use crate::model::{ElementWithoutRoute, HttpContract, HttpContractFaultKind, HttpRoute};

const DUE_DAYS: &str = "stateFunction:ReadingRoom/DueDays";
const RECORD_PER_LOAN: &str =
    "{[loanId |-> bookLoan.id, dueDay |-> bookLoan.id + 7] : bookLoan \\in bookLoans}";

/// The room that also serves `DueDays`, whose body this is, to the librarian.
fn reading_room_with_due_days(body: &str) -> String {
    reading_room_with(
        &[&format!(
            "\\* When each loan is due.\n\\* @served librarian\nDueDays == {body}"
        )],
        &[],
    )
}

/// The same with one record per loan, and with `written` replaced by `replacement`.
fn contract_with_record_per_loan(written: &str, replacement: &str) -> HttpContract {
    http_contract_of(
        &replaced(
            &reading_room_with_due_days(RECORD_PER_LOAN),
            written,
            replacement,
        ),
        &actors_of_reading_room(),
    )
}

/// The requests that other elements join, each with the ids of these.
fn joined_requests(http_contract: &HttpContract) -> Vec<(String, Vec<&str>)> {
    http_contract
        .routes
        .iter()
        .filter(|route: &&HttpRoute| !route.joined_element_ids.is_empty())
        .map(|route: &HttpRoute| {
            (
                route.written_request(),
                route
                    .joined_element_ids
                    .iter()
                    .map(String::as_str)
                    .collect(),
            )
        })
        .collect()
}

fn is_told_without_route(http_contract: &HttpContract) -> bool {
    http_contract
        .elements_without_route
        .iter()
        .any(|without_route: &ElementWithoutRoute| without_route.element_id == DUE_DAYS)
}

#[test]
fn one_record_per_member_joins_the_two_routes_that_read_the_collection() {
    for body in [RECORD_PER_LOAN, &format!("({RECORD_PER_LOAN})")] {
        let http_contract: HttpContract =
            http_contract_of(&reading_room_with_due_days(body), &actors_of_reading_room());
        assert_eq!(http_contract.faults, []);
        assert_eq!(
            joined_requests(&http_contract),
            [
                ("GET /api/book-loans".to_string(), vec![DUE_DAYS]),
                ("GET /api/book-loans/{id}".to_string(), vec![DUE_DAYS]),
            ]
        );
        assert!(requests_from(&http_contract, DUE_DAYS).is_empty());
        assert!(!is_told_without_route(&http_contract));
    }
}

#[test]
fn several_join_one_collection_in_the_order_of_the_file() {
    let http_contract: HttpContract = contract_with_record_per_loan(
        "\\* When each loan is due.",
        "\\* @served librarian\nTitles == {[title |-> 1] : bookLoan \\in bookLoans}\n\n\\* When each loan is due.",
    );
    assert_eq!(
        joined_requests(&http_contract)[0].1,
        ["stateFunction:ReadingRoom/Titles", DUE_DAYS]
    );
}

#[test]
fn what_is_not_written_as_one_record_per_member_has_its_own_address() {
    for body in [
        "{bookLoan.id : bookLoan \\in bookLoans}",
        "{[loanId |-> bookLoan.id] : bookLoan \\in LateLoans}",
        "{[loanId |-> bookLoan.id] : bookLoan \\in {other \\in bookLoans : other.isLate}}",
        "{[loanId |-> id] : id \\in Nat}",
        "{[first |-> one.id, second |-> other.id] : one, other \\in bookLoans}",
        "{[loanId |-> bookLoan.id, day |-> day] : bookLoan \\in bookLoans, day \\in Nat}",
        "{[bookLoan EXCEPT !.isLate = TRUE] : bookLoan \\in bookLoans}",
        "[bookLoan \\in bookLoans |-> [loanId |-> bookLoan.id]]",
        &format!("{RECORD_PER_LOAN} \\cup {{}}"),
        &format!("IF HasHours THEN {RECORD_PER_LOAN} ELSE None"),
    ] {
        let http_contract: HttpContract =
            http_contract_of(&reading_room_with_due_days(body), &actors_of_reading_room());
        assert_eq!(http_contract.faults, [], "{body}");
        assert_eq!(
            requests_from(&http_contract, DUE_DAYS),
            ["GET /api/due-days"],
            "{body}"
        );
        assert_eq!(joined_requests(&http_contract), [], "{body}");
    }
}

#[test]
fn one_with_a_parameter_has_its_own_address() {
    let http_contract: HttpContract =
        contract_with_record_per_loan("DueDays == ", "DueDays(today) == ");
    assert_eq!(
        requests_from(&http_contract, DUE_DAYS),
        ["GET /api/due-days"]
    );
}

#[test]
fn one_that_is_not_served_joins_nothing_and_says_why() {
    let http_contract: HttpContract =
        contract_with_record_per_loan("\\* @served librarian\nDueDays", "DueDays");
    assert_eq!(http_contract.faults, []);
    assert_eq!(joined_requests(&http_contract), []);
    assert!(is_told_without_route(&http_contract));
}

#[test]
fn a_collection_that_is_not_served_cannot_be_joined() {
    let http_contract: HttpContract =
        contract_with_record_per_loan("    \\* @served librarian\n    bookLoans", "    bookLoans");
    assert_eq!(
        written_faults(&http_contract),
        ["ReadingRoom.tla:57 DueDays joins a collection that is not served: bookLoans"]
    );
    assert_eq!(
        http_contract.faults[0].kind,
        HttpContractFaultKind::JoinsUnservedCollection
    );
    assert!(requests_from(&http_contract, DUE_DAYS).is_empty());
}

#[test]
fn a_reader_of_what_joins_must_read_the_collection() {
    let http_contract: HttpContract = contract_with_record_per_loan(
        "\\* @served librarian\nDueDays",
        "\\* @served librarian gate\nDueDays",
    );
    assert_eq!(
        written_faults(&http_contract),
        ["ReadingRoom.tla:58 DueDays joins the collection bookLoans, which is not served to all its readers: gate"]
    );
    assert_eq!(
        http_contract.faults[0].kind,
        HttpContractFaultKind::JoinedForOtherReaders
    );
    assert_eq!(joined_requests(&http_contract), []);
    assert!(requests_from(&http_contract, DUE_DAYS).is_empty());
}

#[test]
fn the_faults_of_joining_are_those_of_the_contract_and_not_of_the_model() {
    for (written, replacement) in [
        ("    \\* @served librarian\n    bookLoans", "    bookLoans"),
        (
            "\\* @served librarian\nDueDays",
            "\\* @served librarian gate\nDueDays",
        ),
    ] {
        let module: String = replaced(
            &reading_room_with_due_days(RECORD_PER_LOAN),
            written,
            replacement,
        );
        let model: FunctionalModel = model_of(
            &[
                ("ReadingRoom.tla", &module),
                ("actors/Actors.tla", &actors_of_reading_room()),
            ],
            &[],
        );
        assert_eq!(model.faults, []);
        let http_contract: HttpContract = model.http_contract.expect("the room is a model");
        assert_eq!(http_contract.faults.len(), 1);
    }
}

#[test]
fn a_collection_may_have_more_readers_than_what_joins_it() {
    let http_contract: HttpContract = contract_with_record_per_loan(
        "    \\* @served librarian\n    bookLoans",
        "    \\* @served librarian gate\n    bookLoans",
    );
    assert_eq!(http_contract.faults, []);
    assert_eq!(joined_requests(&http_contract).len(), 2);
}

#[test]
fn a_collection_whose_mark_names_no_reader_is_told_once() {
    let http_contract: HttpContract = contract_with_record_per_loan(
        "    \\* @served librarian\n    bookLoans",
        "    \\* @served\n    bookLoans",
    );
    assert_eq!(http_contract.faults.len(), 1);
}
