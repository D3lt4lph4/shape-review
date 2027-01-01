//! The parts that a variable or a part holds, directly or through the fields of others.

use crate::extract::functional_model::tla::held_parts::{HeldPartStatement, HeldParts};
use crate::extract::functional_model::tla::module_set::StatementId;
use crate::extract::functional_model::tla::record_fields::RecordField;
use crate::model::Multiplicity;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReachedParts {
    /// Whether each part is somewhere under a collection, by the part.
    is_in_collection_by_part: BTreeMap<StatementId, bool>,
}

impl ReachedParts {
    pub fn of_variable(held_parts: &HeldParts, variable_id: StatementId) -> ReachedParts {
        let mut reached_parts: ReachedParts = ReachedParts::default();
        reached_parts.add(held_parts, held_parts.of_variable(variable_id), false);
        reached_parts
    }

    /// Those that the fields of a part hold.
    pub fn of_part(held_parts: &HeldParts, part_id: StatementId) -> ReachedParts {
        let mut reached_parts: ReachedParts = ReachedParts::default();
        reached_parts.add_fields_of(held_parts, part_id, false);
        reached_parts
    }

    fn add(
        &mut self,
        held_parts: &HeldParts,
        parts: Vec<HeldPartStatement>,
        holder_is_in_collection: bool,
    ) {
        for HeldPartStatement {
            part_id,
            multiplicity,
        } in parts
        {
            let is_in_collection: bool =
                holder_is_in_collection || multiplicity == Multiplicity::Many;
            let already_said: Option<&bool> = self.is_in_collection_by_part.get(&part_id);
            if already_said.is_some_and(|already_in: &bool| *already_in || !is_in_collection) {
                continue;
            }
            self.is_in_collection_by_part
                .insert(part_id, is_in_collection);
            self.add_fields_of(held_parts, part_id, is_in_collection);
        }
    }

    fn add_fields_of(
        &mut self,
        held_parts: &HeldParts,
        part_id: StatementId,
        is_in_collection: bool,
    ) {
        for field in held_parts.fields_of(part_id) {
            let parts: Vec<HeldPartStatement> =
                held_parts.named_in(part_id.module_index, field.set);
            self.add(held_parts, parts, is_in_collection);
        }
    }

    /// Whether no set says what the variable holds.
    pub fn is_empty(&self) -> bool {
        self.is_in_collection_by_part.is_empty()
    }

    pub fn contains(&self, part_id: StatementId) -> bool {
        self.is_in_collection_by_part.contains_key(&part_id)
    }

    pub fn has_in_collection(&self, part_id: StatementId) -> bool {
        self.is_in_collection_by_part.get(&part_id) == Some(&true)
    }

    /// Whether this part is among them and is the only one with a field of this name.
    pub fn only_one_with_field(
        &self,
        held_parts: &HeldParts,
        part_id: StatementId,
        field_name: &str,
    ) -> bool {
        let has_field = |reached_id: &&StatementId| -> bool {
            held_parts
                .fields_of(**reached_id)
                .iter()
                .any(|field: &RecordField| field.name == field_name)
        };
        self.is_in_collection_by_part
            .keys()
            .filter(has_field)
            .eq([&part_id])
    }
}
