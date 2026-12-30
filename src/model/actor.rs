//! Who does actions of the functional model, as the model declares it.

use super::{ActorKind, TlaPlace};
use serde::{Deserialize, Serialize};

/// An actor that the models of a repository declare. Its name identifies it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Actor {
    pub name: String,
    pub kind: ActorKind,
    /// What it is; empty when the declaration does not say, which is a fault.
    pub sentence: String,
    /// Where it is declared.
    pub place: TlaPlace,
}
