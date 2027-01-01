//! Reads what `[value EXCEPT !.field = other, ...]` may be. The status of a member of a variable that
//! is replaced so is moved.

use super::possible_values::{MemberPart, PartMember, PossibleValues, Standing, StatusesOfMember};
use super::scope::Scope;
use super::value_reader::{ValueReader, REPLACED_VALUE};
use super::written_member::WrittenMember;
use crate::extract::functional_model::tla::expression::{Expression, Replacement, ReplacementStep};
use crate::extract::functional_model::tla::processes::status::Statuses;
use std::collections::BTreeMap;

impl<'e, 'a> ValueReader<'e, '_, 'a> {
    pub(super) fn read_with_replacements(
        &mut self,
        changed: &'e Expression<'a>,
        replacements: &'e [Replacement<'a>],
        scope: &Scope<'e, 'a>,
    ) -> PossibleValues<'a> {
        let written_member: Option<WrittenMember> = WrittenMember::of(changed);
        let mut values: PossibleValues = self.read(changed, scope);
        for replacement in replacements {
            values = self.with_replacement(values, written_member.clone(), replacement, scope);
        }
        values
    }

    fn with_replacement(
        &mut self,
        mut values: PossibleValues<'a>,
        written_member: Option<WrittenMember<'a>>,
        replacement: &'e Replacement<'a>,
        scope: &Scope<'e, 'a>,
    ) -> PossibleValues<'a> {
        let Some((last_step, steps_to_owner)) = replacement.path.split_last() else {
            return values.and_unfollowed();
        };
        let mut owner_values: PossibleValues = values.clone();
        let mut written_owner: Option<WrittenMember> = written_member;
        for step in steps_to_owner {
            written_owner = written_owner.map(|owner: WrittenMember<'a>| owner.with_step(step));
            owner_values = self.after_step(&owner_values, step);
            owner_values = self.left_by_conditions(owner_values, written_owner.clone(), scope);
        }
        let written_replaced: Option<WrittenMember> = written_owner
            .clone()
            .map(|owner: WrittenMember<'a>| owner.with_step(last_step));
        let replaced_values: PossibleValues = self.left_by_conditions(
            self.after_step(&owner_values, last_step),
            written_replaced,
            scope,
        );
        let mut value_scope: Scope = scope.clone();
        value_scope.bind_value(REPLACED_VALUE, replaced_values);
        let new_values: PossibleValues = self.read(&replacement.value, &value_scope);

        let is_owner_changed_value: bool = steps_to_owner.is_empty();
        match last_step {
            ReplacementStep::Field(field_name) => {
                if *field_name == self.status_field.name {
                    let left_to_owner: Option<&Statuses> = written_owner
                        .as_ref()
                        .and_then(|owner: &WrittenMember<'a>| scope.statuses_left_to(owner));
                    let changed_members: BTreeMap<PartMember, StatusesOfMember> =
                        self.with_other_status(&owner_values, left_to_owner, &new_values);
                    if is_owner_changed_value {
                        values
                            .members
                            .retain(|member: &PartMember, _| !self.has_status(member));
                    }
                    if steps_to_owner.iter().all(is_key) {
                        for (member, statuses) in changed_members {
                            values.add_member(member, statuses);
                        }
                    } else {
                        values.hold_inside(PossibleValues {
                            members: changed_members,
                            ..PossibleValues::default()
                        });
                    }
                }
                if is_owner_changed_value {
                    values.records = values
                        .records
                        .into_iter()
                        .map(|mut record: BTreeMap<&'a str, PossibleValues<'a>>| {
                            record.insert(field_name, new_values.clone());
                            record
                        })
                        .collect();
                }
                values.hold_inside(new_values);
            }
            // Another value in the place of a member.
            ReplacementStep::Keys { .. } if steps_to_owner.iter().all(is_key) => {
                values.add(new_values);
            }
            ReplacementStep::Keys { .. } => values.hold_inside(new_values),
        }
        values
    }

    /// The members whose status is replaced, with the statuses they then may have.
    fn with_other_status(
        &self,
        owner_values: &PossibleValues<'a>,
        left_to_owner: Option<&Statuses>,
        new_values: &PossibleValues<'a>,
    ) -> BTreeMap<PartMember, StatusesOfMember> {
        let now: Statuses = self.statuses_or_every(new_values);
        let mut changed_values: PossibleValues = PossibleValues::default();
        for (member, statuses) in &owner_values.members {
            if !self.has_status(member) {
                continue;
            }
            let (standing, before): (Standing, Statuses) = match member.standing {
                Standing::Kept => (Standing::Moved, statuses.now.clone()),
                Standing::New | Standing::Moved => (member.standing, statuses.before.clone()),
            };
            changed_values.add_member(
                PartMember {
                    standing,
                    ..*member
                },
                StatusesOfMember {
                    before,
                    now: now.clone(),
                },
            );
        }
        if owner_values.is_partly_unfollowed {
            changed_values.add_member(
                PartMember {
                    part: MemberPart::SaidByVariable,
                    standing: Standing::Moved,
                },
                StatusesOfMember {
                    before: left_to_owner
                        .cloned()
                        .unwrap_or_else(|| self.status_field.every_status()),
                    now,
                },
            );
        }
        changed_values.members
    }

    /// The statuses that a value may be; every one when it may be something else.
    pub fn statuses_or_every(&self, values: &PossibleValues<'a>) -> Statuses {
        values
            .only_statuses()
            .unwrap_or_else(|| self.status_field.every_status())
    }

    fn after_step(
        &self,
        values: &PossibleValues<'a>,
        step: &ReplacementStep<'a>,
    ) -> PossibleValues<'a> {
        match step {
            ReplacementStep::Field(field_name) => self.field_of(values, field_name),
            ReplacementStep::Keys { .. } => values.clone(),
        }
    }
}

fn is_key(step: &ReplacementStep) -> bool {
    matches!(step, ReplacementStep::Keys { .. })
}
