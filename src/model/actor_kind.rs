//! What kind of thing an actor of the functional model is.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ActorKind {
    /// A human, through a page.
    Person,
    /// Another system, which calls the API.
    Service,
    /// The program that the model describes.
    Program,
}
