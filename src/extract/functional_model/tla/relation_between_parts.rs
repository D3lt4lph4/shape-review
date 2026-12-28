//! Whether a condition compares a field of one part to a field of another. A field that holds a part
//! is not a value to compare: `floorConfiguration.lines` only says where the lines are.

use super::body_names::stands_for_a_value;
use super::held_parts::{FieldOfPart, HeldPartStatement, HeldParts};
use super::module_set::{StatementId, StatementKind};
use super::set_members::{members_of_named_set, SetMembers, MEMBERS};
use super::stated_conditions::without_parentheses;
use super::token::{closing_index, split_outside_brackets, Token};

const COMPARISONS: [&str; 16] = [
    "=",
    "#",
    "/=",
    "\\neq",
    "\\in",
    "\\notin",
    "\\subseteq",
    "\\subset",
    "\\supseteq",
    "<",
    ">",
    "<=",
    ">=",
    "=<",
    "\\leq",
    "\\geq",
];
/// What ends one side of a comparison, beside a bracket.
const SIDE_ENDS: [&str; 22] = [
    "/\\", "\\/", "=>", "<=>", "\\equiv", "~>", "~", "\\lnot", ":", ",", "==", "|->", "->", "[]",
    "THEN", "ELSE", "IN", "IF", "LET", "CASE", "\\A", "\\E",
];

/// The two fields of a comparison, each of another part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RelationBetweenParts<'a> {
    pub left: FieldOfPart<'a>,
    pub right: FieldOfPart<'a>,
}

/// The first comparison of a condition that relates two parts.
pub(super) fn relation_between_parts<'a>(
    held_parts: &HeldParts<'_, 'a>,
    module_index: usize,
    condition: &[Token<'a>],
) -> Option<RelationBetweenParts<'a>> {
    let mut comparisons: Vec<Comparison> = Vec::new();
    add_comparisons(&mut comparisons, condition);
    let mut members: Vec<Member> = Vec::new();
    add_members(&mut members, condition);
    let named_fields: NamedFields = NamedFields {
        held_parts,
        module_index,
    };
    comparisons.into_iter().find_map(|comparison: Comparison| {
        let left_fields: Vec<FieldOfPart> = named_fields.of_side(comparison.left, &members);
        let right_fields: Vec<FieldOfPart> = named_fields.of_side(comparison.right, &members);
        left_fields.into_iter().find_map(|left: FieldOfPart| {
            right_fields
                .iter()
                .find(|right: &&FieldOfPart| right.part_id != left.part_id)
                .map(|right: &FieldOfPart| RelationBetweenParts {
                    left,
                    right: *right,
                })
        })
    })
}

struct Comparison<'t, 'a> {
    left: &'t [Token<'a>],
    right: &'t [Token<'a>],
}

/// Adds the comparisons outside the brackets of `tokens`, then those inside.
fn add_comparisons<'t, 'a>(comparisons: &mut Vec<Comparison<'t, 'a>>, tokens: &'t [Token<'a>]) {
    let mut left: Option<&[Token]> = None;
    let mut insides: Vec<&[Token]> = Vec::new();
    let mut start: usize = 0;
    let mut index: usize = 0;
    while index <= tokens.len() {
        let token: Option<&Token> = tokens.get(index);
        if token.is_some_and(Token::opens_bracket) {
            let closing: usize = closing_index(tokens, index);
            insides.push(&tokens[index + 1..closing.max(index + 1)]);
            index = closing + 1;
            continue;
        }
        let compares: bool = token.is_some_and(|token: &Token| is_one_of(token, &COMPARISONS));
        let ends_side: bool =
            compares || token.is_none_or(|token: &Token| is_one_of(token, &SIDE_ENDS));
        if ends_side {
            let side: &[Token] = &tokens[start.min(index)..index];
            if let Some(left) = left {
                comparisons.push(Comparison { left, right: side });
            }
            left = compares.then_some(side);
            start = index + 1;
        }
        index += 1;
    }
    for inside in insides {
        add_comparisons(comparisons, inside);
    }
}

/// A name bound to the members of a set: `\A name \in Set`, `{name.field : name \in Set}`.
#[derive(Debug, Clone, Copy)]
struct Member<'t, 'a> {
    name: Token<'a>,
    set: &'t [Token<'a>],
    /// What stands in the brackets it is bound in: elsewhere its name stands for something else.
    scope: &'t [Token<'a>],
}

fn add_members<'t, 'a>(members: &mut Vec<Member<'t, 'a>>, scope: &'t [Token<'a>]) {
    let mut index: usize = 0;
    while index < scope.len() {
        if scope[index].opens_bracket() {
            let closing: usize = closing_index(scope, index);
            add_members(members, &scope[index + 1..closing.max(index + 1)]);
            index = closing;
        } else if scope[index].is("\\in") {
            let after: &[Token] = &scope[index + 1..];
            let set: &[Token] = &after[..side_length(after)];
            // `\A name, otherName \in Set` binds both.
            let mut name_index: usize = index;
            while name_index > 0 && scope[name_index - 1].name().is_some() {
                members.push(Member {
                    name: scope[name_index - 1],
                    set,
                    scope,
                });
                let follows_name: bool = name_index > 2 && scope[name_index - 2].is(",");
                if !follows_name {
                    break;
                }
                name_index -= 2;
            }
        }
        index += 1;
    }
}

/// How many tokens stand before what ends the side of a comparison.
fn side_length(tokens: &[Token]) -> usize {
    let mut index: usize = 0;
    while index < tokens.len() && !is_one_of(&tokens[index], &SIDE_ENDS) {
        if tokens[index].opens_bracket() {
            index = closing_index(tokens, index);
        }
        index += 1;
    }
    index.min(tokens.len())
}

/// `name.field`, `name[position].field.field`: a name with what is looked up on it.
struct Path<'t, 'a> {
    name: &'t Token<'a>,
    field_names: Vec<&'a str>,
    length: usize,
}

fn path_at<'t, 'a>(tokens: &'t [Token<'a>], start: usize) -> Path<'t, 'a> {
    let mut field_names: Vec<&str> = Vec::new();
    let mut index: usize = start + 1;
    loop {
        match &tokens[index.min(tokens.len())..] {
            [point, field, ..] if point.is(".") && field.name().is_some() => {
                field_names.extend(field.name());
                index += 2;
            }
            [opening, ..] if opening.is("[") => index = closing_index(tokens, index) + 1,
            _ => break,
        }
    }
    Path {
        name: &tokens[start],
        field_names,
        length: index - start,
    }
}

struct NamedFields<'h, 's, 'a> {
    held_parts: &'h HeldParts<'s, 'a>,
    module_index: usize,
}

impl<'a> NamedFields<'_, '_, 'a> {
    /// The fields whose values one side of a comparison is made of.
    fn of_side(&self, side: &[Token<'a>], members: &[Member<'_, 'a>]) -> Vec<FieldOfPart<'a>> {
        let mut fields: Vec<FieldOfPart> = Vec::new();
        let mut index: usize = 0;
        while index < side.len() {
            if side[index].name().is_none() || !stands_for_a_value(side, index) {
                index += 1;
                continue;
            }
            let applies_operator: bool =
                side.get(index + 1).is_some_and(|next: &Token| next.is("("));
            if applies_operator {
                index = if side[index].is(MEMBERS) {
                    index + 1
                } else {
                    closing_index(side, index + 1) + 1
                };
                continue;
            }
            let path: Path = path_at(side, index);
            fields.extend(self.of_path(&path, members));
            index += path.length;
        }
        fields
    }

    fn of_path(&self, path: &Path<'_, 'a>, members: &[Member<'_, 'a>]) -> Vec<FieldOfPart<'a>> {
        let Some((name, names_of_holding_fields)) = path.field_names.split_last() else {
            return vec![];
        };
        if let Some(copied_field) = self.copied_field(path, members) {
            return vec![copied_field];
        }
        self.parts_at(path.name, names_of_holding_fields, members)
            .into_iter()
            .filter(|part_id: &StatementId| {
                self.held_parts
                    .of_field(*part_id, name)
                    .is_some_and(|held: Vec<HeldPartStatement>| held.is_empty())
            })
            .map(|part_id: StatementId| FieldOfPart { part_id, name })
            .collect()
    }

    /// The field that `member.field` copies, for a member of a state function whose members are
    /// records written in place.
    fn copied_field(
        &self,
        path: &Path<'_, 'a>,
        members: &[Member<'_, 'a>],
    ) -> Option<FieldOfPart<'a>> {
        let [field_name] = path.field_names[..] else {
            return None;
        };
        let [set_name] = member_named(path.name, members)?.set else {
            return None;
        };
        match members_of_named_set(self.held_parts, self.module_index, set_name.written)? {
            SetMembers::Records(copied_fields) => copied_fields.get(field_name).copied(),
            SetMembers::Parts(_) => None,
        }
    }

    /// The parts that a name stands for, or that the fields after it lead to.
    fn parts_at(
        &self,
        name: &Token<'a>,
        field_names: &[&str],
        members: &[Member<'_, 'a>],
    ) -> Vec<StatementId> {
        let mut parts: Vec<StatementId> = match member_named(name, members) {
            Some(member) => {
                // A set does not speak of the name it is the set of.
                let other_members: Vec<Member> = members
                    .iter()
                    .copied()
                    .filter(|other: &Member| other.name.offset != member.name.offset)
                    .collect();
                self.parts_in_set(member.set, &other_members)
            }
            None => self
                .held_parts
                .module_set
                .find(self.module_index, name.written)
                .filter(|id: &StatementId| id.kind == StatementKind::Variable)
                .map_or(vec![], |variable_id: StatementId| {
                    part_ids(self.held_parts.of_variable(variable_id))
                }),
        };
        for field_name in field_names {
            parts = parts
                .into_iter()
                .filter_map(|part_id: StatementId| self.held_parts.of_field(part_id, field_name))
                .flat_map(part_ids)
                .collect();
        }
        parts
    }

    /// The parts among the members of `variable.field`, `Members(variable.field)`,
    /// `{member \in Set : condition}`, or of a variable or a state function named alone.
    fn parts_in_set(&self, set: &[Token<'a>], members: &[Member<'_, 'a>]) -> Vec<StatementId> {
        match without_parentheses(set) {
            [operator, opening, inside @ .., closing]
                if operator.is(MEMBERS) && opening.is("(") && closing.is(")") =>
            {
                self.parts_in_set(inside, members)
            }
            [opening, inside @ .., closing] if opening.is("{") && closing.is("}") => {
                match split_outside_brackets(inside, ":")[0] {
                    [name, relation, set @ ..] if relation.is("\\in") && name.name().is_some() => {
                        self.parts_in_set(set, members)
                    }
                    _ => vec![],
                }
            }
            [name] if name.name().is_some() && member_named(name, members).is_none() => {
                match members_of_named_set(self.held_parts, self.module_index, name.written) {
                    Some(SetMembers::Parts(part_ids)) => part_ids,
                    Some(SetMembers::Records(_)) => vec![],
                    None => self.parts_at(name, &[], members),
                }
            }
            path_tokens @ [name, ..] if name.name().is_some() => {
                let path: Path = path_at(path_tokens, 0);
                if path.length == path_tokens.len() {
                    self.parts_at(path.name, &path.field_names, members)
                } else {
                    vec![]
                }
            }
            _ => vec![],
        }
    }
}

/// What a name is bound to where it stands: by the closest brackets around it, and in the same
/// brackets by the last binding before it, or by the first after it (`{name.field : name \in Set}`).
fn member_named<'m, 't, 'a>(
    name: &Token,
    members: &'m [Member<'t, 'a>],
) -> Option<&'m Member<'t, 'a>> {
    let holds_name = |member: &&Member| -> bool {
        member.name.written == name.written
            && member
                .scope
                .iter()
                .any(|token: &Token| token.offset == name.offset)
    };
    members
        .iter()
        .filter(holds_name)
        .min_by_key(|member: &&Member| {
            (
                member.scope.len(),
                member.name.offset > name.offset,
                member.name.offset.abs_diff(name.offset),
            )
        })
}

fn part_ids(held_parts: Vec<HeldPartStatement>) -> Vec<StatementId> {
    held_parts
        .into_iter()
        .map(|held_part: HeldPartStatement| held_part.part_id)
        .collect()
}

fn is_one_of(token: &Token, written: &[&str]) -> bool {
    written.iter().any(|word: &&str| token.is(word))
}
