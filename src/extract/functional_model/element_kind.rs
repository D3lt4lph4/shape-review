//! The kinds of element that have a name, and the ids the graph gives to such elements.

/// The kinds of element that have a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ElementKind {
    Variable,
    Part,
    Action,
    StateFunction,
    Invariant,
    Eventually,
}

impl ElementKind {
    /// The kind in a sentence, with its article.
    pub fn with_article(self) -> &'static str {
        match self {
            ElementKind::Variable => "a variable",
            ElementKind::Part => "a part",
            ElementKind::Action => "an action",
            ElementKind::StateFunction => "a state function",
            ElementKind::Invariant => "an invariant",
            ElementKind::Eventually => "what must happen sooner or later",
        }
    }

    /// What the id of such an element starts with.
    fn id_prefix(self) -> &'static str {
        match self {
            ElementKind::Variable => "variable",
            ElementKind::Part => "part",
            ElementKind::Action => "action",
            ElementKind::StateFunction => "stateFunction",
            ElementKind::Invariant => "invariant",
            ElementKind::Eventually => "eventually",
        }
    }
}

pub(super) fn model_id(model_name: &str) -> String {
    format!("model:{model_name}")
}

/// The id of an element. `owner_name` is the model of the element or, in TLA+, the module that
/// defines it.
pub(super) fn element_id(kind: ElementKind, owner_name: &str, name: &str) -> String {
    format!("{}:{owner_name}/{name}", kind.id_prefix())
}

/// The id of an assumption, by its name or, when it has none, by its sentence.
pub(super) fn assumption_id(owner_name: &str, name_or_sentence: &str) -> String {
    format!("assumption:{owner_name}/{name_or_sentence}")
}
