//! The kinds of warning of the HTTP contract.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HttpContractWarningKind {
    /// Several elements that give one method at one address.
    SharedRoute,
}
