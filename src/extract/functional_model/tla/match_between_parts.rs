//! The matches between parts: a field of one part and a field of another that a state function
//! compares, where nothing says that they must agree.

use super::classification::ClassifiedStatements;
use super::held_parts::{FieldOfPart, HeldParts};
use super::module_set::{ModuleSet, StatementId};
use super::named_statements::NamedStatements;
use super::reference_between_parts::ReferenceBetweenParts;
use super::traced_comparison::{ComparedSide, ComparisonPlace, TracedComparison};
use super::value_origin::FieldOfInstance;
use super::value_tracer::{ReadBodies, ValueTracer};
use crate::extract::functional_model::element_kind::ElementKind;
use std::collections::{BTreeMap, BTreeSet};

/// The matches, and what was met on the way and could not be followed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct MatchesBetweenParts<'a> {
    pub matches: Vec<MatchBetweenParts<'a>>,
    /// The comparisons with a side that no call lets follow to a field.
    pub skipped_comparisons: BTreeSet<ComparisonPlace>,
    /// The definitions that state functions name and whose bodies are written in a way that is not
    /// read.
    pub unread_definition_ids: BTreeSet<StatementId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MatchBetweenParts<'a> {
    /// Without a direction: in the order of the variables, then of the parts.
    pub ends: [MatchEnd<'a>; 2],
    pub comparisons: Vec<MatchingComparison>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct MatchEnd<'a> {
    /// The variable that the part is reached from.
    pub variable_id: StatementId,
    pub field: FieldOfPart<'a>,
}

/// One of the places where the two fields are compared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MatchingComparison {
    pub written_at: ComparisonPlace,
    /// The state function it is written in, or the closest that names the definition it is in.
    pub state_function_id: StatementId,
    /// The state functions furthest out from which it is reached.
    pub outermost_state_function_ids: BTreeSet<StatementId>,
}

type ComparisonsByPlace = BTreeMap<(ComparisonPlace, StatementId), BTreeSet<StatementId>>;

pub(super) fn matches_between_parts<'a>(
    held_parts: &HeldParts<'_, 'a>,
    references: &[ReferenceBetweenParts<'a>],
) -> MatchesBetweenParts<'a> {
    let module_set: &ModuleSet = held_parts.module_set;
    let classified_statements: &ClassifiedStatements = held_parts.classified_statements;
    let bodies: ReadBodies = ReadBodies::new(module_set);
    let mut tracer: ValueTracer = ValueTracer::new(&bodies, *held_parts);
    let mut comparisons_by_ends: BTreeMap<[MatchEnd; 2], ComparisonsByPlace> = BTreeMap::new();
    let mut followed_places: BTreeSet<ComparisonPlace> = BTreeSet::new();
    let mut unfollowed_places: BTreeSet<ComparisonPlace> = BTreeSet::new();
    for id in classified_statements.classification_by_id.keys() {
        for comparison in tracer.trace_alone(*id).comparisons {
            let (Some(state_function_id), Some(outermost_id)) = (
                comparison.state_function_id,
                comparison.outermost_state_function_id,
            ) else {
                continue;
            };
            if comparison.is_followed() {
                followed_places.insert(comparison.written_at);
            } else if comparison.may_hide_match() {
                unfollowed_places.insert(comparison.written_at);
            }
            for ends in ends_matched(&comparison) {
                if !is_reference(references, &ends) {
                    comparisons_by_ends
                        .entry(ends)
                        .or_default()
                        .entry((comparison.written_at, state_function_id))
                        .or_default()
                        .insert(outermost_id);
                }
            }
        }
    }
    let matches: Vec<MatchBetweenParts> = comparisons_by_ends
        .into_iter()
        .map(
            |(ends, comparisons_by_place): ([MatchEnd<'a>; 2], ComparisonsByPlace)| {
                MatchBetweenParts {
                    ends,
                    comparisons: matching_comparisons(
                        held_parts.named_statements,
                        comparisons_by_place,
                    ),
                }
            },
        )
        .collect();
    MatchesBetweenParts {
        matches,
        skipped_comparisons: &unfollowed_places - &followed_places,
        unread_definition_ids: unread_definition_ids(held_parts, &bodies),
    }
}

/// Every pair of a field on the left and a field on the right that are two fields of two instances.
/// Sides that may both come from the same fields are one value, computed for two things.
fn ends_matched<'a>(comparison: &TracedComparison<'a>) -> Vec<[MatchEnd<'a>; 2]> {
    let ends_of = |side: &ComparedSide<'a>| -> BTreeSet<MatchEnd<'a>> {
        side.fields.iter().map(match_end).collect()
    };
    if ends_of(&comparison.left) == ends_of(&comparison.right) {
        return vec![];
    }
    let mut matched: Vec<[MatchEnd; 2]> = Vec::new();
    for left in &comparison.left.fields {
        for right in &comparison.right.fields {
            let is_same_field: bool = left.field_of_part() == right.field_of_part();
            if is_same_field || left.owner == right.owner {
                continue;
            }
            let mut ends: [MatchEnd; 2] = [match_end(left), match_end(right)];
            ends.sort();
            matched.push(ends);
        }
    }
    matched
}

fn match_end<'a>(field: &FieldOfInstance<'a>) -> MatchEnd<'a> {
    MatchEnd {
        variable_id: field.owner.variable_id,
        field: field.field_of_part(),
    }
}

fn is_reference(references: &[ReferenceBetweenParts], ends: &[MatchEnd; 2]) -> bool {
    let fields: [FieldOfPart; 2] = [ends[0].field, ends[1].field];
    references.iter().any(|reference: &ReferenceBetweenParts| {
        fields == [reference.holder, reference.target]
            || fields == [reference.target, reference.holder]
    })
}

fn matching_comparisons(
    named_statements: &NamedStatements,
    comparisons_by_place: ComparisonsByPlace,
) -> Vec<MatchingComparison> {
    comparisons_by_place
        .into_iter()
        .map(
            |((written_at, state_function_id), caller_ids): (
                (ComparisonPlace, StatementId),
                BTreeSet<StatementId>,
            )| MatchingComparison {
                written_at,
                state_function_id,
                outermost_state_function_ids: outermost(named_statements, &caller_ids),
            },
        )
        .collect()
}

/// Those that no other of them names, directly or through what it names.
fn outermost(
    named_statements: &NamedStatements,
    caller_ids: &BTreeSet<StatementId>,
) -> BTreeSet<StatementId> {
    let names = |one: &StatementId, other: &StatementId| -> bool {
        named_statements.reached_from(*one).contains(other)
    };
    caller_ids
        .iter()
        .copied()
        .filter(|id: &StatementId| {
            !caller_ids
                .iter()
                .any(|other_id: &StatementId| names(other_id, id) && !names(id, other_id))
        })
        .collect()
}

fn unread_definition_ids(held_parts: &HeldParts, bodies: &ReadBodies) -> BTreeSet<StatementId> {
    let named_by_state_functions: BTreeSet<StatementId> = held_parts
        .classified_statements
        .elements_of(ElementKind::StateFunction)
        .into_iter()
        .flat_map(|id: StatementId| held_parts.named_statements.reached_from(id))
        .collect();
    &bodies.unread_ids() & &named_by_state_functions
}
