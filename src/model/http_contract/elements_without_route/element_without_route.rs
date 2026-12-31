//! An action or a state function that nobody reaches over HTTP.

use super::reason_without_route::ReasonWithoutRoute;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElementWithoutRoute {
    /// The id of the action or of the state function.
    #[serde(rename = "element")]
    pub element_id: String,
    pub reason: ReasonWithoutRoute,
}
