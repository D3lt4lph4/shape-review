//! Which of the three readings a state function is.

use super::record_per_member::collection_with_record_per_member;
use super::selection_reader::SelectionReader;
use crate::extract::functional_model::tla::aggregates::HeldAggregates;
use crate::extract::functional_model::tla::module::Definition;
use crate::extract::functional_model::tla::module_set::{ModuleSet, StatementId};
use crate::extract::functional_model::tla::value_tracer::ReadBodies;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateFunctionReading {
    /// Values of this variable, unchanged: some members, one, the whole value, or none.
    SelectionOf { variable_id: StatementId },
    /// One record for each member of this collection.
    RecordPerMemberOf { collection_id: StatementId },
    /// Anything else.
    OfItsOwn,
}

pub fn reading_of_state_function(
    module_set: &ModuleSet,
    bodies: &ReadBodies,
    aggregates_by_variable: &BTreeMap<StatementId, HeldAggregates>,
    id: StatementId,
) -> StateFunctionReading {
    if let Some(variable_id) =
        SelectionReader::new(module_set, bodies, aggregates_by_variable).selected_variable(id)
    {
        return StateFunctionReading::SelectionOf { variable_id };
    }
    match collection_with_record_per_member(module_set, bodies, aggregates_by_variable, id) {
        Some(collection_id) => StateFunctionReading::RecordPerMemberOf { collection_id },
        None => StateFunctionReading::OfItsOwn,
    }
}

/// Whether a definition gives one value, and not one for each argument or key.
pub(super) fn is_without_parameter(definition: &Definition) -> bool {
    definition.parameter_names.is_empty() && definition.bound_token_count == 0
}
