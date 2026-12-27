//! A `.cfg` file: what TLC runs of a module.

use super::token::{tokenize, Token};

/// A name with the line it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ConfiguredName<'a> {
    pub name: &'a str,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Configuration<'a> {
    pub path: &'a str,
    /// The names under `INVARIANT`, `INVARIANTS`, `PROPERTY` and `PROPERTIES`.
    pub invariants: Vec<ConfiguredName<'a>>,
    /// The names under `SPECIFICATION` and `NEXT`: the definitions that say which steps are taken.
    pub steps: Vec<ConfiguredName<'a>>,
}

/// The sections of a `.cfg` file that say something of the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Invariants,
    Steps,
    Other,
}

fn section(token: &Token) -> Option<Section> {
    let section: Section = match token.name()? {
        "INVARIANT" | "INVARIANTS" | "PROPERTY" | "PROPERTIES" => Section::Invariants,
        "SPECIFICATION" | "NEXT" => Section::Steps,
        "INIT" | "CONSTANT" | "CONSTANTS" | "CONSTRAINT" | "CONSTRAINTS" | "ACTION_CONSTRAINT"
        | "ACTION_CONSTRAINTS" | "SYMMETRY" | "VIEW" | "CHECK_DEADLOCK" | "ALIAS"
        | "POSTCONDITION" => Section::Other,
        _ => return None,
    };
    Some(section)
}

impl<'a> Configuration<'a> {
    pub fn read(path: &'a str, text: &'a str) -> Configuration<'a> {
        let mut configuration: Configuration = Configuration {
            path,
            ..Configuration::default()
        };
        let mut current_section: Section = Section::Other;
        for token in tokenize(text).tokens {
            if let Some(new_section) = section(&token) {
                current_section = new_section;
                continue;
            }
            let Some(name) = token.name() else {
                continue;
            };
            let configured_name: ConfiguredName = ConfiguredName {
                name,
                line: token.line,
            };
            match current_section {
                Section::Invariants => configuration.invariants.push(configured_name),
                Section::Steps => configuration.steps.push(configured_name),
                Section::Other => {}
            }
        }
        configuration
    }

    /// The name of its file, without the folder and the extension.
    pub fn file_name(&self) -> &'a str {
        let file_name: &str = self.path.rsplit('/').next().unwrap_or(self.path);
        file_name.strip_suffix(".cfg").unwrap_or(file_name)
    }
}
