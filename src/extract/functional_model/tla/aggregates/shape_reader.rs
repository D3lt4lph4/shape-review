//! Reads the shape of the members of a set from the way the set is written, following the names in it
//! to their definitions. A set written in a way that is not known here has plain members.

use super::shape::{Shape, ShapeOfField};
use crate::extract::functional_model::tla::module::Definition;
use crate::extract::functional_model::tla::module_set::{ModuleSet, StatementId};
use crate::extract::functional_model::tla::record_fields::{record_fields, RecordField};
use crate::extract::functional_model::tla::token::{closing_index, split_outside_brackets, Token};

pub struct ShapeReader<'s, 'a> {
    module_set: &'s ModuleSet<'a>,
    /// The definitions being followed: a name met again inside its own is not followed.
    followed_ids: Vec<StatementId>,
}

impl<'s, 'a> ShapeReader<'s, 'a> {
    pub fn new(module_set: &'s ModuleSet<'a>) -> ShapeReader<'s, 'a> {
        ShapeReader {
            module_set,
            followed_ids: Vec::new(),
        }
    }

    /// The shape of the members of a set written in this module.
    pub fn shape_of_members(&mut self, module_index: usize, set: &[Token<'a>]) -> Shape<'a> {
        let mut shapes: Vec<Shape> = split_outside_brackets(without_parentheses(set), "\\cup")
            .into_iter()
            // Values written in braces, such as `{None}`, stand for something absent or for words:
            // they are no kind of their own.
            .filter(|alternative: &&[Token]| {
                !alternative
                    .first()
                    .is_some_and(|token: &Token| token.is("{"))
            })
            .map(|alternative: &[Token<'a>]| self.shape_in_alternative(module_index, alternative))
            .collect();
        if shapes.len() == 1 {
            return shapes.remove(0);
        }
        if shapes
            .iter()
            .all(|shape: &Shape| *shape == Shape::PlainValue)
        {
            return Shape::PlainValue;
        }
        Shape::OneOfSeveralKinds
    }

    /// The shape of the members of one side of a `\cup`.
    fn shape_in_alternative(
        &mut self,
        module_index: usize,
        alternative: &[Token<'a>],
    ) -> Shape<'a> {
        match alternative {
            [name] => self.shape_in_named_set(module_index, name),
            [subset, set @ ..] if subset.is("SUBSET") => self.collection(module_index, set),
            [sequence, opening, ..] if sequence.is("Seq") && opening.is("(") => {
                self.collection(module_index, &alternative[1..])
            }
            [opening, ..] if opening.is("[") => self.shape_in_brackets(module_index, alternative),
            _ if is_in_parentheses(alternative) => self.shape_of_members(module_index, alternative),
            _ => Shape::PlainValue,
        }
    }

    fn collection(&mut self, module_index: usize, set: &[Token<'a>]) -> Shape<'a> {
        Shape::Collection(Box::new(self.shape_of_members(module_index, set)))
    }

    fn shape_in_named_set(&mut self, module_index: usize, name: &Token<'a>) -> Shape<'a> {
        let module_set: &'s ModuleSet<'a> = self.module_set;
        let followed: Option<(StatementId, &Definition<'a>)> = module_set
            .find(module_index, name.written)
            .filter(|id: &StatementId| !self.followed_ids.contains(id))
            .and_then(|id: StatementId| Some((id, module_set.definition(id)?)));
        let Some((id, definition)) = followed else {
            return Shape::PlainValue;
        };
        self.followed_ids.push(id);
        let shape: Shape = self.shape_of_members(id.module_index, &definition.body);
        self.followed_ids.pop();
        shape
    }

    /// `[Keys -> Set]` or `[field : Set, ...]`.
    fn shape_in_brackets(&mut self, module_index: usize, set: &[Token<'a>]) -> Shape<'a> {
        let closing: usize = closing_index(set, 0);
        if closing == 0 {
            // A bracket that opens nothing.
            return Shape::PlainValue;
        }
        let in_brackets: &[Token] = &set[..=closing];
        let function_sides: Vec<&[Token]> = split_outside_brackets(&set[1..closing], "->");
        if let [_, .., values] = function_sides[..] {
            return self.collection(module_index, values);
        }
        let Some(fields) = record_fields(in_brackets) else {
            return Shape::PlainValue;
        };
        Shape::RecordOfFields(
            fields
                .into_iter()
                .map(|field: RecordField<'_, 'a>| ShapeOfField {
                    name: field.name,
                    shape: self.shape_of_members(module_index, field.set),
                })
                .collect(),
        )
    }
}

/// Whether one pair of parentheses holds the whole set.
fn is_in_parentheses(set: &[Token]) -> bool {
    set.len() > 1 && set[0].is("(") && closing_index(set, 0) == set.len() - 1
}

fn without_parentheses<'t, 'a>(set: &'t [Token<'a>]) -> &'t [Token<'a>] {
    let mut inside: &[Token] = set;
    while is_in_parentheses(inside) {
        inside = &inside[1..inside.len() - 1];
    }
    inside
}
