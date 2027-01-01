//! The steps that a value makes when it is put in a variable: each new member it holds is created,
//! each member with a changed status is moved.

use super::action_steps::ActionSteps;
use super::reached_parts::ReachedParts;
use crate::extract::functional_model::tla::processes::followed_values::{
    MemberPart, PossibleValues, Standing, ValueReader,
};
use crate::extract::functional_model::tla::processes::status::StatusField;
use crate::extract::functional_model::tla::record_fields::RecordField;
use std::collections::BTreeMap;

pub struct StepsPutInVariable<'r, 'e, 's, 'a> {
    value_reader: &'r ValueReader<'e, 's, 'a>,
    /// Whether a member that is not followed can only be of the part that has the status.
    is_only_part_with_status: bool,
}

impl<'r, 'e, 's, 'a> StepsPutInVariable<'r, 'e, 's, 'a> {
    pub fn new(
        value_reader: &'r ValueReader<'e, 's, 'a>,
        parts_of_variable: &ReachedParts,
    ) -> StepsPutInVariable<'r, 'e, 's, 'a> {
        let status_field: &StatusField = value_reader.status_field;
        StepsPutInVariable {
            value_reader,
            is_only_part_with_status: parts_of_variable.only_one_with_field(
                &value_reader.held_parts,
                status_field.part_id,
                status_field.name,
            ),
        }
    }

    pub fn add_to(&self, action_steps: &mut ActionSteps, values: &PossibleValues<'a>) {
        let status_field: &StatusField = self.value_reader.status_field;
        for (member, statuses) in &values.members {
            match (member.part, member.standing) {
                (_, Standing::Kept) => {}
                (MemberPart::Told(part_id), Standing::New) if part_id == status_field.part_id => {
                    action_steps.created_with.add(&statuses.now);
                }
                (MemberPart::Told(part_id), Standing::New) => {
                    let held: ReachedParts =
                        ReachedParts::of_part(&self.value_reader.held_parts, part_id);
                    if held.contains(status_field.part_id) {
                        action_steps.created_with.add(&status_field.every_status());
                    }
                }
                (MemberPart::Told(part_id), Standing::Moved) if part_id == status_field.part_id => {
                    action_steps.add_move(&statuses.before, &statuses.now);
                }
                (MemberPart::SaidByVariable, Standing::Moved) if self.is_only_part_with_status => {
                    action_steps.add_move(&statuses.before, &statuses.now);
                }
                // A changed member of another part, or of one that nothing says.
                _ => {}
            }
        }
        for record in &values.records {
            self.add_record_to(action_steps, record);
        }
        for held_values in &values.held_inside {
            self.add_to(action_steps, held_values);
        }
    }

    /// A record written in place is a new member of the part that has its fields.
    fn add_record_to(
        &self,
        action_steps: &mut ActionSteps,
        record: &BTreeMap<&'a str, PossibleValues<'a>>,
    ) {
        let status_field: &StatusField = self.value_reader.status_field;
        let mut names_of_part: Vec<&str> = self
            .value_reader
            .held_parts
            .fields_of(status_field.part_id)
            .iter()
            .map(|field: &RecordField| field.name)
            .collect();
        names_of_part.sort_unstable();
        let is_of_part: bool = record.keys().eq(names_of_part.iter());
        if is_of_part && self.is_only_part_with_status {
            action_steps.created_with.add(
                &self
                    .value_reader
                    .statuses_or_every(&record[status_field.name]),
            );
        }
        for field_values in record.values() {
            self.add_to(action_steps, field_values);
        }
    }
}
