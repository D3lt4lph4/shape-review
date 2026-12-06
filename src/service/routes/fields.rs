//! The fields of the bodies that change the settings or start a sync, checked before anything
//! is done: no unknown field, the right type, and a value of the right form. The checks of the
//! settings themselves (`crate::hosting::settings`) are used where they exist; this adds what the
//! old Node server also refused (`mockups/serve.mjs`), so that the service refuses at least as
//! much.

use crate::hosting::settings::source::{check_host, check_project};
use crate::hosting::settings::{
    check_branch, check_name, check_variable, simple_branch, PlatformKind,
};
use crate::model::Language;
use crate::review::manage::Clearable;
use serde_json::{Map, Value};

/// A JSON body, already known to be an object.
pub type Body = Map<String, Value>;

/// The longest source accepted, in bytes.
pub const SOURCE_LIMIT: usize = 2048;

/// The most repository names a sync may be given.
pub const NAMES_LIMIT: usize = 64;

/// Refuses a body with a field not in `known`.
pub fn only(body: &Body, known: &[&str]) -> Result<(), String> {
    match body.keys().find(|k| !known.contains(&k.as_str())) {
        Some(extra) => Err(format!("unknown field: {}", printable(extra))),
        None => Ok(()),
    }
}

/// A field name as it may be repeated in a refusal: without control characters, not too long.
fn printable(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(64).collect()
}

/// The text of the field `key`, checked by `check`. Left out, `null` or empty is `None`, or
/// refused with `<key> is needed` when `required`.
pub fn text(
    body: &Body,
    key: &str,
    required: bool,
    check: fn(&str) -> Result<(), String>,
) -> Result<Option<String>, String> {
    match body.get(key) {
        None | Some(Value::Null) => absent(key, required),
        Some(Value::String(s)) if s.is_empty() => absent(key, required),
        Some(Value::String(s)) => {
            if s.chars().any(char::is_control) {
                return Err(format!("{key} holds control characters"));
            }
            check(s)?;
            Ok(Some(s.clone()))
        }
        Some(_) => Err(format!("{key} must be text")),
    }
}

fn absent(key: &str, required: bool) -> Result<Option<String>, String> {
    if required {
        Err(format!("{key} is needed"))
    } else {
        Ok(None)
    }
}

/// The boolean field `key`; left out or `null` is `None`.
pub fn flag(body: &Body, key: &str) -> Result<Option<bool>, String> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(format!("{key} is true or false")),
    }
}

/// A repository or platform name: [`check_name`] (1 to 64 lower-case letters, digits, `-` and
/// `_`, starting with a letter or digit, and not a Windows device name such as `con` or `com1`).
pub fn name(value: &str) -> Result<(), String> {
    check_name(value).map_err(|e| e.to_string())
}

/// A source as the old server took it: a `ssh://` or `https://` URL, `user@host:path`, or the
/// absolute path of a folder (`C:\...`, `\\server\...`, `/...`); at most [`SOURCE_LIMIT`] bytes,
/// not starting with `-`. A relative path is refused: it would depend on the service's folder.
/// The settings check it again when it is saved.
pub fn source(value: &str) -> Result<(), String> {
    let refused = || {
        Err(
            "a source is ssh://..., https://..., user@host:path or the absolute path of a folder"
                .to_string(),
        )
    };
    if value.len() > SOURCE_LIMIT || value.starts_with('-') {
        return refused();
    }
    let after = |prefix: &str| value.strip_prefix(prefix).map(|r| r.chars().next());
    let url = [after("ssh://"), after("https://")]
        .into_iter()
        .flatten()
        .any(|next| next.is_some_and(|c| c != '/'));
    let b = value.as_bytes();
    let drive =
        b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/');
    let share = value.starts_with("\\\\") && b.get(2).is_some_and(|c| *c != b'\\');
    let root = value.starts_with('/') && b.get(1).is_some_and(|c| *c != b'/');
    if url || drive || share || root || scp(value) {
        Ok(())
    } else {
        refused()
    }
}

/// `user@host:path`: a user of letters, digits, `.`, `_` and `-`, a host of letters, digits,
/// `.` and `-`, and a path that does not start with `:`.
fn scp(value: &str) -> bool {
    let Some((user, rest)) = value.split_once('@') else {
        return false;
    };
    let Some((host, path)) = rest.split_once(':') else {
        return false;
    };
    let user_ok = !user.is_empty()
        && user
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    let host_ok = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'));
    user_ok && host_ok && path.chars().next().is_some_and(|c| c != ':')
}

/// A project path: [`check_project`] (`owner/name` or `group/.../name`).
pub fn project(value: &str) -> Result<(), String> {
    check_project(value).map_err(|e| e.to_string())
}

/// A target branch: [`simple_branch`] (at most 255 characters, starting with a letter, a digit
/// or `_`, made of letters, digits, `.`, `_`, `/` and `-`, without `//`); then [`check_branch`]
/// (no `..`, no ending `/`, `.` or `.lock`, ...).
pub fn target(value: &str) -> Result<(), String> {
    if !simple_branch(value) {
        return Err("a target is a branch name".to_string());
    }
    check_branch(value).map_err(|e| e.to_string())
}

/// A language the tool reads: `java`, `rust` or `typescript`.
pub fn lang(value: &str) -> Result<(), String> {
    match Language::from_name(value) {
        Some(_) => Ok(()),
        None => Err("a language is java, rust or typescript".to_string()),
    }
}

/// A kind of platform: `github`, `gitlab` or `git`.
pub fn kind(value: &str) -> Result<(), String> {
    match PlatformKind::from_name(value) {
        Some(_) => Ok(()),
        None => Err("a kind is github, gitlab or git".to_string()),
    }
}

/// A host with an optional port: a name of at most 253 letters, digits, `.` and `-` starting with
/// a letter or digit ([`check_host`]), then `:` and 1 to 5 digits that make a port.
pub fn host(value: &str) -> Result<(), String> {
    let (name, port) = match value.split_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (value, None),
    };
    let name_ok = name.len() <= 253
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && check_host(name).is_ok();
    let port_ok = port.is_none_or(|p| {
        (1..=5).contains(&p.len())
            && p.chars().all(|c| c.is_ascii_digit())
            && p.parse::<u16>().is_ok()
    });
    if name_ok && port_ok {
        Ok(())
    } else {
        Err("a host is a name, with a :port if needed".to_string())
    }
}

/// The name of the environment variable holding a token: [`check_variable`]. Never the token.
pub fn token_env(value: &str) -> Result<(), String> {
    check_variable(value).map_err(|e| e.to_string())
}

/// The fields to put back to their default: a list of `platform`, `project`, `target`, `lang`.
pub fn clear(body: &Body) -> Result<Vec<Clearable>, String> {
    let refused = || "clear lists platform, project, target or lang".to_string();
    let items = match body.get("clear") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(items)) => items,
        Some(_) => return Err(refused()),
    };
    let mut cleared = Vec::new();
    for item in items {
        let field = item
            .as_str()
            .and_then(Clearable::from_name)
            .ok_or_else(refused)?;
        if !cleared.contains(&field) {
            cleared.push(field);
        }
    }
    Ok(cleared)
}

/// The repository names of a sync: a list of at most [`NAMES_LIMIT`] valid names; left out or
/// `null` is every enabled repository.
pub fn names(body: &Body) -> Result<Vec<String>, String> {
    let refused = || "names is a list of repository names".to_string();
    let items = match body.get("names") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(items)) if items.len() <= NAMES_LIMIT => items,
        Some(_) => return Err(refused()),
    };
    items
        .iter()
        .map(|item| {
            let text = item.as_str().ok_or_else(refused)?;
            name(text)?;
            Ok(text.to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn body(value: Value) -> Body {
        match value {
            Value::Object(object) => object,
            _ => panic!("an object"),
        }
    }

    #[test]
    fn unknown_fields_and_types() {
        let b = body(json!({ "name": "a", "evil": 1 }));
        assert_eq!(only(&b, &["name"]).unwrap_err(), "unknown field: evil");
        assert!(only(&b, &["name", "evil"]).is_ok());
        let b = body(json!({ "name": 3, "flag": "true", "empty": "", "nothing": null }));
        assert_eq!(
            text(&b, "name", true, name).unwrap_err(),
            "name must be text"
        );
        assert_eq!(flag(&b, "flag").unwrap_err(), "flag is true or false");
        assert_eq!(text(&b, "empty", false, name).unwrap(), None);
        assert_eq!(
            text(&b, "empty", true, name).unwrap_err(),
            "empty is needed"
        );
        assert_eq!(text(&b, "nothing", false, name).unwrap(), None);
        assert_eq!(
            text(&b, "missing", true, name).unwrap_err(),
            "missing is needed"
        );
        assert_eq!(flag(&b, "nothing").unwrap(), None);
        let b = body(json!({ "target": "main\u{7}", "source": "/x\ny" }));
        assert_eq!(
            text(&b, "target", false, target).unwrap_err(),
            "target holds control characters"
        );
        assert_eq!(
            text(&b, "source", false, source).unwrap_err(),
            "source holds control characters"
        );
    }

    /// Each value against its check: accepted or not.
    fn table(check: fn(&str) -> Result<(), String>, good: &[&str], bad: &[&str]) {
        for value in good {
            assert!(check(value).is_ok(), "{value:?} should pass");
        }
        for value in bad {
            assert!(check(value).is_err(), "{value:?} should be refused");
        }
    }

    #[test]
    fn repository_names() {
        let longest = "a".repeat(64);
        let too_long = "a".repeat(65);
        table(
            name,
            &[
                "a", "repo-1", "my_repo", "0x", &longest, "com", "console", "com10",
            ],
            &[
                "", "A", "Repo", "-a", "_a", "a.b", "a b", "a/b", "..", "é", &too_long, "con",
                "nul", "prn", "aux", "com1", "com9", "lpt1", "lpt0",
            ],
        );
    }

    #[test]
    fn sources() {
        let long = format!("https://example.com/{}", "a".repeat(SOURCE_LIMIT));
        table(
            source,
            &[
                "https://example.com/o/r.git",
                "ssh://git@example.com:22/o/r.git",
                "git@github.com:o/r.git",
                "C:\\git\\r",
                "c:/git/r",
                "\\\\server\\share\\r",
                "/home/ann/r",
            ],
            &[
                "-uhelp",
                "--upload-pack=x",
                "https:///x",
                "ssh:///x",
                "HTTPS://example.com/x",
                "http://example.com/x",
                "file:///etc",
                "ext::sh -c x",
                "relative/path",
                ".",
                "..",
                "//server/x",
                "\\\\\\x",
                "git@github.com::x",
                "@github.com:x",
                "git@:x",
                "C:",
                &long,
            ],
        );
    }

    #[test]
    fn targets() {
        let longest = "a".repeat(255);
        let too_long = "a".repeat(256);
        table(
            target,
            &["main", "release/1.2", "_x", "feat/a-b_c", &longest],
            &[
                "", "-x", "--orphan", ".x", "/x", "a..b", "a//b", "a/", "a.lock", "a.", "a b",
                "a~1", "a^", "a:b", "a?", "a*", "a[", "a\\b", "a@{1}", "é", &too_long,
            ],
        );
    }

    #[test]
    fn projects_languages_kinds_hosts_and_variables() {
        table(
            project,
            &["o/r", "group/sub/r", "a_b/c.d-e", "_o/r"],
            &["", "r", "/r", "o/", "o//r", ".o/r", "o/-r", "o/r b", "o/r?"],
        );
        table(
            lang,
            &["java", "rust", "typescript"],
            &["", "Rust", "ts", "go"],
        );
        table(
            kind,
            &["github", "gitlab", "git"],
            &["", "GitHub", "bitbucket"],
        );
        table(
            host,
            &[
                "github.com",
                "gitlab.example.com:8443",
                "a",
                "h:1",
                "h:65535",
            ],
            &[
                "",
                ".x",
                "-x",
                "x:",
                ":80",
                "x:123456",
                "x:65536",
                "x:8a",
                "x:1:2",
                "a b",
                "a/b",
                "a_b",
                &"a".repeat(254),
            ],
        );
        table(
            token_env,
            &["GITHUB_TOKEN", "_x", "a1", &"A".repeat(128)],
            &["", "1A", "A-B", "ghp_not a name", "A$", &"A".repeat(129)],
        );
    }

    #[test]
    fn clear_and_names() {
        let ok = body(json!({ "clear": ["lang", "target", "lang"] }));
        assert_eq!(clear(&ok).unwrap(), [Clearable::Lang, Clearable::Target]);
        assert!(clear(&body(json!({}))).unwrap().is_empty());
        for bad in [json!("lang"), json!(["source"]), json!([1]), json!({})] {
            assert_eq!(
                clear(&body(json!({ "clear": bad }))).unwrap_err(),
                "clear lists platform, project, target or lang"
            );
        }
        assert_eq!(
            super::names(&body(json!({ "names": ["a", "b"] }))).unwrap(),
            ["a", "b"]
        );
        assert!(super::names(&body(json!({ "names": null })))
            .unwrap()
            .is_empty());
        let many: Vec<String> = (0..65).map(|i| format!("r{i}")).collect();
        for bad in [json!("a"), json!([1]), json!(many), json!({})] {
            assert_eq!(
                super::names(&body(json!({ "names": bad }))).unwrap_err(),
                "names is a list of repository names"
            );
        }
        assert!(super::names(&body(json!({ "names": ["Bad"] }))).is_err());
        assert!(super::names(&body(json!({ "names": ["con"] }))).is_err());
    }
}
