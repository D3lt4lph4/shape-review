//! The HTTP methods that the routes of a model have.

use serde::{Deserialize, Serialize};

/// In the order in which the routes of one address are listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    /// Reads what is served.
    Get,
    /// Adds to a collection, or changes it in another way.
    Post,
    /// Replaces the one aggregate of a variable.
    Put,
}

impl HttpMethod {
    /// The method as a request writes it.
    pub fn written(self) -> &'static str {
        match self {
            HttpMethod::Get => "GET",
            HttpMethod::Post => "POST",
            HttpMethod::Put => "PUT",
        }
    }
}
