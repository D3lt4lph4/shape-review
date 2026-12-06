//! The hand-written tables (`data/*.toml`) a graph is built with, where each is read from, and
//! the reading of a table file. Each table is built into the program as it was in `data/` when
//! the program was built, so that the program finds its tables from any folder; a file named
//! instead (the command line's `--roles`, `--class-roles`, `--member-kinds`, `--java-libraries`)
//! overrides it.

use crate::extract::assemble::roles::ClassRoles;
use crate::extract::Tables;
use crate::graph::library_roles::Roles;
use crate::model::Language;
use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};

/// A table built into the program: the file it was read from, and its text.
type BuiltIn = (&'static str, &'static str);

/// The library roles table built into the program.
const LIBRARY_ROLES: BuiltIn = (
    "data/library-roles.toml",
    include_str!("../../data/library-roles.toml"),
);

/// The member kinds table built into the program.
const MEMBER_KINDS: BuiltIn = (
    "data/member-kinds.toml",
    include_str!("../../data/member-kinds.toml"),
);

/// The Java libraries table built into the program.
const JAVA_LIBRARIES: BuiltIn = (
    "data/java-libraries.toml",
    include_str!("../../data/java-libraries.toml"),
);

/// The class roles table built into the program for `lang`.
fn class_roles_of(lang: Language) -> BuiltIn {
    match lang {
        Language::Java => (
            "data/class-roles.toml",
            include_str!("../../data/class-roles.toml"),
        ),
        Language::Rust => (
            "data/class-roles-rust.toml",
            include_str!("../../data/class-roles-rust.toml"),
        ),
        Language::TypeScript => (
            "data/class-roles-ts.toml",
            include_str!("../../data/class-roles-ts.toml"),
        ),
    }
}

/// Where each table is read from: the file named, else the copy built into the program. A named
/// file that is missing is an empty table.
#[derive(Debug, Clone, Default)]
pub struct TablePaths {
    /// The library roles table.
    pub roles: Option<PathBuf>,
    /// One class roles table for every language; left out, each language has its own.
    pub class_roles: Option<PathBuf>,
    /// The member kinds table.
    pub member_kinds: Option<PathBuf>,
    /// Which Maven library each Java import package comes from.
    pub java_libraries: Option<PathBuf>,
}

impl TablePaths {
    /// Loads the library roles and the tables for `langs`.
    pub fn load(&self, langs: &[Language]) -> Result<(Roles, Tables)> {
        let mut tables = Tables {
            member_kinds: load(
                self.member_kinds.as_deref(),
                MEMBER_KINDS,
                "member kinds table",
                "no method will be an `endpoint` and no field injected by annotation",
            )?,
            java_libraries: load(
                self.java_libraries.as_deref(),
                JAVA_LIBRARIES,
                "Java libraries table",
                "Java classes will not be linked to libraries",
            )?,
            ..Tables::default()
        };
        for &lang in langs {
            let roles: ClassRoles = load(
                self.class_roles.as_deref(),
                class_roles_of(lang),
                "class roles table",
                "every class `role` will be empty",
            )?;
            tables.class_roles.insert(lang, roles);
        }
        let roles = load(
            self.roles.as_deref(),
            LIBRARY_ROLES,
            "library roles table",
            "`overlaps` will be empty",
        )?;
        Ok((roles, tables))
    }
}

/// Reads a table from the file `path`, else from its copy built into the program.
fn load<T: DeserializeOwned + Default>(
    path: Option<&Path>,
    (name, text): BuiltIn,
    label: &str,
    effect: &str,
) -> Result<T> {
    match path {
        Some(path) => load_table(path, label, effect),
        None => toml::from_str(text).with_context(|| format!("invalid built-in {label} {name}")),
    }
}

/// Reads a TOML table. A missing file gives the empty table and a warning on stderr; a file that
/// exists but is broken is an error.
fn load_table<T: DeserializeOwned + Default>(path: &Path, label: &str, effect: &str) -> Result<T> {
    if !path.exists() {
        eprintln!("warning: {label} {} not found; {effect}", path.display());
        return Ok(T::default());
    }
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("could not read {}", path.display()))?;
    toml::from_str(&text).with_context(|| format!("invalid {label} {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::assemble::roles::MemberKinds;
    use crate::extract::java::libraries::JavaLibraries;

    fn missing<T: DeserializeOwned + Default>() -> T {
        load_table(Path::new("does/not/exist.toml"), "table", "nothing").expect("not an error")
    }

    #[test]
    fn a_missing_file_gives_an_empty_table() {
        assert_eq!(missing::<Roles>(), Roles::default());
        assert_eq!(missing::<ClassRoles>(), ClassRoles::default());
        assert_eq!(missing::<MemberKinds>(), MemberKinds::default());
        assert_eq!(missing::<JavaLibraries>(), JavaLibraries::default());
    }

    #[test]
    fn the_built_in_tables_are_read_from_any_folder_and_a_file_overrides_them() {
        let all = [Language::Java, Language::Rust, Language::TypeScript];
        let (roles, tables) = TablePaths::default().load(&all).expect("built-in tables");
        assert_ne!(roles, Roles::default());
        assert_ne!(tables.member_kinds, MemberKinds::default());
        assert_ne!(tables.java_libraries, JavaLibraries::default());
        for lang in all {
            assert_ne!(tables.class_roles[&lang], ClassRoles::default(), "{lang:?}");
        }
        // The same as the files of data/, which the tests run beside.
        let files = TablePaths {
            roles: Some("data/library-roles.toml".into()),
            class_roles: Some("data/class-roles-rust.toml".into()),
            member_kinds: Some("data/member-kinds.toml".into()),
            java_libraries: Some("data/java-libraries.toml".into()),
        };
        let (file_roles, file_tables) = files.load(&[Language::Rust]).expect("files");
        assert_eq!(file_roles, roles);
        assert_eq!(file_tables.member_kinds, tables.member_kinds);
        assert_eq!(file_tables.java_libraries, tables.java_libraries);
        assert_eq!(
            file_tables.class_roles[&Language::Rust],
            tables.class_roles[&Language::Rust]
        );
        // A file named instead is read, even an empty one.
        let none = TablePaths {
            class_roles: Some("does/not/exist.toml".into()),
            ..TablePaths::default()
        };
        let (_, empty) = none
            .load(&[Language::Java])
            .expect("a missing file is empty");
        assert_eq!(empty.class_roles[&Language::Java], ClassRoles::default());
    }
}
