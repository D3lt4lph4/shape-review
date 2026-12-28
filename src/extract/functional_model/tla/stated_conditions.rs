//! What an invariant states: the conditions of the conjunction its body is, after the guard under
//! which they hold (`Guard => condition /\ condition`).

use super::body_names::ends_expression;
use super::token::{closing_index, Token};

/// The words whose expression goes on as far as it can: an operator after one belongs to it.
const OPEN_ENDED_WORDS: [&str; 9] = [
    "\\A", "\\E", "\\AA", "\\EE", "CHOOSE", "LET", "IF", "CASE", "LAMBDA",
];
const IMPLIES: &str = "=>";
const AND: &str = "/\\";
const OR: &str = "\\/";
/// The operators that hold `/\` and `\/` together on each of their sides.
const LOOSEST_OPERATORS: [&str; 5] = [IMPLIES, "<=>", "\\equiv", "~>", "-+->"];

pub(super) fn stated_conditions<'t, 'a>(body: &'t [Token<'a>]) -> Vec<&'t [Token<'a>]> {
    members_of_conjunction(after_guard(without_parentheses(body)))
}

/// The tokens inside the parentheses that hold them all, if any do.
pub(super) fn without_parentheses<'t, 'a>(tokens: &'t [Token<'a>]) -> &'t [Token<'a>] {
    let is_in_parentheses: bool = tokens.len() > 2
        && tokens[0].is("(")
        && closing_index(tokens, 0) == tokens.len() - 1
        && tokens[tokens.len() - 1].is(")");
    if is_in_parentheses {
        without_parentheses(&tokens[1..tokens.len() - 1])
    } else {
        tokens
    }
}

fn after_guard<'t, 'a>(body: &'t [Token<'a>]) -> &'t [Token<'a>] {
    loosest_and_joining_operators(body)
        .into_iter()
        .find(|index: &usize| body[*index].is(IMPLIES))
        .map_or(body, |index: usize| &body[index + 1..])
}

fn members_of_conjunction<'t, 'a>(condition: &'t [Token<'a>]) -> Vec<&'t [Token<'a>]> {
    let condition: &[Token] = without_parentheses(condition);
    let separator_indexes: Vec<usize> = if starts_list(condition, 0) {
        if !condition[0].is(AND) || list_end(condition, 0) < condition.len() {
            return vec![condition];
        }
        list_signs(condition)
    } else {
        loosest_and_joining_operators(condition)
    };
    let is_conjunction: bool = !separator_indexes.is_empty()
        && separator_indexes
            .iter()
            .all(|index: &usize| condition[*index].is(AND));
    if !is_conjunction {
        return vec![condition];
    }
    let mut members: Vec<&[Token]> = Vec::new();
    let mut start: usize = 0;
    for end in separator_indexes.into_iter().chain([condition.len()]) {
        if end > start {
            members.extend(members_of_conjunction(&condition[start..end]));
        }
        start = end + 1;
    }
    members
}

/// The indexes of the operators that join the conditions a body is made of: those in no bracket, in
/// no list and not in what an open-ended word holds.
fn loosest_and_joining_operators(tokens: &[Token]) -> Vec<usize> {
    let mut operator_indexes: Vec<usize> = Vec::new();
    let mut index: usize = 0;
    while index < tokens.len() {
        let token: &Token = &tokens[index];
        if is_one_of(token, &OPEN_ENDED_WORDS) {
            break;
        }
        if starts_list(tokens, index) {
            index = list_end(tokens, index);
            continue;
        }
        if token.opens_bracket() {
            index = closing_index(tokens, index);
        } else if token.is(AND) || token.is(OR) || is_one_of(token, &LOOSEST_OPERATORS) {
            operator_indexes.push(index);
        }
        index += 1;
    }
    operator_indexes
}

/// Whether the token at `index` is the first sign of a list of conditions, one under the other.
fn starts_list(tokens: &[Token], index: usize) -> bool {
    let is_sign: bool = tokens
        .get(index)
        .is_some_and(|token: &Token| token.is(AND) || token.is(OR));
    is_sign && (index == 0 || !ends_expression(&tokens[index - 1]))
}

/// The index after the list that starts at `start`: it ends where something stands at its column or
/// before, and is not one more of its signs.
fn list_end(tokens: &[Token], start: usize) -> usize {
    let first_sign: &Token = &tokens[start];
    let mut index: usize = start + 1;
    while index < tokens.len() {
        let token: &Token = &tokens[index];
        let is_next_sign: bool = token.column == first_sign.column && token.is(first_sign.written);
        if token.line > first_sign.line && token.column <= first_sign.column && !is_next_sign {
            return index;
        }
        if token.opens_bracket() {
            index = closing_index(tokens, index);
        }
        index += 1;
    }
    tokens.len()
}

/// The indexes of the signs of the list that `tokens` are.
fn list_signs(tokens: &[Token]) -> Vec<usize> {
    let mut sign_indexes: Vec<usize> = Vec::new();
    let mut index: usize = 0;
    while index < tokens.len() {
        if tokens[index].opens_bracket() {
            index = closing_index(tokens, index);
        } else if tokens[index].is(tokens[0].written) && tokens[index].column == tokens[0].column {
            sign_indexes.push(index);
        }
        index += 1;
    }
    sign_indexes
}

fn is_one_of(token: &Token, written: &[&str]) -> bool {
    written.iter().any(|word: &&str| token.is(word))
}
