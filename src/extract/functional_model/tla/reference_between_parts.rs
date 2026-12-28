//! The references between parts: a field of one part that holds the name, key or identifier of
//! another, as an invariant says by stating that the other exists.

use super::classification::{fault_at, ClassifiedStatements};
use super::held_parts::{FieldOfPart, HeldPartStatement, HeldParts};
use super::module::Definition;
use super::module_set::{Heading, ModuleSet, StatementId, StatementKind};
use super::named_statements::NamedStatements;
use super::reference_shape::{reference_shape, FieldOfMembers, MemberSet};
use super::relation_between_parts::{relation_between_parts, RelationBetweenParts};
use super::set_members::{members_of_field_of_variable, members_of_named_set, SetMembers};
use super::stated_conditions::stated_conditions;
use super::token::Token;
use crate::extract::functional_model::element_kind::ElementKind;
use crate::model::{ModelFault, ModelFaultKind, Multiplicity};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ReferenceBetweenParts<'a> {
    pub holder: FieldOfPart<'a>,
    pub target: FieldOfPart<'a>,
    pub is_optional: bool,
    pub other_allowed_value: Option<&'a str>,
    pub uses_every_target: bool,
    pub invariant_id: StatementId,
}

/// What one condition of an invariant says of two parts.
enum StatedReference<'a> {
    Read(ReferenceBetweenParts<'a>),
    /// It has the shape of a reference, over a set whose members are not followed.
    OverUnfollowedSet(&'a str),
    Unrecognised,
}

/// The references that the invariants state. An invariant that relates two parts in another way, or
/// over a set that is not followed, is reported, once.
pub(super) fn references_between_parts<'a>(
    held_parts: &HeldParts<'_, 'a>,
    faults: &mut Vec<ModelFault>,
) -> Vec<ReferenceBetweenParts<'a>> {
    let module_set: &ModuleSet = held_parts.module_set;
    let classified_statements: &ClassifiedStatements = held_parts.classified_statements;
    let mut references: Vec<ReferenceBetweenParts> = Vec::new();
    for invariant_id in classified_statements.elements_of(ElementKind::Invariant) {
        let Some(definition) = module_set.definition(invariant_id) else {
            continue;
        };
        let mut unread_reason: Option<String> = None;
        for condition in stated_conditions(&definition.body) {
            match reference_stated(held_parts, invariant_id, condition) {
                StatedReference::Read(reference) if !references.contains(&reference) => {
                    references.push(reference)
                }
                StatedReference::Read(_) => {}
                StatedReference::OverUnfollowedSet(set_name) => {
                    unread_reason = unread_reason
                        .or_else(|| Some(format!("the members of {set_name} are not followed")));
                }
                StatedReference::Unrecognised => {
                    unread_reason = unread_reason.or_else(|| {
                        relation_between_parts(held_parts, invariant_id.module_index, condition)
                            .map(|relation: RelationBetweenParts| {
                                written_relation(module_set, relation)
                            })
                    });
                }
            }
        }
        if let Some(reason) = unread_reason {
            faults.push(unread_relation_fault(
                module_set,
                invariant_id,
                definition,
                &reason,
            ));
        }
    }
    references
}

fn written_relation(module_set: &ModuleSet, relation: RelationBetweenParts) -> String {
    let written = |field: FieldOfPart| -> String {
        format!("{}.{}", module_set.heading(field.part_id).name, field.name)
    };
    format!(
        "it relates {} to {}",
        written(relation.left),
        written(relation.right)
    )
}

fn unread_relation_fault(
    module_set: &ModuleSet,
    invariant_id: StatementId,
    definition: &Definition,
    reason: &str,
) -> ModelFault {
    let text: String = format!(
        "{} is an invariant over two parts, not read as a reference: {reason}",
        definition.name
    );
    fault_at(
        module_set,
        invariant_id.module_index,
        definition.line,
        ModelFaultKind::InvariantOverTwoParts,
        text,
    )
}

fn reference_stated<'a>(
    held_parts: &HeldParts<'_, 'a>,
    invariant_id: StatementId,
    condition: &[Token<'a>],
) -> StatedReference<'a> {
    let module_index: usize = invariant_id.module_index;
    let Some(shape) = reference_shape(condition) else {
        return StatedReference::Unrecognised;
    };
    let stands_for_constant: bool = shape
        .other_allowed_value
        .is_none_or(|name: &str| is_constant(held_parts, module_index, name));
    if !stands_for_constant {
        return StatedReference::Unrecognised;
    }
    let holder: Option<FieldOfPart> = field_of_part(held_parts, module_index, &shape.holder);
    let target: Option<FieldOfPart> = field_of_part(held_parts, module_index, &shape.target);
    match (holder, target) {
        // A field that is said to hold its own values says nothing.
        (Some(holder), Some(target)) if holder != target => {
            StatedReference::Read(ReferenceBetweenParts {
                holder,
                target,
                is_optional: shape.is_optional,
                other_allowed_value: shape.other_allowed_value,
                uses_every_target: shape.uses_every_target,
                invariant_id,
            })
        }
        _ => [(holder, shape.holder), (target, shape.target)]
            .into_iter()
            .filter(|(field, _): &(Option<FieldOfPart>, FieldOfMembers)| field.is_none())
            .find_map(
                |(_, field): (Option<FieldOfPart>, FieldOfMembers<'a>)| match field.members {
                    MemberSet::Named(set_name) => {
                        (!is_constant(held_parts, module_index, set_name)
                            && held_parts.module_set.find(module_index, set_name).is_some())
                        .then_some(StatedReference::OverUnfollowedSet(set_name))
                    }
                    MemberSet::FieldOfVariable { .. } => None,
                },
            )
            .unwrap_or(StatedReference::Unrecognised),
    }
}

/// Whether a name stands for the same value in every state: a constant, or a definition without
/// parameters that reads no variable.
fn is_constant(held_parts: &HeldParts, module_index: usize, name: &str) -> bool {
    let module_set: &ModuleSet = held_parts.module_set;
    let named_statements: &NamedStatements = held_parts.named_statements;
    module_set
        .find(module_index, name)
        .is_some_and(|id: StatementId| {
            let heading: Heading = module_set.heading(id);
            heading.parameter_count == 0
                && id.kind != StatementKind::Variable
                && named_statements.variables_read(id).is_empty()
        })
}

/// The one part whose field this is, if the set holds one.
fn field_of_part<'a>(
    held_parts: &HeldParts<'_, 'a>,
    module_index: usize,
    field: &FieldOfMembers<'a>,
) -> Option<FieldOfPart<'a>> {
    let (name, names_of_holding_fields): (&&str, &[&str]) = field.field_names.split_last()?;
    let set_members: SetMembers = match field.members {
        MemberSet::Named(set_name) => members_of_named_set(held_parts, module_index, set_name),
        MemberSet::FieldOfVariable {
            variable_name,
            field_name,
        } => members_of_field_of_variable(held_parts, module_index, variable_name, field_name),
    }?;
    let mut parts: Vec<StatementId> = match set_members {
        SetMembers::Parts(part_ids) => part_ids,
        SetMembers::Records(copied_fields) => {
            return copied_fields
                .get(name)
                .copied()
                .filter(|_: &FieldOfPart| names_of_holding_fields.is_empty());
        }
    };
    for holding_field_name in names_of_holding_fields {
        parts = parts
            .into_iter()
            .filter_map(|part_id: StatementId| held_parts.of_field(part_id, holding_field_name))
            .flatten()
            .filter(|held_part: &HeldPartStatement| held_part.multiplicity != Multiplicity::Many)
            .map(|held_part: HeldPartStatement| held_part.part_id)
            .collect();
    }
    parts.retain(|part_id: &StatementId| held_parts.of_field(*part_id, name).is_some());
    match parts[..] {
        [part_id] => Some(FieldOfPart { part_id, name }),
        _ => None,
    }
}
