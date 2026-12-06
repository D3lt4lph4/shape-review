//! The languages the program reads.

/// The programming language of a project, written in the graph file as `java`, `rust` or
/// `typescript`.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Java,
    Rust,
    /// TypeScript, in `.ts` files and in the `<script>` of Vue single-file components.
    TypeScript,
}

impl Language {
    /// Every language, in the order their trees are listed in a graph.
    pub const ALL: [Language; 3] = [Language::Java, Language::Rust, Language::TypeScript];

    /// The language called `name` (`java`, `rust`, `typescript`).
    pub fn from_name(name: &str) -> Option<Language> {
        Language::ALL.into_iter().find(|lang| lang.name() == name)
    }

    /// What separates a type from its member when the language names one: `Type::method` in
    /// Rust, `Type.method` elsewhere.
    pub fn member_separator(self) -> &'static str {
        match self {
            Language::Rust => "::",
            Language::Java | Language::TypeScript => ".",
        }
    }

    /// Where the source files of the language start inside a project, as a path with its
    /// closing slash.
    pub fn source_root(self) -> &'static str {
        match self {
            Language::Java => "src/main/java/",
            Language::Rust | Language::TypeScript => "src/",
        }
    }

    /// The table of class roles read for the language when none is named.
    pub fn default_roles_file(self) -> &'static str {
        match self {
            Language::Java => "data/class-roles.toml",
            Language::Rust => "data/class-roles-rust.toml",
            Language::TypeScript => "data/class-roles-ts.toml",
        }
    }

    /// The lower-case name, as typed on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Language::Java => "java",
            Language::Rust => "rust",
            Language::TypeScript => "typescript",
        }
    }
}
