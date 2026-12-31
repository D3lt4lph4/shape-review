//! The HTTP contract of the models: the routes that follow from what they serve (`@served`) and from
//! the actions that a person or a service does (`@actor`). No route is written in a model.
//!
//! | In the model | Route |
//! |---|---|
//! | served variable, one aggregate | `GET /api/<name>` |
//! | served variable, a collection | `GET /api/<name>/{id}` |
//! | served state function | `GET /api/<name>` |
//! | action of a person or a service on a variable of one aggregate | `PUT /api/<variable>` |
//! | action of a person or a service on a collection | `POST /api/<variable>` |

mod contract_element;
mod derivation;
mod elements_without_route;
mod faults;
mod routes;

pub use self::contract_element::ContractElement;
pub(super) use self::derivation::HttpContractDerivation;
pub use self::elements_without_route::{ElementWithoutRoute, ReasonWithoutRoute};
pub use self::faults::{HttpContractFault, HttpContractFaultKind};
pub use self::routes::{HttpMethod, HttpRoute};

/// What follows from all the models of one commit. With a fault there is no contract to rely on: the
/// routes are then only those that could still be told.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HttpContract {
    /// By address, then by method.
    pub routes: Vec<HttpRoute>,
    /// The actions and the state functions that have none, in the order of the files. A variable that
    /// is not served is not told.
    pub elements_without_route: Vec<ElementWithoutRoute>,
    /// By place.
    pub faults: Vec<HttpContractFault>,
}
