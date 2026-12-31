//! What keeps the HTTP contract from being told: faults of the models themselves, and those that only
//! the contract has.

mod faults_of_model;
mod http_contract_fault;
mod marks_outside_models;

pub(super) use self::faults_of_model::faults_of_model;
pub use self::http_contract_fault::{HttpContractFault, HttpContractFaultKind};
pub(super) use self::marks_outside_models::marks_outside_models;
