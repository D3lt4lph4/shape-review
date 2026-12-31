//! Why an element of a model has no route.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReasonWithoutRoute {
    /// A state function without `@served`.
    NotServed,
    /// An action that only the program itself does.
    DoneByProgramOnly,
}
