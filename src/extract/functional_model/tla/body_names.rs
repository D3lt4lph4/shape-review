//! The names a body holds, sorted by what it does with them: the values it reads, the next values it
//! gives. Which of them are variables or definitions is for the caller to say.

use super::token::{closing_index, Token};
use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct BodyNames<'a> {
    /// The names whose present value is read.
    pub read: Vec<&'a str>,
    /// The names under a prime: `name'`, or inside `<<name, other>>'`.
    pub primed: Vec<&'a str>,
    /// The names under an `UNCHANGED`.
    pub unchanged: Vec<&'a str>,
    /// Whether the body speaks of a step: a prime or an `UNCHANGED`.
    pub describes_step: bool,
}

pub(super) fn body_names<'a>(body: &[Token<'a>]) -> BodyNames<'a> {
    let mut names: BodyNames = BodyNames::default();
    let primed_ranges: Vec<Range<usize>> = (0..body.len())
        .filter(|index: &usize| body[*index].is("'"))
        .map(|index: usize| primed_range(body, index))
        .collect();
    names.describes_step = !primed_ranges.is_empty();
    let mut index: usize = 0;
    while index < body.len() {
        if body[index].is("UNCHANGED") {
            names.describes_step = true;
            let end: usize = after_unchanged(body, index).min(body.len());
            names
                .unchanged
                .extend(body[index + 1..end].iter().filter_map(Token::name));
            index = end;
            continue;
        }
        if let Some(name) = body[index]
            .name()
            .filter(|_: &&str| stands_for_a_value(body, index))
        {
            if primed_ranges
                .iter()
                .any(|range: &Range<usize>| range.contains(&index))
            {
                names.primed.push(name);
            } else {
                names.read.push(name);
            }
        }
        index += 1;
    }
    names
}

/// The index after what an `UNCHANGED` holds: a name, or names in brackets.
fn after_unchanged(body: &[Token], unchanged_index: usize) -> usize {
    match body.get(unchanged_index + 1) {
        Some(next) if next.opens_bracket() => closing_index(body, unchanged_index + 1) + 1,
        _ => unchanged_index + 2,
    }
}

/// What the prime at `prime_index` applies to: a name with what is called or looked up on it, or a
/// pair of brackets.
fn primed_range(body: &[Token], prime_index: usize) -> Range<usize> {
    let mut start: usize = prime_index;
    while start > 0 {
        let before: &Token = &body[start - 1];
        if before.closes_bracket() {
            start = opening_index(body, start - 1);
        } else if before.name().is_some() {
            start -= 1;
            // `name.field'`: the prime reaches the name as well.
            if start == 0 || !body[start - 1].is(".") {
                break;
            }
            start -= 1;
            continue;
        } else {
            break;
        }
        // Brackets after an operator hold the whole primed expression; after a name or other
        // brackets, they belong to what stands before them.
        let is_applied: bool =
            start > 0 && (body[start - 1].name().is_some() || body[start - 1].closes_bracket());
        if !is_applied {
            break;
        }
    }
    start..prime_index
}

fn opening_index(body: &[Token], closing_index: usize) -> usize {
    let mut depth: usize = 0;
    for index in (0..=closing_index).rev() {
        if body[index].closes_bracket() {
            depth += 1;
        } else if body[index].opens_bracket() {
            depth -= 1;
            if depth == 0 {
                return index;
            }
        }
    }
    0
}

/// Whether the name at `index` stands for a value, and not for a field, for a name of another module
/// or for the variables a temporal formula is subscripted with.
pub(super) fn stands_for_a_value(body: &[Token], index: usize) -> bool {
    let previous_is = |written: &str| index > 0 && body[index - 1].is(written);
    let next_is = |written: &str| {
        body.get(index + 1)
            .is_some_and(|next: &Token| next.is(written))
    };
    let is_field_of_set: bool = next_is(":") && (previous_is("[") || previous_is(","));
    let is_subscript: bool = previous_is("_") || previous_is("WF_") || previous_is("SF_");
    !(previous_is(".")
        || previous_is("!")
        || previous_is("INSTANCE")
        || next_is("|->")
        || next_is("<-")
        || is_field_of_set
        || is_subscript)
}

/// Whether a body is a temporal formula: `[]` or `<>` before a formula, `~>`, or a fairness
/// condition. The `[]` between two cases of a `CASE` stands after an expression.
pub(super) fn is_temporal(body: &[Token]) -> bool {
    body.iter()
        .enumerate()
        .any(|(index, token): (usize, &Token)| {
            let follows_expression: bool = index > 0 && ends_expression(&body[index - 1]);
            (token.is("[]") && !follows_expression)
                || token.is("<>")
                || token.is("~>")
                || token.is("WF_")
                || token.is("SF_")
        })
}

/// Whether a body says that something happens sooner or later, with `~>` or `<>`.
pub(super) fn says_sooner_or_later(body: &[Token]) -> bool {
    body.iter()
        .any(|token: &Token| token.is("~>") || token.is("<>"))
}

/// Whether an expression may end with this token.
pub(super) fn ends_expression(token: &Token) -> bool {
    use super::token::TokenKind;
    let is_word_of_language: bool = matches!(token.written, "IN" | "THEN" | "ELSE" | "LET");
    match token.kind {
        TokenKind::Name => !is_word_of_language,
        TokenKind::Number | TokenKind::Text => true,
        TokenKind::Operator => token.closes_bracket() || matches!(token.written, "'" | "@"),
        TokenKind::SeparatorLine | TokenKind::ModuleEnd => false,
    }
}

/// A set that a body says something of a variable with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HoldingSet<'t, 'a> {
    /// `variable \in Set`: the variable is one value of the set.
    ValueOf(&'t [Token<'a>]),
    /// `variable \subseteq Set`: the variable is several values of the set.
    SubsetOf(&'t [Token<'a>]),
}

/// The sets that a body says a variable is in, or is a part of: what follows `variable \in`,
/// `variable \subseteq` or the same with a prime, up to the end of that condition.
pub(super) fn sets_holding<'t, 'a>(
    body: &'t [Token<'a>],
    variable_name: &str,
) -> Vec<HoldingSet<'t, 'a>> {
    let mut holding_sets: Vec<HoldingSet> = Vec::new();
    for (index, token) in body.iter().enumerate() {
        if !token.is(variable_name) || !stands_for_a_value(body, index) {
            continue;
        }
        let after_name: usize = index + 1;
        let after_prime: usize = after_name
            + usize::from(
                body.get(after_name)
                    .is_some_and(|next: &Token| next.is("'")),
            );
        let Some(relation) = body.get(after_prime) else {
            continue;
        };
        let set_start: usize = after_prime + 1;
        let mut set_end: usize = set_start;
        while set_end < body.len() && !ends_condition(&body[set_end]) {
            if body[set_end].opens_bracket() {
                set_end = closing_index(body, set_end);
            }
            set_end += 1;
        }
        let set: &[Token] = &body[set_start..set_end.min(body.len())];
        if relation.is("\\in") {
            holding_sets.push(HoldingSet::ValueOf(set));
        } else if relation.is("\\subseteq") {
            holding_sets.push(HoldingSet::SubsetOf(set));
        }
    }
    holding_sets
}

fn ends_condition(token: &Token) -> bool {
    token.closes_bracket()
        || [
            "/\\", "\\/", "=>", "<=>", ",", ":", "THEN", "ELSE", "IN", "->",
        ]
        .iter()
        .any(|written: &&str| token.is(written))
}
