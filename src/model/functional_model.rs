//! The functional model of a repository, as its own file (`model/model.toml`) states it: what the
//! system keeps, the actions that change it, what is computed from it and what must always hold.
//! Each of these is a node of the graph, described in `docs/graph-format.md`, "The model".

use super::Status;
use serde::{Deserialize, Serialize};

/// One functional model. A repository may state several, such as its back end and the small state
/// of its front end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub status: Status,
    pub sentence: String,
}

/// What a variable, an action, a state function and an invariant all have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelElement {
    pub id: String,
    pub name: String,
    pub status: Status,
    /// The id of the [`Model`] it belongs to.
    pub model: String,
    pub sentence: String,
}

/// Something the system keeps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variable {
    #[serde(flatten)]
    pub element: ModelElement,
    pub code: Vec<CodeReference>,
}

/// One of the only ways the variables change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    #[serde(flatten)]
    pub element: ModelElement,
    /// The condition under which the action is allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precondition: Option<String>,
    pub code: Vec<CodeReference>,
}

/// A value computed from the variables: it is not kept and changes nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateFunction {
    #[serde(flatten)]
    pub element: ModelElement,
    pub code: Vec<CodeReference>,
}

/// What must hold in every state the actions can reach.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invariant {
    #[serde(flatten)]
    pub element: ModelElement,
    /// The tests that state it; empty when none does.
    #[serde(rename = "statedBy")]
    pub stated_by: Vec<TestReference>,
    /// The TLA+ file and operator that state the same thing, as the model file writes them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tla: Option<String>,
}

/// What a model takes for granted about the outside. It has no name: its sentence identifies it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assumption {
    pub id: String,
    pub status: Status,
    /// The id of the [`Model`] it belongs to.
    pub model: String,
    pub sentence: String,
}

/// Where the model file says an element is in the code, and what is there at the commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeReference {
    /// As written in the model file: `path::Item`, or `path` for a whole file.
    pub reference: String,
    #[serde(rename = "match")]
    pub code_match: CodeMatch,
    /// The ids of the class nodes it leads to: the class named, the class that holds the member
    /// named, or every class of a whole file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
}

/// What a code reference leads to at the commit its model file is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CodeMatch {
    /// A type that is a class node.
    Class,
    /// A function, a constant or a field that a class node lists.
    Member,
    /// A whole file.
    File,
    /// A name the file holds, of something the graph does not describe (a type alias, or code in
    /// a file that is not read).
    Text,
    /// The file exists and does not hold the name.
    NoItem,
    /// The file does not exist.
    NoFile,
}

impl CodeMatch {
    /// Whether what the reference names exists.
    pub fn exists(self) -> bool {
        !matches!(self, CodeMatch::NoItem | CodeMatch::NoFile)
    }
}

/// A test that states an invariant. Tests are not nodes of the graph, so it is kept as written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestReference {
    /// As written in the model file: `path::test_name`.
    pub reference: String,
    /// Whether the test's file exists at the commit.
    #[serde(rename = "fileExists")]
    pub file_exists: bool,
}

/// Why the model file of a commit is refused. None of its elements is then in the graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRefusal {
    pub commit: RefusedCommit,
    pub reasons: Vec<String>,
}

/// Which of the two compared commits holds the refused model file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RefusedCommit {
    Base,
    /// The head, or the only commit of a graph that compares nothing.
    Head,
}
