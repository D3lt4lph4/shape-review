//! What `Next` passes to an action that has parameters: `\E repair \in repairs : StartRepair(repair)`.

use crate::extract::functional_model::tla::classification::NEXT;
use crate::extract::functional_model::tla::expression::Expression;
use crate::extract::functional_model::tla::held_parts::HeldParts;
use crate::extract::functional_model::tla::module_set::StatementId;
use crate::extract::functional_model::tla::processes::followed_values::{
    PossibleValues, Scope, ValueReader,
};
use std::collections::BTreeSet;

/// The arguments of each call of the action in the `Next` of each model that has it. One call with
/// arguments that nothing is known of when none is found.
pub fn calls_from_next<'a>(
    value_reader: &mut ValueReader<'_, '_, 'a>,
    action_id: StatementId,
) -> Vec<Vec<PossibleValues<'a>>> {
    let HeldParts {
        module_set,
        classified_statements,
        ..
    } = value_reader.held_parts;
    let parameter_count: usize = module_set.heading(action_id).parameter_count;
    if parameter_count == 0 {
        return vec![vec![]];
    }
    let next_ids: BTreeSet<StatementId> = classified_statements
        .models_by_action
        .get(&action_id)
        .into_iter()
        .flatten()
        .filter_map(|model_index: &usize| module_set.find(*model_index, NEXT))
        .collect();
    let mut calls: Vec<Vec<PossibleValues>> = Vec::new();
    for next_id in next_ids {
        if let Some((body, scope)) = value_reader.body_called_with(next_id, &[]) {
            add_calls(value_reader, action_id, body, &scope, &mut calls);
        }
    }
    if calls.is_empty() {
        calls.push(vec![PossibleValues::unfollowed(); parameter_count]);
    }
    calls
}

fn add_calls<'e, 'a>(
    value_reader: &mut ValueReader<'e, '_, 'a>,
    action_id: StatementId,
    expression: &'e Expression<'a>,
    scope: &Scope<'e, 'a>,
    calls: &mut Vec<Vec<PossibleValues<'a>>>,
) {
    match expression {
        Expression::Operation { operands, .. } => {
            for operand in operands {
                add_calls(value_reader, action_id, operand, scope, calls);
            }
        }
        Expression::Condition {
            bounds, condition, ..
        } => {
            let inside: Scope = value_reader.with_bounds(bounds, scope);
            add_calls(value_reader, action_id, condition, &inside, calls);
        }
        Expression::Application {
            operator,
            arguments,
        } => {
            let called_id: Option<StatementId> = value_reader
                .held_parts
                .module_set
                .find(scope.module_index, operator.written);
            if called_id == Some(action_id) {
                calls.push(value_reader.read_arguments(arguments, scope));
            }
        }
        _ => {}
    }
}
