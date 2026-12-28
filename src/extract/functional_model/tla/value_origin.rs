//! Where a value of a state function comes from: a part under a variable, or a field of one.

use super::held_parts::{FieldOfPart, HeldPartStatement, HeldParts};
use super::module_set::StatementId;
use std::collections::BTreeSet;

/// Everything a value may come from. A set or a sequence comes from what its members come from. A
/// value that comes from nothing is one of its own, such as a constant or a number.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Default)]
pub(super) struct ValueOrigins<'a>(BTreeSet<ValueOrigin<'a>>);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ValueOrigin<'a> {
    Part(PartInstance),
    /// A field that holds no part.
    Field(FieldOfInstance<'a>),
    /// A record written in place, with the origins of each of its fields.
    Record(Vec<(&'a str, ValueOrigins<'a>)>),
    /// Something that is not followed.
    Untraced,
}

/// A part reached from a variable.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct PartInstance {
    pub part_id: StatementId,
    pub variable_id: StatementId,
    pub choice: InstanceChoice,
}

/// How one instance was taken among those a variable holds: two values taken in the same way are
/// the same instance.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum InstanceChoice {
    /// None was: it is the only one, or it is all of them.
    NotTaken,
    /// By the name bound at this place.
    BoundName { module_index: usize, offset: usize },
    /// By the key written between the brackets, in this module.
    Key { module_index: usize, key: String },
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct FieldOfInstance<'a> {
    pub owner: PartInstance,
    pub name: &'a str,
}

impl<'a> FieldOfInstance<'a> {
    pub fn field_of_part(&self) -> FieldOfPart<'a> {
        FieldOfPart {
            part_id: self.owner.part_id,
            name: self.name,
        }
    }
}

impl<'a> ValueOrigins<'a> {
    pub fn untraced() -> ValueOrigins<'a> {
        ValueOrigins(BTreeSet::from([ValueOrigin::Untraced]))
    }

    pub fn of_record(fields: Vec<(&'a str, ValueOrigins<'a>)>) -> ValueOrigins<'a> {
        ValueOrigins(BTreeSet::from([ValueOrigin::Record(fields)]))
    }

    /// The parts a variable holds; untraced when no set says them.
    pub fn of_variable(held_parts: &HeldParts, variable_id: StatementId) -> ValueOrigins<'a> {
        let parts: Vec<HeldPartStatement> = held_parts.of_variable(variable_id);
        if parts.is_empty() {
            return ValueOrigins::untraced();
        }
        ValueOrigins(
            parts
                .into_iter()
                .map(|held_part: HeldPartStatement| {
                    ValueOrigin::Part(PartInstance {
                        part_id: held_part.part_id,
                        variable_id,
                        choice: InstanceChoice::NotTaken,
                    })
                })
                .collect(),
        )
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn is_untraced(&self) -> bool {
        self.0.contains(&ValueOrigin::Untraced)
    }

    pub fn fields(&self) -> Vec<&FieldOfInstance<'a>> {
        self.0
            .iter()
            .filter_map(|origin: &ValueOrigin<'a>| match origin {
                ValueOrigin::Field(field) => Some(field),
                _ => None,
            })
            .collect()
    }

    pub fn add(&mut self, others: ValueOrigins<'a>) {
        self.0.extend(others.0);
    }

    /// The origins of `value.field`.
    pub fn of_field(&self, held_parts: &HeldParts, field_name: &'a str) -> ValueOrigins<'a> {
        let mut origins: ValueOrigins = ValueOrigins::default();
        for origin in &self.0 {
            match origin {
                ValueOrigin::Part(instance) => {
                    origins.add(field_of_instance(held_parts, instance, field_name));
                }
                ValueOrigin::Record(fields) => {
                    for (name, field_origins) in fields {
                        if *name == field_name {
                            origins.add(field_origins.clone());
                        }
                    }
                }
                ValueOrigin::Untraced => origins.add(ValueOrigins::untraced()),
                ValueOrigin::Field(_) => {}
            }
        }
        origins
    }

    /// The origins of one of the values, taken in this way.
    pub fn taken_by(&self, choice: &InstanceChoice) -> ValueOrigins<'a> {
        ValueOrigins(
            self.0
                .iter()
                .cloned()
                .map(|origin: ValueOrigin<'a>| match origin {
                    ValueOrigin::Part(instance) => ValueOrigin::Part(PartInstance {
                        choice: choice.clone(),
                        ..instance
                    }),
                    other_origin => other_origin,
                })
                .collect(),
        )
    }
}

/// A field that holds parts leads to them; any other is a value by itself.
fn field_of_instance<'a>(
    held_parts: &HeldParts,
    instance: &PartInstance,
    field_name: &'a str,
) -> ValueOrigins<'a> {
    let Some(parts_of_field) = held_parts.of_field(instance.part_id, field_name) else {
        return ValueOrigins::default();
    };
    if parts_of_field.is_empty() {
        return ValueOrigins(BTreeSet::from([ValueOrigin::Field(FieldOfInstance {
            owner: instance.clone(),
            name: field_name,
        })]));
    }
    ValueOrigins(
        parts_of_field
            .into_iter()
            .map(|held_part: HeldPartStatement| {
                ValueOrigin::Part(PartInstance {
                    part_id: held_part.part_id,
                    ..instance.clone()
                })
            })
            .collect(),
    )
}
