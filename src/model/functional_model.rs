//! The functional model of a repository, as its TLA+ files state it (or, without them, the file
//! `model/model.toml`): what the system keeps, the parts of what it keeps, the actions that change it,
//! what is computed from it and what must always hold.
//! Each of these is a node of the graph, described in `docs/graph-format.md`, "The model".

use super::{ActionInSteps, Status};
use serde::{Deserialize, Serialize};

/// One functional model. A repository may state several, such as its back end and the small state
/// of its front end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub status: Status,
    pub sentence: String,
    /// Where the TLA+ module starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<TlaPlace>,
}

/// A line of a file of the TLA+ model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TlaPlace {
    /// The path from the root of the repository.
    pub file: String,
    pub line: usize,
}

/// Where an element of the model stands among the others: the file that holds it, in the folder of its
/// kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSection {
    /// Its path from the folder of the models; absent for a file that is in that folder itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Its name without the extension.
    pub file: String,
}

/// How far an element of the model is verified.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Cover {
    /// TLC tries to break it in every state it reaches.
    Checked,
    /// TLC works it out, nothing judges the result.
    Computed,
    /// A Rust test checks it against the code: it states it, or states an invariant built from it.
    Tested,
    /// Only written down.
    Declared,
}

/// What a variable, a part, an action, a state function and an invariant all have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelElement {
    pub id: String,
    pub name: String,
    pub status: Status,
    /// The ids of the models it belongs to: several for a definition that models share.
    pub models: Vec<String>,
    pub sentence: String,
    /// Absent when the model is not written in TLA+, as are the three below.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<Cover>,
    /// The body of its TLA+ definition without its comments; absent also when it has no body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<ModelSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<TlaPlace>,
}

impl ModelElement {
    /// Forgets where it stands in the TLA+ files.
    pub(super) fn remove_place(&mut self) {
        self.section = None;
        self.place = None;
    }
}

/// Something the system keeps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variable {
    #[serde(flatten)]
    pub element: ModelElement,
    /// The parts named by the sets it is said to be in: its root part, or several when it can be one
    /// or another. Empty when no set says it, and in a model that is not written in TLA+.
    #[serde(rename = "heldParts", default, skip_serializing_if = "Vec::is_empty")]
    pub held_parts: Vec<HeldPart>,
    /// Whether a page may read it (`@served`).
    #[serde(rename = "served", default, skip_serializing_if = "std::ops::Not::not")]
    pub is_served: bool,
    /// The names of the declared actors that read it, each once, in the order they are declared; empty
    /// when it is not served.
    #[serde(rename = "readers", default, skip_serializing_if = "Vec::is_empty")]
    pub reader_names: Vec<String>,
    pub code: Vec<CodeReference>,
}

impl Variable {
    /// Forgets where it stands in the TLA+ files, and the order its readers are declared in.
    pub(super) fn remove_place(&mut self) {
        self.element.remove_place();
        self.reader_names.sort();
    }
}

/// What a variable is made of: a set of records with these fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    #[serde(flatten)]
    pub element: ModelElement,
    pub fields: Vec<PartField>,
    pub code: Vec<CodeReference>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartField {
    pub name: String,
    /// The set its values are from, as the TLA+ file writes it.
    pub set: String,
    /// The parts that set names, each once.
    #[serde(rename = "heldParts", default, skip_serializing_if = "Vec::is_empty")]
    pub held_parts: Vec<HeldPart>,
    /// The parts it holds the name, key or identifier of, as the invariants say.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<PartReference>,
}

/// What a field holds the name, key or identifier of, by an invariant that says it exists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartReference {
    /// The id of the part referred to.
    #[serde(rename = "part")]
    pub part_id: String,
    /// The field of that part whose value is held.
    #[serde(rename = "field")]
    pub field_name: String,
    /// Whether the field may refer to nothing.
    #[serde(
        rename = "optional",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub is_optional: bool,
    /// The constant that the field may hold in place of a reference, other than `None`.
    #[serde(
        rename = "otherAllowedValue",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub other_allowed_value: Option<String>,
    /// Whether the invariant also says that every target is referred to.
    #[serde(
        rename = "everyTargetUsed",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub uses_every_target: bool,
    /// The id of the invariant that states it.
    #[serde(rename = "invariant")]
    pub invariant_id: String,
}

/// A field of one part and a field of another that a state function compares, where nothing says
/// that they must agree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartMatch {
    /// The two fields, without a direction.
    pub ends: [PartMatchEnd; 2],
    /// Every place where they are compared.
    pub comparisons: Vec<FieldComparison>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartMatchEnd {
    /// The id of the variable that the part is reached from.
    #[serde(rename = "variable")]
    pub variable_id: String,
    /// The id of the part.
    #[serde(rename = "part")]
    pub part_id: String,
    #[serde(rename = "field")]
    pub field_name: String,
}

/// One place where the two fields of a match are compared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldComparison {
    /// The definition whose body holds it.
    #[serde(rename = "definition")]
    pub definition_name: String,
    pub place: TlaPlace,
    /// The id of the state function it is in, or of the closest one that names that definition.
    #[serde(rename = "stateFunction")]
    pub state_function_id: String,
    /// The ids of the state functions furthest out from which it is reached.
    #[serde(rename = "outermostStateFunctions")]
    pub outermost_state_function_ids: Vec<String>,
}

/// Something of the state functions that may hold a match and could not be followed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnfollowedComparison {
    pub kind: UnfollowedKind,
    /// The definition whose body holds it.
    #[serde(rename = "definition")]
    pub definition_name: String,
    pub place: TlaPlace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UnfollowedKind {
    /// A comparison with a side that no call lets follow to the field of a part.
    UntracedSide,
    /// A whole definition, whose body is written in a way that is not read.
    UnreadDefinition,
}

/// A part that a variable or a field holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldPart {
    /// The id of the part.
    #[serde(rename = "part")]
    pub part_id: String,
    pub multiplicity: Multiplicity,
}

/// How many of a part one value holds, from the narrowest to the widest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Multiplicity {
    /// Also when the set does not say it in a way the reader knows.
    One,
    /// One or none: `Part \cup {None}`.
    Optional,
    /// Any number: a set, a sequence or a function of them.
    Many,
}

/// One of the only ways the variables change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    #[serde(flatten)]
    pub element: ModelElement,
    /// The condition under which the action is allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precondition: Option<String>,
    /// The group of aggregates it changes with other actions, as the name of its file says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<String>,
    /// The module that writes it in steps; absent when there is none.
    #[serde(rename = "inSteps", default, skip_serializing_if = "Option::is_none")]
    pub in_steps: Option<ActionInSteps>,
    /// Why nothing can come between its look and its change.
    #[serde(
        rename = "oneStepReason",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub one_step_reason: Option<String>,
    /// The names of the declared actors that do it, each once, in the order they are declared; empty
    /// when the model does not say.
    #[serde(rename = "actors", default, skip_serializing_if = "Vec::is_empty")]
    pub actor_names: Vec<String>,
    pub code: Vec<CodeReference>,
}

impl Action {
    /// Forgets where it stands in the TLA+ files, the area, which its file gives, and the order its
    /// actors are declared in.
    pub(super) fn remove_place(&mut self) {
        self.element.remove_place();
        self.area = None;
        self.actor_names.sort();
        if let Some(in_steps) = &mut self.in_steps {
            in_steps.remove_place();
        }
    }
}

/// A value computed from the variables: it is not kept and changes nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateFunction {
    #[serde(flatten)]
    pub element: ModelElement,
    /// Whether a page may read it (`@served`).
    #[serde(rename = "served", default, skip_serializing_if = "std::ops::Not::not")]
    pub is_served: bool,
    /// The names of the declared actors that read it, each once, in the order they are declared; empty
    /// when it is not served.
    #[serde(rename = "readers", default, skip_serializing_if = "Vec::is_empty")]
    pub reader_names: Vec<String>,
    pub code: Vec<CodeReference>,
}

impl StateFunction {
    /// Forgets where it stands in the TLA+ files, and the order its readers are declared in.
    pub(super) fn remove_place(&mut self) {
        self.element.remove_place();
        self.reader_names.sort();
    }
}

/// What must hold in every state the actions can reach.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invariant {
    #[serde(flatten)]
    pub element: ModelElement,
    /// The tests that state it; empty when none does.
    #[serde(rename = "statedBy")]
    pub stated_by: Vec<TestReference>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub code: Vec<CodeReference>,
    /// The TLA+ file and operator that state the same thing, as the model file writes them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tla: Option<String>,
}

/// What must happen sooner or later, under what the runs that check it promise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Eventually {
    #[serde(flatten)]
    pub element: ModelElement,
    /// The tests that try it; empty when none does.
    #[serde(rename = "statedBy")]
    pub stated_by: Vec<TestReference>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub code: Vec<CodeReference>,
    /// The `.cfg` files of the runs that list it and are expected to pass.
    #[serde(rename = "keptByRuns")]
    pub kept_by_runs: Vec<String>,
    /// Those of the runs that are expected to fail, which show that it can be broken.
    #[serde(rename = "brokenByRuns")]
    pub broken_by_runs: Vec<String>,
}

/// What a model takes for granted about the outside. Its name identifies it, or its sentence when it
/// has none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assumption {
    pub id: String,
    pub status: Status,
    /// The ids of the models it belongs to.
    pub models: Vec<String>,
    /// Only there when a guard may be covered by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub sentence: String,
    /// What makes it a fact; without any, it is taken on trust.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub code: Vec<CodeReference>,
    /// The tests that see what it excludes refused.
    #[serde(rename = "testedBy", default, skip_serializing_if = "Vec::is_empty")]
    pub tested_by: Vec<TestReference>,
    /// Absent when the model is not written in TLA+, as is its place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<ModelSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<TlaPlace>,
}

/// Where the model says an element is in the code, and what is there at the commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeReference {
    /// As the model writes it: `path::Item`, or `path` for a whole file.
    pub reference: String,
    #[serde(rename = "match")]
    pub code_match: CodeMatch,
    /// The ids of the class nodes it leads to: the class named, the class that holds the member
    /// named, or every class of a whole file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
}

/// What a reference leads to at the commit its model is in.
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

    /// What is not there, for a reference that leads nowhere.
    pub fn what_is_missing(self, reference: &str) -> String {
        match (self, reference.split_once("::")) {
            (CodeMatch::NoItem, Some((path, item_name))) => format!("no {item_name} in {path}"),
            (_, Some((path, _))) => format!("no file {path}"),
            (_, None) => format!("no file {reference}"),
        }
    }
}

/// A test that the model names. Tests are not nodes of the graph, so it is kept as written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestReference {
    /// As the model writes it: `path::test_name`.
    pub reference: String,
    /// What is there at the commit: the file with the name of the test (`text`), the file alone or
    /// nothing.
    #[serde(rename = "match")]
    pub test_match: CodeMatch,
}

/// Something of the TLA+ model that its reader does not classify, and reports instead of guessing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelFault {
    pub kind: ModelFaultKind,
    pub text: String,
    pub place: TlaPlace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelFaultKind {
    /// A mark that does not exist, or that is not written as it must be.
    UnknownMark,
    /// A mark on something it says nothing of.
    MisplacedMark,
    /// A mark that names an element that does not exist, or one of another kind.
    WrongNameInMark,
    /// Code named above a definition that is not an element, and that does not exist.
    MissingCode,
    /// A name under `INVARIANTS` or `PROPERTIES` that no module defines.
    UndefinedInvariant,
    /// An alternative of `Next` that is not a named definition.
    UnfollowedNext,
    /// Two definitions of one name in the modules of one model.
    NameDefinedTwice,
    /// A definition that changes a variable and is not an alternative of `Next`.
    ChangeOutsideNext,
    /// A constant operator without the mark that says its kind.
    ConstantWithoutKind,
    /// A module that belongs to no model, or a configuration that belongs to no module.
    NoModel,
    /// A module of the folder of the steps that is not named after an action.
    StepsWithoutAction,
    /// A module of the folder of the steps that marks no guard.
    StepsWithoutGuard,
    /// An action that does not say who does it, where actors are declared or others do.
    ActionWithoutActor,
    /// Something served that does not say who reads it.
    ServedWithoutReader,
    /// The program named as a reader: it reads its own state without a route.
    ProgramAsReader,
    /// A reader named several times by one mark.
    ReaderNamedTwice,
    /// An actor of an action, or a reader, that is not declared.
    UndeclaredActor,
    /// A declared actor that does no action and reads nothing served.
    ActorWithoutAction,
    /// A second declaration of an actor.
    ActorDeclaredTwice,
    /// A declaration of an actor that does not say what it is.
    ActorWithoutSentence,
    /// Marks that name actors, without the module that declares them.
    NoActorsModule,
    /// An invariant that compares fields of two parts and is not read as a reference.
    InvariantOverTwoParts,
    /// Text that the reader does not read.
    UnreadText,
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
