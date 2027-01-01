//! The HTTP contract that follows from the TLA+ models of a repository. It names an element of a model
//! by the id of its node: the node says the rest.

mod elements_without_route;
mod faults;
mod routes;
mod warnings;

pub use self::elements_without_route::{ElementWithoutRoute, ReasonWithoutRoute};
pub use self::faults::{HttpContractFault, HttpContractFaultKind};
pub use self::routes::{HttpMethod, HttpRoute};
pub use self::warnings::{HttpContractWarning, HttpContractWarningKind};
use serde::{Deserialize, Serialize};

/// What follows from all the models of one commit. With a fault there is no contract to rely on: the
/// routes are then only those that could still be told.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HttpContract {
    /// By address, then by query, the routes without one first, then by method.
    pub routes: Vec<HttpRoute>,
    /// The actions and the state functions that have none, in the order of the files. A variable that
    /// is not served is not told.
    #[serde(
        rename = "elementsWithoutRoute",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub elements_without_route: Vec<ElementWithoutRoute>,
    /// By place.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faults: Vec<HttpContractFault>,
    /// What the convention leaves open, in the order of the routes. The contract holds all the same.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<HttpContractWarning>,
}
