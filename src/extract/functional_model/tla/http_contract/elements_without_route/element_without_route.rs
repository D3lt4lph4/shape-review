//! An action or a state function that nobody reaches over HTTP.

use super::reason_without_route::ReasonWithoutRoute;
use crate::extract::functional_model::tla::http_contract::contract_element::ContractElement;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementWithoutRoute {
    pub element: ContractElement,
    pub reason: ReasonWithoutRoute,
}
