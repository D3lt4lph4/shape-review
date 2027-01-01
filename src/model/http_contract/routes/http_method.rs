//! The HTTP methods that the routes of a model have.

use serde::{Deserialize, Serialize};

/// In the order in which the routes of one address are listed: that of their names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    /// Removes one member of a collection.
    Delete,
    /// Reads what is served.
    Get,
    /// Changes one member of a collection.
    Patch,
    /// Adds to a collection, or changes it in another way than one member at a time.
    Post,
    /// Replaces the one aggregate of a variable.
    Put,
}

impl HttpMethod {
    /// The method as a request writes it.
    pub fn written(self) -> &'static str {
        match self {
            HttpMethod::Delete => "DELETE",
            HttpMethod::Get => "GET",
            HttpMethod::Patch => "PATCH",
            HttpMethod::Post => "POST",
            HttpMethod::Put => "PUT",
        }
    }
}
