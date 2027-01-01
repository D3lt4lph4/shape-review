//! What one action does to the status of one field.

use crate::extract::functional_model::tla::processes::status::Statuses;

/// Empty statuses where it does no such thing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ActionSteps {
    /// The statuses that the members it adds may have.
    pub created_with: Statuses,
    /// The statuses that the members it moves may have before.
    pub moved_from: Statuses,
    /// The statuses that the members it moves may have after.
    pub moved_to: Statuses,
}

impl ActionSteps {
    /// Adds a move; one from or to no status cannot happen.
    pub fn add_move(&mut self, from_statuses: &Statuses, to_statuses: &Statuses) {
        if !from_statuses.is_empty() && !to_statuses.is_empty() {
            self.moved_from.add(from_statuses);
            self.moved_to.add(to_statuses);
        }
    }
}
