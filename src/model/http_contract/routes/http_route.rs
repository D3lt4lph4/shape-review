//! One route of the HTTP contract.

use super::http_method::HttpMethod;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpRoute {
    pub method: HttpMethod,
    pub address: String,
    /// What follows the `?` of the address: `only=late-loans` gives a selection of what is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// The id of what it comes from: the variable or the state function it reads, or the action it
    /// does.
    #[serde(rename = "element")]
    pub element_id: String,
    /// The ids of the state functions whose fields join those of each member that the route gives.
    #[serde(
        rename = "joinedElements",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub joined_element_ids: Vec<String>,
}

impl HttpRoute {
    /// The method and the address with its query, as a request writes them.
    pub fn written_request(&self) -> String {
        let written_query: String = self
            .query
            .as_ref()
            .map_or(String::new(), |query: &String| format!("?{query}"));
        format!("{} {}{written_query}", self.method.written(), self.address)
    }

    /// Whether a request cannot tell the two apart.
    pub fn has_same_request(&self, other: &HttpRoute) -> bool {
        self.method == other.method && self.address == other.address && self.query == other.query
    }
}
