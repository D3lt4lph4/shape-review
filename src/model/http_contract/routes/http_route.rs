//! One route of the HTTP contract.

use super::http_method::HttpMethod;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpRoute {
    pub method: HttpMethod,
    pub address: String,
    /// The id of what it comes from: the variable or the state function it reads, or the action it
    /// does.
    #[serde(rename = "element")]
    pub element_id: String,
}
