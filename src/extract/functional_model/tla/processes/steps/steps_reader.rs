//! Reads the steps of the actions: it goes through the body of each to what it puts in the variables,
//! `variable' = value`, with the conditions that stand around.

use super::action_steps::ActionSteps;
use super::calls_from_next::calls_from_next;
use super::reached_parts::ReachedParts;
use super::steps_put_in_variable::StepsPutInVariable;
use crate::extract::functional_model::tla::expression::Expression;
use crate::extract::functional_model::tla::held_parts::HeldParts;
use crate::extract::functional_model::tla::module_set::{StatementId, StatementKind};
use crate::extract::functional_model::tla::processes::followed_values::{
    PossibleValues, Scope, ValueReader,
};
use crate::extract::functional_model::tla::processes::status::StatusField;
use crate::extract::functional_model::tla::token::Token;
use crate::extract::functional_model::tla::value_tracer::ReadBodies;
use std::collections::BTreeMap;

pub struct StepsReader<'e, 's, 'a> {
    value_reader: ValueReader<'e, 's, 'a>,
    parts_by_variable: BTreeMap<StatementId, ReachedParts>,
}

impl<'e, 's, 'a> StepsReader<'e, 's, 'a> {
    pub fn new(
        status_field: &'e StatusField<'a>,
        bodies: &'e ReadBodies<'a>,
        held_parts: HeldParts<'s, 'a>,
    ) -> StepsReader<'e, 's, 'a> {
        StepsReader {
            value_reader: ValueReader::new(status_field, bodies, held_parts),
            parts_by_variable: BTreeMap::new(),
        }
    }

    pub fn steps_of(&mut self, action_id: StatementId) -> ActionSteps {
        let mut action_steps: ActionSteps = ActionSteps::default();
        for arguments in calls_from_next(&mut self.value_reader, action_id) {
            self.add_steps_of_call(action_id, &arguments, &mut action_steps);
        }
        action_steps
    }

    /// The steps of a definition that changes variables, called with these arguments.
    fn add_steps_of_call(
        &mut self,
        id: StatementId,
        arguments: &[PossibleValues<'a>],
        action_steps: &mut ActionSteps,
    ) {
        if let Some((body, scope)) = self.value_reader.body_called_with(id, arguments) {
            self.value_reader.followed_ids.push(id);
            self.add_steps(body, &scope, action_steps);
            self.value_reader.followed_ids.pop();
        }
    }

    /// The steps of a formula, where what is written around it holds.
    fn add_steps(
        &mut self,
        formula: &'e Expression<'a>,
        scope: &Scope<'e, 'a>,
        action_steps: &mut ActionSteps,
    ) {
        match formula {
            Expression::Operation { operands, .. } => {
                // The conditions stand beside what the action does, before or after it.
                let inside: Scope =
                    scope.where_holds(self.value_reader.left_when(formula, scope, true));
                for operand in operands {
                    self.add_steps(operand, &inside, action_steps);
                }
            }
            Expression::Condition {
                bounds, condition, ..
            } => {
                let inside: Scope = self.value_reader.with_bounds(bounds, scope);
                self.add_steps(condition, &inside, action_steps);
            }
            Expression::WithDefinitions { definitions, value } => {
                let inside: Scope = self.value_reader.with_definitions(definitions, scope);
                self.add_steps(value, &inside, action_steps);
            }
            Expression::Alternatives { conditions, values } => {
                for (value, inside) in self.value_reader.alternatives(conditions, values, scope) {
                    self.add_steps(value, &inside, action_steps);
                }
            }
            Expression::Comparison { left, sign, right } if sign.is("=") || sign.is("\\in") => {
                if let Expression::Primed(changed) = &**left {
                    self.add_steps_of_change(changed, right, scope, action_steps);
                }
            }
            Expression::Name(name) => self.add_steps_of_named(name, &[], scope, action_steps),
            Expression::Application {
                operator,
                arguments,
            } => self.add_steps_of_named(operator, arguments, scope, action_steps),
            _ => {}
        }
    }

    /// A definition that the action is made of.
    fn add_steps_of_named(
        &mut self,
        name: &Token<'a>,
        arguments: &'e [Expression<'a>],
        scope: &Scope<'e, 'a>,
        action_steps: &mut ActionSteps,
    ) {
        if let Some(operator) = scope.operator(name.written) {
            let argument_values: Vec<PossibleValues> =
                self.value_reader.read_arguments(arguments, scope);
            if let Some(inside) = ValueReader::scope_called_with(operator, argument_values) {
                self.add_steps(&operator.definition.value, &inside, action_steps);
            }
            return;
        }
        let HeldParts {
            module_set,
            named_statements,
            ..
        } = self.value_reader.held_parts;
        let changing_id: Option<StatementId> = module_set
            .find(scope.module_index, name.written)
            .filter(|id: &StatementId| {
                id.kind == StatementKind::Definition
                    && !scope.binds(name.written)
                    && !named_statements.variables_changed(*id).is_empty()
            });
        if let Some(id) = changing_id {
            let argument_values: Vec<PossibleValues> =
                self.value_reader.read_arguments(arguments, scope);
            self.add_steps_of_call(id, &argument_values, action_steps);
        }
    }

    /// `variable' = value`, when the variable can hold members with the status.
    fn add_steps_of_change(
        &mut self,
        changed: &Expression<'a>,
        value: &'e Expression<'a>,
        scope: &Scope<'e, 'a>,
        action_steps: &mut ActionSteps,
    ) {
        let held_parts: HeldParts = self.value_reader.held_parts;
        let Expression::Name(variable_name) = changed else {
            return;
        };
        let Some(variable_id) = held_parts
            .module_set
            .find(scope.module_index, variable_name.written)
            .filter(|id: &StatementId| id.kind == StatementKind::Variable)
        else {
            return;
        };
        let parts_of_variable: &ReachedParts = self
            .parts_by_variable
            .entry(variable_id)
            .or_insert_with(|| ReachedParts::of_variable(&held_parts, variable_id));
        let may_hold_status: bool = parts_of_variable.is_empty()
            || parts_of_variable.has_in_collection(self.value_reader.status_field.part_id);
        if may_hold_status {
            let values: PossibleValues = self.value_reader.read(value, scope);
            StepsPutInVariable::new(&self.value_reader, parts_of_variable)
                .add_to(action_steps, &values);
        }
    }
}
