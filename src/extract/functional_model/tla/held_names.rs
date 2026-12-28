//! The names a set is written with, each with how many of its values one value of the set holds:
//! several in `SUBSET Name`, `Seq(Name)` and `[Keys -> Name]`, one or none in `Name \cup {None}`.

use super::body_names::stands_for_a_value;
use super::token::{closing_index, split_outside_brackets, Token};
use crate::model::Multiplicity;

/// The name that stands for something absent.
pub(super) const ABSENT: &str = "None";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct HeldName<'a> {
    pub name: &'a str,
    pub multiplicity: Multiplicity,
}

pub(super) fn held_names<'a>(set: &[Token<'a>]) -> Vec<HeldName<'a>> {
    set.iter()
        .enumerate()
        .filter(|(index, _): &(usize, &Token)| stands_for_a_value(set, *index))
        .filter_map(|(_, token): (usize, &Token<'a>)| {
            Some(HeldName {
                name: token.name()?,
                multiplicity: multiplicity_at(set, token.offset),
            })
        })
        .collect()
}

/// How many values of the name that starts at `offset` one value of the set holds. It is read from
/// the outside in: the brackets around the name say it, and the words before them. An operator that
/// is not known here says nothing: the name then counts as one.
fn multiplicity_at(set: &[Token], offset: usize) -> Multiplicity {
    let mut multiplicity: Multiplicity = Multiplicity::One;
    let mut open_stretch: &[Token] = set;
    loop {
        let field_set: &[Token] =
            stretch_around(stretch_around(open_stretch, ",", offset), ":", offset);
        let alternatives: Vec<&[Token]> = split_outside_brackets(field_set, "\\cup");
        if alternatives
            .iter()
            .any(|alternative: &&[Token]| holds_only_absence(alternative))
        {
            multiplicity = Multiplicity::Optional;
        }
        let alternative: &[Token] = stretch_around(field_set, "\\cup", offset);
        let Some(brackets) = outer_brackets_around(alternative, offset) else {
            let is_subset: bool = alternative
                .iter()
                .any(|token: &Token| token.offset < offset && token.is("SUBSET"));
            return if is_subset {
                Multiplicity::Many
            } else {
                multiplicity
            };
        };
        if holds_several(&brackets) {
            return Multiplicity::Many;
        }
        open_stretch = brackets.tokens_inside;
    }
}

/// The stretch between two separators that the name at `offset` stands in.
fn stretch_around<'t, 'a>(
    tokens: &'t [Token<'a>],
    separator: &str,
    offset: usize,
) -> &'t [Token<'a>] {
    split_outside_brackets(tokens, separator)
        .into_iter()
        .find(|stretch: &&[Token]| holds_offset(stretch, offset))
        .unwrap_or(tokens)
}

/// A pair of brackets with what stands before it.
struct Brackets<'t, 'a> {
    tokens_before: &'t [Token<'a>],
    opening_token: Token<'a>,
    tokens_inside: &'t [Token<'a>],
}

fn outer_brackets_around<'t, 'a>(
    tokens: &'t [Token<'a>],
    offset: usize,
) -> Option<Brackets<'t, 'a>> {
    let mut index: usize = 0;
    while index < tokens.len() {
        if tokens[index].opens_bracket() {
            let closing: usize = closing_index(tokens, index);
            let tokens_inside: &[Token] = &tokens[index + 1..closing];
            if holds_offset(tokens_inside, offset) {
                return Some(Brackets {
                    tokens_before: &tokens[..index],
                    opening_token: tokens[index],
                    tokens_inside,
                });
            }
            index = closing;
        }
        index += 1;
    }
    None
}

fn holds_several(brackets: &Brackets) -> bool {
    let is_set_of_functions: bool = brackets.opening_token.is("[")
        && split_outside_brackets(brackets.tokens_inside, "->").len() > 1;
    let is_sequence: bool = brackets
        .tokens_before
        .last()
        .is_some_and(|token: &Token| token.is("Seq"));
    let is_subset: bool = brackets
        .tokens_before
        .iter()
        .any(|token: &Token| token.is("SUBSET"));
    is_set_of_functions || is_sequence || is_subset
}

/// Whether it is written `{None}`.
fn holds_only_absence(alternative: &[Token]) -> bool {
    matches!(alternative, [opening, absent, closing]
        if opening.is("{") && absent.is(ABSENT) && closing.is("}"))
}

fn holds_offset(tokens: &[Token], offset: usize) -> bool {
    tokens.iter().any(|token: &Token| token.offset == offset)
}
