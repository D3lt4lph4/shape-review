//! Works out the HTTP contract of the models: the routes that follow from what a person or a service
//! reads (`@served`) and from the actions that one does (`@actor`). No route is written in a model.
//!
//! | In the model | Route |
//! |---|---|
//! | served variable, one aggregate | `GET /api/<name>` |
//! | served variable, a collection | `GET /api/<name>/{id}` |
//! | served state function | `GET /api/<name>` |
//! | action of a person or a service on a variable of one aggregate | `PUT /api/<variable>` |
//! | action of a person or a service on a collection | `POST /api/<variable>` |

mod address;
mod derivation;
mod faults;
mod shared_routes;

pub(super) use self::derivation::HttpContractDerivation;
