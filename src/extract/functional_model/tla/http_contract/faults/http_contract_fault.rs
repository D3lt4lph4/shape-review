//! What keeps the HTTP contract from being told.

use crate::model::{ModelFaultKind, TlaPlace};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpContractFault {
    pub kind: HttpContractFaultKind,
    pub text: String,
    pub place: TlaPlace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpContractFaultKind {
    /// A fault of the model itself, in who does its actions or in what it serves.
    FaultOfModel(ModelFaultKind),
    /// An action that does not say who does it, whether or not the model names actors elsewhere.
    ActionWithoutActor,
    /// A mark of the HTTP contract on something that is in no model.
    MarkOutsideModels,
    /// A variable that is neither one aggregate nor a collection of aggregates of one kind.
    VariableWithoutAggregate,
    /// An action of a person or a service that changes no variable, or several.
    ActionNotOnOneVariable,
}
