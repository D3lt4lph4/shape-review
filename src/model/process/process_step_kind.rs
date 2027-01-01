//! The ways an action acts on the members of a process.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProcessStepKind {
    /// It adds a new member.
    Creates,
    /// It changes the status of a member that is there.
    Moves,
}
