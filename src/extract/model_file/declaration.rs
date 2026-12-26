//! The model file as it is written: one type per table, with the keys of format 1 and no other.

use crate::model::LinkKind;
use serde::Deserialize;

/// Everything a model file declares.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ModelFileDeclaration {
    /// Checked before the rest is read, by [`super::parse`].
    #[serde(rename = "format")]
    _format: i64,
    #[serde(rename = "model", default)]
    pub models: Vec<ModelDeclaration>,
    #[serde(rename = "variable", default)]
    pub variables: Vec<VariableDeclaration>,
    #[serde(rename = "action", default)]
    pub actions: Vec<ActionDeclaration>,
    #[serde(rename = "state_function", default)]
    pub state_functions: Vec<StateFunctionDeclaration>,
    #[serde(rename = "invariant", default)]
    pub invariants: Vec<InvariantDeclaration>,
    #[serde(rename = "assumption", default)]
    pub assumptions: Vec<AssumptionDeclaration>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ModelDeclaration {
    pub name: String,
    pub sentence: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct VariableDeclaration {
    pub model: String,
    pub name: String,
    pub sentence: String,
    pub code: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ActionDeclaration {
    pub model: String,
    pub name: String,
    pub sentence: String,
    pub precondition: Option<String>,
    pub changes: Vec<String>,
    pub code: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StateFunctionDeclaration {
    pub model: String,
    pub name: String,
    pub sentence: String,
    pub reads: Vec<String>,
    pub code: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct InvariantDeclaration {
    pub model: String,
    pub name: String,
    pub sentence: String,
    pub built_from: Vec<String>,
    pub kept_by: Vec<String>,
    #[serde(default)]
    pub stated_by: Vec<String>,
    pub tla: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AssumptionDeclaration {
    pub model: String,
    pub sentence: String,
}

/// The kinds of element that have a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ElementKind {
    Variable,
    Action,
    StateFunction,
    Invariant,
}

impl ElementKind {
    /// The kind in a sentence, with its article.
    pub fn with_article(self) -> &'static str {
        match self {
            ElementKind::Variable => "a variable",
            ElementKind::Action => "an action",
            ElementKind::StateFunction => "a state function",
            ElementKind::Invariant => "an invariant",
        }
    }

    /// What the id of such an element starts with.
    pub fn id_prefix(self) -> &'static str {
        match self {
            ElementKind::Variable => "variable",
            ElementKind::Action => "action",
            ElementKind::StateFunction => "stateFunction",
            ElementKind::Invariant => "invariant",
        }
    }
}

/// A key by which an element names other elements of its model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NamingKey {
    Changes,
    Reads,
    BuiltFrom,
    KeptBy,
}

impl NamingKey {
    /// The key as written in the file.
    pub fn written(self) -> &'static str {
        match self {
            NamingKey::Changes => "changes",
            NamingKey::Reads => "reads",
            NamingKey::BuiltFrom => "built_from",
            NamingKey::KeptBy => "kept_by",
        }
    }

    /// The only kind of element the key may name.
    pub fn named_kind(self) -> ElementKind {
        match self {
            NamingKey::Changes | NamingKey::Reads => ElementKind::Variable,
            NamingKey::BuiltFrom => ElementKind::StateFunction,
            NamingKey::KeptBy => ElementKind::Action,
        }
    }

    /// The link of the graph the key becomes.
    pub fn link_kind(self) -> LinkKind {
        match self {
            NamingKey::Changes => LinkKind::Changes,
            NamingKey::Reads => LinkKind::Reads,
            NamingKey::BuiltFrom => LinkKind::BuiltFrom,
            NamingKey::KeptBy => LinkKind::KeptBy,
        }
    }
}

/// A named element with the other elements it names, whatever its kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NamedElement<'a> {
    pub kind: ElementKind,
    pub model: &'a str,
    pub name: &'a str,
    pub named_elements: Vec<(NamingKey, &'a [String])>,
}

impl ModelFileDeclaration {
    /// Every element that has a name, in the order of the kinds, then of the file.
    pub fn named_elements(&self) -> Vec<NamedElement<'_>> {
        let variables = self.variables.iter().map(|variable| NamedElement {
            kind: ElementKind::Variable,
            model: &variable.model,
            name: &variable.name,
            named_elements: vec![],
        });
        let actions = self.actions.iter().map(|action| NamedElement {
            kind: ElementKind::Action,
            model: &action.model,
            name: &action.name,
            named_elements: vec![(NamingKey::Changes, &action.changes)],
        });
        let state_functions = self
            .state_functions
            .iter()
            .map(|state_function| NamedElement {
                kind: ElementKind::StateFunction,
                model: &state_function.model,
                name: &state_function.name,
                named_elements: vec![(NamingKey::Reads, &state_function.reads)],
            });
        let invariants = self.invariants.iter().map(|invariant| NamedElement {
            kind: ElementKind::Invariant,
            model: &invariant.model,
            name: &invariant.name,
            named_elements: vec![
                (NamingKey::BuiltFrom, &invariant.built_from),
                (NamingKey::KeptBy, &invariant.kept_by),
            ],
        });
        variables
            .chain(actions)
            .chain(state_functions)
            .chain(invariants)
            .collect()
    }
}
