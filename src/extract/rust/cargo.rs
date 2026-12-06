//! Reads what a Rust `Cargo.toml` says: the crates it depends on, and the name of the crate it
//! declares.

use crate::extract::contract::BuildFacts;
use anyhow::{Context, Result};
use toml::Table;

/// Reads the `Cargo.toml` at `path` (relative to the repository root).
///
/// Libraries come from `[dependencies]`, `[build-dependencies]` and their
/// `[target.'cfg(...)'.dependencies]` forms, but not from `[dev-dependencies]`, which only tests
/// use. Each is written `source:name`, where the source is `crates.io`, `git` or `path` and the
/// name is the crate's real name (its `package = "..."` when it is renamed).
///
/// The declared crate is the `[lib]` name, or else the `[package]` name with `-` turned into
/// `_`: the name other crates write in their paths. Its root package is `crate` for a
/// `Cargo.toml` at the repository root (see [`root_package`]).
pub fn read(path: &str, text: &str) -> Result<BuildFacts> {
    let table: Table = text.parse().context("the Cargo.toml is not valid TOML")?;
    let mut found = Vec::new();
    for section in ["dependencies", "build-dependencies"] {
        found.extend(dependencies(table.get(section)));
        if let Some(targets) = table.get("target").and_then(|t| t.as_table()) {
            for target in targets.values() {
                found.extend(dependencies(target.get(section)));
            }
        }
    }
    let libraries = found.iter().map(|(_, library)| library.clone()).collect();
    let code_names = found;
    let dir = path.strip_suffix("Cargo.toml").unwrap_or("");
    let lib_name = table
        .get("lib")
        .and_then(|lib| lib.get("name"))
        .and_then(|name| name.as_str());
    let package_name = table
        .get("package")
        .and_then(|package| package.get("name"))
        .and_then(|name| name.as_str());
    let crates = lib_name
        .or(package_name)
        .map(|name| (name.replace('-', "_"), root_package(dir)))
        .into_iter()
        .collect();
    Ok(BuildFacts {
        libraries,
        crates,
        aliases: Vec::new(),
        code_names,
    })
}

/// The root package of the crate whose `Cargo.toml` sits in the folder `dir` (empty or ending in
/// `/`): `crate` at the repository root, else the folder path with `.` between the parts, such as
/// `tools.gen` for `tools/gen/`.
pub fn root_package(dir: &str) -> String {
    let parts: Vec<String> = dir
        .split('/')
        .filter(|part| !part.is_empty())
        .map(|part| part.replace(['.', '-'], "_"))
        .collect();
    if parts.is_empty() {
        "crate".to_string()
    } else {
        parts.join(".")
    }
}

/// For each entry of a dependencies table: the name code uses for it (the key, `-` turned into
/// `_`) and the library, `source:name`.
fn dependencies(section: Option<&toml::Value>) -> Vec<(String, String)> {
    let Some(table) = section.and_then(|s| s.as_table()) else {
        return Vec::new();
    };
    table
        .iter()
        .map(|(key, spec)| {
            let detail = spec.as_table();
            let field = |name: &str| detail.and_then(|d| d.get(name));
            let name = field("package").and_then(|p| p.as_str()).unwrap_or(key);
            let source = if field("git").is_some() {
                "git"
            } else if field("path").is_some() {
                "path"
            } else {
                "crates.io"
            };
            (key.replace('-', "_"), format!("{source}:{name}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARGO: &str = r#"
[package]
name = "my-tool"
version = "0.1.0"

[dependencies]
anyhow = "1"
serde = { version = "1", features = ["derive"] }
local = { path = "../local" }
renamed = { package = "real-name", version = "2" }
fork = { git = "https://example.com/fork" }

[dependencies.tabled]
version = "0.1"

[dev-dependencies]
pretty_assertions = "1"

[build-dependencies]
cc = "1"

[target.'cfg(windows)'.dependencies]
winapi = "0.3"
"#;

    #[test]
    fn libraries_come_from_every_dependency_table_but_dev() {
        let facts = read("Cargo.toml", CARGO).expect("valid");
        assert_eq!(
            facts.libraries,
            [
                "crates.io:anyhow",
                "git:fork",
                "path:local",
                "crates.io:real-name",
                "crates.io:serde",
                "crates.io:tabled",
                "crates.io:winapi",
                "crates.io:cc",
            ]
        );
        assert_eq!(facts.crates, [("my_tool".to_string(), "crate".to_string())]);
        // Code names a renamed dependency by its key.
        assert!(facts
            .code_names
            .contains(&("renamed".to_string(), "crates.io:real-name".to_string())));
    }

    #[test]
    fn a_lib_name_wins_and_member_crates_get_their_folder_as_root() {
        let text = "[package]\nname = \"x\"\n[lib]\nname = \"core_lib\"\n";
        let facts = read("tools/gen/Cargo.toml", text).expect("valid");
        assert_eq!(
            facts.crates,
            [("core_lib".to_string(), "tools.gen".to_string())]
        );
        assert!(facts.libraries.is_empty());
    }

    #[test]
    fn a_workspace_without_a_package_declares_no_crate() {
        let facts = read("Cargo.toml", "[workspace]\nmembers = [\"a\"]\n").expect("valid");
        assert!(facts.crates.is_empty());
    }

    // ----- characterization: the pieces of the `path:` rule of `read_language` -----
    //
    // `read_language` drops a `path:` library whose name, `-` turned into `_`, is a crate the
    // build files declare. It needs a git repository, so these tests pin what it is fed.

    #[test]
    fn a_path_dependency_is_written_with_its_real_name() {
        let text = "[package]\nname = \"tiny-app\"\n[dependencies]\ntiny-core = { path = \"../core\" }\nrenamed = { path = \"../x\", package = \"real-x\" }\nboth = { path = \"../y\", git = \"https://example.com/y\" }\n";
        let facts = read("app/Cargo.toml", text).expect("valid");
        // `-` is kept in the library; the git source wins over the path.
        assert_eq!(
            facts.libraries,
            ["git:both", "path:real-x", "path:tiny-core"]
        );
        assert!(facts
            .code_names
            .contains(&("tiny_core".to_string(), "path:tiny-core".to_string())));
        assert_eq!(facts.crates, [("tiny_app".to_string(), "app".to_string())]);
    }

    #[test]
    fn a_member_crate_is_declared_under_the_name_the_path_rule_looks_up() {
        let member = read(
            "core/Cargo.toml",
            "[package]\nname = \"tiny-core\"\nversion = \"0.1.0\"\n",
        )
        .expect("valid");
        let app = read(
            "app/Cargo.toml",
            "[package]\nname = \"tiny-app\"\n[dependencies]\ntiny-core = { path = \"../core\" }\nother = { path = \"../other\" }\n",
        )
        .expect("valid");
        let crates: std::collections::BTreeMap<String, String> =
            member.crates.into_iter().collect();
        assert_eq!(crates["tiny_core"], "core");
        // The same lookup `read_language` makes: the first is a member, the second a library.
        let member_of = |library: &str| {
            library
                .strip_prefix("path:")
                .is_some_and(|name| crates.contains_key(&name.replace('-', "_")))
        };
        let kept: Vec<&String> = app.libraries.iter().filter(|l| !member_of(l)).collect();
        assert_eq!(kept, ["path:other"]);
    }

    #[test]
    fn broken_toml_is_an_error() {
        assert!(read("Cargo.toml", "[package\nname=").is_err());
    }
}
