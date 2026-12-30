//! Who does an action of the functional model.

use serde::{Deserialize, Serialize};

/// The actors there are. The derived `Ord` follows the declaration order, which is the order the
/// graph file lists them in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Actor {
    /// A person, through the page.
    Owner,
    /// The program itself.
    Program,
}

impl Actor {
    pub const ALL: [Actor; 2] = [Actor::Owner, Actor::Program];

    /// The word that stands for it after `@actor`.
    pub fn written(self) -> &'static str {
        match self {
            Actor::Owner => "owner",
            Actor::Program => "program",
        }
    }
}
