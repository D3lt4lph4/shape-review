//! The variables, the actions and the state functions, as the HTTP contract names them.

use crate::extract::functional_model::element_kind::ElementKind;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractElement {
    /// The id of its node in the graph.
    pub id: String,
    pub name: String,
    pub kind: ElementKind,
}
