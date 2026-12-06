//! The contract of a language reader: the trait it fulfils ([`LanguageExtractor`]) and the
//! language-neutral description it must produce of what it read
//! ([`ParsedFile`], with its types, methods, imports and calls, and [`BuildFacts`] for a build file).
//!
//! The readers (`java`, `rust`, `typescript`) depend on this module and on nothing else of each
//! other; putting the parsed files together into classes and links is the work of `assemble`.

use crate::model::{ClassType, Complexity, Field, Http, MethodKind, Relation, Trigger, Visibility};
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub use crate::model::Language;

/// One `import` statement, as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    /// The dotted path without a trailing `.*`.
    pub path: String,
    pub is_static: bool,
    pub wildcard: bool,
}

/// A type name used in a specific way inside a declaration (a field type, a `throws`...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeRef {
    /// A simple name, not yet resolved to a project class.
    pub name: String,
    pub relation: Relation,
}

/// A call `receiver.method(...)`, where `receiver` has a declared type (or is a class name).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallRef {
    /// A simple type name, not yet resolved to a project class.
    pub type_name: String,
    pub method: String,
    /// The methods (constructors under the class name) whose body makes this call, in source
    /// order. Empty for a call in a field initialiser or an initialiser block.
    pub callers: Vec<String>,
    /// The callers that make this call at least once inside a loop body, in source order.
    pub in_loop: Vec<String>,
}

/// A method or constructor as read from the source.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MethodDecl {
    pub name: String,
    /// `name(Type a, Type b): Return`, or `Name(Type a)` for a constructor.
    pub signature: String,
    pub kind: MethodKind,
    /// Names of the other methods of the same class that the body calls, in source order.
    pub calls_self: Vec<String>,
    /// The names of `calls_self` called at least once inside a loop body.
    pub calls_self_in_loop: Vec<String>,
    /// How complex the body is; all zero for a method without a body.
    pub complexity: Complexity,
    /// First sentence of the method's doc comment.
    pub summary: String,
    /// The HTTP endpoint, for a method with a Spring mapping annotation.
    pub http: Option<Http>,
    /// What sets off a front-end entry point.
    pub trigger: Option<Trigger>,
    /// The HTTP request a front-end method sends.
    pub request: Option<Http>,
    pub visibility: Visibility,
    pub is_static: bool,
    pub constructor: bool,
    pub is_abstract: bool,
    /// Simple names of the annotations on the method.
    pub annotations: Vec<String>,
    /// The return type as written; empty for a constructor.
    pub return_type: String,
    /// 1-based start line, and length in lines.
    pub line: usize,
    pub lines: usize,
    /// Name plus parameter types: what identifies the method when two commits are compared.
    pub key: String,
    /// The method's source (signature and body), whitespace normalised.
    pub text: String,
    /// The line spans `(first line, count)` the method is made of, when it is gathered from
    /// several places (a Vue component's `setup`, a front end's `main`); empty for an ordinary
    /// method, which spans `lines` lines from `line`.
    pub spans: Vec<(usize, usize)>,
    /// The method's lines as written, cut from the file by
    /// [`fill`](crate::extract::assemble::source::fill).
    pub source: String,
}

/// A top-level type declared in a file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TypeDecl {
    pub name: String,
    pub kind: ClassType,
    pub is_abstract: bool,
    /// Simple names of the annotations on the type, in source order.
    pub annotations: Vec<String>,
    /// Simple names of the types it extends or implements.
    pub supertypes: Vec<String>,
    /// First sentence of the doc comment before the declaration.
    pub summary: String,
    pub fields: Vec<Field>,
    pub methods: Vec<MethodDecl>,
    /// Type names used in a specific way (see [`Relation`]).
    pub refs: Vec<TypeRef>,
    /// Simple name of the `extends` type of a class (the target of `super.method()`).
    pub superclass: Option<String>,
    /// Calls on receivers with a declared type, in order of first appearance.
    pub calls: Vec<CallRef>,
    /// Identifiers in the declaration and body that are not part of a specific relation.
    pub loose: HashSet<String>,
    /// The package of the type when it is not the file's own (a type in an inline Rust
    /// `mod x { }`). `None` for the file's package.
    pub package: Option<String>,
    /// For methods added to a type declared in another file (a Rust `impl` block): the name of
    /// that type, looked up like any other name. Such a declaration makes no class of its own;
    /// its members, relations and calls go to that type. `None` for an ordinary type.
    pub target: Option<String>,
    /// The number of lines that belong to the type; 0 means the whole file (Java).
    pub lines: usize,
    /// A digest of the type's own text, which then stands for its content in place of the
    /// file's blob id: a Rust file holds many types, and a change to one should not mark the
    /// others `changed`. Empty for the file's blob (Java).
    pub digest: String,
    /// Names the type reads from outside the project, as written, for linking it to the
    /// libraries it uses: the crate roots a Rust type's code names (`serde_json`), the packages a
    /// TypeScript file imports (`vue`, `@vue-flow/core`). Java types are linked from their file's
    /// imports instead, so this stays empty for them.
    pub externals: BTreeSet<String>,
    /// The class's full name when it is not the package followed by `name`: a TypeScript type
    /// whose name another file of its folder also takes is named after its file. `None` for
    /// every other type.
    pub id: Option<String>,
}

/// What a language extractor learns from one file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedFile {
    /// Empty for the default package.
    pub package: String,
    pub imports: Vec<Import>,
    pub types: Vec<TypeDecl>,
    pub lines: usize,
    /// First sentence of the doc comment before the `package` statement (the one of a
    /// `package-info.java`), or of the inner doc comment of a Rust module. Empty when there is
    /// none.
    pub package_summary: String,
    pub language: Language,
    /// The routes a front-end router file declares.
    pub routes: Vec<Route>,
}

/// A route of a front-end router: a path and the component it shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Route {
    /// The full path, such as `/actions/:id`.
    pub path: String,
    /// The component, as a path joined with `::` (looked up like any resolved name).
    pub component: String,
}

/// What one build file (`pom.xml`, `Cargo.toml`) says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildFacts {
    /// The libraries it depends on, as `group:artifact`.
    pub libraries: Vec<String>,
    /// The project's own crates it declares: the name code uses for each, and its root package.
    pub crates: Vec<(String, String)>,
    /// Import aliases it declares (a `tsconfig.json`): a prefix such as `@/` and the folder it
    /// stands for, relative to the repository root.
    pub aliases: Vec<(String, String)>,
    /// The name code uses for each library, with the library (`group:artifact`): a Cargo
    /// dependency's key with `-` turned into `_` (`serde_json`), an npm package's name.
    pub code_names: Vec<(String, String)>,
}

/// What a reader finds in the body of one method, before it becomes the calls and references of
/// its declaration. The Rust and TypeScript readers fill one per body; each folds it into its
/// declaration its own way.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BodyFacts {
    /// Calls on other classes, in source order: the class, the method, and whether the call is
    /// made inside a loop. In Rust, also calls on the owner for methods not known in its file.
    pub calls: Vec<(String, String, bool)>,
    /// The owner's other methods it calls, and whether inside a loop. In source order.
    pub own: Vec<(String, bool)>,
    /// Types it builds: `new T(..)`, a struct literal `T { .. }`, a tuple constructor `T(..)`.
    pub creates: Vec<String>,
    /// Types it mentions in any other way.
    pub loose: Vec<String>,
    pub complexity: Complexity,
    /// The first HTTP request it sends (a front end).
    pub request: Option<Http>,
}

/// What is known about the whole project before its source files are read.
#[derive(Debug, Clone, Default)]
pub struct Project {
    /// Every file path at the commit, relative to the repository root.
    pub paths: BTreeSet<String>,
    /// The project's own crates (from the build files): name to root package.
    pub crates: BTreeMap<String, String>,
    /// Import aliases (from `tsconfig.json`): prefix and the folder it stands for.
    pub aliases: Vec<(String, String)>,
}

/// A reader for one programming language.
pub trait LanguageExtractor {
    /// Whether the file at `path` (relative to the repository root) is source code to read.
    fn is_source_file(&self, path: &str) -> bool;
    /// Whether the file at `path` is a build file that names libraries.
    fn is_build_file(&self, path: &str) -> bool;
    /// Reads one build file. An error skips the file with a warning.
    fn read_build_file(&self, path: &str, text: &str) -> Result<BuildFacts>;
    /// Reads one file. It cannot fail: unreadable code just yields fewer facts.
    fn parse(&self, path: &str, source: &str, project: &Project) -> ParsedFile;
    /// Learns what this reader needs to know about every source file before any of them is
    /// parsed, and keeps it: `sources` holds `(path, text)` of every source file. Nothing by
    /// default.
    fn index(&mut self, _sources: &[(String, String)], _project: &Project) {}
}
