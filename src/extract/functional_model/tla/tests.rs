//! Tests of the conventions, on TLA+ files that the official parser accepts (`fixtures/`).

mod actions_in_steps;
mod actors;
mod cover;
mod http_contract;
mod matches_between_parts;
mod models_in_folders;
mod processes;
mod references_between_parts;
mod references_over_sets;
mod served;

use super::super::code_reference::CodeAtCommit;
use super::super::FunctionalModel;
use super::{functional_model, TlaFile};
use crate::extract::Snapshot;
use crate::model::{
    Cover, HeldPart, Link, LinkKind, ModelElement, ModelFault, ModelFaultKind, Multiplicity, Node,
    PartField, TlaPlace,
};
use std::path::Path;

/// The two tills: the one that is checked, with what it shares with the safe, and the safe.
const TILL_FILES: [(&str, &str); 3] = [
    ("Safe.tla", include_str!("fixtures/Safe.tla")),
    ("Till.tla", include_str!("fixtures/Till.tla")),
    ("TillAmounts.tla", include_str!("fixtures/TillAmounts.tla")),
];
const DECLARED_TILL: (&str, &str) = (
    "DeclaredTill.tla",
    include_str!("fixtures/DeclaredTill.tla"),
);
const TILL_CONFIGURATION: (&str, &str) = ("Till.cfg", include_str!("fixtures/Till.cfg"));
const FAULTY_FILES: [(&str, &str); 2] = [
    ("Faulty.tla", include_str!("fixtures/Faulty.tla")),
    (
        "FaultyShared.tla",
        include_str!("fixtures/FaultyShared.tla"),
    ),
];
const UNEXTENDED: (&str, &str) = ("Unextended.tla", include_str!("fixtures/Unextended.tla"));

/// The desk that lends books, with the line endings the tests write, however git checked it out.
fn loan_desk() -> String {
    include_str!("fixtures/loan_desk/LoanDesk.tla").replace("\r\n", "\n")
}

/// The module that declares its actors.
fn actors_of_loan_desk() -> String {
    include_str!("fixtures/loan_desk/actors/Actors.tla").replace("\r\n", "\n")
}

/// The model of these two modules of the desk.
fn loan_desk_of(module: &str, actors_module: &str) -> FunctionalModel {
    model_of(
        &[
            ("LoanDesk.tla", module),
            ("actors/Actors.tla", actors_module),
        ],
        &[],
    )
}

/// That desk with `written` replaced by `replacement`.
fn loan_desk_with(written: &str, replacement: &str) -> FunctionalModel {
    let module: String = loan_desk();
    assert!(module.contains(written), "the module holds {written}");
    loan_desk_of(
        &module.replace(written, replacement),
        &actors_of_loan_desk(),
    )
}

fn tla_file((name, text): (&str, &str)) -> TlaFile {
    TlaFile {
        path: format!("model/tla/{name}"),
        text: text.to_string(),
    }
}

/// The model of these files in a repository without code.
fn model_of(
    module_files: &[(&str, &str)],
    configuration_files: &[(&str, &str)],
) -> FunctionalModel {
    let snapshot: Snapshot = Snapshot::default();
    let modules: Vec<TlaFile> = module_files.iter().copied().map(tla_file).collect();
    let configurations: Vec<TlaFile> = configuration_files.iter().copied().map(tla_file).collect();
    let code: CodeAtCommit = CodeAtCommit::new(Path::new("no repository"), &[], &snapshot);
    functional_model(&modules, &configurations, &code).expect("nothing is read from a repository")
}

fn till() -> FunctionalModel {
    model_of(&TILL_FILES, &[TILL_CONFIGURATION])
}

fn declared_till() -> FunctionalModel {
    model_of(
        &[TILL_FILES.as_slice(), &[DECLARED_TILL]].concat(),
        &[TILL_CONFIGURATION],
    )
}

fn node<'m>(model: &'m FunctionalModel, id: &str) -> &'m Node {
    model
        .nodes
        .iter()
        .find(|node| node.id() == id)
        .unwrap_or_else(|| panic!("no element {id}"))
}

fn element<'m>(model: &'m FunctionalModel, id: &str) -> &'m ModelElement {
    match node(model, id) {
        Node::Variable(variable) => &variable.element,
        Node::Part(part) => &part.element,
        Node::Action(action) => &action.element,
        Node::StateFunction(state_function) => &state_function.element,
        Node::Invariant(invariant) => &invariant.element,
        _ => panic!("{id} is not a named element"),
    }
}

fn ids_starting_with<'m>(model: &'m FunctionalModel, start: &str) -> Vec<&'m str> {
    model
        .nodes
        .iter()
        .map(Node::id)
        .filter(|id| id.starts_with(start))
        .collect()
}

/// What an element leads to by the links of one kind.
fn linked_from<'m>(model: &'m FunctionalModel, id: &str, link_kind: LinkKind) -> Vec<&'m str> {
    let is_wanted = |link: &&Link| link.from == id && link.kind == link_kind;
    model
        .links
        .iter()
        .filter(is_wanted)
        .map(|link| link.to.as_str())
        .collect()
}

fn cover(model: &FunctionalModel, id: &str) -> Option<Cover> {
    element(model, id).cover
}

/// Each fault of a kind as `file:line text`, without the folder of the file.
fn faults(model: &FunctionalModel, kind: ModelFaultKind) -> Vec<String> {
    let is_wanted = |fault: &&ModelFault| fault.kind == kind;
    model
        .faults
        .iter()
        .filter(is_wanted)
        .map(|fault| {
            format!(
                "{}:{} {}",
                fault.place.file.replace("model/tla/", ""),
                fault.place.line,
                fault.text
            )
        })
        .collect()
}

#[test]
fn a_module_that_declares_variables_is_a_model_with_the_comment_under_its_header() {
    let model: FunctionalModel = till();
    assert_eq!(
        ids_starting_with(&model, "model:"),
        ["model:Safe", "model:Till"]
    );
    let Node::Model(till) = node(&model, "model:Till") else {
        panic!("a model");
    };
    assert_eq!(
        till.sentence,
        "A till that keeps an amount and the payments it comes from."
    );
}

#[test]
fn a_file_that_follows_the_conventions_has_no_fault() {
    assert_eq!(till().faults, []);
    assert_eq!(declared_till().faults, []);
}

#[test]
fn a_shared_definition_is_there_once_with_the_models_that_use_it() {
    let model: FunctionalModel = till();
    assert_eq!(
        ids_starting_with(&model, "stateFunction:TillAmounts/"),
        ["stateFunction:TillAmounts/Amounts"]
    );
    assert_eq!(
        element(&model, "stateFunction:TillAmounts/Amounts").models,
        ["model:Safe", "model:Till"]
    );
}

#[test]
fn a_variable_has_the_comment_on_its_line_or_above_it() {
    let model: FunctionalModel = till();
    assert_eq!(
        element(&model, "variable:Till/amount").sentence,
        "The money in the till."
    );
    let payments: &Node = node(&model, "variable:Till/payments");
    assert_eq!(
        element(&model, payments.id()).sentence,
        "Every payment since the till was emptied, in the order they came."
    );
    let references: Vec<&str> = payments
        .code_references()
        .iter()
        .map(|code| code.reference.as_str())
        .collect();
    assert_eq!(references, ["src/till.rs::Till", "src/payment.rs::Payment"]);
}

#[test]
fn an_element_says_the_line_it_stands_on_and_its_body() {
    let model: FunctionalModel = till();
    let expected_amount: &ModelElement = element(&model, "stateFunction:Till/ExpectedAmount");
    let place: &TlaPlace = expected_amount.place.as_ref().expect("a place");
    let written_line: Option<&str> = TILL_FILES[1].1.lines().nth(place.line - 1);
    assert_eq!(place.file, "model/tla/Till.tla");
    assert_eq!(written_line, Some("ExpectedAmount == Sum(payments)"));
    assert_eq!(expected_amount.definition.as_deref(), Some("Sum(payments)"));
}

#[test]
fn a_set_of_records_is_a_part_with_its_fields() {
    let model: FunctionalModel = till();
    let Node::Part(drawer) = node(&model, "part:Till/Drawer") else {
        panic!("a part");
    };
    let field = |name: &str, set: &str, held_parts: Vec<HeldPart>| PartField {
        name: name.to_string(),
        set: set.to_string(),
        held_parts,
        references: vec![],
    };
    assert_eq!(
        drawer.fields,
        [
            field("number", "Drawers", vec![]),
            field(
                "customers",
                "SUBSET Customer",
                vec![held_part("part:Till/Customer", Multiplicity::Many)]
            ),
            field(
                "history",
                "[Drawers -> Seq(Payment)]",
                vec![held_part("part:TillAmounts/Payment", Multiplicity::Many)]
            ),
        ]
    );
    assert_eq!(drawer.element.sentence, "A drawer that is open.");
}

fn held_part(part_id: &str, multiplicity: Multiplicity) -> HeldPart {
    HeldPart {
        part_id: part_id.to_string(),
        multiplicity,
    }
}

fn parts_held_by_variable<'m>(model: &'m FunctionalModel, id: &str) -> &'m [HeldPart] {
    let Node::Variable(variable) = node(model, id) else {
        panic!("a variable");
    };
    &variable.held_parts
}

/// The multiplicity of the part `Payment` in a field whose values are from `set`.
fn multiplicity_in(set: &str) -> Multiplicity {
    let customer: String = TILL_FILES[1].1.replace(
        "lastPayment : Payment \\cup {[amount |-> 0, byCard |-> FALSE]}",
        &format!("lastPayment : {set}"),
    );
    let model: FunctionalModel = model_of(
        &[TILL_FILES[0], ("Till.tla", &customer), TILL_FILES[2]],
        &[],
    );
    let Node::Part(customer) = node(&model, "part:Till/Customer") else {
        panic!("a part");
    };
    let last_payment: &PartField = &customer.fields[1];
    assert_eq!(last_payment.set, set);
    assert_eq!(last_payment.held_parts.len(), 1, "{set} holds one part");
    last_payment.held_parts[0].multiplicity
}

#[test]
fn a_set_a_sequence_or_a_function_of_a_part_holds_many() {
    for set in [
        "SUBSET Payment",
        "Seq(Payment)",
        "[Drawers -> Payment]",
        "SUBSET (Payment \\cup {None})",
        "Seq(Payment \\cup {None})",
        "SUBSET Payment \\cup {None}",
        "[last : SUBSET Payment]",
    ] {
        assert_eq!(multiplicity_in(set), Multiplicity::Many, "{set}");
    }
}

#[test]
fn a_part_or_none_is_optional() {
    for set in [
        "Payment \\cup {None}",
        "{None} \\cup Payment",
        "(Payment \\cup {None})",
        "Payment \\cup {None} \\cup {Nobody}",
    ] {
        assert_eq!(multiplicity_in(set), Multiplicity::Optional, "{set}");
    }
}

#[test]
fn a_part_that_no_set_repeats_is_held_once() {
    for set in [
        "Payment",
        "Payment \\cup {[amount |-> 0]}",
        "{payment \\in Payment : payment.byCard}",
        "[drawers : SUBSET Drawers, last : Payment]",
    ] {
        assert_eq!(multiplicity_in(set), Multiplicity::One, "{set}");
    }
}

#[test]
fn a_part_named_twice_in_a_set_is_held_as_the_widest_says() {
    assert_eq!(
        multiplicity_in("Payment \\cup Seq(Payment)"),
        Multiplicity::Many
    );
}

#[test]
fn a_part_holds_the_parts_that_the_sets_of_its_fields_name() {
    let model: FunctionalModel = till();
    assert_eq!(
        linked_from(&model, "part:Till/Drawer", LinkKind::Holds),
        ["part:Till/Customer", "part:TillAmounts/Payment"]
    );
    assert_eq!(
        linked_from(&model, "part:Till/Customer", LinkKind::Holds),
        ["part:TillAmounts/Payment"]
    );
}

#[test]
fn a_variable_holds_the_parts_of_the_set_it_is_said_to_be_in() {
    let model: FunctionalModel = till();
    assert_eq!(
        linked_from(&model, "variable:Till/drawer", LinkKind::Holds),
        ["part:Till/Drawer"]
    );
    assert_eq!(
        linked_from(&model, "variable:Till/payments", LinkKind::Holds),
        ["part:TillAmounts/Payment"]
    );
    assert_eq!(
        linked_from(&model, "variable:Safe/lastPayments", LinkKind::Holds),
        ["part:TillAmounts/Payment"]
    );
}

#[test]
fn a_variable_says_how_many_of_its_root_part_it_holds() {
    let model: FunctionalModel = till();
    assert_eq!(
        parts_held_by_variable(&model, "variable:Till/drawer"),
        [held_part("part:Till/Drawer", Multiplicity::One)]
    );
    assert_eq!(
        parts_held_by_variable(&model, "variable:Till/payments"),
        [held_part("part:TillAmounts/Payment", Multiplicity::Many)]
    );
}

#[test]
fn a_variable_that_is_a_subset_of_a_part_holds_many() {
    let till: String = TILL_FILES[1]
        .1
        .replace("payments \\in Seq(Payment)", "payments \\subseteq Payment");
    let model: FunctionalModel = model_of(
        &[TILL_FILES[0], ("Till.tla", &till), TILL_FILES[2]],
        &[TILL_CONFIGURATION],
    );
    assert_eq!(
        parts_held_by_variable(&model, "variable:Till/payments"),
        [held_part("part:TillAmounts/Payment", Multiplicity::Many)]
    );
}

#[test]
fn a_variable_in_a_set_that_names_no_part_has_no_root_part() {
    assert_eq!(parts_held_by_variable(&till(), "variable:Till/amount"), []);
}

#[test]
fn the_alternatives_of_next_are_the_actions() {
    let model: FunctionalModel = till();
    assert_eq!(
        ids_starting_with(&model, "action:"),
        [
            "action:Safe/Save",
            "action:Safe/Wait",
            "action:Safe/Empty",
            "action:Till/PayIn",
            "action:Till/Empty",
            "action:Till/OpenDrawer"
        ]
    );
}

#[test]
fn the_actions_of_a_model_that_another_extends_are_in_both() {
    assert_eq!(
        element(&declared_till(), "action:Till/PayIn").models,
        ["model:Till", "model:DeclaredTill"]
    );
}

#[test]
fn an_action_changes_what_it_primes_and_not_what_it_keeps() {
    let model: FunctionalModel = till();
    let changed = |id: &str| linked_from(&model, id, LinkKind::Changes);
    assert_eq!(
        changed("action:Till/PayIn"),
        ["variable:Till/amount", "variable:Till/payments"]
    );
    assert_eq!(
        changed("action:Till/Empty"),
        ["variable:Till/amount", "variable:Till/payments"]
    );
    // `Shown'` reaches the amount too, which the action keeps.
    assert_eq!(changed("action:Till/OpenDrawer"), ["variable:Till/drawer"]);
    assert!(changed("action:Safe/Wait").is_empty());
}

#[test]
fn an_element_reads_variables_through_the_definitions_it_names() {
    let model: FunctionalModel = till();
    let read = |id: &str| linked_from(&model, id, LinkKind::Reads);
    assert_eq!(
        read("stateFunction:Till/ExpectedAmount"),
        ["variable:Till/payments"]
    );
    assert_eq!(
        read("invariant:Till/AmountIsPaid"),
        ["variable:Till/amount", "variable:Till/payments"]
    );
    assert_eq!(
        read("action:Till/PayIn"),
        ["variable:Till/amount", "variable:Till/payments"]
    );
    assert!(read("action:Till/Empty").is_empty());
}

#[test]
fn an_invariant_is_built_from_the_state_functions_it_names() {
    let model: FunctionalModel = till();
    assert_eq!(
        linked_from(&model, "invariant:Till/AmountIsPaid", LinkKind::BuiltFrom),
        ["stateFunction:Till/ExpectedAmount"]
    );
    assert_eq!(
        linked_from(
            &model,
            "stateFunction:Till/ExpectedAmount",
            LinkKind::BuiltFrom
        ),
        ["stateFunction:Till/Sum"]
    );
    assert!(linked_from(&model, "stateFunction:Till/Sum", LinkKind::BuiltFrom).is_empty());
}

#[test]
fn an_invariant_is_kept_by_the_actions_that_change_what_it_reads() {
    let model: FunctionalModel = till();
    assert_eq!(
        linked_from(&model, "invariant:Till/AmountIsPaid", LinkKind::KeptBy),
        ["action:Till/PayIn", "action:Till/Empty"]
    );
}

#[test]
fn invariants_come_from_the_configurations_and_from_their_mark() {
    let model: FunctionalModel = till();
    assert_eq!(
        ids_starting_with(&model, "invariant:Till/"),
        [
            "invariant:Till/TypeOk",
            "invariant:Till/AmountIsPaid",
            "invariant:Till/EmptiedInTheEnd",
            "invariant:Till/NoPaymentAboveAmount"
        ]
    );
}

#[test]
fn what_only_the_checker_needs_is_left_out() {
    let model: FunctionalModel = till();
    for name in ["Init", "Next", "vars", "Spec", "FewPayments"] {
        assert!(
            !model.nodes.iter().any(|node| node.name() == name),
            "{name}"
        );
    }
}

#[test]
fn a_case_with_several_arms_is_not_a_temporal_formula() {
    let model: FunctionalModel = till();
    assert_eq!(
        element(&model, "stateFunction:Till/Size").sentence,
        "The size of the till, in words."
    );
}

#[test]
fn a_recursive_definition_has_the_comment_above_its_recursive_line() {
    let model: FunctionalModel = till();
    assert_eq!(
        element(&model, "stateFunction:Till/Sum").sentence,
        "The amounts of these payments together."
    );
}

#[test]
fn a_function_defined_with_brackets_is_a_definition() {
    let model: FunctionalModel = till();
    assert_eq!(
        element(&model, "stateFunction:Till/DrawerBeside")
            .definition
            .as_deref(),
        Some("[number \\in Drawers] number + 1")
    );
}

#[test]
fn a_comment_marked_as_an_assumption_is_one_whatever_its_form() {
    let model: FunctionalModel = till();
    assert_eq!(
        ids_starting_with(&model, "assumption:"),
        [
            "assumption:Till/Nobody takes money without saying so.",
            "assumption:TillAmounts/An amount is counted in whole euros."
        ]
    );
}

#[test]
fn what_a_configuration_runs_is_checked() {
    let model: FunctionalModel = till();
    for id in [
        "invariant:Till/AmountIsPaid",
        "stateFunction:Till/ExpectedAmount",
        "stateFunction:Till/Sum",
        "variable:Till/payments",
        "part:Till/Drawer",
        "action:Till/PayIn",
    ] {
        assert_eq!(cover(&model, id), Some(Cover::Checked), "{id}");
    }
}

#[test]
fn what_only_a_test_states_is_tested() {
    let model: FunctionalModel = till();
    assert_eq!(
        cover(&model, "invariant:Till/NoPaymentAboveAmount"),
        Some(Cover::Tested)
    );
    assert_eq!(
        cover(&model, "stateFunction:Till/LargestPaid"),
        Some(Cover::Tested)
    );
}

#[test]
fn what_no_check_and_no_test_reaches_is_declared() {
    let model: FunctionalModel = till();
    assert_eq!(
        cover(&model, "stateFunction:Till/Size"),
        Some(Cover::Declared)
    );
    assert_eq!(cover(&model, "action:Safe/Save"), Some(Cover::Declared));
}

#[test]
fn a_configuration_checks_only_the_actions_of_the_steps_it_takes() {
    let configuration: String = TILL_CONFIGURATION
        .1
        .replace("SPECIFICATION Spec", "INIT Init\nNEXT Empty");
    let model: FunctionalModel =
        model_of(&TILL_FILES, &[("Till_only_emptied.cfg", &configuration)]);
    assert_eq!(cover(&model, "action:Till/Empty"), Some(Cover::Checked));
    assert_eq!(cover(&model, "action:Till/PayIn"), Some(Cover::Declared));
}

#[test]
fn a_declared_constant_operator_is_what_its_marks_say() {
    let model: FunctionalModel = declared_till();
    let may_open: &str = "stateFunction:DeclaredTill/MayOpen";
    assert_eq!(element(&model, may_open).definition, None);
    // A list of names may go on on the next line.
    assert_eq!(
        linked_from(&model, may_open, LinkKind::Reads),
        ["variable:Till/drawer", "variable:DeclaredTill/cashier"]
    );
    let Node::Action(take_over) = node(&model, "action:DeclaredTill/TakeOver") else {
        panic!("an action");
    };
    assert_eq!(
        take_over.precondition.as_deref(),
        Some("The till is counted and the drawer is shut.")
    );
    assert_eq!(
        linked_from(&model, "action:DeclaredTill/TakeOver", LinkKind::Changes),
        ["variable:DeclaredTill/cashier"]
    );
}

#[test]
fn a_declared_invariant_is_linked_through_the_state_function_it_names() {
    let model: FunctionalModel = declared_till();
    let invariant_id: &str = "invariant:DeclaredTill/OnlyWhoMayOpens";
    assert_eq!(
        linked_from(&model, invariant_id, LinkKind::BuiltFrom),
        ["stateFunction:DeclaredTill/MayOpen"]
    );
    assert_eq!(
        linked_from(&model, invariant_id, LinkKind::KeptBy),
        ["action:Till/OpenDrawer", "action:DeclaredTill/TakeOver"]
    );
    assert_eq!(
        cover(&model, "stateFunction:DeclaredTill/MayOpen"),
        Some(Cover::Tested)
    );
}

// ----- what is reported -----

fn faulty() -> FunctionalModel {
    model_of(&FAULTY_FILES, &[])
}

#[test]
fn a_mark_that_does_not_exist_or_is_not_well_written_is_reported() {
    assert_eq!(
        faults(&faulty(), ModelFaultKind::UnknownMark),
        [
            "Faulty.tla:11 the mark @cdoe does not exist",
            "Faulty.tla:14 @code src/till.rs is not written path::name",
            "Faulty.tla:60 \"and said again.\" stands after a mark: a sentence comes before the marks",
        ]
    );
}

#[test]
fn a_mark_on_something_it_says_nothing_of_is_reported() {
    assert_eq!(
        faults(&faulty(), ModelFaultKind::MisplacedMark),
        [
            "Faulty.tla:3 @code says nothing of a module",
            "Faulty.tla:7 @test does not fit count, which is a variable",
            "Faulty.tla:24 @reads does not fit Reading, which is a state function",
            "Faulty.tla:27 @code does not fit Next, which is not shown",
            "Faulty.tla:38 @changes does not fit Said, which is a state function without a body",
            "Faulty.tla:41 @code does not fit Limit, which is no element of the model",
            "Faulty.tla:46 @code stands above no definition and no declaration",
            "Faulty.tla:49 @code does not fit Quick, which is not shown",
            "Faulty.tla:51 @code stands above no definition and no declaration",
            "Faulty.tla:54 @assumption has no sentence above it, or stands inside a definition",
        ]
    );
}

#[test]
fn a_name_in_a_mark_that_stands_for_nothing_or_for_another_kind_is_reported() {
    assert_eq!(
        faults(&faulty(), ModelFaultKind::WrongNameInMark),
        [
            "Faulty.tla:37 @reads names nothing, which no module declares",
            "Faulty.tla:37 @reads names Wrong, which is not a variable",
        ]
    );
}

#[test]
fn an_alternative_of_next_that_is_not_a_definition_alone_is_reported() {
    assert_eq!(
        faults(&faulty(), ModelFaultKind::UnfollowedNext),
        [
            "Faulty.tla:29 the alternative `count = 0 /\\ AddOne` of Next is not a definition named alone",
            "Faulty.tla:30 the alternative `UNCHANGED <<count, other>>` of Next is not a definition named alone",
        ]
    );
}

#[test]
fn a_change_that_is_not_an_alternative_of_next_is_reported_with_its_missing_code() {
    let model: FunctionalModel = faulty();
    assert_eq!(
        faults(&model, ModelFaultKind::ChangeOutsideNext),
        ["Faulty.tla:19 AddOne changes count and is not an alternative of Next"]
    );
    assert_eq!(
        faults(&model, ModelFaultKind::MissingCode),
        ["Faulty.tla:18 AddOne: no file src/gone.rs"]
    );
}

#[test]
fn a_constant_operator_without_a_kind_is_reported() {
    assert_eq!(
        faults(&faulty(), ModelFaultKind::ConstantWithoutKind),
        ["Faulty.tla:34 Unsaid is declared without a mark that says its kind: @state_function, @action or @invariant"]
    );
}

#[test]
fn text_that_is_not_read_is_reported() {
    assert_eq!(
        faults(&faulty(), ModelFaultKind::UnreadText),
        [
            "Faulty.tla:44 `Indented` starts nothing that is read here",
            "Faulty.tla:56 the definitions that this INSTANCE brings are not read",
            "Faulty.tla:63 the module Inner inside this one is not read",
        ]
    );
}

#[test]
fn what_is_reported_does_not_break_the_rest_of_the_model() {
    let model: FunctionalModel = faulty();
    assert_eq!(
        ids_starting_with(&model, "variable:"),
        ["variable:Faulty/count", "variable:Faulty/other"]
    );
    assert_eq!(
        ids_starting_with(&model, "action:"),
        ["action:Faulty/AddTwice"]
    );
    assert_eq!(
        linked_from(&model, "action:Faulty/AddTwice", LinkKind::Changes),
        ["variable:Faulty/count", "variable:Faulty/other"]
    );
}

#[test]
fn an_invariant_that_no_module_defines_is_reported() {
    let configuration: &str = "SPECIFICATION Spec\nINVARIANTS\n    TypeOk\n    Gone\n";
    let model: FunctionalModel = model_of(&TILL_FILES, &[("Till.cfg", configuration)]);
    assert_eq!(
        faults(&model, ModelFaultKind::UndefinedInvariant),
        ["Till.cfg:4 Gone is to be checked, and no module defines it"]
    );
}

#[test]
fn a_configuration_or_a_module_that_belongs_to_nothing_is_reported() {
    let model: FunctionalModel = model_of(
        &[TILL_FILES.as_slice(), &[UNEXTENDED]].concat(),
        &[("Tillage.cfg", TILL_CONFIGURATION.1)],
    );
    assert_eq!(
        faults(&model, ModelFaultKind::NoModel),
        [
            "Tillage.cfg:1 no module has the name of this file, or the part of it before a `_`",
            "Unextended.tla:1 no model extends Unextended: what it defines (1) is in no model",
        ]
    );
}

#[test]
fn a_name_defined_twice_in_one_model_is_reported() {
    let shared: String = TILL_FILES[2]
        .1
        .replace("Amounts ==", "Size == 1\n\nAmounts ==");
    let model: FunctionalModel = model_of(&[TILL_FILES[1], ("TillAmounts.tla", &shared)], &[]);
    let line: usize = shared
        .lines()
        .position(|line| line == "Size == 1")
        .expect("the line")
        + 1;
    assert_eq!(
        faults(&model, ModelFaultKind::NameDefinedTwice),
        [format!("TillAmounts.tla:{line} Size is defined in TillAmounts and in Till, which the model Till holds both")]
    );
}

#[test]
fn a_file_without_a_module_is_reported() {
    let model: FunctionalModel = model_of(&[("Notes.tla", "Nothing here.")], &[]);
    assert_eq!(
        faults(&model, ModelFaultKind::UnreadText),
        ["Notes.tla:1 the file has no module"]
    );
    assert_eq!(model.nodes, []);
}
