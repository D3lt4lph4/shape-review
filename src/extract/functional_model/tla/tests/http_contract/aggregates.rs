//! Whether a variable is one aggregate or a collection, read from its shape in `TypeOk`: a collection
//! is read as a list, and at an address that ends with the id of a member.

use super::{
    actors_of_reading_room, http_contract_of, http_contract_with, reading_room, routes_from,
    written_faults,
};
use crate::model::{HttpContract, HttpContractFaultKind, HttpMethod};

const SHAPE_OF_BOOK_LOANS: &str = "bookLoans \\subseteq BookLoan\n";
/// The line of the variable `bookLoans`.
const PLACE_OF_BOOK_LOANS: &str = "ReadingRoom.tla:13 bookLoans";

/// The contract of the room where `TypeOk` says this of `bookLoans`.
fn http_contract_with_shape(conjunct: &str) -> HttpContract {
    http_contract_with(SHAPE_OF_BOOK_LOANS, &format!("{conjunct}\n"))
}

/// The addresses `bookLoans` is read at, and the method of the action that adds to it.
fn addresses_and_method(conjunct: &str) -> (Vec<String>, HttpMethod) {
    let http_contract: HttpContract = http_contract_with_shape(conjunct);
    assert_eq!(http_contract.faults, [], "{conjunct}");
    let addresses: Vec<String> = routes_from(&http_contract, "variable:ReadingRoom/bookLoans")
        .into_iter()
        .map(|(method, address): (HttpMethod, &str)| {
            assert_eq!(method, HttpMethod::Get);
            address.to_string()
        })
        .collect();
    let [(method, "/api/book-loans")] =
        routes_from(&http_contract, "action:ReadingRoom/LendBook")[..]
    else {
        panic!("one route changes bookLoans");
    };
    (addresses, method)
}

#[test]
fn a_set_a_sequence_and_a_function_are_collections() {
    for conjunct in [
        "bookLoans \\subseteq BookLoan",
        "bookLoans \\in SUBSET BookLoan",
        "bookLoans \\in (SUBSET (BookLoan))",
        "bookLoans \\in Seq(BookLoan)",
        "bookLoans \\in [Nat -> BookLoan]",
        "bookLoans \\in [Nat -> BookLoan \\cup {None}]",
        "bookLoans \\subseteq Nat",
        "bookLoans \\subseteq [id : Nat, tags : SUBSET BookLoan]",
        "bookLoans \\in [Nat -> SUBSET Nat]",
    ] {
        assert_eq!(
            addresses_and_method(conjunct),
            (
                vec![
                    "/api/book-loans".to_string(),
                    "/api/book-loans/{id}".to_string()
                ],
                HttpMethod::Post
            ),
            "{conjunct}"
        );
    }
}

#[test]
fn a_part_and_a_plain_value_are_one_aggregate() {
    for conjunct in [
        "bookLoans \\in BookLoan",
        "bookLoans \\in BookLoan \\cup {None}",
        "bookLoans \\in Nat",
        "bookLoans \\in {\"on\", \"off\"}",
        "bookLoans \\in Nat \\cup BOOLEAN",
        "bookLoans \\in [lent : SUBSET BookLoan]",
        "bookLoans \\in [lent : SUBSET BookLoan, givenBack : Seq(BookLoan), limit : Nat]",
    ] {
        assert_eq!(
            addresses_and_method(conjunct),
            (vec!["/api/book-loans".to_string()], HttpMethod::Put),
            "{conjunct}"
        );
    }
}

#[test]
fn a_name_is_followed_to_its_definition() {
    let module: String = reading_room()
        .replace(
            "\\* What is kept has its shape.",
            "SetsOfLoans == SUBSET BookLoan\n\n\\* What is kept has its shape.",
        )
        .replace(SHAPE_OF_BOOK_LOANS, "bookLoans \\in SetsOfLoans\n");
    let http_contract: HttpContract = http_contract_of(&module, &actors_of_reading_room());
    assert_eq!(http_contract.faults, []);
    assert_eq!(
        routes_from(&http_contract, "variable:ReadingRoom/bookLoans"),
        [
            (HttpMethod::Get, "/api/book-loans"),
            (HttpMethod::Get, "/api/book-loans/{id}")
        ]
    );
}

#[test]
fn a_shape_that_is_no_aggregate_is_reported_and_gives_no_route() {
    for (conjunct, what_is_wrong) in [
        ("visitorCount >= 0", "is given no shape by TypeOk"),
        (
            "bookLoans \\in BookLoan \\cup OpeningHours",
            "holds things of several kinds",
        ),
        (
            "bookLoans \\subseteq (BookLoan \\cup Nat)",
            "holds things of several kinds",
        ),
        (
            "bookLoans \\in [Nat -> SUBSET BookLoan]",
            "is a collection of collections",
        ),
        (
            "bookLoans \\in [lent : SUBSET BookLoan, givenBack : Seq(BookLoan)]",
            "is several collections side by side (lent, givenBack): each is to be a variable",
        ),
    ] {
        let http_contract: HttpContract = http_contract_with_shape(conjunct);
        assert_eq!(
            written_faults(&http_contract),
            [format!("{PLACE_OF_BOOK_LOANS} {what_is_wrong}")]
        );
        assert_eq!(
            http_contract.faults[0].kind,
            HttpContractFaultKind::VariableWithoutAggregate
        );
        assert_eq!(
            routes_from(&http_contract, "variable:ReadingRoom/bookLoans"),
            []
        );
        assert_eq!(
            routes_from(&http_contract, "action:ReadingRoom/LendBook"),
            []
        );
    }
}
