//! What the members of a set are, when the set is a variable, a field of one, or a state function
//! without parameters that only flattens what the variables hold. It is read from the way these are
//! written, and nothing else is followed:
//!
//! ```text
//! variable        set.field-of-a-variable        Members(set)        StateFunction
//! UNION {set of each member : member \in set}
//! {member : member \in set}        {member.field : member \in set}
//! {[field |-> member.field, ...] : member \in set}
//! ```

use super::expression::{Bound, Expression, RecordValue};
use super::expression_reader::body_expression;
use super::held_parts::{FieldOfPart, HeldPartStatement, HeldParts};
use super::module_set::{StatementId, StatementKind};
use crate::extract::functional_model::element_kind::ElementKind;
use crate::model::Multiplicity;
use std::collections::BTreeMap;

/// The operator that gives the set of the members of a sequence.
pub(super) const MEMBERS: &str = "Members";
const UNION: &str = "UNION";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SetMembers<'a> {
    /// Each member is one of these parts.
    Parts(Vec<StatementId>),
    /// Each member is a record written in place: by its name, the field of a part that each of its
    /// fields copies. A field whose value is not such a copy is not among them.
    Records(BTreeMap<&'a str, FieldOfPart<'a>>),
}

/// The parts that a name bound to the members of a set stands for.
type BoundParts<'a> = BTreeMap<&'a str, Vec<StatementId>>;

/// The members of the set that a name of this module stands for: a variable that is a collection of
/// parts, or a state function that is followed.
pub(super) fn members_of_named_set<'a>(
    held_parts: &HeldParts<'_, 'a>,
    module_index: usize,
    name: &str,
) -> Option<SetMembers<'a>> {
    SetReader {
        held_parts,
        followed_ids: Vec::new(),
    }
    .named_set(module_index, name)
}

/// The members of `variable.field`.
pub(super) fn members_of_field_of_variable<'a>(
    held_parts: &HeldParts<'_, 'a>,
    module_index: usize,
    variable_name: &str,
    field_name: &str,
) -> Option<SetMembers<'a>> {
    let reader: SetReader = SetReader {
        held_parts,
        followed_ids: Vec::new(),
    };
    let owner_part_ids: Vec<StatementId> = reader.parts_of_variable(module_index, variable_name);
    some_parts(reader.parts_in_field(owner_part_ids, field_name, is_several))
}

struct SetReader<'h, 's, 'a> {
    held_parts: &'h HeldParts<'s, 'a>,
    /// The state functions being followed: one that names itself is not.
    followed_ids: Vec<StatementId>,
}

impl<'a> SetReader<'_, '_, 'a> {
    fn named_set(&mut self, module_index: usize, name: &str) -> Option<SetMembers<'a>> {
        let id: StatementId = self.held_parts.module_set.find(module_index, name)?;
        if id.kind == StatementKind::Variable {
            let held: Vec<HeldPartStatement> = self.held_parts.of_variable(id);
            let is_collection: bool = held
                .iter()
                .all(|held_part: &HeldPartStatement| is_several(held_part.multiplicity));
            return is_collection.then(|| part_ids(held)).and_then(some_parts);
        }
        let is_followable: bool = self.held_parts.classified_statements.element_kind(id)
            == Some(ElementKind::StateFunction)
            && self.held_parts.module_set.heading(id).parameter_count == 0
            && !self.followed_ids.contains(&id);
        if !is_followable {
            return None;
        }
        let body: Expression<'a> = body_expression(self.held_parts.module_set.definition(id)?)?;
        self.followed_ids.push(id);
        let members: Option<SetMembers> = self.set(id.module_index, &body, &BoundParts::new());
        self.followed_ids.pop();
        members
    }

    /// The members of a set written as an expression.
    fn set(
        &mut self,
        module_index: usize,
        expression: &Expression<'a>,
        bound_parts: &BoundParts<'a>,
    ) -> Option<SetMembers<'a>> {
        match expression {
            Expression::Name(name) if !bound_parts.contains_key(name.written) => {
                self.named_set(module_index, name.written)
            }
            Expression::Field { owner, field_name } => {
                let owner_part_ids: Vec<StatementId> =
                    self.value_parts(module_index, owner, bound_parts);
                some_parts(self.parts_in_field(owner_part_ids, field_name, is_several))
            }
            Expression::Application {
                operator,
                arguments,
            } if operator.is(MEMBERS) => match &arguments[..] {
                [sequence] => self.set(module_index, sequence, bound_parts),
                _ => None,
            },
            Expression::Operation { operator, operands } if operator.is(UNION) => {
                let [Expression::ValuePerMember { bounds, value, .. }] = &operands[..] else {
                    return None;
                };
                let bound_parts: BoundParts = self.bind(module_index, bounds, bound_parts)?;
                self.set(module_index, value, &bound_parts)
            }
            Expression::ValuePerMember { bounds, value, .. } => {
                let bound_parts: BoundParts = self.bind(module_index, bounds, bound_parts)?;
                self.member(module_index, value, &bound_parts)
            }
            _ => None,
        }
    }

    /// The names bound around, with the one of `name \in Set`.
    fn bind(
        &mut self,
        module_index: usize,
        bounds: &[Bound<'a>],
        bound_parts: &BoundParts<'a>,
    ) -> Option<BoundParts<'a>> {
        let [Bound {
            names,
            set: Some(set),
            is_tuple: false,
        }] = bounds
        else {
            return None;
        };
        let [name] = &names[..] else {
            return None;
        };
        let SetMembers::Parts(member_part_ids) = self.set(module_index, set, bound_parts)? else {
            return None;
        };
        let mut with_name: BoundParts = bound_parts.clone();
        with_name.insert(name.written, member_part_ids);
        Some(with_name)
    }

    /// What one value put in a set is.
    fn member(
        &self,
        module_index: usize,
        value: &Expression<'a>,
        bound_parts: &BoundParts<'a>,
    ) -> Option<SetMembers<'a>> {
        match value {
            Expression::Record(record_values) => Some(SetMembers::Records(
                record_values
                    .iter()
                    .filter_map(|record_value: &RecordValue<'a>| {
                        let copied: FieldOfPart =
                            self.copied_field(module_index, &record_value.value, bound_parts)?;
                        Some((record_value.field_name, copied))
                    })
                    .collect(),
            )),
            _ => some_parts(self.value_parts(module_index, value, bound_parts)),
        }
    }

    /// The field of one part that a value is a copy of: `member.field.field`.
    fn copied_field(
        &self,
        module_index: usize,
        value: &Expression<'a>,
        bound_parts: &BoundParts<'a>,
    ) -> Option<FieldOfPart<'a>> {
        let Expression::Field { owner, field_name } = value else {
            return None;
        };
        let holding_part_ids: Vec<StatementId> = self
            .value_parts(module_index, owner, bound_parts)
            .into_iter()
            .filter(|part_id: &StatementId| {
                self.held_parts
                    .of_field(*part_id, field_name)
                    .is_some_and(|held: Vec<HeldPartStatement>| held.is_empty())
            })
            .collect();
        match holding_part_ids[..] {
            [part_id] => Some(FieldOfPart {
                part_id,
                name: field_name,
            }),
            _ => None,
        }
    }

    /// The parts that one value is: a bound member, a variable that is one part, or a field of one
    /// of these that holds one part.
    fn value_parts(
        &self,
        module_index: usize,
        value: &Expression<'a>,
        bound_parts: &BoundParts<'a>,
    ) -> Vec<StatementId> {
        match value {
            Expression::Name(name) => bound_parts
                .get(name.written)
                .cloned()
                .unwrap_or_else(|| self.parts_of_variable(module_index, name.written)),
            Expression::Field { owner, field_name } => {
                let owner_part_ids: Vec<StatementId> =
                    self.value_parts(module_index, owner, bound_parts);
                self.parts_in_field(owner_part_ids, field_name, |multiplicity: Multiplicity| {
                    !is_several(multiplicity)
                })
            }
            _ => vec![],
        }
    }

    /// The parts that a variable that is not a collection is.
    fn parts_of_variable(&self, module_index: usize, name: &str) -> Vec<StatementId> {
        self.held_parts
            .module_set
            .find(module_index, name)
            .filter(|id: &StatementId| id.kind == StatementKind::Variable)
            .map_or(vec![], |variable_id: StatementId| {
                part_ids(self.held_parts.of_variable(variable_id))
            })
    }

    fn parts_in_field(
        &self,
        owner_part_ids: Vec<StatementId>,
        field_name: &str,
        is_wanted: impl Fn(Multiplicity) -> bool,
    ) -> Vec<StatementId> {
        owner_part_ids
            .into_iter()
            .filter_map(|part_id: StatementId| self.held_parts.of_field(part_id, field_name))
            .flatten()
            .filter(|held_part: &HeldPartStatement| is_wanted(held_part.multiplicity))
            .map(|held_part: HeldPartStatement| held_part.part_id)
            .collect()
    }
}

fn is_several(multiplicity: Multiplicity) -> bool {
    multiplicity == Multiplicity::Many
}

fn part_ids(held_parts: Vec<HeldPartStatement>) -> Vec<StatementId> {
    held_parts
        .into_iter()
        .map(|held_part: HeldPartStatement| held_part.part_id)
        .collect()
}

fn some_parts<'a>(found_part_ids: Vec<StatementId>) -> Option<SetMembers<'a>> {
    (!found_part_ids.is_empty()).then_some(SetMembers::Parts(found_part_ids))
}
