//! One route of the HTTP contract.

use super::http_method::HttpMethod;
use crate::extract::functional_model::tla::http_contract::contract_element::ContractElement;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRoute {
    pub method: HttpMethod,
    pub address: String,
    /// What it comes from: the variable or the state function it reads, or the action it does.
    pub element: ContractElement,
}
