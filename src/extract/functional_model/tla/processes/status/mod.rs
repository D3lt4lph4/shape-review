//! The fields of parts that hold a status, and the statuses they can have.

mod enumerated_texts;
mod status_field;
mod statuses;

pub(super) use self::enumerated_texts::enumerated_texts;
pub(super) use self::status_field::{status_fields, StatusField};
pub(super) use self::statuses::Statuses;
