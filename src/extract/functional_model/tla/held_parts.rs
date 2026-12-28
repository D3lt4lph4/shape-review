//! The parts that variables and fields hold, read from the sets they are said to be in.

use super::body_names::{sets_holding, HoldingSet};
use super::classification::ClassifiedStatements;
use super::held_names::{held_names, HeldName};
use super::module::Definition;
use super::module_set::{ModuleSet, StatementId};
use super::named_statements::NamedStatements;
use super::record_fields::{record_fields, RecordField};
use super::token::Token;
use crate::extract::functional_model::element_kind::ElementKind;
use crate::model::Multiplicity;

/// A part that a variable or a field holds, by the statement that defines it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct HeldPartStatement {
    pub part_id: StatementId,
    pub multiplicity: Multiplicity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct FieldOfPart<'a> {
    pub part_id: StatementId,
    pub name: &'a str,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct HeldParts<'s, 'a> {
    pub module_set: &'s ModuleSet<'a>,
    pub named_statements: &'s NamedStatements,
    pub classified_statements: &'s ClassifiedStatements,
}

impl<'s, 'a> HeldParts<'s, 'a> {
    /// A variable holds the parts named by a set it is said to be in: `variable \in [Ids -> Part]`,
    /// at the start, in a step or in an invariant.
    pub fn of_variable(&self, variable_id: StatementId) -> Vec<HeldPartStatement> {
        let mut held_parts: Vec<HeldPartStatement> = Vec::new();
        let variable_name: &str = self.module_set.heading(variable_id).name;
        for id in self.classified_statements.classification_by_id.keys() {
            let Some(definition) = self.module_set.definition(*id) else {
                continue;
            };
            let speaks_of_variable: bool =
                self.module_set.find(id.module_index, variable_name) == Some(variable_id);
            if !speaks_of_variable
                || !self.classified_statements.states_a_fact(
                    self.module_set,
                    self.named_statements,
                    *id,
                )
            {
                continue;
            }
            for holding_set in sets_holding(&definition.body, variable_name) {
                let parts_held_by_set: Vec<HeldPartStatement> = match holding_set {
                    HoldingSet::ValueOf(set) => self.named_in(id.module_index, set),
                    HoldingSet::SubsetOf(set) => self
                        .named_in(id.module_index, set)
                        .into_iter()
                        .map(|held_part: HeldPartStatement| HeldPartStatement {
                            multiplicity: Multiplicity::Many,
                            ..held_part
                        })
                        .collect(),
                };
                for held_part in parts_held_by_set {
                    add_held_part(&mut held_parts, held_part);
                }
            }
        }
        held_parts
    }

    /// The parts that a set written in this module names.
    pub fn named_in(&self, module_index: usize, set: &[Token]) -> Vec<HeldPartStatement> {
        let mut held_parts: Vec<HeldPartStatement> = Vec::new();
        for HeldName { name, multiplicity } in held_names(set) {
            let Some(part_id) = self.module_set.find(module_index, name) else {
                continue;
            };
            if self.classified_statements.element_kind(part_id) == Some(ElementKind::Part) {
                add_held_part(
                    &mut held_parts,
                    HeldPartStatement {
                        part_id,
                        multiplicity,
                    },
                );
            }
        }
        held_parts
    }

    pub fn fields_of(&self, part_id: StatementId) -> Vec<RecordField<'s, 'a>> {
        self.module_set
            .definition(part_id)
            .and_then(|definition: &Definition<'a>| record_fields(&definition.body))
            .unwrap_or_default()
    }

    /// The parts that a field of a part holds; `None` when the part has no such field.
    pub fn of_field(
        &self,
        part_id: StatementId,
        field_name: &str,
    ) -> Option<Vec<HeldPartStatement>> {
        self.fields_of(part_id)
            .into_iter()
            .find(|field: &RecordField| field.name == field_name)
            .map(|field: RecordField| self.named_in(part_id.module_index, field.set))
    }
}

/// Adds a part unless it is there: named twice, it is held as many times as the widest set says.
fn add_held_part(held_parts: &mut Vec<HeldPartStatement>, held_part: HeldPartStatement) {
    let same_held_part: Option<&mut HeldPartStatement> = held_parts
        .iter_mut()
        .find(|other: &&mut HeldPartStatement| other.part_id == held_part.part_id);
    match same_held_part {
        Some(other) => other.multiplicity = other.multiplicity.max(held_part.multiplicity),
        None => held_parts.push(held_part),
    }
}
