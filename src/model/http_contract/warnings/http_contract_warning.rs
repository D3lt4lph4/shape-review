//! One thing that the HTTP contract leaves open.

use super::http_contract_warning_kind::HttpContractWarningKind;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpContractWarning {
    pub kind: HttpContractWarningKind,
    pub text: String,
    /// The ids of the elements it is about, in the order of their routes.
    #[serde(rename = "elements")]
    pub element_ids: Vec<String>,
}
