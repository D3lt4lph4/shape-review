//! The graph file: the types that are written as JSON and read by the review page.
//!
//! The format is described in `docs/graph-format.md`. Field names follow it exactly, so a few
//! fields carry an explicit `#[serde(rename = ...)]`.

mod action_in_steps;
mod actor;
mod actor_kind;
mod functional_model;
mod http_contract;
mod language;
mod process;

pub use self::action_in_steps::{ActionInSteps, CoveringAssumption, Guard, GuardRealisation};
pub use self::actor::Actor;
pub use self::actor_kind::ActorKind;
pub use self::functional_model::{
    Action, Assumption, CodeMatch, CodeReference, Cover, Eventually, FieldComparison, HeldPart,
    Invariant, Model, ModelElement, ModelFault, ModelFaultKind, ModelRefusal, ModelSection,
    Multiplicity, Part, PartField, PartMatch, PartMatchEnd, PartReference, RefusedCommit,
    StateFunction, TestReference, TlaPlace, UnfollowedComparison, UnfollowedKind, Variable,
};
pub use self::http_contract::{
    ElementWithoutRoute, HttpContract, HttpContractFault, HttpContractFaultKind,
    HttpContractWarning, HttpContractWarningKind, HttpMethod, HttpRoute, ReasonWithoutRoute,
};
pub use self::language::Language;
pub use self::process::{Process, ProcessStep, ProcessStepKind};
use serde::{Deserialize, Serialize};

/// Version of the graph file format that this program writes.
pub const FORMAT_VERSION: u32 = 18;

/// How a node or a link differs between the base commit and the head commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Unchanged,
    Added,
    Removed,
    Changed,
}

/// A commit named in the graph file: the ref the user typed and its short hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevInfo {
    #[serde(rename = "ref")]
    pub git_ref: String,
    pub commit: String,
}

/// One node of the graph. The `kind` field of the JSON object picks the variant.
///
/// An enum fits here because each kind has different extra fields; serde's "internally
/// tagged" representation writes the variant name into the `kind` field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Node {
    Package {
        id: String,
        name: String,
        status: Status,
        /// The id of the package one segment up; `None` (JSON `null`) for the root.
        parent: Option<String>,
        /// First sentence of the Javadoc in `package-info.java`; empty when there is none.
        summary: String,
        /// The language of the classes below it; `None` for the top of a graph that holds
        /// several languages.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lang: Option<Language>,
    },
    Class {
        id: String,
        name: String,
        status: Status,
        /// The id of the package that declares the class.
        parent: String,
        file: String,
        lines: usize,
        #[serde(rename = "linesAdded")]
        lines_added: usize,
        #[serde(rename = "linesRemoved")]
        lines_removed: usize,
        /// What kind of type it is.
        #[serde(rename = "type")]
        class_type: ClassType,
        #[serde(rename = "abstract")]
        is_abstract: bool,
        /// Simple names of the annotations on the type, without `@`.
        annotations: Vec<String>,
        /// What the class does in the application; empty when no rule matches.
        role: String,
        /// First sentence of the class's Javadoc; empty when there is none.
        summary: String,
        /// The language the class is written in.
        #[serde(default)]
        lang: Language,
        /// The id of the project (see [`Project`]) the class belongs to. Empty in a file written
        /// before graphs had projects.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        project: String,
        /// The id of the package that is the class's module, the box it is drawn in on a map
        /// (see [`crate::graph::modules`]). Empty in a file written before graphs said so.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        module: String,
        fields: Vec<Field>,
        methods: Vec<Method>,
    },
    Library {
        id: String,
        name: String,
        status: Status,
        group: String,
    },
    Model(Model),
    Variable(Variable),
    Part(Part),
    Action(Action),
    #[serde(rename = "stateFunction")]
    StateFunction(StateFunction),
    Invariant(Invariant),
    Eventually(Eventually),
    Assumption(Assumption),
}

impl Node {
    /// The unique id of the node, whatever its kind.
    pub fn id(&self) -> &str {
        match self {
            Node::Package { id, .. } | Node::Class { id, .. } | Node::Library { id, .. } => id,
            Node::Model(model) => &model.id,
            Node::Variable(variable) => &variable.element.id,
            Node::Part(part) => &part.element.id,
            Node::Action(action) => &action.element.id,
            Node::StateFunction(state_function) => &state_function.element.id,
            Node::Invariant(invariant) => &invariant.element.id,
            Node::Eventually(eventually) => &eventually.element.id,
            Node::Assumption(assumption) => &assumption.id,
        }
    }

    /// The name of the node, whatever its kind; for an assumption that has none, its sentence.
    pub fn name(&self) -> &str {
        match self {
            Node::Package { name, .. } | Node::Class { name, .. } | Node::Library { name, .. } => {
                name
            }
            Node::Model(model) => &model.name,
            Node::Variable(variable) => &variable.element.name,
            Node::Part(part) => &part.element.name,
            Node::Action(action) => &action.element.name,
            Node::StateFunction(state_function) => &state_function.element.name,
            Node::Invariant(invariant) => &invariant.element.name,
            Node::Eventually(eventually) => &eventually.element.name,
            Node::Assumption(assumption) => {
                assumption.name.as_ref().unwrap_or(&assumption.sentence)
            }
        }
    }

    /// The status of the node, whatever its kind.
    pub fn status(&self) -> Status {
        match self {
            Node::Package { status, .. }
            | Node::Class { status, .. }
            | Node::Library { status, .. } => *status,
            Node::Model(model) => model.status,
            Node::Variable(variable) => variable.element.status,
            Node::Part(part) => part.element.status,
            Node::Action(action) => action.element.status,
            Node::StateFunction(state_function) => state_function.element.status,
            Node::Invariant(invariant) => invariant.element.status,
            Node::Eventually(eventually) => eventually.element.status,
            Node::Assumption(assumption) => assumption.status,
        }
    }

    /// The same node with another status.
    pub fn with_status(mut self, new_status: Status) -> Node {
        let status: &mut Status = match &mut self {
            Node::Package { status, .. }
            | Node::Class { status, .. }
            | Node::Library { status, .. } => status,
            Node::Model(model) => &mut model.status,
            Node::Variable(variable) => &mut variable.element.status,
            Node::Part(part) => &mut part.element.status,
            Node::Action(action) => &mut action.element.status,
            Node::StateFunction(state_function) => &mut state_function.element.status,
            Node::Invariant(invariant) => &mut invariant.element.status,
            Node::Eventually(eventually) => &mut eventually.element.status,
            Node::Assumption(assumption) => &mut assumption.status,
        };
        *status = new_status;
        self
    }

    /// The same node without its place in the TLA+ files, which moves when a line is added above it
    /// or its file is put in another folder.
    pub fn without_place(mut self) -> Node {
        match &mut self {
            Node::Package { .. } | Node::Class { .. } | Node::Library { .. } => {}
            Node::Model(model) => model.place = None,
            Node::Variable(variable) => variable.remove_place(),
            Node::Part(part) => part.element.remove_place(),
            Node::Action(action) => action.remove_place(),
            Node::StateFunction(state_function) => state_function.remove_place(),
            Node::Invariant(invariant) => invariant.element.remove_place(),
            Node::Eventually(eventually) => eventually.element.remove_place(),
            Node::Assumption(assumption) => {
                assumption.section = None;
                assumption.place = None;
            }
        }
        self
    }

    /// Where the model says one of its elements is in the code; empty for a node of the code.
    pub fn code_references(&self) -> &[CodeReference] {
        match self {
            Node::Variable(variable) => &variable.code,
            Node::Part(part) => &part.code,
            Node::Action(action) => &action.code,
            Node::StateFunction(state_function) => &state_function.code,
            Node::Invariant(invariant) => &invariant.code,
            Node::Eventually(eventually) => &eventually.code,
            Node::Assumption(assumption) => &assumption.code,
            _ => &[],
        }
    }
}

/// What a link means: a class depends on a class or uses a library, or how an element of the
/// functional model relates to another or to the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkKind {
    Depends,
    Uses,
    /// An action changes a variable.
    Changes,
    /// An action, a state function or an invariant reads a variable.
    Reads,
    /// A variable or a part holds a part.
    Holds,
    /// An invariant or a state function is built from a state function.
    #[serde(rename = "builtFrom")]
    BuiltFrom,
    /// An invariant is kept by an action.
    #[serde(rename = "keptBy")]
    KeptBy,
    /// An element of the model is implemented by a class.
    #[serde(rename = "implementedBy")]
    ImplementedBy,
}

/// Why one class depends on another. The derived `Ord` follows the declaration order, which is
/// the order the graph file lists them in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Relation {
    Extends,
    Implements,
    Holds,
    Takes,
    Returns,
    Throws,
    Calls,
    /// Sends an HTTP request that an endpoint of `to` serves (front end to back end).
    Requests,
    Creates,
    /// Shows it in its template (a Vue component using another component).
    Renders,
    Annotated,
    References,
}

/// A directed link between two node ids. Its status is never `Changed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub from: String,
    pub to: String,
    pub kind: LinkKind,
    /// Why the link exists. Present (and never empty) on `depends` links only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<Relation>,
    /// The methods of `to` that `from` calls. Present exactly when `relations` has `calls`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<CallInfo>,
    pub status: Status,
}

/// A method of the target class that the source class calls, with its change status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallInfo {
    pub method: String,
    /// The methods of the calling class whose body makes this call, in source order, at head
    /// (at base for a removed call). Empty for a call outside any method.
    pub from: Vec<String>,
    /// The methods of `from` that make this call at least once inside a loop body, in the same
    /// order.
    #[serde(rename = "inLoop", default)]
    pub in_loop: Vec<String>,
    pub status: Status,
}

/// What kind of type a class node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClassType {
    #[default]
    Class,
    Interface,
    Enum,
    Record,
    Annotation,
    /// The free functions, constants and statics of one Rust module or TypeScript file,
    /// gathered in one node.
    Module,
    /// A Vue single-file component.
    Component,
    /// A Pinia store.
    Store,
    /// A TypeScript file that exports a composable (`useXxx`), with its state and functions.
    Composable,
}

/// Who can see a method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Visibility {
    Public,
    Protected,
    Private,
    #[default]
    Package,
}

/// What a field is for. The first matching rule wins (see `docs/graph-format.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldKind {
    Constant,
    Dependency,
    Component,
    #[default]
    State,
    /// An event a Vue component emits (`defineEmits`).
    Event,
}

/// What a method is for. The first matching rule wins (see `docs/graph-format.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MethodKind {
    Constructor,
    Endpoint,
    Accessor,
    Override,
    Factory,
    Helper,
    #[default]
    Operation,
}

/// A field of a class (or a component of a record), with its change status.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    /// The type as written in the source, whitespace normalised.
    #[serde(rename = "type")]
    pub type_name: String,
    pub kind: FieldKind,
    pub visibility: Visibility,
    #[serde(rename = "static")]
    pub is_static: bool,
    #[serde(rename = "final")]
    pub is_final: bool,
    /// Simple names of the annotations on the field, without `@`.
    pub annotations: Vec<String>,
    pub status: Status,
}

/// The HTTP endpoint a method serves, from a Spring mapping annotation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Http {
    /// `GET`, `POST`, `PUT`, `DELETE`, `PATCH`, ..., or `ANY`.
    pub verb: String,
    /// The class-level path followed by the method's own.
    pub path: String,
}

/// What sets off a front-end entry point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TriggerKind {
    /// Opening a page: the component a route shows.
    Route,
    /// The user acting on an element of the template (`@click`).
    Event,
    /// An event emitted by a child component (`@saved` on `<Child>`).
    Emit,
    /// A lifecycle hook (`onMounted`) or a router guard (`beforeEach`).
    Hook,
    /// A watcher (`watch`, `watchEffect`).
    Watch,
    /// The start of the application (`main.ts`).
    Start,
}

/// What sets off a front-end entry point, and its name: the route path, the event name, the
/// hook name or the watched source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trigger {
    pub kind: TriggerKind,
    pub name: String,
}

/// How complex a method body is, counted from its tokens (rules in `docs/graph-format.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Complexity {
    /// Decision points: `if`, `case`, `catch`, `&&`, `||`, `? :` and each loop. 0 for none.
    pub branches: usize,
    /// The deepest nesting of control structures; 0 when there are none.
    pub nesting: usize,
    /// The deepest loop inside a loop: 0 for no loop, 1 for a loop, 2 for a loop in a loop.
    #[serde(rename = "loopDepth")]
    pub loop_depth: usize,
}

/// A method or constructor of a class, with its change status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Method {
    pub name: String,
    pub signature: String,
    pub kind: MethodKind,
    pub visibility: Visibility,
    #[serde(rename = "static")]
    pub is_static: bool,
    pub constructor: bool,
    /// The other methods of the same class that this method's body calls, each once, in source
    /// order.
    #[serde(rename = "callsSelf")]
    pub calls_self: Vec<String>,
    /// The names of `calls_self` that are called at least once inside a loop body.
    #[serde(rename = "callsSelfInLoop", default)]
    pub calls_self_in_loop: Vec<String>,
    /// The complexity at head, or at base for a removed method.
    #[serde(default)]
    pub complexity: Complexity,
    /// The complexity at base, present on a `changed` method only.
    #[serde(
        rename = "complexityBefore",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub complexity_before: Option<Complexity>,
    /// First sentence of the method's Javadoc; empty when there is none.
    pub summary: String,
    /// Present on a method with a Spring mapping annotation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http: Option<Http>,
    /// Present on a front-end entry point: what sets it off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<Trigger>,
    /// Present on a front-end method that sends an HTTP request: its verb and path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<Http>,
    /// True for a method with no body that is not `default` or `static`.
    #[serde(rename = "abstract")]
    pub is_abstract: bool,
    /// Simple names of the annotations on the method, without `@`.
    pub annotations: Vec<String>,
    /// 1-based line where the method starts.
    pub line: usize,
    /// Length of the method in lines.
    pub lines: usize,
    /// The method's lines as written, at head (at base for a removed method). By default only
    /// on methods the branch adds, changes or removes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The method's lines at base, on a `changed` method that carries `source`.
    #[serde(
        rename = "sourceBefore",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub source_before: Option<String>,
    /// How many steps of the call stack under this method (itself included) the branch touches,
    /// counted along every path down the stack (see `src/stacks.rs`). Left out when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub touched: usize,
    /// What the stack under an entry point holds, for ordering the entry points. Present on
    /// entry points only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<Stack>,
    pub status: Status,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// The stack under an entry point, in numbers: how many methods it reaches, its heaviest step,
/// and how much heavier the branch made it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Stack {
    /// The methods the stack reaches, each once, the entry point included.
    pub steps: usize,
    /// The most complex method of the stack (most branches, then nesting, then loop depth);
    /// `None` when no method of it has a branch.
    pub heaviest: Option<HeaviestStep>,
    /// The branches the branch added (or, when negative, removed) over the methods of the stack
    /// it adds, changes or removes.
    pub rise: i64,
    /// The method of the stack whose branches rose the most; `None` when none rose.
    #[serde(rename = "mostRisen")]
    pub most_risen: Option<RisenStep>,
}

/// The heaviest method of a stack, and the path of steps that first reaches it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeaviestStep {
    /// The class id (`cls:...`).
    pub class: String,
    pub method: String,
    /// The steps from the entry point down to it, each `<class id>#<method>`, both ends included.
    pub path: Vec<String>,
}

/// The method of a stack whose branches rose the most, and by how many.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RisenStep {
    /// The class id (`cls:...`).
    pub class: String,
    pub method: String,
    pub by: usize,
}

/// A job done by two or more libraries present at head.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Overlap {
    pub role: String,
    pub libraries: Vec<String>,
    /// For each of `libraries`, the packages whose classes use it at head, as package ids.
    #[serde(rename = "usedIn", default)]
    pub used_in: std::collections::BTreeMap<String, Vec<String>>,
}

/// What kind of thing a finding points at (see `src/findings.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FindingKind {
    /// Modules that depend on each other in a loop.
    Cycle,
    /// A front-end request that no back-end endpoint serves, or an endpoint that lost its caller.
    Request,
    /// An HTTP request or a repository call made inside a loop.
    LoopCall,
    /// A method the branch made markedly heavier.
    Heavier,
    /// Methods the branch adds that are heavy from the start.
    NewHeavy,
    /// Entry points the branch removes.
    EntryPointsGone,
    /// A module the branch adds.
    NewModule,
    /// Modules that start depending on other modules.
    ModuleDependency,
    /// Two libraries that do the same job.
    Overlap,
    /// A module that starts using a library, or a new library.
    Library,
    /// Entry points the branch adds.
    EntryPoints,
    /// Entry points whose parameters change.
    Reshaped,
    /// A call made inside a loop to a method that loops itself.
    LoopInLoop,
    /// A class that stops using another itself and goes through a new class.
    Moved,
    /// The heaviest methods (a single commit only).
    Heaviest,
    /// A model file that breaks a rule of its format.
    ModelRefused,
    /// Parts of the TLA+ model that its reader does not classify.
    ModelUnclassified,
    /// Code or tests that the model names and that do not exist.
    ModelCodeMissing,
    /// Guards of actions that nothing in the code holds.
    GuardWithoutMechanism,
    /// Invariants that no test states.
    InvariantWithoutTest,
}

/// Where a finding, or one line of its evidence, can be looked at: a class on the map, the path of
/// call-stack steps from an entry point down to a method, or an element of the functional model.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Spot {
    /// The class id (`cls:...`) to show on the map.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    /// The steps from an entry point down to the method, each `<class id>#<method>`, both ends
    /// included; empty when no entry point reaches it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<String>,
    /// The id of an element of the functional model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
}

/// One line of evidence behind a finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub text: String,
    #[serde(flatten)]
    pub spot: Spot,
}

/// Something a reviewer of architecture and algorithms should look at first: one plain
/// sentence, the evidence behind it, and where to look.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub kind: FindingKind,
    pub text: String,
    #[serde(flatten)]
    pub spot: Spot,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<Evidence>,
}

/// The whole graph file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Graph {
    pub version: u32,
    pub repo: String,
    /// `None` when the file describes a single commit.
    pub base: Option<RevInfo>,
    pub head: RevInfo,
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    pub overlaps: Vec<Overlap>,
    /// What a reviewer should look at first, most important first (see `src/findings.rs`).
    #[serde(default)]
    pub findings: Vec<Finding>,
    /// The projects the classes belong to, sorted by id (see `src/projects.rs`). Empty in a file
    /// written before graphs had projects.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<Project>,
    /// Present when the repository's model file is refused.
    #[serde(
        rename = "modelRefusal",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub model_refusal: Option<ModelRefusal>,
    /// The actors that the TLA+ model declares at head, in the order they are declared.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actors: Vec<Actor>,
    /// The routes that follow from the TLA+ model at head; `None` without one.
    #[serde(
        rename = "httpContract",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub http_contract: Option<HttpContract>,
    /// The processes of the TLA+ model at head; `None` without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub processes: Option<Vec<Process>>,
    /// What the reader of the TLA+ model does not classify at head.
    #[serde(rename = "modelFaults", default, skip_serializing_if = "Vec::is_empty")]
    pub model_faults: Vec<ModelFault>,
    /// The fields of parts that the state functions of the model compare, at head.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub matches: Vec<PartMatch>,
    /// What may hold more of them and could not be followed, at head.
    #[serde(
        rename = "unfollowedComparisons",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub unfollowed_comparisons: Vec<UnfollowedComparison>,
}

/// One project of the repository: the classes of one language below one folder, such as a Java
/// back end in `backend/` and a Vue front end in `frontend/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    /// Unique in the graph: `path` with `.` for `/`, or the language name when `path` is empty.
    pub id: String,
    /// The folder before the language's source root, `/`-separated, without a trailing slash;
    /// empty at the repository root.
    pub path: String,
    pub lang: Language,
    /// How many class nodes belong to it, removed ones included.
    pub classes: usize,
}

impl Graph {
    /// A short, human-readable summary: counts of packages, classes, links and libraries.
    pub fn summary(&self) -> String {
        let count_nodes = |wanted: fn(&Node) -> bool, status: Option<Status>| {
            self.nodes
                .iter()
                .filter(|n| wanted(n) && status.is_none_or(|s| n.status() == s))
                .count()
        };
        let is_class = |n: &Node| matches!(n, Node::Class { .. });
        let is_package = |n: &Node| matches!(n, Node::Package { .. });
        let is_library = |n: &Node| matches!(n, Node::Library { .. });
        let links_with = |s: Status| self.links.iter().filter(|l| l.status == s).count();

        format!(
            "packages {}, classes {} (+{} -{} ~{}), libraries {}\nlinks {} (+{} -{}), overlaps {}",
            count_nodes(is_package, None),
            count_nodes(is_class, None),
            count_nodes(is_class, Some(Status::Added)),
            count_nodes(is_class, Some(Status::Removed)),
            count_nodes(is_class, Some(Status::Changed)),
            count_nodes(is_library, None),
            self.links.len(),
            links_with(Status::Added),
            links_with(Status::Removed),
            self.overlaps.len(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn class_node_uses_format_field_names() {
        let node = Node::Class {
            id: "cls:a.B".into(),
            name: "B".into(),
            status: Status::Added,
            parent: "mod:x".into(),
            file: "B.java".into(),
            lines: 3,
            lines_added: 3,
            lines_removed: 0,
            class_type: ClassType::Record,
            is_abstract: false,
            annotations: vec![],
            role: String::new(),
            summary: String::new(),
            lang: Language::Java,
            project: String::new(),
            module: String::new(),
            fields: vec![],
            methods: vec![],
        };
        let json = serde_json::to_value(&node).expect("serialises");
        assert_eq!(json["kind"], "class");
        assert_eq!(json["status"], "added");
        assert_eq!(json["linesAdded"], 3);
        assert!(json.get("layer").is_none());
        assert_eq!(json["type"], "record");
        assert_eq!(json["abstract"], false);
    }

    #[test]
    fn link_relations_are_ordered_and_skipped_when_empty() {
        let mut relations = vec![Relation::References, Relation::Extends, Relation::Takes];
        relations.sort();
        assert_eq!(
            relations,
            [Relation::Extends, Relation::Takes, Relation::References]
        );
        let uses = Link {
            from: "mod:a".into(),
            to: "lib:g:a".into(),
            kind: LinkKind::Uses,
            relations: vec![],
            calls: vec![],
            status: Status::Added,
        };
        let json = serde_json::to_value(&uses).expect("serialises");
        assert!(json.get("relations").is_none());
        assert_eq!(json["kind"], "uses");
    }

    #[test]
    fn method_complexity_uses_format_field_names() {
        let method = Method {
            name: "run".into(),
            signature: "run()".into(),
            kind: MethodKind::Operation,
            visibility: Visibility::Public,
            is_static: false,
            constructor: false,
            calls_self: vec!["check".into()],
            calls_self_in_loop: vec!["check".into()],
            complexity: Complexity {
                branches: 14,
                nesting: 3,
                loop_depth: 2,
            },
            complexity_before: None,
            summary: String::new(),
            http: None,
            trigger: None,
            request: None,
            is_abstract: false,
            annotations: vec![],
            line: 1,
            lines: 9,
            source: None,
            source_before: None,
            touched: 0,
            stack: None,
            status: Status::Unchanged,
        };
        assert!(serde_json::to_value(&method)
            .expect("serialises")
            .get("source")
            .is_none());
        let json = serde_json::to_value(&method).expect("serialises");
        assert_eq!(json["complexity"]["branches"], 14);
        assert_eq!(json["complexity"]["loopDepth"], 2);
        assert_eq!(json["callsSelfInLoop"][0], "check");
        assert!(json.get("complexityBefore").is_none());
        let changed = Method {
            complexity_before: Some(Complexity::default()),
            status: Status::Changed,
            ..method
        };
        let json = serde_json::to_value(&changed).expect("serialises");
        assert_eq!(json["complexityBefore"]["nesting"], 0);
        let call = CallInfo {
            method: "save".into(),
            from: vec!["run".into()],
            in_loop: vec!["run".into()],
            status: Status::Added,
        };
        assert_eq!(
            serde_json::to_value(&call).expect("serialises")["inLoop"][0],
            "run"
        );
    }

    #[test]
    fn rev_info_writes_ref() {
        let rev = RevInfo {
            git_ref: "main".into(),
            commit: "abc1234".into(),
        };
        let json = serde_json::to_value(&rev).expect("serialises");
        assert_eq!(json["ref"], "main");
    }
}
