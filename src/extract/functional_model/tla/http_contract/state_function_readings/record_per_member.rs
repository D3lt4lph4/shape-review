//! Recognises the state functions that give one record per member of a collection:
//! `{[loanId |-> loan.id, dueDay |-> DueDayOfLoan(loan)] : loan \in loans}`.

use super::state_function_reading::is_without_parameter;
use crate::extract::functional_model::tla::aggregates::HeldAggregates;
use crate::extract::functional_model::tla::expression::{Bound, Expression, Gathering};
use crate::extract::functional_model::tla::module::Definition;
use crate::extract::functional_model::tla::module_set::{ModuleSet, StatementId};
use crate::extract::functional_model::tla::value_tracer::ReadBodies;
use std::collections::BTreeMap;

/// The variable whose members each have a record; `None` for a body written in another way.
pub fn collection_with_record_per_member(
    module_set: &ModuleSet,
    bodies: &ReadBodies,
    aggregates_by_variable: &BTreeMap<StatementId, HeldAggregates>,
    id: StatementId,
) -> Option<StatementId> {
    module_set
        .definition(id)
        .filter(|definition: &&Definition| is_without_parameter(definition))?;
    let Expression::ValuePerMember {
        gathering: Gathering::Set,
        bounds,
        value,
    } = bodies.of(id)?
    else {
        return None;
    };
    let (
        Expression::Record(_),
        [Bound {
            names,
            set: Some(Expression::Name(set_name)),
            is_tuple: false,
        }],
    ) = (&**value, &bounds[..])
    else {
        return None;
    };
    if names.len() != 1 {
        // A record for each pair of members.
        return None;
    }
    module_set
        .find(id.module_index, set_name.written)
        .filter(|set_id: &StatementId| {
            aggregates_by_variable.get(set_id) == Some(&HeldAggregates::Collection)
        })
}
