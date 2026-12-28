//! Tests of the references whose sets are variables or state functions, each on the one invariant
//! `Stated` of `Library.tla`, with the state functions written in the place of `Functions`.

use super::{faults, model_of, node};
use crate::extract::functional_model::FunctionalModel;
use crate::model::{ModelFaultKind, Node, PartReference};

const LIBRARY: &str = include_str!("../fixtures/Library.tla");
const EMPTY_STATEMENT: &str = "Stated ==\n    TRUE\n";
const EMPTY_FUNCTIONS: &str = "Functions ==\n    TRUE\n";

fn model_stating(state_functions: &str, invariant_body: &str) -> FunctionalModel {
    assert!(LIBRARY.contains(EMPTY_STATEMENT) && LIBRARY.contains(EMPTY_FUNCTIONS));
    let module: String = LIBRARY
        .replace(EMPTY_FUNCTIONS, &format!("{state_functions}\n"))
        .replace(EMPTY_STATEMENT, &format!("Stated ==\n{invariant_body}\n"));
    model_of(&[("Library.tla", &module)], &[])
}

/// Every reference as `Part.field -> Part.field`.
fn references(model: &FunctionalModel) -> Vec<String> {
    let mut written: Vec<String> = Vec::new();
    for model_node in &model.nodes {
        let Node::Part(part) = model_node else {
            continue;
        };
        for field in &part.fields {
            for reference in &field.references {
                let reference: &PartReference = reference;
                written.push(format!(
                    "{}.{} -> {}.{}",
                    part.element.name,
                    field.name,
                    node(model, &reference.part_id).name(),
                    reference.field_name
                ));
            }
        }
    }
    written
}

/// What is reported of `Stated`, without the file and the line.
fn unread(model: &FunctionalModel) -> Vec<String> {
    faults(model, ModelFaultKind::InvariantOverTwoParts)
        .into_iter()
        .map(|fault: String| {
            let (_, text) = fault.split_once(' ').expect("a place before the text");
            text.replace(
                "Stated is an invariant over two parts, not read as a reference: ",
                "",
            )
        })
        .collect()
}

fn assert_references(state_functions: &str, invariant_body: &str, expected: &[&str]) {
    let model: FunctionalModel = model_stating(state_functions, invariant_body);
    assert_eq!(references(&model), expected, "{state_functions}");
    assert_eq!(model.faults, [], "{state_functions}");
}

fn assert_unread(state_functions: &str, invariant_body: &str, expected: &[&str]) {
    let model: FunctionalModel = model_stating(state_functions, invariant_body);
    assert_eq!(references(&model), [""; 0], "{state_functions}");
    assert_eq!(unread(&model), expected, "{state_functions}");
}

const LOAN_OF_READER: &str = "Loan.readerKey -> Reader.key";
const LOANS_AMONG_READERS: &str =
    r"    {loan.readerKey : loan \in Loans} \subseteq {reader.key : reader \in readers}";
const LOANS_NOT_FOLLOWED: &str = "the members of Loans are not followed";

#[test]
fn a_variable_that_is_a_collection_is_a_set_of_its_part() {
    for invariant_body in [
        r"    {book.shelfNumber : book \in catalogue.books} \subseteq {shelf.number : shelf \in Members(shelves)}",
        r"    \A book \in catalogue.books : \E shelf \in Members(shelves) : shelf.number = book.shelfNumber",
    ] {
        assert_references("", invariant_body, &["Book.shelfNumber -> Shelf.number"]);
    }
}

#[test]
fn a_state_function_that_flattens_the_parts_of_a_variable_is_followed() {
    for state_functions in [
        r"Loans == UNION {copy.loans : copy \in copies}",
        r"Loans == UNION {{loan : loan \in copy.loans} : copy \in copies}",
        r"Loans == UNION {{[isbn |-> copy.book.isbn, readerKey |-> loan.readerKey] : loan \in copy.loans} : copy \in copies}",
        "Kept == UNION {copy.loans : copy \\in copies}\n\nLoans == Kept",
    ] {
        assert_references(state_functions, LOANS_AMONG_READERS, &[LOAN_OF_READER]);
    }
}

#[test]
fn a_copied_field_belongs_to_the_part_it_is_copied_from() {
    assert_references(
        r"Lent == UNION {{[number |-> copy.book.shelfNumber] : loan \in copy.loans} : copy \in copies}",
        r"    \A lent \in Lent : \E shelf \in Members(shelves) : shelf.number = lent.number",
        &["Book.shelfNumber -> Shelf.number"],
    );
}

#[test]
fn a_state_function_may_be_the_target() {
    assert_references(
        r"Books == {copy.book : copy \in copies}",
        r"    {isbn.shelfNumber : isbn \in catalogue.books} \subseteq {book.isbn : book \in Books}",
        &["Book.shelfNumber -> Book.isbn"],
    );
}

#[test]
fn a_state_function_that_does_more_than_flatten_is_reported() {
    for state_functions in [
        r#"Loans == {loan \in UNION {copy.loans : copy \in copies} : loan.readerKey # "gone"}"#,
        r"Loans == UNION {copy.loans : copy \in {kept \in copies : kept.loans # {}}}",
        r"Loans == (UNION {copy.loans : copy \in copies}) \cup {}",
        r"Loans == UNION {{[readerKey |-> Len(loan.readerKey)] : loan \in copy.loans} : copy \in copies}",
        r"Loans == UNION {Loans : copy \in copies}",
    ] {
        assert_unread(state_functions, LOANS_AMONG_READERS, &[LOANS_NOT_FOLLOWED]);
    }
}

#[test]
fn a_variable_that_is_one_part_is_no_set() {
    assert_unread(
        "",
        r"    {book.shelfNumber : book \in catalogue} \subseteq {shelf.number : shelf \in Members(shelves)}",
        &["the members of catalogue are not followed"],
    );
}

#[test]
fn a_set_of_constants_says_nothing() {
    assert_unread(
        "",
        r"    {text.readerKey : text \in Texts} \subseteq {reader.key : reader \in readers}",
        &[],
    );
}

#[test]
fn a_field_is_no_reference_to_itself() {
    let model: FunctionalModel = model_stating(
        "",
        r"    {reader.key : reader \in readers} \subseteq {other.key : other \in readers}",
    );
    assert_eq!(references(&model), [""; 0]);
}

#[test]
fn another_relation_over_the_members_of_a_state_function_is_reported() {
    for state_functions in [
        r"Loans == UNION {copy.loans : copy \in copies}",
        r"Loans == UNION {{[readerKey |-> loan.readerKey] : loan \in copy.loans} : copy \in copies}",
    ] {
        assert_unread(
            state_functions,
            r"    \A loan \in Loans : \E reader \in readers : reader.key >= loan.readerKey",
            &["it relates Reader.key to Loan.readerKey"],
        );
    }
}
