//! A field of a part whose values are from a closed list of texts.

use super::enumerated_texts::enumerated_texts;
use super::statuses::Statuses;
use crate::extract::functional_model::element_kind::ElementKind;
use crate::extract::functional_model::tla::expression::Expression;
use crate::extract::functional_model::tla::expression_reader::written_expression;
use crate::extract::functional_model::tla::held_parts::HeldParts;
use crate::extract::functional_model::tla::module_set::StatementId;
use crate::extract::functional_model::tla::record_fields::RecordField;

/// A list of one text says nothing of where a member is in its life.
const FEWEST_STATUSES: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusField<'a> {
    pub part_id: StatementId,
    pub name: &'a str,
    /// Each once, in the order the model writes them.
    status_names: Vec<&'a str>,
}

impl StatusField<'_> {
    pub fn every_status(&self) -> Statuses {
        Statuses::at(0..self.status_names.len())
    }

    /// The statuses among these texts.
    pub fn statuses_among(&self, texts: &[&str]) -> Statuses {
        Statuses::at(
            (0..self.status_names.len())
                .filter(|position: &usize| texts.contains(&self.status_names[*position])),
        )
    }

    /// The names of these statuses, in the order the model writes them.
    pub fn written(&self, statuses: &Statuses) -> Vec<String> {
        statuses
            .positions()
            .map(|position: usize| self.status_names[position].to_string())
            .collect()
    }
}

/// The status fields of the parts of all the models.
pub fn status_fields<'a>(held_parts: &HeldParts<'_, 'a>) -> Vec<StatusField<'a>> {
    held_parts
        .classified_statements
        .elements_of(ElementKind::Part)
        .into_iter()
        .flat_map(|part_id: StatementId| {
            held_parts.fields_of(part_id).into_iter().filter_map(
                move |field: RecordField<'_, 'a>| status_field(held_parts, part_id, &field),
            )
        })
        .collect()
}

fn status_field<'a>(
    held_parts: &HeldParts<'_, 'a>,
    part_id: StatementId,
    field: &RecordField<'_, 'a>,
) -> Option<StatusField<'a>> {
    let set: Expression = written_expression(field.set)?;
    let status_names: Vec<&str> =
        enumerated_texts(held_parts.module_set, part_id.module_index, &set)?;
    (status_names.len() >= FEWEST_STATUSES).then_some(StatusField {
        part_id,
        name: field.name,
        status_names,
    })
}
