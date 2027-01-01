//! Recognises the state functions that give values of one variable unchanged, and follows the names of
//! the definitions they are made from to that variable.

use super::state_function_reading::is_without_parameter;
use crate::extract::functional_model::tla::aggregates::HeldAggregates;
use crate::extract::functional_model::tla::expression::{Bound, Expression, SelectedMembers};
use crate::extract::functional_model::tla::module::Definition;
use crate::extract::functional_model::tla::module_set::{ModuleSet, StatementId};
use crate::extract::functional_model::tla::value_tracer::ReadBodies;
use std::collections::BTreeMap;

/// The constant that stands for something absent.
const NONE: &str = "None";

/// Values of one variable, unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Selection {
    variable_id: StatementId,
    values: SelectedValues,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SelectedValues {
    /// A set of members of a collection: some of them, or one, may be selected in turn.
    Members,
    /// One member, or the value of a variable that is one aggregate.
    OneValue,
}

pub struct SelectionReader<'e, 's, 'a> {
    module_set: &'s ModuleSet<'a>,
    bodies: &'e ReadBodies<'a>,
    /// The variables whose aggregates can be told: nothing is a selection of another one.
    aggregates_by_variable: &'s BTreeMap<StatementId, HeldAggregates>,
    /// The definitions being followed: one that names itself is not.
    followed_ids: Vec<StatementId>,
}

impl<'e, 's, 'a> SelectionReader<'e, 's, 'a> {
    pub fn new(
        module_set: &'s ModuleSet<'a>,
        bodies: &'e ReadBodies<'a>,
        aggregates_by_variable: &'s BTreeMap<StatementId, HeldAggregates>,
    ) -> SelectionReader<'e, 's, 'a> {
        SelectionReader {
            module_set,
            bodies,
            aggregates_by_variable,
            followed_ids: Vec::new(),
        }
    }

    /// The variable that a definition gives a selection of; `None` when it is no selection.
    pub fn selected_variable(&mut self, id: StatementId) -> Option<StatementId> {
        self.definition(id)
            .map(|selection: Selection| selection.variable_id)
    }

    fn definition(&mut self, id: StatementId) -> Option<Selection> {
        self.module_set
            .definition(id)
            .filter(|definition: &&Definition| {
                is_without_parameter(definition) && !self.followed_ids.contains(&id)
            })?;
        let bodies: &'e ReadBodies<'a> = self.bodies;
        let body: &Expression = bodies.of(id)?;
        self.followed_ids.push(id);
        let selection: Option<Selection> = self.selection(id.module_index, body);
        self.followed_ids.pop();
        selection
    }

    fn selection(&mut self, module_index: usize, expression: &Expression<'a>) -> Option<Selection> {
        match expression {
            Expression::Name(name) => {
                let id: StatementId = self.module_set.find(module_index, name.written)?;
                self.definition(id)
            }
            Expression::Selection {
                selected, bound, ..
            } => self.selected_members(module_index, *selected, bound),
            // `IF`: a `CASE` has as many conditions as values.
            Expression::Alternatives { conditions, values } if conditions.len() < values.len() => {
                match &values[..] {
                    [value, other_value] if is_none(other_value) && !is_none(value) => {
                        self.variable_or_selection(module_index, value)
                    }
                    [value, other_value] if is_none(value) && !is_none(other_value) => {
                        self.variable_or_selection(module_index, other_value)
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn selected_members(
        &mut self,
        module_index: usize,
        selected: SelectedMembers,
        bound: &Bound<'a>,
    ) -> Option<Selection> {
        let set: &Expression = bound
            .set
            .as_ref()
            .filter(|_: &&Expression| !bound.is_tuple)?;
        let values: SelectedValues = match selected {
            SelectedMembers::Several => SelectedValues::Members,
            SelectedMembers::One => SelectedValues::OneValue,
        };
        self.variable_or_selection(module_index, set)
            .filter(|members: &Selection| members.values == SelectedValues::Members)
            .map(|members: Selection| Selection { values, ..members })
    }

    fn variable_or_selection(
        &mut self,
        module_index: usize,
        expression: &Expression<'a>,
    ) -> Option<Selection> {
        self.variable(module_index, expression)
            .or_else(|| self.selection(module_index, expression))
    }

    /// A variable itself, by its name.
    fn variable(&self, module_index: usize, expression: &Expression<'a>) -> Option<Selection> {
        let Expression::Name(name) = expression else {
            return None;
        };
        let variable_id: StatementId = self.module_set.find(module_index, name.written)?;
        let values: SelectedValues = match self.aggregates_by_variable.get(&variable_id)? {
            HeldAggregates::One => SelectedValues::OneValue,
            HeldAggregates::Collection => SelectedValues::Members,
        };
        Some(Selection {
            variable_id,
            values,
        })
    }
}

fn is_none(expression: &Expression) -> bool {
    matches!(expression, Expression::Name(name) if name.is(NONE))
}
