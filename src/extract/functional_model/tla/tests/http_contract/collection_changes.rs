//! The routes of the actions on a collection: what changes one member, what removes one, and all the
//! rest, which keeps the address of the whole collection.

use super::{actors_of_reading_room, http_contract_of, reading_room_with, replaced, requests_from};
use crate::model::HttpContract;

const CHANGES_ONE_LOAN: &str = "PATCH /api/book-loans/{id}";
const REMOVES_ONE_LOAN: &str = "DELETE /api/book-loans/{id}";
const ANY_OTHER: &str = "POST /api/book-loans";

const LOAN_MADE_LATE: &str =
    "bookLoans' = (bookLoans \\ {bookLoan}) \\cup {[bookLoan EXCEPT !.isLate = TRUE]}";
const LOAN_LEFT_OUT: &str = "bookLoans' = bookLoans \\ {bookLoan}";

/// The one request that does `TriedAction`, which starts with this formula, in the room with these
/// definitions too.
fn request_of_action_beside(other_definitions: &str, formula: &str) -> String {
    request_of_action(&reading_room_trying(other_definitions, formula))
}

fn reading_room_trying(other_definitions: &str, formula: &str) -> String {
    reading_room_with(
        &[&format!(
            "{other_definitions}\n\n\\* What is tried.\n\\* @actor librarian\nTriedAction ==\n    /\\ {formula}\n    /\\ UNCHANGED <<openingHours, visitorCount>>"
        )],
        &["TriedAction"],
    )
}

fn request_of_action(module: &str) -> String {
    let http_contract: HttpContract = http_contract_of(module, &actors_of_reading_room());
    assert_eq!(http_contract.faults, [], "{module}");
    let requests: Vec<String> = requests_from(&http_contract, "action:ReadingRoom/TriedAction");
    assert_eq!(requests.len(), 1, "one route does TriedAction");
    requests[0].clone()
}

/// The request of an action on the loans kept as a function, each by its id.
fn request_of_action_on_loans_by_id(formula: &str) -> String {
    request_of_action(&replaced(
        &reading_room_trying("", formula),
        "bookLoans \\subseteq BookLoan\n",
        "bookLoans \\in [Nat -> BookLoan]\n",
    ))
}

fn assert_requests(expected: &str, formulas: &[&str]) {
    for formula in formulas {
        assert_eq!(request_of_action_beside("", formula), expected, "{formula}");
    }
}

#[test]
fn a_member_put_back_with_other_fields_is_changed() {
    assert_requests(
        CHANGES_ONE_LOAN,
        &[
            &format!("\\E bookLoan \\in bookLoans : {LOAN_MADE_LATE}"),
            &format!("\\E bookLoan \\in LateLoans, day \\in Nat : bookLoan.id # day /\\ {LOAN_MADE_LATE}"),
            "\\E bookLoan \\in bookLoans : bookLoans' =\n            (bookLoans \\ {bookLoan})\n                \\cup {[bookLoan EXCEPT !.isLate = TRUE, !.id = @ + 1]}",
        ],
    );
}

#[test]
fn a_value_replaced_at_one_key_is_a_member_that_is_changed() {
    for formula in [
        "\\E id \\in Nat : bookLoans' = [bookLoans EXCEPT ![id].isLate = TRUE]",
        "\\E id \\in Nat : bookLoans' = [bookLoans EXCEPT ![id].isLate = TRUE, ![id].id = @ + 1]",
        "\\E id \\in Nat, bookLoan \\in BookLoan : bookLoans' = [bookLoans EXCEPT ![id] = bookLoan]",
    ] {
        assert_eq!(
            request_of_action_on_loans_by_id(formula),
            CHANGES_ONE_LOAN,
            "{formula}"
        );
    }
}

#[test]
fn values_replaced_at_two_keys_or_at_one_that_is_no_bound_name_are_any_other_change() {
    for formula in [
        "\\E id, otherId \\in Nat : bookLoans' = [bookLoans EXCEPT ![id].isLate = TRUE, ![otherId].isLate = TRUE]",
        "\\E bookLoan \\in BookLoan : bookLoans' = [bookLoans EXCEPT ![bookLoan.id].isLate = TRUE]",
        "bookLoans' = [bookLoans EXCEPT ![1].isLate = TRUE]",
        "bookLoans' = [bookLoans EXCEPT ![visitorCount].isLate = TRUE]",
        "bookLoans' = [id \\in Nat |-> [bookLoans[id] EXCEPT !.isLate = TRUE]]",
    ] {
        assert_eq!(
            request_of_action_on_loans_by_id(formula),
            ANY_OTHER,
            "{formula}"
        );
    }
}

#[test]
fn a_member_left_out_is_removed() {
    assert_requests(
        REMOVES_ONE_LOAN,
        &[
            &format!("\\E bookLoan \\in bookLoans : {LOAN_LEFT_OUT}"),
            &format!("\\E bookLoan \\in LateLoans : bookLoan.id > 3 /\\ {LOAN_LEFT_OUT}"),
            &format!("\\E bookLoan \\in bookLoans : LET isOld == bookLoan.id < 9 IN isOld /\\ {LOAN_LEFT_OUT}"),
        ],
    );
}

#[test]
fn a_member_added_goes_to_the_collection() {
    assert_requests(
        ANY_OTHER,
        &[
            "\\E bookLoan \\in BookLoan : bookLoans' = bookLoans \\cup {bookLoan}",
            "bookLoans' = bookLoans \\cup {[id |-> 1, isLate |-> FALSE]}",
        ],
    );
}

#[test]
fn several_members_at_once_go_to_the_collection() {
    assert_requests(
        ANY_OTHER,
        &[
            "bookLoans' = bookLoans \\ LateLoans",
            "bookLoans' = {[bookLoan EXCEPT !.isLate = TRUE] : bookLoan \\in bookLoans}",
            "\\E one, other \\in bookLoans : bookLoans' = bookLoans \\ {one, other}",
            "\\E someLoans \\in SUBSET bookLoans : bookLoans' = bookLoans \\ someLoans",
            "\\E bookLoan \\in bookLoans : bookLoans' = bookLoans \\ {bookLoan} \\ LateLoans",
            "\\E bookLoan \\in bookLoans : bookLoans' = (bookLoans \\ {bookLoan}) \\cup {[bookLoan EXCEPT !.id = 1], [bookLoan EXCEPT !.id = 2]}",
        ],
    );
}

#[test]
fn another_order_or_another_form_of_a_change_goes_to_the_collection() {
    assert_requests(
        ANY_OTHER,
        &[
            "\\E bookLoan \\in bookLoans : bookLoans' = {[bookLoan EXCEPT !.isLate = TRUE]} \\cup (bookLoans \\ {bookLoan})",
            "\\E bookLoan \\in bookLoans : bookLoans' = {other \\in bookLoans : other.id # bookLoan.id} \\cup {[bookLoan EXCEPT !.isLate = TRUE]}",
            "\\E bookLoan \\in bookLoans : bookLoans' = {other \\in bookLoans : other # bookLoan}",
            "\\E bookLoan \\in bookLoans : bookLoans' = (bookLoans \\ {bookLoan}) \\cup {[id |-> bookLoan.id, isLate |-> TRUE]}",
            "\\E one, other \\in bookLoans : bookLoans' = (bookLoans \\ {one}) \\cup {[other EXCEPT !.isLate = TRUE]}",
            "\\E bookLoan \\in bookLoans : bookLoans' = LateLoans \\ {bookLoan}",
            "bookLoans' = bookLoans \\ {CHOOSE bookLoan \\in bookLoans : TRUE}",
            "bookLoans' \\in SUBSET bookLoans",
        ],
    );
}

#[test]
fn only_a_name_that_there_is_binds_is_one_member() {
    assert_requests(
        ANY_OTHER,
        &[
            &format!("\\A bookLoan \\in bookLoans : {LOAN_LEFT_OUT}"),
            &format!("\\E bookLoan \\in bookLoans : \\A bookLoan \\in LateLoans : {LOAN_LEFT_OUT}"),
        ],
    );
}

#[test]
fn a_definition_that_binds_the_member_and_changes_it_is_followed() {
    assert_eq!(
        request_of_action_beside(
            &format!("OneIsLate == \\E bookLoan \\in bookLoans : {LOAN_MADE_LATE}"),
            "OneIsLate"
        ),
        CHANGES_ONE_LOAN
    );
}

#[test]
fn a_member_passed_as_a_parameter_is_not_followed() {
    for (change, name) in [(LOAN_MADE_LATE, "MarkLate"), (LOAN_LEFT_OUT, "Forget")] {
        assert_eq!(
            request_of_action_beside(
                &format!("{name}(bookLoan) == {change}"),
                &format!("\\E bookLoan \\in bookLoans : {name}(bookLoan)")
            ),
            ANY_OTHER
        );
    }
}

#[test]
fn an_action_called_with_a_member_by_next_goes_to_the_collection() {
    let module: String = replaced(
        &replaced(
            &reading_room_trying("", LOAN_LEFT_OUT),
            "TriedAction ==",
            "TriedAction(bookLoan) ==",
        ),
        "Next == TriedAction",
        "Next == (\\E bookLoan \\in bookLoans : TriedAction(bookLoan))",
    );
    assert_eq!(request_of_action(&module), ANY_OTHER);
}

#[test]
fn branches_that_do_the_same_thing_do_it_together_and_others_do_neither() {
    let in_branches = |change: &str, other_change: &str| -> String {
        format!(
            "\\E bookLoan \\in bookLoans : IF bookLoan.isLate THEN {change} ELSE {other_change}"
        )
    };
    assert_requests(
        CHANGES_ONE_LOAN,
        &[
            &in_branches(LOAN_MADE_LATE, LOAN_MADE_LATE),
            &in_branches(LOAN_MADE_LATE, "UNCHANGED bookLoans"),
        ],
    );
    assert_requests(
        REMOVES_ONE_LOAN,
        &[&in_branches(LOAN_LEFT_OUT, LOAN_LEFT_OUT)],
    );
    assert_requests(ANY_OTHER, &[&in_branches(LOAN_MADE_LATE, LOAN_LEFT_OUT)]);
}

#[test]
fn any_other_use_of_the_next_value_sends_the_action_to_the_collection() {
    for condition in [
        "bookLoans' # {}",
        "{} # bookLoans'",
        "(\\A other \\in bookLoans' : other.id > 3)",
        "LoansAreLeft",
    ] {
        assert_eq!(
            request_of_action_beside(
                "LoansAreLeft == bookLoans' # {}",
                &format!("\\E bookLoan \\in bookLoans : {LOAN_LEFT_OUT} /\\ {condition}")
            ),
            ANY_OTHER,
            "{condition}"
        );
    }
}

#[test]
fn an_action_without_a_body_goes_to_the_collection() {
    let module: String = replaced(
        &reading_room_with(&[], &["TriedAction"]),
        "CONSTANT None\n",
        "CONSTANT None\n\n\\* What is tried.\n\\* @action\n\\* @actor librarian\n\\* @changes bookLoans\nCONSTANT TriedAction\n",
    );
    let http_contract: HttpContract = http_contract_of(&module, &actors_of_reading_room());
    assert_eq!(
        requests_from(&http_contract, "action:ReadingRoom/TriedAction"),
        [ANY_OTHER]
    );
}
