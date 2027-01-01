//! Works out the HTTP contract of the models: the routes that follow from what a person or a service
//! reads (`@served`) and from the actions that one does (`@actor`). No route is written in a model.
//!
//! | In the model | Route |
//! |---|---|
//! | served variable, one aggregate | `GET /api/<name>` |
//! | served variable, a collection | `GET /api/<name>` and `GET /api/<name>/{id}` |
//! | served state function, a selection of one variable | `GET /api/<variable>?only=<name>` |
//! | served state function, one record per member of a collection | none: it joins the two of the collection |
//! | any other served state function | `GET /api/<name>` |
//! | action of a person or a service on a variable of one aggregate | `PUT /api/<variable>` |
//! | action of one on a collection, that changes one member | `PATCH /api/<variable>/{id}` |
//! | action of one on a collection, that removes one member | `DELETE /api/<variable>/{id}` |
//! | any other action of one on a collection | `POST /api/<variable>` |

mod address;
mod collection_changes;
mod derivation;
mod faults;
mod shared_routes;
mod state_function_readings;

pub(super) use self::derivation::HttpContractDerivation;
