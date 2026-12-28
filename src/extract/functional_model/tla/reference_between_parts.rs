//! The references between parts: a field of one part that holds the name, key or identifier of
//! another, as an invariant says by stating that the other exists.

use super::classification::{fault_at, ClassifiedStatements};
use super::held_parts::{FieldOfPart, HeldPartStatement, HeldParts};
use super::module::Definition;
use super::module_set::{Heading, ModuleSet, StatementId, StatementKind};
use super::named_statements::NamedStatements;
use super::reference_shape::{reference_shape, FieldOfMembers, MemberSet, ReferenceShape};
use super::relation_between_parts::{relation_between_parts, RelationBetweenParts};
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

/// The references that the invariants state. An invariant that relates two parts in another way is
/// reported, once.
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
        let mut unread_relation: Option<RelationBetweenParts> = None;
        for condition in stated_conditions(&definition.body) {
            match reference_stated(held_parts, invariant_id, condition) {
                Some(reference) if !references.contains(&reference) => references.push(reference),
                Some(_) => {}
                None => {
                    unread_relation = unread_relation.or_else(|| {
                        relation_between_parts(held_parts, invariant_id.module_index, condition)
                    });
                }
            }
        }
        if let Some(relation) = unread_relation {
            faults.push(unread_relation_fault(
                module_set,
                invariant_id,
                definition,
                relation,
            ));
        }
    }
    references
}

fn unread_relation_fault(
    module_set: &ModuleSet,
    invariant_id: StatementId,
    definition: &Definition,
    relation: RelationBetweenParts,
) -> ModelFault {
    let written = |field: FieldOfPart| -> String {
        format!("{}.{}", module_set.heading(field.part_id).name, field.name)
    };
    let text: String = format!(
        "{} is an invariant over two parts, not read as a reference: it relates {} to {}",
        definition.name,
        written(relation.left),
        written(relation.right)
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
) -> Option<ReferenceBetweenParts<'a>> {
    let shape: ReferenceShape = reference_shape(condition)?;
    let module_index: usize = invariant_id.module_index;
    let stands_for_constant: bool = shape
        .other_allowed_value
        .is_none_or(|name: &str| is_constant(held_parts, module_index, name));
    if !stands_for_constant {
        return None;
    }
    Some(ReferenceBetweenParts {
        holder: field_of_part(held_parts, module_index, &shape.holder)?,
        target: field_of_part(held_parts, module_index, &shape.target)?,
        is_optional: shape.is_optional,
        other_allowed_value: shape.other_allowed_value,
        uses_every_target: shape.uses_every_target,
        invariant_id,
    })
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
    let mut parts: Vec<StatementId> = parts_in_set(held_parts, module_index, &field.members);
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

/// The parts that a field of a variable holds several of.
fn parts_in_set(
    held_parts: &HeldParts,
    module_index: usize,
    members: &MemberSet,
) -> Vec<StatementId> {
    held_parts
        .module_set
        .find(module_index, members.variable_name)
        .filter(|id: &StatementId| id.kind == StatementKind::Variable)
        .map_or(vec![], |variable_id: StatementId| {
            held_parts.of_variable(variable_id)
        })
        .into_iter()
        .filter_map(|root: HeldPartStatement| held_parts.of_field(root.part_id, members.field_name))
        .flatten()
        .filter(|held_part: &HeldPartStatement| held_part.multiplicity == Multiplicity::Many)
        .map(|held_part: HeldPartStatement| held_part.part_id)
        .collect()
}
