//! The functional model a repository states: what the system keeps, the actions that change it, what
//! is computed from it and what must always hold, each with its place in the code. It is read at the
//! commit it is in and becomes nodes and links of the graph.
//!
//! It is written in TLA+ ([`tla`]). A repository without TLA+ files may still state it in a file of
//! its own ([`model_file`]).

mod code_reference;
mod element_kind;
pub mod model_file;
mod model_links;
mod sql_declaration;
pub mod tla;

use self::code_reference::CodeAtCommit;
use crate::extract::Snapshot;
use crate::hosting::git::TreeEntry;
use crate::model::{
    Actor, HttpContract, Link, ModelFault, Node, PartMatch, Process, UnfollowedComparison,
};
use anyhow::Result;
use std::path::Path;

/// What one commit says of its functional model.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum StatedModel {
    /// The commit states no model.
    #[default]
    Absent,
    /// The model file breaks these rules of its format.
    Refused(Vec<String>),
    Accepted(Box<FunctionalModel>),
}

/// The elements of the models of one commit and the links between them and to the classes that
/// implement them. Nothing is compared yet: every status is `unchanged`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FunctionalModel {
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    /// The actors it declares, in the order they are declared.
    pub actors: Vec<Actor>,
    /// What the reader of the TLA+ files could not classify.
    pub faults: Vec<ModelFault>,
    /// The fields of parts that the state functions compare.
    pub matches: Vec<PartMatch>,
    /// What may hold more of them and could not be followed.
    pub unfollowed_comparisons: Vec<UnfollowedComparison>,
    /// The routes that follow from it; `None` when no model is written in TLA+.
    pub http_contract: Option<HttpContract>,
    /// The lives of the members it keeps through a status; `None` when no model is written in TLA+.
    pub processes: Option<Vec<Process>>,
}

/// Reads the model among `files`, the files of the commit whose code is `snapshot`.
pub fn read(repo: &Path, files: &[TreeEntry], snapshot: &Snapshot) -> Result<StatedModel> {
    let code: CodeAtCommit = CodeAtCommit::new(repo, files, snapshot);
    match tla::read(repo, files, &code)? {
        Some(functional_model) => Ok(StatedModel::Accepted(Box::new(functional_model))),
        None => model_file::read(repo, files, &code),
    }
}
