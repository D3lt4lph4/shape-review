//! The fields of a part: of a body that is a set of records, `[field : Set, ...]`, and nothing else.

use super::token::{closing_index, split_outside_brackets, Token};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RecordField<'t, 'a> {
    pub name: &'a str,
    /// The set its values are from.
    pub set: &'t [Token<'a>],
}

pub(super) fn record_fields<'t, 'a>(body: &'t [Token<'a>]) -> Option<Vec<RecordField<'t, 'a>>> {
    let is_in_brackets: bool = body.first()?.is("[") && closing_index(body, 0) == body.len() - 1;
    if !is_in_brackets {
        return None;
    }
    split_outside_brackets(&body[1..body.len() - 1], ",")
        .into_iter()
        .map(|field: &[Token<'a>]| match field {
            [name, colon, set @ ..] if colon.is(":") && !set.is_empty() => Some(RecordField {
                name: name.name()?,
                set,
            }),
            _ => None,
        })
        .collect()
}
