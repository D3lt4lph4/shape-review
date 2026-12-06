//! Which Maven library a Java import comes from: the hand-written table of
//! `data/java-libraries.toml`. A Maven artifact does not say which packages it holds, so the
//! build files alone cannot tell.

use anyhow::Result;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// The table of `data/java-libraries.toml`: Java package prefixes to the Maven libraries that
/// bring them, most direct first.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct JavaLibraries {
    #[serde(default)]
    pub(super) prefixes: BTreeMap<String, Vec<String>>,
}

impl JavaLibraries {
    /// Reads the table from TOML text.
    pub fn parse(text: &str) -> Result<JavaLibraries> {
        Ok(toml::from_str(text)?)
    }

    /// The library an import comes from: the longest prefix of the table that the import's path
    /// starts with (on a `.` boundary), then the first of its libraries that is `present`.
    pub fn library_for<'a>(&'a self, import: &str, present: &BTreeSet<String>) -> Option<&'a str> {
        let matches = |prefix: &str| {
            import == prefix
                || import
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with('.'))
        };
        let (_, candidates) = self
            .prefixes
            .iter()
            .filter(|(prefix, _)| matches(prefix))
            .max_by_key(|(prefix, _)| prefix.len())?;
        candidates
            .iter()
            .find(|c| present.contains(*c))
            .map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = r#"
[prefixes]
"org.springframework.web" = ["org.springframework:spring-web", "org.springframework.boot:spring-boot-starter-web"]
"org.springframework.web.servlet" = ["org.springframework:spring-webmvc"]
"lombok" = ["org.projectlombok:lombok"]
"#;

    fn present(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn the_longest_prefix_and_the_first_present_library_win() {
        let table = JavaLibraries::parse(TABLE).expect("valid");
        let libs = present(&[
            "org.springframework.boot:spring-boot-starter-web",
            "org.projectlombok:lombok",
        ]);
        assert_eq!(
            table.library_for("org.springframework.web.bind.annotation.GetMapping", &libs),
            Some("org.springframework.boot:spring-boot-starter-web")
        );
        // A longer prefix whose libraries are all missing links nothing, rather than falling
        // back to a shorter one.
        assert_eq!(
            table.library_for("org.springframework.web.servlet.View", &libs),
            None
        );
        assert_eq!(
            table.library_for("lombok", &libs),
            Some("org.projectlombok:lombok")
        );
        assert_eq!(table.library_for("lombokx.Thing", &libs), None);
        assert_eq!(table.library_for("com.other.Thing", &libs), None);
    }
}
