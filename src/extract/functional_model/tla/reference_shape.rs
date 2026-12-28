//! The two ways an invariant says that what a field holds is the name, key or identifier of
//! something that exists. Nothing else is read as a reference:
//!
//! ```text
//! \A holder \in HolderSet : \E target \in TargetSet : target.field = holder.field
//! {holder.field : holder \in HolderSet} \subseteq {target.field : target \in TargetSet}
//! ```
//!
//! A set is `variable.field`, or a name: that of a variable or of a state function; each of them
//! also inside `Members(...)`.

use super::held_names::ABSENT;
use super::set_members::MEMBERS;
use super::stated_conditions::without_parentheses;
use super::token::{split_outside_brackets, Token};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReferenceShape<'a> {
    pub holder: FieldOfMembers<'a>,
    pub target: FieldOfMembers<'a>,
    /// Whether a holder may hold `None`, or the other allowed value, in place of a reference.
    pub is_optional: bool,
    /// A constant that the field may also hold, and that stands for no target.
    pub other_allowed_value: Option<&'a str>,
    /// Whether every target is also referred to.
    pub uses_every_target: bool,
}

/// `member.field` for every member of a set, or `member.field.field` through a part it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FieldOfMembers<'a> {
    pub members: MemberSet<'a>,
    pub field_names: Vec<&'a str>,
}

/// The set that members are taken from, without the `Members(...)` of a sequence around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MemberSet<'a> {
    /// A variable or a state function.
    Named(&'a str),
    FieldOfVariable {
        variable_name: &'a str,
        field_name: &'a str,
    },
}

pub(super) fn reference_shape<'a>(condition: &[Token<'a>]) -> Option<ReferenceShape<'a>> {
    let shape: ReferenceShape =
        target_for_every_holder(condition).or_else(|| held_among_targets(condition))?;
    let fits: bool = shape.holder.field_names.len() <= 2 && shape.target.field_names.len() == 1;
    fits.then_some(shape)
}

/// `\A holder \in HolderSet : \E target \in TargetSet : target.field = holder.field`.
fn target_for_every_holder<'a>(condition: &[Token<'a>]) -> Option<ReferenceShape<'a>> {
    let holders: Quantified = quantified("\\A", condition)?;
    let absence: Option<AllowedAbsence> = allowed_absence(holders.condition, holders.member_name);
    let of_present: &[Token] = absence
        .as_ref()
        .map_or(holders.condition, |absence: &AllowedAbsence| {
            absence.otherwise
        });
    let targets: Quantified = quantified("\\E", without_parentheses(of_present))?;
    let [left, right] = split_outside_brackets(without_parentheses(targets.condition), "=")[..]
    else {
        return None;
    };
    let (target_field_names, holder_field_names): (Vec<&str>, Vec<&str>) =
        match field_names(left, targets.member_name) {
            Some(names) => (names, field_names(right, holders.member_name)?),
            None => (
                field_names(right, targets.member_name)?,
                field_names(left, holders.member_name)?,
            ),
        };
    if absence
        .as_ref()
        .is_some_and(|absence: &AllowedAbsence| absence.field_names != holder_field_names)
    {
        return None;
    }
    Some(ReferenceShape {
        holder: FieldOfMembers {
            members: holders.members,
            field_names: holder_field_names,
        },
        target: FieldOfMembers {
            members: targets.members,
            field_names: target_field_names,
        },
        is_optional: absence.is_some(),
        other_allowed_value: None,
        uses_every_target: false,
    })
}

/// `{holder.field : holder \in HolderSet} \subseteq {target.field : target \in TargetSet}`, or `=`,
/// with or without `\cup {Constant}` at the end.
fn held_among_targets<'a>(condition: &[Token<'a>]) -> Option<ReferenceShape<'a>> {
    let (held, relation, allowed): (&[Token], &Token, &[Token]) =
        ["\\subseteq", "="]
            .into_iter()
            .find_map(|relation: &str| split_at_first(condition, relation))?;
    let (targets, allowed_value): (&[Token], Option<&str>) =
        match split_outside_brackets(without_parentheses(allowed), "\\cup")[..] {
            [targets] => (targets, None),
            [targets, [opening, value, closing]] if opening.is("{") && closing.is("}") => {
                (targets, Some(value.name()?))
            }
            _ => return None,
        };
    Some(ReferenceShape {
        holder: set_of_field(held)?,
        target: set_of_field(targets)?,
        is_optional: allowed_value.is_some(),
        other_allowed_value: allowed_value.filter(|value: &&str| *value != ABSENT),
        uses_every_target: relation.is("="),
    })
}

/// `\A member \in MemberSet : condition`, or the same with `\E`.
struct Quantified<'t, 'a> {
    member_name: &'a str,
    members: MemberSet<'a>,
    condition: &'t [Token<'a>],
}

fn quantified<'t, 'a>(quantifier: &str, tokens: &'t [Token<'a>]) -> Option<Quantified<'t, 'a>> {
    let [first, bound @ ..] = tokens else {
        return None;
    };
    let (member, _, condition) = split_at_first(bound, ":")?;
    if !first.is(quantifier) {
        return None;
    }
    let (member_name, members): (&str, MemberSet) = bound_member(member)?;
    Some(Quantified {
        member_name,
        members,
        condition: without_parentheses(condition),
    })
}

/// What a condition allows a field to be in place of a reference, and what it says otherwise.
struct AllowedAbsence<'t, 'a> {
    field_names: Vec<&'a str>,
    otherwise: &'t [Token<'a>],
}

/// `holder.field = None \/ otherwise`, or `holder.field # None => otherwise`.
fn allowed_absence<'t, 'a>(
    condition: &'t [Token<'a>],
    holder_name: &str,
) -> Option<AllowedAbsence<'t, 'a>> {
    // Both alternatives may have their sign, one under the other.
    let alternatives: &[Token] = match condition {
        [first, alternatives @ ..] if first.is("\\/") => alternatives,
        _ => condition,
    };
    let (test, relations, otherwise): (&[Token], &[&str], &[Token]) =
        if let Some((test, _, otherwise)) = split_at_first(alternatives, "\\/") {
            (test, &["="], otherwise)
        } else {
            let (test, _, otherwise) = split_at_first(condition, "=>")?;
            (test, &["#", "/="], otherwise)
        };
    let [field @ .., relation, absent] = without_parentheses(test) else {
        return None;
    };
    let is_test_of_absence: bool =
        absent.is(ABSENT) && relations.iter().any(|sign: &&str| relation.is(sign));
    is_test_of_absence.then_some(AllowedAbsence {
        field_names: field_names(field, holder_name)?,
        otherwise,
    })
}

/// `{member.field : member \in MemberSet}`.
fn set_of_field<'a>(tokens: &[Token<'a>]) -> Option<FieldOfMembers<'a>> {
    let [opening, inside @ .., closing] = without_parentheses(tokens) else {
        return None;
    };
    if !opening.is("{") || !closing.is("}") {
        return None;
    }
    let (field, _, member) = split_at_first(inside, ":")?;
    let (member_name, members): (&str, MemberSet) = bound_member(member)?;
    Some(FieldOfMembers {
        members,
        field_names: field_names(field, member_name)?,
    })
}

/// `member \in MemberSet`.
fn bound_member<'a>(tokens: &[Token<'a>]) -> Option<(&'a str, MemberSet<'a>)> {
    match tokens {
        [member, relation, set @ ..] if relation.is("\\in") => {
            Some((member.name()?, member_set(set)?))
        }
        _ => None,
    }
}

fn member_set<'a>(tokens: &[Token<'a>]) -> Option<MemberSet<'a>> {
    match tokens {
        [name] => Some(MemberSet::Named(name.name()?)),
        [variable, point, field] if point.is(".") => Some(MemberSet::FieldOfVariable {
            variable_name: variable.name()?,
            field_name: field.name()?,
        }),
        [members, opening, inside @ .., closing]
            if members.is(MEMBERS) && opening.is("(") && closing.is(")") =>
        {
            member_set(inside)
        }
        _ => None,
    }
}

/// The names after `owner_name` in `owner.field` or `owner.field.field`.
fn field_names<'a>(tokens: &[Token<'a>], owner_name: &str) -> Option<Vec<&'a str>> {
    let (owner, fields) = without_parentheses(tokens).split_first()?;
    if !owner.is(owner_name) || fields.is_empty() {
        return None;
    }
    fields
        .chunks(2)
        .map(|point_and_field: &[Token<'a>]| match point_and_field {
            [point, field] if point.is(".") => field.name(),
            _ => None,
        })
        .collect()
}

/// What stands before and after the first `separator` that is in no bracket, and the separator.
fn split_at_first<'t, 'a>(
    tokens: &'t [Token<'a>],
    separator: &str,
) -> Option<(&'t [Token<'a>], &'t Token<'a>, &'t [Token<'a>])> {
    let before: &[Token] = split_outside_brackets(tokens, separator)[0];
    let (separator, after) = tokens[before.len()..].split_first()?;
    Some((before, separator, after))
}
