//! Reads the build files of a front end: the libraries of a `package.json`, and the import
//! aliases of a `tsconfig.json` (which may hold comments and trailing commas).

use crate::extract::contract::BuildFacts;
use anyhow::{Context, Result};
use serde_json::Value;

/// The libraries of a `package.json`: its `dependencies` and `optionalDependencies`, as
/// `npm:<name>` (`npm:vue`, `npm:@vue-flow/core`). `devDependencies` are left out, as Cargo's
/// `[dev-dependencies]` are: they build and test the code, they are not part of it.
pub fn read_package(text: &str) -> Result<BuildFacts> {
    let json: Value = serde_json::from_str(text).context("the package.json is not valid JSON")?;
    let mut libraries = Vec::new();
    let mut code_names = Vec::new();
    for section in ["dependencies", "optionalDependencies"] {
        if let Some(deps) = json.get(section).and_then(Value::as_object) {
            libraries.extend(deps.keys().map(|name| format!("npm:{name}")));
            code_names.extend(
                deps.keys()
                    .map(|name| (name.clone(), format!("npm:{name}"))),
            );
        }
    }
    Ok(BuildFacts {
        libraries,
        code_names,
        ..BuildFacts::default()
    })
}

/// The import aliases of the `tsconfig.json` at `path`: each `compilerOptions.paths` entry of
/// the form `"@/*": ["src/*"]`, relative to `baseUrl`. An alias is written as the folder of the
/// `tsconfig.json`, a tab, and the prefix (`frontend/\t@/`), with the folder it stands for
/// (`frontend/src/`), so that it only applies to the files of that front end.
pub fn read_tsconfig(path: &str, text: &str) -> Result<BuildFacts> {
    let json: Value =
        serde_json::from_str(&strip_jsonc(text)).context("the tsconfig.json is not valid JSON")?;
    let dir = path.strip_suffix("tsconfig.json").unwrap_or("");
    let options = json.get("compilerOptions");
    let base = options
        .and_then(|o| o.get("baseUrl"))
        .and_then(Value::as_str)
        .unwrap_or(".");
    let mut aliases = Vec::new();
    if let Some(paths) = options
        .and_then(|o| o.get("paths"))
        .and_then(Value::as_object)
    {
        for (pattern, targets) in paths {
            let (Some(prefix), Some(target)) = (
                pattern.strip_suffix('*'),
                targets
                    .as_array()
                    .and_then(|t| t.first())
                    .and_then(Value::as_str)
                    .and_then(|t| t.strip_suffix('*')),
            ) else {
                continue;
            };
            let folder = resolve_dots_keeping_slash(&format!("{dir}{base}/{target}"));
            aliases.push((format!("{dir}\t{prefix}"), folder));
        }
    }
    Ok(BuildFacts {
        aliases,
        ..BuildFacts::default()
    })
}

/// A path with `.` and `..` resolved, keeping a trailing `/`.
fn resolve_dots_keeping_slash(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    let joined = parts.join("/");
    if path.ends_with('/') && !joined.is_empty() {
        joined + "/"
    } else {
        joined
    }
}

/// JSON with comments (`//`, `/* */`) and trailing commas turned into plain JSON.
pub fn strip_jsonc(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let start = i;
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(bytes.len());
                out.push_str(&text[start..i]);
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i < bytes.len() && !text[i..].starts_with("*/") {
                    i += 1;
                }
                i += 2;
            }
            b',' => {
                let rest = text[i + 1..].trim_start();
                if !(rest.starts_with('}') || rest.starts_with(']')) {
                    out.push(',');
                }
                i += 1;
            }
            _ => {
                let len = text[i..].chars().next().map_or(1, char::len_utf8);
                out.push_str(&text[i..i + len]);
                i += len;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_json_lists_dependencies_but_not_dev_dependencies() {
        let facts = read_package(
            r#"{ "name": "x", "dependencies": { "vue": "^3", "@vue-flow/core": "^1" }, "devDependencies": { "vite": "^5" } }"#,
        )
        .expect("valid");
        assert_eq!(facts.libraries, ["npm:@vue-flow/core", "npm:vue"]);
    }

    #[test]
    fn a_package_json_library_never_has_a_path_source() {
        // Even a `file:` or `link:` dependency is written `npm:<name>`, so the `path:` rule of
        // `read_language` sees no npm library.
        let facts = read_package(
            r#"{ "dependencies": { "local": "file:../local", "linked": "link:../l", "vue": "^3" }, "optionalDependencies": { "opt": "^1" } }"#,
        )
        .expect("valid");
        assert_eq!(
            facts.libraries,
            ["npm:linked", "npm:local", "npm:vue", "npm:opt"]
        );
        assert!(facts.libraries.iter().all(|l| !l.starts_with("path:")));
        assert!(facts.crates.is_empty());
    }

    #[test]
    fn tsconfig_aliases_with_comments_and_trailing_commas() {
        let text = "{\n  // comment\n  \"compilerOptions\": {\n    /* Paths */\n    \"baseUrl\": \".\",\n    \"paths\": { \"@/*\": [\"src/*\"], \"~lib/*\": [\"../shared/*\"], },\n  },\n}";
        let facts = read_tsconfig("frontend/tsconfig.json", text).expect("valid");
        assert_eq!(
            facts.aliases,
            [
                ("frontend/\t@/".to_string(), "frontend/src/".to_string()),
                ("frontend/\t~lib/".to_string(), "shared/".to_string()),
            ]
        );
        assert_eq!(
            strip_jsonc(r#"{"a": "//x", "b": [1,],}"#),
            r#"{"a": "//x", "b": [1]}"#
        );
    }
}
