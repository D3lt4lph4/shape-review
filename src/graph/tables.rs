//! The hand-written tables (`data/*.toml`) a graph is built with, where each is read from, and
//! the reading of a table file.

use crate::extract::assemble::roles::ClassRoles;
use crate::extract::Tables;
use crate::graph::library_roles::Roles;
use crate::model::Language;
use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};

/// Where each table is read from; a missing file is an empty table.
#[derive(Debug, Clone)]
pub struct TablePaths {
    /// The library roles table.
    pub roles: PathBuf,
    /// One class roles table for every language; left out, each language has its own.
    pub class_roles: Option<PathBuf>,
    /// The member kinds table.
    pub member_kinds: PathBuf,
    /// Which Maven library each Java import package comes from.
    pub java_libraries: PathBuf,
}

impl Default for TablePaths {
    fn default() -> Self {
        TablePaths {
            roles: PathBuf::from("data/library-roles.toml"),
            class_roles: None,
            member_kinds: PathBuf::from("data/member-kinds.toml"),
            java_libraries: PathBuf::from("data/java-libraries.toml"),
        }
    }
}

impl TablePaths {
    /// Loads the library roles and the tables for `langs`.
    pub fn load(&self, langs: &[Language]) -> Result<(Roles, Tables)> {
        let mut tables = Tables {
            member_kinds: load_table(
                &self.member_kinds,
                "member kinds table",
                "no method will be an `endpoint` and no field injected by annotation",
            )?,
            java_libraries: load_table(
                &self.java_libraries,
                "Java libraries table",
                "Java classes will not be linked to libraries",
            )?,
            ..Tables::default()
        };
        for &lang in langs {
            let path = self
                .class_roles
                .clone()
                .unwrap_or_else(|| PathBuf::from(lang.default_roles_file()));
            let roles: ClassRoles = load_table(
                &path,
                "class roles table",
                "every class `role` will be empty",
            )?;
            tables.class_roles.insert(lang, roles);
        }
        let roles = load_table(
            &self.roles,
            "library roles table",
            "`overlaps` will be empty",
        )?;
        Ok((roles, tables))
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
}
