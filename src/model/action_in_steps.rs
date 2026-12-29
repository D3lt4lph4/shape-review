//! An action as a program does it: it looks, and later it acts. What keeps the second step right when
//! somebody else acted between the two is its guard, held by something in the code.
//! Described in `docs/graph-format.md`, "Actions in steps".

use super::{CodeReference, TestReference, TlaPlace};
use serde::{Deserialize, Serialize};

/// The module that writes an action in steps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionInSteps {
    pub guards: Vec<Guard>,
    /// Where the module starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<TlaPlace>,
}

impl ActionInSteps {
    /// Forgets where it stands in the TLA+ files.
    pub(super) fn remove_place(&mut self) {
        self.place = None;
        for guard in &mut self.guards {
            guard.place = None;
        }
    }
}

/// The condition that the acting step checks again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guard {
    pub name: String,
    pub sentence: String,
    /// The body of its TLA+ definition without its comments.
    pub definition: String,
    pub realisation: GuardRealisation,
    /// What makes the condition and the change one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub code: Vec<CodeReference>,
    /// The tests that try it with two callers.
    #[serde(rename = "testedBy", default, skip_serializing_if = "Vec::is_empty")]
    pub tested_by: Vec<TestReference>,
    /// Absent when no assumption is said to cover it.
    #[serde(rename = "coveredBy", default, skip_serializing_if = "Option::is_none")]
    pub covered_by: Option<CoveringAssumption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<TlaPlace>,
}

/// What the code has for a guard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GuardRealisation {
    /// Something in the code refuses the act when the condition does not hold.
    OwnMechanism,
    /// Only what an assumption excludes could break it, and the code enforces that assumption.
    CoveredByAssumption,
    Nothing,
}

/// The assumption without which alone a guard could break.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoveringAssumption {
    /// The id of the assumption.
    #[serde(rename = "assumption")]
    pub assumption_id: String,
    pub reason: String,
}
