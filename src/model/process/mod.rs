//! The processes of the TLA+ models of a repository: the life of a member of a kept collection
//! through a status. A process names the elements of a model by the ids of their nodes.

mod process_step;
mod process_step_kind;

pub use self::process_step::ProcessStep;
pub use self::process_step_kind::ProcessStepKind;
use serde::{Deserialize, Serialize};

/// A field of a part that says which status its members have, with the actions that move them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Process {
    /// The id of the part.
    #[serde(rename = "part")]
    pub part_id: String,
    /// The field that holds the status.
    #[serde(rename = "field")]
    pub field_name: String,
    /// In the order the model writes them.
    pub statuses: Vec<String>,
    /// In the order of the actions in the graph, a creation before a move of the same action.
    pub steps: Vec<ProcessStep>,
}
