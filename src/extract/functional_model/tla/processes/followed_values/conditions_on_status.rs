//! The statuses that a condition leaves to the values it looks at: `repair.status = "waiting"`,
//! `repair.status \in {"repaired", "given_up"}`, `repair \in WaitingRepairs`. A condition that is not
//! read leaves every status.

use super::possible_values::{PartMember, PossibleValues, StatusesOfMember};
use super::scope::{Scope, StatusesByMember};
use super::value_reader::ValueReader;
use super::written_member::WrittenMember;
use crate::extract::functional_model::tla::expression::Expression;
use crate::extract::functional_model::tla::module_set::{StatementId, StatementKind};
use crate::extract::functional_model::tla::processes::status::{enumerated_texts, Statuses};
use crate::extract::functional_model::tla::token::Token;

const AND_SIGNS: [&str; 2] = ["/\\", "\\land"];
const OR_SIGNS: [&str; 2] = ["\\/", "\\lor"];
const NOT_SIGNS: [&str; 3] = ["~", "\\lnot", "\\neg"];
const IMPLIES_SIGN: &str = "=>";

impl<'e, 'a> ValueReader<'e, '_, 'a> {
    /// What a condition leaves when it holds or, with `holds` false, when it does not.
    pub fn left_when(
        &mut self,
        condition: &'e Expression<'a>,
        scope: &Scope<'e, 'a>,
        holds: bool,
    ) -> StatusesByMember<'a> {
        match condition {
            Expression::Operation { operator, operands } => {
                self.left_by_operation(operator, operands, scope, holds)
            }
            Expression::Comparison { left, sign, right } => {
                self.left_by_comparison(left, sign, right, scope, holds)
            }
            Expression::Application {
                operator,
                arguments,
            } => self.left_by_application(operator, arguments, scope, holds),
            _ => StatusesByMember::new(),
        }
    }

    fn left_by_operation(
        &mut self,
        operator: &Token<'a>,
        operands: &'e [Expression<'a>],
        scope: &Scope<'e, 'a>,
        holds: bool,
    ) -> StatusesByMember<'a> {
        if NOT_SIGNS.contains(&operator.written) {
            return match operands {
                [condition] => self.left_when(condition, scope, !holds),
                _ => StatusesByMember::new(),
            };
        }
        let is_implication: bool = operator.is(IMPLIES_SIGN);
        let is_and: bool = AND_SIGNS.contains(&operator.written);
        if !is_and && !is_implication && !OR_SIGNS.contains(&operator.written) {
            return StatusesByMember::new();
        }
        let left_by_operands: Vec<StatusesByMember> = operands
            .iter()
            .enumerate()
            .map(|(position, operand): (usize, &'e Expression<'a>)| {
                // `one => other` is `~one \/ other`.
                let operand_holds: bool = holds != (is_implication && position == 0);
                self.left_when(operand, scope, operand_holds)
            })
            .collect();
        if is_and == holds {
            left_by_all(left_by_operands)
        } else {
            left_by_any(left_by_operands)
        }
    }

    fn left_by_comparison(
        &mut self,
        left: &'e Expression<'a>,
        sign: &Token<'a>,
        right: &'e Expression<'a>,
        scope: &Scope<'e, 'a>,
        holds: bool,
    ) -> StatusesByMember<'a> {
        let (is_equality, is_stated): (bool, bool) = match sign.written {
            "=" => (true, true),
            "#" | "/=" | "\\neq" => (true, false),
            "\\in" => (false, true),
            "\\notin" => (false, false),
            _ => return StatusesByMember::new(),
        };
        let is_equal_or_in: bool = is_stated == holds;
        let left_by_left: StatusesByMember =
            self.left_to_one_side(left, right, scope, is_equal_or_in);
        if !is_equality {
            return left_by_left;
        }
        let left_by_right: StatusesByMember =
            self.left_to_one_side(right, left, scope, is_equal_or_in);
        left_by_all(vec![left_by_left, left_by_right])
    }

    /// What is left to one side by its being, or not being, the other side or a member of it.
    fn left_to_one_side(
        &mut self,
        side: &'e Expression<'a>,
        other_side: &'e Expression<'a>,
        scope: &Scope<'e, 'a>,
        is_equal_or_in: bool,
    ) -> StatusesByMember<'a> {
        let status_field_name: &str = self.status_field.name;
        let (member, statuses): (Option<WrittenMember>, Option<Statuses>) = match side {
            Expression::Field { owner, field_name } if *field_name == status_field_name => {
                let statuses: Option<Statuses> = if is_equal_or_in {
                    self.read(other_side, scope).only_statuses()
                } else {
                    self.listed_statuses(other_side, scope)
                        .map(|listed: Statuses| self.status_field.every_status().without(&listed))
                };
                (WrittenMember::of(owner), statuses)
            }
            Expression::Name(name) if is_equal_or_in && scope.binds(name.written) => (
                Some(WrittenMember::of_name(name.written)),
                self.statuses_of_members(other_side, scope),
            ),
            _ => (None, None),
        };
        member.zip(statuses).into_iter().collect()
    }

    /// The statuses written one by one, as a text or as an enumeration: a value that is not among
    /// them has another.
    fn listed_statuses(
        &self,
        expression: &Expression<'a>,
        scope: &Scope<'e, 'a>,
    ) -> Option<Statuses> {
        let texts: Vec<&str> = match expression {
            Expression::Text(text) => vec![text],
            Expression::Name(name) if scope.binds(name.written) => return None,
            _ => enumerated_texts(self.held_parts.module_set, scope.module_index, expression)?,
        };
        Some(self.status_field.statuses_among(&texts))
    }

    /// The statuses of the members of a set, when it is followed and has members with a status.
    fn statuses_of_members(
        &mut self,
        set: &'e Expression<'a>,
        scope: &Scope<'e, 'a>,
    ) -> Option<Statuses> {
        let values: PossibleValues = self.read(set, scope);
        if values.is_partly_unfollowed || !values.records.is_empty() {
            return None;
        }
        let mut statuses: Option<Statuses> = None;
        for (member, statuses_of_member) in &values.members {
            let (member, statuses_of_member): (&PartMember, &StatusesOfMember) =
                (member, statuses_of_member);
            if self.has_status(member) {
                statuses
                    .get_or_insert_with(Statuses::default)
                    .add(&statuses_of_member.now);
            }
        }
        statuses
    }

    /// `IsWaiting(repair)`: what the definition leaves to its parameters is left to the arguments.
    fn left_by_application(
        &mut self,
        operator: &Token<'a>,
        arguments: &'e [Expression<'a>],
        scope: &Scope<'e, 'a>,
        holds: bool,
    ) -> StatusesByMember<'a> {
        let defined_id: Option<StatementId> = self
            .held_parts
            .module_set
            .find(scope.module_index, operator.written)
            .filter(|id: &StatementId| {
                id.kind == StatementKind::Definition && !scope.binds(operator.written)
            });
        let Some(id) = defined_id else {
            return StatusesByMember::new();
        };
        let argument_values: Vec<PossibleValues> = self.read_arguments(arguments, scope);
        let Some((body, inside)) = self.body_called_with(id, &argument_values) else {
            return StatusesByMember::new();
        };
        self.followed_ids.push(id);
        let left_to_parameters: StatusesByMember = self.left_when(body, &inside, holds);
        self.followed_ids.pop();
        let parameter_names: Vec<&str> = self
            .held_parts
            .module_set
            .definition(id)
            .map(|definition| definition.parameter_names.clone())
            .unwrap_or_default();
        let left_to_arguments = left_to_parameters.into_iter().filter_map(
            |(member, statuses): (WrittenMember<'a>, Statuses)| {
                let position: usize = parameter_names
                    .iter()
                    .position(|parameter_name: &&str| *parameter_name == member.name)?;
                let argument: WrittenMember = WrittenMember::of(&arguments[position])?;
                Some((member.seen_from_call(&argument)?, statuses))
            },
        );
        // One value may be passed for two parameters.
        left_by_all(
            left_to_arguments
                .map(|left: (WrittenMember<'a>, Statuses)| StatusesByMember::from([left]))
                .collect(),
        )
    }
}

/// What conditions that all hold leave.
fn left_by_all(conditions: Vec<StatusesByMember>) -> StatusesByMember {
    let mut left_by_all: StatusesByMember = StatusesByMember::new();
    for left_by_condition in conditions {
        for (member, statuses) in left_by_condition {
            let left: Statuses = match left_by_all.get(&member) {
                Some(already_left) => already_left.common_with(&statuses),
                None => statuses,
            };
            left_by_all.insert(member, left);
        }
    }
    left_by_all
}

/// What conditions of which one holds leave: nothing is said of a value that one does not look at.
fn left_by_any(conditions: Vec<StatusesByMember>) -> StatusesByMember {
    conditions
        .into_iter()
        .reduce(
            |left_by_any: StatusesByMember, left_by_condition: StatusesByMember| {
                left_by_any
                    .into_iter()
                    .filter_map(|(member, mut statuses): (WrittenMember, Statuses)| {
                        statuses.add(left_by_condition.get(&member)?);
                        Some((member, statuses))
                    })
                    .collect()
            },
        )
        .unwrap_or_default()
}
