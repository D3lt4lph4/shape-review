//! Tests of the references between parts, each on the one invariant `Stated` of `Orders.tla`.

use super::{faults, model_of, node};
use crate::extract::functional_model::FunctionalModel;
use crate::model::{ModelFaultKind, Node, PartReference};

const ORDERS: &str = include_str!("../fixtures/Orders.tla");
const EMPTY_STATEMENT: &str = "Stated ==\n    TRUE\n";

fn model_stating(invariant_body: &str) -> FunctionalModel {
    assert!(ORDERS.contains(EMPTY_STATEMENT));
    let module: String = ORDERS.replace(EMPTY_STATEMENT, &format!("Stated ==\n{invariant_body}\n"));
    model_of(&[("Orders.tla", &module)], &[])
}

/// Every reference as `Part.field -> Part.field`, with what else is said of it.
fn references(model: &FunctionalModel) -> Vec<String> {
    let mut written: Vec<String> = Vec::new();
    for model_node in &model.nodes {
        let Node::Part(part) = model_node else {
            continue;
        };
        for field in &part.fields {
            for reference in &field.references {
                assert_eq!(reference.invariant_id, "invariant:Orders/Stated");
                written.push(format!(
                    "{}.{} -> {}",
                    part.element.name,
                    field.name,
                    written_target(model, reference)
                ));
            }
        }
    }
    written
}

fn written_target(model: &FunctionalModel, reference: &PartReference) -> String {
    let mut written: String = format!(
        "{}.{}",
        node(model, &reference.part_id).name(),
        reference.field_name
    );
    if reference.is_optional {
        written.push_str(" optional");
    }
    if let Some(value) = &reference.other_allowed_value {
        written.push_str(&format!(" or {value}"));
    }
    if reference.uses_every_target {
        written.push_str(" every");
    }
    written
}

fn assert_references(invariant_body: &str, expected: &[&str]) {
    let model: FunctionalModel = model_stating(invariant_body);
    assert_eq!(references(&model), expected, "{invariant_body}");
    assert_eq!(model.faults, [], "{invariant_body}");
}

/// That an invariant states no reference, and what is then reported of it.
fn assert_no_reference(invariant_body: &str, expected_relation: Option<&str>) {
    let model: FunctionalModel = model_stating(invariant_body);
    let expected: Vec<String> = expected_relation
        .into_iter()
        .map(|relation: &str| {
            format!(
                "Orders.tla:53 Stated is an invariant over two parts, not read as a reference: it relates {relation}"
            )
        })
        .collect();
    assert_eq!(references(&model), [""; 0], "{invariant_body}");
    assert_eq!(
        faults(&model, ModelFaultKind::InvariantOverTwoParts),
        expected,
        "{invariant_body}"
    );
}

const SHELF_OF_ORDER: &str = "Order.shelfNumber -> Shelf.number";

#[test]
fn a_target_for_every_holder_is_a_reference_in_either_order() {
    for equality in [
        "shelf.number = order.shelfNumber",
        "order.shelfNumber = shelf.number",
        "(order.shelfNumber = shelf.number)",
    ] {
        assert_references(
            &format!(
                "    \\A order \\in Members(shop.orders) : \\E shelf \\in stock.shelves : {equality}"
            ),
            &[SHELF_OF_ORDER],
        );
    }
}

#[test]
fn held_values_among_those_of_the_targets_are_a_reference() {
    assert_references(
        r"    {order.shelfNumber : order \in stock.returnedOrders} \subseteq {shelf.number : shelf \in stock.shelves}",
        &[SHELF_OF_ORDER],
    );
}

#[test]
fn a_guard_may_stand_before_a_reference() {
    let stated: &str = r"\A order \in Members(shop.orders) : \E shelf \in stock.shelves : shelf.number = order.shelfNumber";
    for guard in [
        "IsOpen",
        "(IsOpen /\\ stock.shelves # {})",
        "IsOpen /\\ stock.shelves # {}",
        "/\\ IsOpen\n    /\\ \\A shelf \\in stock.shelves : shelf.aisle > 0\n   ",
    ] {
        assert_references(&format!("    {guard} => {stated}"), &[SHELF_OF_ORDER]);
    }
}

#[test]
fn each_member_of_a_conjunction_may_be_a_reference() {
    let expected: [&str; 2] = [
        SHELF_OF_ORDER,
        "Delivery.customerKey -> Customer.key optional",
    ];
    for conjunction in [
        r"    /\ IsOpen
    /\ \A order \in Members(shop.orders) :
        \E shelf \in stock.shelves : shelf.number = order.shelfNumber
    /\ {order.delivery.customerKey : order \in Members(shop.orders)}
        \subseteq {customer.key : customer \in Members(shop.customers)} \cup {None}",
        r"    IsOpen =>
        /\ {order.delivery.customerKey : order \in Members(shop.orders)}
            \subseteq {customer.key : customer \in Members(shop.customers)} \cup {None}
        /\ \A order \in Members(shop.orders) :
            \E shelf \in stock.shelves : shelf.number = order.shelfNumber",
        r"    IsOpen => (
        {order.delivery.customerKey : order \in Members(shop.orders)}
            \subseteq {customer.key : customer \in Members(shop.customers)} \cup {None}
        /\ \A order \in Members(shop.orders) :
            \E shelf \in stock.shelves : shelf.number = order.shelfNumber)",
    ] {
        let mut sorted: Vec<&str> = expected.to_vec();
        // `Delivery` is defined before `Order`.
        sorted.reverse();
        assert_references(conjunction, &sorted);
    }
}

#[test]
fn a_holder_that_may_hold_none_is_an_optional_reference() {
    for stated in [
        r"order.customerKey = None \/ \E customer \in Members(shop.customers) : customer.key = order.customerKey",
        r"order.customerKey # None => \E customer \in Members(shop.customers) : customer.key = order.customerKey",
        "\n        \\/ order.customerKey = None\n        \\/ \\E customer \\in Members(shop.customers) : customer.key = order.customerKey",
    ] {
        assert_references(
            &format!(r"    \A order \in Members(shop.orders) : {stated}"),
            &["Order.customerKey -> Customer.key optional"],
        );
    }
    assert_references(
        r"    {order.customerKey : order \in Members(shop.orders)}
        \subseteq {customer.key : customer \in Members(shop.customers)} \cup {None}",
        &["Order.customerKey -> Customer.key optional"],
    );
}

#[test]
fn another_allowed_value_is_named() {
    assert_references(
        r"    {order.customerKey : order \in Members(shop.orders)}
        \subseteq {customer.key : customer \in Members(shop.customers)} \cup {Anyone}",
        &["Order.customerKey -> Customer.key optional or Anyone"],
    );
}

#[test]
fn equal_sets_say_that_every_target_is_used() {
    assert_references(
        r"    IsOpen =>
        {order.customerKey : order \in Members(shop.orders)}
            = {customer.key : customer \in Members(shop.customers)}",
        &["Order.customerKey -> Customer.key every"],
    );
}

#[test]
fn a_field_reached_through_a_part_belongs_to_that_part() {
    assert_references(
        r"    \A order \in Members(shop.orders) :
        \/ order.delivery.customerKey = None
        \/ \E customer \in Members(shop.customers) : customer.key = order.delivery.customerKey",
        &["Delivery.customerKey -> Customer.key optional"],
    );
}

#[test]
fn a_part_may_refer_to_itself() {
    assert_references(
        r"    {order.replaces : order \in Members(shop.orders)}
        \subseteq {order.id : order \in Members(shop.orders)} \cup {None}",
        &["Order.replaces -> Order.id optional"],
    );
}

#[test]
fn a_relation_of_two_parts_in_another_shape_is_reported() {
    for (invariant_body, relation) in [
        // More is said of the target than that it exists.
        (
            r"    \A order \in stock.returnedOrders : \E shelf \in stock.shelves : shelf.number = order.shelfNumber /\ shelf.aisle > 0",
            "Shelf.number to Order.shelfNumber",
        ),
        // The absence tested is that of another field.
        (
            r"    \A order \in stock.returnedOrders : order.replaces = None \/ \E shelf \in stock.shelves : shelf.number = order.shelfNumber",
            "Shelf.number to Order.shelfNumber",
        ),
        // The holder is a variable and not a member of one of its fields.
        (
            r"    shop.mainCustomerKey \in {customer.key : customer \in Members(shop.customers)}",
            "Shop.mainCustomerKey to Customer.key",
        ),
        (
            r"    \E customer \in Members(shop.customers) : customer.key = shop.mainCustomerKey",
            "Customer.key to Shop.mainCustomerKey",
        ),
        // Two other values, or one that is not a constant.
        (
            r"    {order.customerKey : order \in stock.returnedOrders} \subseteq {customer.key : customer \in Members(shop.customers)} \cup {None} \cup {Anyone}",
            "Order.customerKey to Customer.key",
        ),
        (
            r"    {order.customerKey : order \in stock.returnedOrders} \subseteq {customer.key : customer \in Members(shop.customers)} \cup {shop}",
            "Order.customerKey to Customer.key",
        ),
        // A member of a conjunction with a guard of its own.
        (
            "    /\\ IsOpen => \\A order \\in stock.returnedOrders : \\E shelf \\in stock.shelves : shelf.number = order.shelfNumber\n    /\\ IsOpen",
            "Shelf.number to Order.shelfNumber",
        ),
        (
            r"    \A order \in stock.returnedOrders, shelf \in stock.shelves : order.shelfNumber # shelf.number",
            "Order.shelfNumber to Shelf.number",
        ),
        (
            r"    \A order \in {anyOrder \in stock.returnedOrders : anyOrder.id > 3} : \A shelf \in stock.shelves : order.shelfNumber <= shelf.number",
            "Order.shelfNumber to Shelf.number",
        ),
    ] {
        assert_no_reference(invariant_body, Some(relation));
    }
}

#[test]
fn an_invariant_that_compares_no_two_parts_is_not_reported() {
    for invariant_body in [
        r"    stock.shelves # {} /\ Members(shop.orders) # {}",
        r"    \A order \in Members(shop.orders) : order.replaces # order.id",
        // Both parts are spoken of, and none of their fields is compared to the other's.
        r"    \A order \in Members(shop.orders), shelf \in stock.shelves : order.id > 0 /\ shelf.aisle > 0",
        r"    \A order \in Members(shop.orders) : order.id > 0 => \E shelf \in stock.shelves : shelf.aisle = 1",
        r"    Len(shop.orders) > 0 => stock.shelves # {}",
        // The same name stands for a member of each set in turn.
        r"    {thing.aisle : thing \in stock.shelves} # {} /\ {thing.id : thing \in Members(shop.orders)} # {thing.replaces : thing \in Members(shop.orders)}",
    ] {
        assert_no_reference(invariant_body, None);
    }
}

#[test]
fn a_member_of_a_conjunction_under_an_equivalence_is_not_stated_alone() {
    // `<=>` holds both sides: neither is stated alone.
    assert_no_reference(
        r"    IsOpen /\ {order.shelfNumber : order \in stock.returnedOrders} \subseteq {shelf.number : shelf \in stock.shelves} <=> IsOpen",
        Some("Order.shelfNumber to Shelf.number"),
    );
}
