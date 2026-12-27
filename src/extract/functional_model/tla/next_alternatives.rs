//! The alternatives of `Next`: the definitions it names between its `\/`, behind any number of `\E`.

use super::token::{closing_index, split_outside_brackets, written_on_one_line, Token};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NextAlternative<'a> {
    Named {
        name: &'a str,
        line: usize,
    },
    /// Something else than a definition named alone.
    Unfollowed {
        written: String,
        line: usize,
    },
}

pub(super) fn next_alternatives<'a>(next_body: &[Token<'a>]) -> Vec<NextAlternative<'a>> {
    let alternatives: Vec<&[Token]> = split_outside_brackets(next_body, "\\/")
        .into_iter()
        .filter(|alternative: &&[Token]| !alternative.is_empty())
        .collect();
    match alternatives.as_slice() {
        [] => vec![],
        [alternative] => one_alternative(alternative),
        _ => alternatives
            .into_iter()
            .flat_map(next_alternatives)
            .collect(),
    }
}

/// An alternative that holds no `\/` outside its brackets.
fn one_alternative<'a>(tokens: &[Token<'a>]) -> Vec<NextAlternative<'a>> {
    let first: &Token = &tokens[0];
    let last_index: usize = tokens.len() - 1;
    if first.is("\\E") {
        if let Some(colon_index) = colon_index(tokens) {
            // Nothing after the colon: a list of alternatives follows, and each is read as one.
            return next_alternatives(&tokens[colon_index + 1..]);
        }
    }
    if first.is("(") && closing_index(tokens, 0) == last_index && last_index > 1 {
        return next_alternatives(&tokens[1..last_index]);
    }
    // A list of conditions with one condition.
    if first.is("/\\") && last_index > 0 && split_outside_brackets(&tokens[1..], "/\\").len() == 1 {
        return next_alternatives(&tokens[1..]);
    }
    let is_named_alone: bool =
        tokens.len() == 1 || (tokens[1].is("(") && closing_index(tokens, 1) == last_index);
    match first.name().filter(|_: &&str| is_named_alone) {
        Some(name) => vec![NextAlternative::Named {
            name,
            line: first.line,
        }],
        None => vec![NextAlternative::Unfollowed {
            written: written_on_one_line(tokens),
            line: first.line,
        }],
    }
}

/// The index of the first `:` outside brackets.
fn colon_index(tokens: &[Token]) -> Option<usize> {
    let bounds: &[Token] = split_outside_brackets(tokens, ":")[0];
    (bounds.len() < tokens.len()).then_some(bounds.len())
}
