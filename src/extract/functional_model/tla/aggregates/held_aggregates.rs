//! Whether a variable holds one aggregate or a collection of them.

use super::no_aggregate::NoAggregate;
use super::shape::Shape;
use super::shape_reader::ShapeReader;
use crate::extract::functional_model::tla::module::Definition;
use crate::extract::functional_model::tla::module_set::{ModuleSet, StatementId, StatementKind};
use crate::extract::functional_model::tla::token::{split_outside_brackets, Token};

/// The definition that gives each variable its shape.
const SHAPES_DEFINITION: &str = "TypeOk";

/// How many aggregates, or plain values, a variable holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldAggregates {
    One,
    Collection,
}

/// What a variable holds; the error says why no aggregate can be told from its shape.
pub fn held_aggregates(
    module_set: &ModuleSet,
    variable_id: StatementId,
) -> Result<HeldAggregates, NoAggregate> {
    let shape: Shape = shape_of_variable(module_set, variable_id).ok_or(NoAggregate::NoShape)?;
    match shape.why_no_aggregate() {
        Some(no_aggregate) => Err(no_aggregate),
        None if matches!(shape, Shape::Collection(_)) => Ok(HeldAggregates::Collection),
        None => Ok(HeldAggregates::One),
    }
}

/// The shape given by the conjunct of `TypeOk` about the variable; `None` when no conjunct is.
fn shape_of_variable<'a>(
    module_set: &ModuleSet<'a>,
    variable_id: StatementId,
) -> Option<Shape<'a>> {
    let variable_name: &str = module_set.heading(variable_id).name;
    module_set
        .statements()
        .into_iter()
        .filter(|id: &StatementId| {
            id.kind == StatementKind::Definition
                && module_set.heading(*id).name == SHAPES_DEFINITION
                && module_set.find(id.module_index, variable_name) == Some(variable_id)
        })
        .find_map(|id: StatementId| {
            let definition: &Definition = module_set.definition(id)?;
            split_outside_brackets(&definition.body, "/\\")
                .into_iter()
                .find_map(|conjunct: &[Token]| {
                    shape_in_conjunct(module_set, id.module_index, conjunct, variable_name)
                })
        })
}

/// The shape that `variable \in Set` or `variable \subseteq Set` gives the variable.
fn shape_in_conjunct<'a>(
    module_set: &ModuleSet<'a>,
    module_index: usize,
    conjunct: &[Token<'a>],
    variable_name: &str,
) -> Option<Shape<'a>> {
    let [name, relation, set @ ..] = conjunct else {
        return None;
    };
    if !name.is(variable_name) || set.is_empty() {
        return None;
    }
    let shape_of_members =
        || -> Shape<'a> { ShapeReader::new(module_set).shape_of_members(module_index, set) };
    if relation.is("\\in") {
        Some(shape_of_members())
    } else if relation.is("\\subseteq") {
        Some(Shape::Collection(Box::new(shape_of_members())))
    } else {
        None
    }
}
