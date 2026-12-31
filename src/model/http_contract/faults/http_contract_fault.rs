//! One thing that keeps the HTTP contract from being told, with the line that has it.

use super::http_contract_fault_kind::HttpContractFaultKind;
use crate::model::TlaPlace;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpContractFault {
    pub kind: HttpContractFaultKind,
    pub text: String,
    pub place: TlaPlace,
}
