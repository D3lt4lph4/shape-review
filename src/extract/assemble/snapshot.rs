//! What the assembly makes: the classes of one commit, the links between them, and the parsed
//! files they come from.

use crate::extract::contract::{Language, MethodDecl, ParsedFile};
use crate::extract::functional_model::StatedModel;
use crate::model::{ClassType, Field, Relation};
use std::collections::{BTreeMap, BTreeSet};

/// A method called on a target class, and which methods of the calling class call it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallTarget {
    pub method: String,
    pub from: Vec<String>,
    /// The methods of `from` that make the call at least once inside a loop body.
    pub in_loop: Vec<String>,
}

/// Why one class links to another: the relations, and the methods it calls on it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LinkInfo {
    pub relations: BTreeSet<Relation>,
    /// The called methods, each once, in order of first appearance in the source.
    pub calls: Vec<CallTarget>,
}

/// A parsed file together with where it came from.
#[derive(Debug, Clone)]
pub struct Unit {
    pub path: String,
    /// The blob id of the file's content; equal blobs mean equal content.
    pub blob: String,
    pub parsed: ParsedFile,
}

/// A class as the rest of the program needs it: no code, only facts.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClassInfo {
    pub fqn: String,
    pub name: String,
    pub package: String,
    pub file: String,
    pub blob: String,
    pub lines: usize,
    pub kind: ClassType,
    pub is_abstract: bool,
    pub annotations: Vec<String>,
    pub role: String,
    pub summary: String,
    pub fields: Vec<Field>,
    pub methods: Vec<MethodDecl>,
    pub language: Language,
}

/// Everything known about the code at one commit.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    /// Keyed by fully qualified name. A `BTreeMap` keeps the output in a stable order.
    pub classes: BTreeMap<String, ClassInfo>,
    /// `groupId:artifactId` of every dependency in the pom files.
    pub libraries: BTreeSet<String>,
    /// Package name to the summary from its `package-info.java` (only non-empty ones).
    pub package_summaries: BTreeMap<String, String>,
    /// `(from, to)` pairs of fully qualified class names, with the reasons for each link.
    pub links: BTreeMap<(String, String), LinkInfo>,
    /// The names each class reads from outside the project, as written (see
    /// [`TypeDecl::externals`](crate::extract::contract::TypeDecl::externals); for Java, its file's imports), before they are matched with
    /// libraries.
    pub externals: BTreeMap<String, BTreeSet<String>>,
    /// `(class, library)` pairs: the fully qualified name of a class and the `group:artifact` of
    /// a library it uses (see [`libraries`](super::libraries)).
    pub uses: BTreeSet<(String, String)>,
    /// The functional model the repository states, if it states one.
    pub stated_model: StatedModel,
}
