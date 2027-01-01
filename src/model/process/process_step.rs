//! What one action does to the status of a process.

use super::process_step_kind::ProcessStepKind;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessStep {
    /// The id of the action.
    #[serde(rename = "action")]
    pub action_id: String,
    pub kind: ProcessStepKind,
    /// The statuses a member may have before, in the order of the process; empty for a creation.
    #[serde(rename = "from")]
    pub from_statuses: Vec<String>,
    /// The statuses a member may have after, in the order of the process.
    #[serde(rename = "to")]
    pub to_statuses: Vec<String>,
}
