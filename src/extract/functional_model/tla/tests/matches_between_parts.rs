//! Tests of the matches between parts, each on bodies put in `Bookings.tla`: `Computed` is a state
//! function, `Named(room, guest)` a definition it may name, `Stated` an invariant.

use super::{faults, model_of, node};
use crate::extract::functional_model::FunctionalModel;
use crate::model::{
    FieldComparison, ModelFaultKind, PartMatch, PartMatchEnd, UnfollowedComparison, UnfollowedKind,
};

const BOOKINGS: &str = include_str!("../fixtures/Bookings.tla");
const COMPUTED: &str = "Computed ==\n    TRUE\n";
const NAMED: &str = "Named(room, guest) ==\n    TRUE\n";
const STATED: &str = "Stated ==\n    TRUE\n";
/// The line of `Bookings.tla` that `Computed ==` stands on.
const COMPUTED_LINE: usize = 46;

const TAG_AMONG_WISHES: &str = "Room.tag ~ Guest.wishes across";
const COUNTRY_OF_GUEST: &str = "Rule.country ~ Guest.homeland across";

/// The model where these definitions stand in place of the empty ones.
fn model_with(replacements: &[(&str, &str)]) -> FunctionalModel {
    let mut module: String = BOOKINGS.to_string();
    for (empty_definition, definition) in replacements {
        assert!(module.contains(empty_definition));
        module = module.replace(empty_definition, definition);
    }
    model_of(&[("Bookings.tla", &module)], &[])
}

fn model_computing(body: &str) -> FunctionalModel {
    model_with(&[(COMPUTED, &format!("Computed ==\n{body}\n"))])
}

/// Every match as `Part.field ~ Part.field`, with whether it stays inside one variable.
fn matches(model: &FunctionalModel) -> Vec<String> {
    let written_end = |end: &PartMatchEnd| -> String {
        format!("{}.{}", node(model, &end.part_id).name(), end.field_name)
    };
    model
        .matches
        .iter()
        .map(|part_match: &PartMatch| {
            let [one, other]: &[PartMatchEnd; 2] = &part_match.ends;
            let extent: &str = if one.variable_id == other.variable_id {
                "inside"
            } else {
                "across"
            };
            format!("{} ~ {} {extent}", written_end(one), written_end(other))
        })
        .collect()
}

/// What was not followed, as `definition:line`, the line counted from that of `Computed ==`.
fn unfollowed(model: &FunctionalModel, kind: UnfollowedKind) -> Vec<String> {
    model
        .unfollowed_comparisons
        .iter()
        .filter(|unfollowed: &&UnfollowedComparison| unfollowed.kind == kind)
        .map(|unfollowed: &UnfollowedComparison| {
            format!(
                "{}:{}",
                unfollowed.definition_name,
                unfollowed.place.line - COMPUTED_LINE
            )
        })
        .collect()
}

fn assert_matches(body: &str, expected: &[&str]) {
    let model: FunctionalModel = model_computing(body);
    assert_eq!(matches(&model), expected, "{body}");
    assert_eq!(model.unfollowed_comparisons, [], "{body}");
}

/// That a body gives no match and that its one comparison is counted as skipped.
fn assert_skipped(body: &str) {
    let model: FunctionalModel = model_computing(body);
    assert_eq!(matches(&model), [""; 0], "{body}");
    assert_eq!(
        unfollowed(&model, UnfollowedKind::UntracedSide).len(),
        1,
        "{body}"
    );
}

#[test]
fn a_comparison_of_two_fields_is_a_match_with_each_sign_in_either_order() {
    for comparison in [
        r"room.name = guest.code",
        r"guest.code = room.name",
        r"room.name # guest.code",
        r"room.name /= guest.code",
        r"room.name \neq guest.code",
    ] {
        assert_matches(
            &format!(
                r"    \E room \in Members(house.rooms), guest \in arrivals.guests : {comparison}"
            ),
            &["Room.name ~ Guest.code across"],
        );
    }
    for comparison in [
        r"room.tag \in guest.wishes",
        r"room.tag \notin guest.wishes",
        r"{room.tag} \subseteq guest.wishes",
    ] {
        assert_matches(
            &format!(
                r"    \A room \in Members(house.rooms) : \A guest \in arrivals.guests : {comparison}"
            ),
            &[TAG_AMONG_WISHES],
        );
    }
}

#[test]
fn a_sign_that_puts_in_order_is_no_match() {
    for sign in ["<", ">", "<=", ">=", "=<", "\\leq", "\\geq"] {
        assert_matches(
            &format!(
                r"    \E payment \in arrivals.payments : \E room \in Members(house.rooms) : payment.amount {sign} room.rule.bedCount"
            ),
            &[],
        );
    }
}

#[test]
fn the_fields_of_a_variable_itself_are_compared() {
    assert_matches(
        r"    \E room \in Members(house.rooms) : room.tag = house.bestTag",
        &["Room.tag ~ House.bestTag inside"],
    );
    assert_matches(
        r"    {room \in Members(house.rooms) : room.tag \notin Members(house.tagOrder)}",
        &["Room.tag ~ House.tagOrder inside"],
    );
}

#[test]
fn a_name_is_followed_from_each_way_to_bind_it() {
    for body in [
        r"    {room \in Members(house.rooms) : \E guest \in arrivals.guests : room.tag \in guest.wishes}",
        r"    CHOOSE room \in Members(house.rooms) : \E guest \in arrivals.guests : room.tag \in guest.wishes",
        r"    {room.tag \in guest.wishes : room \in Members(house.rooms), guest \in arrivals.guests}",
        r"    [guest \in arrivals.guests |-> {position \in DOMAIN house.rooms : house.rooms[position].tag \in guest.wishes}]",
        r"    \E room, otherRoom \in Members(house.rooms), guest \in arrivals.guests : otherRoom.tag \in guest.wishes",
    ] {
        assert_matches(body, &[TAG_AMONG_WISHES]);
    }
}

#[test]
fn a_member_of_a_field_without_parts_stands_for_the_field() {
    assert_matches(
        r"    \E room \in Members(house.rooms), guest \in arrivals.guests : \E key \in Members(room.keys) : key = guest.code",
        &["Room.keys ~ Guest.code across"],
    );
}

#[test]
fn a_field_reached_through_a_part_belongs_to_that_part() {
    assert_matches(
        r"    \E room \in Members(house.rooms), guest \in arrivals.guests : room.rule.country = guest.homeland",
        &[COUNTRY_OF_GUEST],
    );
}

#[test]
fn a_parameter_is_followed_two_calls_deep() {
    let model: FunctionalModel = model_with(&[(
        COMPUTED,
        r"Fits(someRule, someGuest) == someRule.country # None => someGuest.homeland = someRule.country
RoomFits(someRoom, someGuest) == Fits(someRoom.rule, someGuest)
Computed ==
    {guest \in arrivals.guests : \E position \in DOMAIN house.rooms : RoomFits(house.rooms[position], guest)}
",
    )]);
    assert_eq!(matches(&model), [COUNTRY_OF_GUEST]);
    assert_eq!(model.unfollowed_comparisons, []);
}

#[test]
fn a_whole_variable_and_a_field_are_followed_as_parameters() {
    let model: FunctionalModel = model_with(&[(
        COMPUTED,
        r"HasTag(someHouse, wishes) == \E room \in Members(someHouse.rooms) : room.tag \in wishes
Computed ==
    \E guest \in arrivals.guests : HasTag(house, guest.wishes)
",
    )]);
    assert_eq!(matches(&model), [TAG_AMONG_WISHES]);
}

#[test]
fn a_parameter_is_what_each_call_passes_and_no_more() {
    let model: FunctionalModel = model_with(&[(
        COMPUTED,
        r"Same(one, other) == one = other
Computed ==
    \E room \in Members(house.rooms), guest \in arrivals.guests :
        Same(room.name, guest.code) /\ Same(room.tag, guest.nickname)
",
    )]);
    assert_eq!(
        matches(&model),
        [
            "Room.name ~ Guest.code across",
            "Room.tag ~ Guest.nickname across"
        ]
    );
}

#[test]
fn the_call_of_a_state_function_may_stand_in_an_invariant() {
    let model: FunctionalModel = model_with(&[
        (
            COMPUTED,
            "Computed(room, guest) ==\n    room.tag \\in guest.wishes\n",
        ),
        (
            STATED,
            "Stated ==\n    \\A room \\in Members(house.rooms), guest \\in arrivals.guests : Computed(room, guest)\n",
        ),
    ]);
    assert_eq!(matches(&model), [TAG_AMONG_WISHES]);
    let comparison: &FieldComparison = &model.matches[0].comparisons[0];
    assert_eq!(
        comparison.outermost_state_function_ids,
        ["stateFunction:Bookings/Computed"]
    );
}

#[test]
fn a_comparison_in_the_body_of_an_invariant_is_no_match() {
    let model: FunctionalModel = model_with(&[(
        STATED,
        "Stated ==\n    \\A room \\in Members(house.rooms), guest \\in arrivals.guests : room.tag \\in guest.wishes\n",
    )]);
    assert_eq!(matches(&model), [""; 0]);
    assert_eq!(model.unfollowed_comparisons, []);
}

#[test]
fn the_definitions_of_a_let_are_followed() {
    assert_matches(
        r"    LET rooms == house.rooms
        carried(guest) == {position \in DOMAIN rooms : rooms[position].tag \in guest.wishes}
        first(positions) == CHOOSE position \in positions : \A otherPosition \in positions : position <= otherPosition
    IN  {rooms[first(carried(guest))] : guest \in arrivals.guests}",
        &[TAG_AMONG_WISHES],
    );
}

#[test]
fn the_test_of_a_select_seq_is_called_with_each_member() {
    assert_matches(
        r"    \E guest \in arrivals.guests :
        LET isWished(room) == room.tag \in guest.wishes
        IN  SelectSeq(house.rooms, isWished) # <<>>",
        &[TAG_AMONG_WISHES],
    );
}

#[test]
fn a_record_written_in_place_keeps_where_its_fields_come_from() {
    assert_matches(
        r"    LET found(guest) == [tags |-> guest.wishes, isNew |-> TRUE]
    IN  \E room \in Members(house.rooms), guest \in arrivals.guests : room.tag \in found(guest).tags",
        &[TAG_AMONG_WISHES],
    );
    assert_matches(
        r"    \E room \in Members(house.rooms), guest \in arrivals.guests :
        LET described == guest @@ [country |-> guest.homeland]
        IN  described.country = room.rule.country /\ room.tag \in described.wishes",
        &[COUNTRY_OF_GUEST, TAG_AMONG_WISHES],
    );
}

#[test]
fn any_value_of_an_alternative_is_followed() {
    let expected: [&str; 2] = [
        "Room.name ~ Guest.code across",
        "Room.tag ~ Guest.code across",
    ];
    for value in [
        r#"IF room.keys = <<>> THEN room.name ELSE room.tag"#,
        r#"CASE room.keys = <<>> -> room.name [] OTHER -> room.tag"#,
        r#"CHOOSE text \in {room.name, room.tag} : TRUE"#,
        r#"CHOOSE text \in {room.name} \cup {room.tag} : TRUE"#,
    ] {
        assert_matches(
            &format!(
                r"    \E room \in Members(house.rooms), guest \in arrivals.guests : ({value}) = guest.code"
            ),
            &expected,
        );
    }
}

#[test]
fn a_set_taken_from_another_keeps_the_members_of_the_first() {
    for rooms in [
        r"Members(house.rooms) \ {}",
        r"Members(house.rooms) \cap {}",
        r"UNION {Members(house.rooms)}",
    ] {
        assert_matches(
            &format!(
                r"    \E room \in {rooms} : \E guest \in arrivals.guests : room.tag \in guest.wishes"
            ),
            &[TAG_AMONG_WISHES],
        );
    }
}

#[test]
fn a_stated_reference_is_not_also_a_match() {
    assert_matches(
        r"    \E payment \in arrivals.payments, guest \in arrivals.guests : payment.guestId = guest.id",
        &[],
    );
}

#[test]
fn two_things_told_apart_are_no_match() {
    for body in [
        r"    \E room, otherRoom \in Members(house.rooms) : room.tag = otherRoom.tag",
        // One value computed for two rooms.
        r"    LET shown(room) == IF room.keys = <<>> THEN room.name ELSE room.tag
    IN  \E room, otherRoom \in Members(house.rooms) : shown(room) = shown(otherRoom)",
    ] {
        assert_matches(body, &[]);
    }
}

#[test]
fn two_fields_of_one_instance_are_no_match() {
    for body in [
        r"    \E room \in Members(house.rooms) : room.name = room.nextRoomName",
        r"    \E position \in DOMAIN house.rooms : house.rooms[position].name = house.rooms[position].nextRoomName",
        r"    house.bestTag \in Members(house.tagOrder)",
    ] {
        assert_matches(body, &[]);
    }
}

#[test]
fn two_fields_of_two_instances_of_a_part_are_a_match() {
    for body in [
        r"    \E room, otherRoom \in Members(house.rooms) : room.nextRoomName = otherRoom.name",
        r"    \E position \in DOMAIN house.rooms : house.rooms[position].nextRoomName = house.rooms[position + 1].name",
    ] {
        assert_matches(body, &["Room.name ~ Room.nextRoomName inside"]);
    }
}

#[test]
fn a_whole_part_and_a_value_of_its_own_are_nothing_to_match() {
    for body in [
        r"    \E room, otherRoom \in Members(house.rooms) : room.rule = otherRoom.rule",
        r#"    \E room \in Members(house.rooms) : room.tag = "sea" \/ room.tag = None"#,
        r"    \E guest \in arrivals.guests : guest.id = Cardinality(arrivals.guests) + 1",
        r"    \E guest \in arrivals.guests : guest.id = Len(house.rooms)",
    ] {
        assert_matches(body, &[]);
    }
}

#[test]
fn a_side_that_is_not_followed_is_skipped_and_counted() {
    for side in [
        // A variable no set says the part of.
        "weather.tag",
        // A constant operator.
        "PriceOf(room)",
        // Operators the modules do not define, a tuple, an EXCEPT, a definition of another module.
        "Head(room.keys)",
        "<<room.tag, room.name>>[1]",
        "[room EXCEPT !.tag = room.name].tag",
        "Other!TagOf(room)",
        // A choice among everything.
        "(CHOOSE anyGuest : TRUE).code",
        // A member of a part, in no variable.
        r"(CHOOSE anyGuest \in Guest : TRUE).code",
    ] {
        assert_skipped(&format!(
            r"    \E room \in Members(house.rooms), guest \in arrivals.guests : guest.code = {side}"
        ));
    }
}

#[test]
fn a_parameter_that_nothing_is_passed_to_is_skipped() {
    let model: FunctionalModel = model_with(&[(
        COMPUTED,
        "Computed(someGuest) ==\n    \\E room \\in Members(house.rooms) : room.tag \\in someGuest.wishes\n",
    )]);
    assert_eq!(matches(&model), [""; 0]);
    assert_eq!(
        unfollowed(&model, UnfollowedKind::UntracedSide),
        ["Computed:1"]
    );
}

#[test]
fn an_operator_given_as_a_parameter_is_skipped() {
    let model: FunctionalModel = model_with(&[(
        COMPUTED,
        r"Holds(Test(_), room) == room.tag = Test(room)
Computed ==
    LET tagOf(someRoom) == someRoom.name
    IN  \E room \in Members(house.rooms) : Holds(tagOf, room)
",
    )]);
    assert_eq!(matches(&model), [""; 0]);
    assert_eq!(
        unfollowed(&model, UnfollowedKind::UntracedSide),
        ["Holds:0"]
    );
}

#[test]
fn a_recursive_definition_is_not_followed_into_itself() {
    let model: FunctionalModel = model_with(&[(
        COMPUTED,
        r"RECURSIVE Last(_)
Last(texts) == IF Len(texts) = 1 THEN texts[1] ELSE Last(Tail(texts))
Computed ==
    \E room \in Members(house.rooms), guest \in arrivals.guests : Last(room.keys) = guest.code
",
    )]);
    assert_eq!(matches(&model), ["Room.keys ~ Guest.code across"]);
}

#[test]
fn a_comparison_followed_from_one_call_is_not_counted_for_another() {
    let model: FunctionalModel = model_with(&[(
        COMPUTED,
        r"IsWished(room, guest) == room.tag \in guest.wishes
Computed ==
    \E room \in Members(house.rooms), guest \in arrivals.guests : IsWished(room, guest) /\ IsWished(room, weather)
",
    )]);
    assert_eq!(matches(&model), [TAG_AMONG_WISHES]);
    assert_eq!(model.unfollowed_comparisons, []);
}

#[test]
fn a_match_names_the_state_functions_around_the_comparison_and_its_place() {
    let model: FunctionalModel = model_with(&[
        (
            NAMED,
            "Named(room, guest) ==\n    /\\ TRUE\n    /\\ room.tag \\in guest.wishes\n",
        ),
        (
            COMPUTED,
            r"WishedRooms(guest) == {room \in Members(house.rooms) : Named(room, guest)}
Computed ==
    {WishedRooms(guest) : guest \in arrivals.guests}
",
        ),
    ]);
    assert_eq!(matches(&model), [TAG_AMONG_WISHES]);
    let [comparison]: &[FieldComparison] = &model.matches[0].comparisons else {
        panic!("one comparison");
    };
    assert_eq!(comparison.definition_name, "Named");
    assert_eq!(comparison.place.file, "model/tla/Bookings.tla");
    assert_eq!(comparison.place.line, COMPUTED_LINE + 8);
    assert_eq!(
        comparison.state_function_id,
        "stateFunction:Bookings/WishedRooms"
    );
    assert_eq!(
        comparison.outermost_state_function_ids,
        ["stateFunction:Bookings/Computed"]
    );
}

#[test]
fn a_body_that_is_not_read_is_counted() {
    let model: FunctionalModel =
        model_computing(r"    LET a \prec b == TRUE IN house.bestTag \in Members(house.tagOrder)");
    assert_eq!(
        unfollowed(&model, UnfollowedKind::UnreadDefinition),
        ["Computed:0"]
    );
}

#[test]
fn conditions_one_under_the_other_are_read_by_their_column() {
    assert_matches(
        r"    \E room \in Members(house.rooms), guest \in arrivals.guests :
        /\ \/ room.tag \in guest.wishes
           \/ room.rule.country = guest.homeland
        /\ guest.code # None => \E key \in Members(room.keys) :
            /\ key = guest.code
            /\ \A otherKey \in Members(room.keys) : otherKey = key
        /\ room.name = guest.nickname",
        &[
            COUNTRY_OF_GUEST,
            "Room.keys ~ Guest.code across",
            "Room.name ~ Guest.nickname across",
            TAG_AMONG_WISHES,
        ],
    );
}

#[test]
fn the_fixture_itself_has_neither_a_match_nor_a_fault() {
    let model: FunctionalModel = model_with(&[]);
    assert_eq!(model.matches, []);
    assert_eq!(model.unfollowed_comparisons, []);
    assert_eq!(faults(&model, ModelFaultKind::UnreadText), [""; 0]);
}
