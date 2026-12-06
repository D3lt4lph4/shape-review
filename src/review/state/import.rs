//! The one-time import of the files the settings, the sync results, the sign-in state and the
//! reader's marks were kept in before the database: `<home>/shape.toml`,
//! `<home>/viewer/data/repos.json`, `<home>/auth.json`, and `review.json` and
//! `review.<account>.json` in the data folder of each repository.
//!
//! When a program that uses the database starts (`shape serve`, `shape platform ...`,
//! `shape repo ...`, `shape sync`), the database holds no platform and no repository, and
//! `shape.toml` exists, the files are read and written into the database in one transaction,
//! under the settings lock so that two programs starting together import once; then they are
//! renamed with `.imported` at the end. Once the database holds settings the files are left alone.
//!
//! An invalid `shape.toml` or `repos.json` stops the import. An `auth.json` or a review file that
//! cannot be read was ignored with a warning before, so it does not stop it: it is left out and
//! not renamed, and the line shown about the import names it.
//!
//! The file of an account is named after the account's id when it is a plain name, else after
//! the SHA-256 of the id ([`account_key`]). The ids of the accounts of `auth.json` give back the
//! id behind such a hash; a hash of an account it does not list is kept as the id, which no
//! account then reads.
//!
//! `auth.json` holds no secret: the client secret only ever came from the environment.
//!
//! A platform of the old file may name a `token_env`, the environment variable its token was read
//! from. It is not imported and the variable is never read: the line shown about the import names
//! those platforms, whose token must be set again (`crate::review::state::tokens`).

use crate::hosting::db::Db;
use crate::hosting::settings::{Settings, SETTINGS_FILE};
use crate::review::state::accounts::{self, Account};
use crate::review::state::{marks, settings};
use crate::review::sync::{data_dir, repos_file};
use anyhow::Result;
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// The end added to the name of an imported file.
pub const IMPORTED: &str = ".imported";

/// The old sign-in state file in the home folder.
pub const AUTH_FILE: &str = "auth.json";

/// The old review file shared without sign-in, in the data folder of a repository.
pub const SHARED_REVIEW_FILE: &str = "review.json";

/// What was imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    pub platforms: usize,
    pub repos: usize,
    /// How many repositories got their last sync result from `repos.json`.
    pub results: usize,
    /// The files read, renamed once the import was committed: `shape.toml`, then `repos.json`
    /// and `auth.json` when they were there.
    pub files: Vec<PathBuf>,
    /// The platforms that named a `token_env`, with the variable's name: their token must be set
    /// again.
    pub token_envs: Vec<(String, String)>,
    /// How many accounts came from `auth.json`; `None` when it was not imported.
    pub accounts: Option<usize>,
    /// Whether `auth.json` held sign-in settings chosen on the page.
    pub sign_in_settings: bool,
    /// The review files read, one state each, renamed once the import was committed.
    pub reviews: Vec<PathBuf>,
    /// The files left out, each with why: neither imported nor renamed.
    pub skipped: Vec<String>,
}

/// Imports the old files of `home` when the database holds no settings and `shape.toml` exists,
/// and returns the line to show about it; `None` when there was nothing to import. An invalid
/// `shape.toml` or `repos.json` stops the import: nothing is written and nothing renamed.
pub fn import_once(db: &Db, home: &Path) -> Result<Option<String>> {
    let Some(imported) = import(db, home)? else {
        return Ok(None);
    };
    let mut line = format!(
        "imported {} platforms, {} repositories and {} sync results into the database from {}",
        imported.platforms,
        imported.repos,
        imported.results,
        imported
            .files
            .iter()
            .map(|f| f.display().to_string())
            .collect::<Vec<_>>()
            .join(" and ")
    );
    if let Some(count) = imported.accounts {
        line.push_str(&format!("; {count} accounts"));
        if imported.sign_in_settings {
            line.push_str(" and the sign-in settings of the page");
        }
    }
    if !imported.reviews.is_empty() {
        line.push_str(&format!(
            "; {} review states from the repositories' folders",
            imported.reviews.len()
        ));
    }
    if !imported.token_envs.is_empty() {
        let named: Vec<String> = imported
            .token_envs
            .iter()
            .map(|(platform, variable)| format!("`{platform}` (was {variable})"))
            .collect();
        line.push_str(&format!(
            "; tokens are no longer read from environment variables: set the token again for {}",
            named.join(", ")
        ));
    }
    if !imported.skipped.is_empty() {
        line.push_str(&format!(
            "; left out and not renamed: {}",
            imported.skipped.join(", ")
        ));
    }
    let mut renamed = Vec::new();
    for file in &imported.files {
        if rename(file, &mut line) {
            renamed.push(format!(
                "{}{IMPORTED}",
                file.file_name().unwrap_or_default().to_string_lossy()
            ));
        }
    }
    let reviews = imported
        .reviews
        .iter()
        .filter(|file| rename(file, &mut line))
        .count();
    if reviews > 0 {
        renamed.push(format!("{reviews} review files"));
    }
    if !renamed.is_empty() {
        line.push_str(&format!("; renamed {}", renamed.join(" and ")));
    }
    Ok(Some(line))
}

/// Renames `file` with [`IMPORTED`] at the end; says in `line` when it could not.
fn rename(file: &Path, line: &mut String) -> bool {
    let mut name = file.as_os_str().to_owned();
    name.push(IMPORTED);
    match std::fs::rename(file, &name) {
        Ok(()) => true,
        Err(e) => {
            line.push_str(&format!("; could not rename {}: {e}", file.display()));
            false
        }
    }
}

/// Writes the old files into the database, in one transaction, when it holds no settings; the
/// files are not renamed here.
pub fn import(db: &Db, home: &Path) -> Result<Option<Imported>> {
    let settings_file = home.join(SETTINGS_FILE);
    if !settings_file.is_file() {
        return Ok(None);
    }
    db.transaction(|transaction| {
        settings::lock(transaction)?;
        if !settings::is_empty(transaction)? {
            return Ok(None);
        }
        let read = Settings::load(home)?;
        let token_envs = token_envs(&std::fs::read_to_string(&settings_file).unwrap_or_default());
        let data = data_dir(home);
        let old = repos_file::load(&data)?;
        settings::write(transaction, &read)?;
        let mut files = vec![settings_file.clone()];
        let mut results = 0;
        if let Some(old) = old {
            for entry in old.repos.iter().filter(|e| read.repo(&e.name).is_some()) {
                settings::write_result(transaction, entry)?;
                results += 1;
            }
            // The rows were written when the file was.
            transaction.execute("UPDATE repo SET updated = $1", &[&old.updated])?;
            files.push(data.join(repos_file::REPOS_FILE));
        }
        let mut skipped = Vec::new();
        let (mut accounts, mut sign_in_settings) = (None, false);
        // The id behind each account's file name.
        let mut ids: HashMap<String, String> = HashMap::new();
        let auth_file = home.join(AUTH_FILE);
        if auth_file.is_file() {
            match read_auth(&auth_file) {
                Ok(OldAuth {
                    settings: chosen,
                    accounts: listed,
                }) => {
                    if let Some(chosen) = &chosen {
                        accounts::set_settings(transaction, chosen)?;
                        sign_in_settings = true;
                    }
                    for (sub, account) in &listed {
                        accounts::add(transaction, sub, account)?;
                        ids.insert(account_key(sub), sub.clone());
                    }
                    accounts = Some(listed.len());
                    files.push(auth_file);
                }
                Err(why) => skipped.push(format!("{} ({why})", auth_file.display())),
            }
        }
        let mut reviews = Vec::new();
        for repo in &read.repos {
            for (file, key) in review_files(&data.join(&repo.name)) {
                let account = key.map(|key| ids.get(&key).cloned().unwrap_or(key));
                match read_review(&file) {
                    Ok((state, updated)) => {
                        marks::write_at(
                            transaction,
                            &repo.name,
                            account.as_deref(),
                            &state,
                            &updated,
                        )?;
                        reviews.push(file);
                    }
                    Err(why) => skipped.push(format!("{} ({why})", file.display())),
                }
            }
        }
        Ok(Some(Imported {
            platforms: read.platforms.len(),
            repos: read.repos.len(),
            results,
            files,
            token_envs,
            accounts,
            sign_in_settings,
            reviews,
            skipped,
        }))
    })
}

/// How the review file of an account was told apart from another's: the account's id when it is
/// 1 to 64 letters, digits, `_` or `-`, else the SHA-256 of the id in hex. The file was
/// `review.<key>.json`.
pub fn account_key(account: &str) -> String {
    if plain_key(account) {
        return account.to_string();
    }
    Sha256::digest(account.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Whether `key` is 1 to 64 letters, digits, `_` or `-`.
fn plain_key(key: &str) -> bool {
    (1..=64).contains(&key.len())
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// The review files in the folder `dir`, in the order of their names, each with the key of its
/// account ([`account_key`]), `None` for the shared one. Nothing when there is no such folder.
fn review_files(dir: &Path) -> Vec<(PathBuf, Option<String>)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<(PathBuf, Option<String>)> = entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name().into_string().ok()?;
            let key = if name == SHARED_REVIEW_FILE {
                None
            } else {
                let key = name.strip_prefix("review.")?.strip_suffix(".json")?;
                if !plain_key(key) {
                    return None;
                }
                Some(key.to_string())
            };
            entry.path().is_file().then(|| (entry.path(), key))
        })
        .collect();
    found.sort();
    found
}

/// The state kept in an old review file, with when the file was last written; else why it
/// cannot be imported.
fn read_review(file: &Path) -> Result<(Value, String), String> {
    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    let state: Value = serde_json::from_str(&text).map_err(|e| format!("it is not valid: {e}"))?;
    if !state.is_object() {
        return Err("it is not a JSON object".into());
    }
    if marks::holds_nul(&state) {
        return Err("it holds a NUL character".into());
    }
    let written = std::fs::metadata(file)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or_else(repos_file::now, |d| repos_file::utc(d.as_secs() as i64));
    Ok((state, written))
}

/// A JSON object read with its keys in the order of the file; a key written twice keeps its
/// last value, in the place of the last.
struct Ordered(Vec<(String, Value)>);

impl<'de> Deserialize<'de> for Ordered {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Ordered, D::Error> {
        struct Keys;
        impl<'de> Visitor<'de> for Keys {
            type Value = Ordered;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Ordered, A::Error> {
                let mut entries: Vec<(String, Value)> = Vec::new();
                while let Some((key, value)) = map.next_entry::<String, Value>()? {
                    entries.retain(|(k, _)| *k != key);
                    entries.push((key, value));
                }
                Ok(Ordered(entries))
            }
        }
        deserializer.deserialize_map(Keys)
    }
}

/// The old sign-in state file as it is read.
#[derive(Deserialize)]
struct Stored {
    #[serde(default)]
    settings: Option<Value>,
    #[serde(default)]
    accounts: Option<Ordered>,
}

/// What an old `auth.json` keeps.
struct OldAuth {
    /// The sign-in settings chosen on the page: a JSON object, checked by the service when it
    /// reads them back.
    settings: Option<Value>,
    /// The accounts, oldest first, each with its id.
    accounts: Vec<(String, Account)>,
}

/// What an old `auth.json` keeps, read as the service read it: each account with a name (an
/// account without one is dropped), `admin` false and `last` empty when missing. Else why it
/// cannot be imported.
fn read_auth(file: &Path) -> Result<OldAuth, String> {
    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    let stored: Stored =
        serde_json::from_str(&text).map_err(|e| format!("it is not valid: {e}"))?;
    let settings = stored.settings.filter(Value::is_object);
    let accounts = stored
        .accounts
        .map(|o| o.0)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(sub, a)| {
            let name = a.get("name")?.as_str()?.to_string();
            let admin = a.get("admin").and_then(Value::as_bool).unwrap_or(false);
            let last = a.get("last").and_then(Value::as_str).unwrap_or("");
            let last = last.to_string();
            Some((sub, Account { name, admin, last }))
        })
        .collect();
    Ok(OldAuth { settings, accounts })
}

/// The platforms of an old `shape.toml` that name a `token_env`: each one's name and the name of
/// the variable, in the order of the file. Only names are read, never a variable's value.
fn token_envs(text: &str) -> Vec<(String, String)> {
    let Ok(value) = toml::from_str::<toml::Value>(text) else {
        return Vec::new();
    };
    let platforms = value.get("platform").and_then(toml::Value::as_array);
    platforms
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let name = p.get("name")?.as_str()?;
            let variable = p.get("token_env")?.as_str()?;
            Some((name.to_string(), variable.to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::state::test_db;
    use std::sync::Barrier;

    /// A temporary home folder, deleted when dropped.
    struct Home(PathBuf);

    impl Home {
        fn new(label: &str) -> Home {
            let path =
                std::env::temp_dir().join(format!("shape-import-{label}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(path.join("viewer/data")).unwrap();
            Home(path)
        }

        fn write(&self, relative: &str, text: &str) {
            let path = self.0.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        fn has(&self, relative: &str) -> bool {
            self.0.join(relative).exists()
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const SETTINGS: &str = r#"
[[platform]]
name = "work"
kind = "gitlab"
host = "gitlab.example.com"
token_env = "WORK_TOKEN"

[[platform]]
name = "hub"
kind = "github"
cli = false

[[repo]]
name = "zulu"
source = "https://gitlab.example.com/team/zulu.git"
platform = "work"

[[repo]]
name = "alpha"
source = "https://github.com/o/alpha.git"
target = "develop"
lang = "java"

[[repo]]
name = "old"
source = "git@github.com:o/old.git"
platform = "hub"
branches = false
enabled = false
"#;

    const REPOS: &str = r#"{"version":1,"updated":"2026-12-06T08:00:00Z","repos":[
  {"name":"zulu","enabled":true,"platform":null,"project":null,"source":"x","sourceKind":"url",
   "target":"main","folder":"zulu","lastSync":"2026-12-06T08:00:00Z","lastOk":"2026-12-06T08:00:00Z",
   "outcome":"ok","error":null,"via":"git","note":null,"open":4,"mrs":0,"branches":4,"changed":1,
   "failed":0,"classes":3,"modules":1,"layout":"ok","seconds":1.5},
  {"name":"gone","enabled":true,"platform":null,"project":null,"source":"x","sourceKind":"url",
   "target":null,"folder":"gone","lastSync":null,"lastOk":null,"outcome":null,"error":null,
   "via":null,"note":null,"open":0,"mrs":0,"branches":0,"changed":0,"failed":0,"layout":null,
   "seconds":0.0}
]}"#;

    fn settings_of(db: &Db) -> Settings {
        settings::read(&mut *db.conn().unwrap()).unwrap()
    }

    #[test]
    fn the_files_are_imported_once_then_renamed() {
        let home = Home::new("once");
        home.write("shape.toml", SETTINGS);
        home.write("viewer/data/repos.json", REPOS);
        let (_schema, db) = test_db("import-once");
        let line = import_once(&db, &home.0).unwrap().unwrap();
        assert!(
            line.starts_with("imported 2 platforms, 3 repositories and 1 sync results"),
            "{line}"
        );
        assert!(
            line.ends_with("; renamed shape.toml.imported and repos.json.imported"),
            "{line}"
        );
        assert!(
            line.contains("; tokens are no longer read from environment variables: set the token again for `work` (was WORK_TOKEN); "),
            "{line}"
        );
        assert_eq!(line.lines().count(), 1);
        let expected: Settings = toml::from_str(SETTINGS).unwrap();
        assert_eq!(settings_of(&db), expected);
        let mut conn = db.conn().unwrap();
        let results = settings::results(&mut *conn).unwrap();
        assert_eq!(
            results.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["zulu", "alpha", "old"]
        );
        assert_eq!((results[0].open, results[0].classes), (4, Some(3)));
        assert_eq!(
            results[0].source,
            "https://gitlab.example.com/team/zulu.git"
        );
        assert!(results[1].last_sync.is_none());
        assert!(!results[2].enabled);
        assert_eq!(
            settings::updated(&mut *conn).unwrap().as_deref(),
            Some("2026-12-06T08:00:00Z")
        );
        assert!(!home.has("shape.toml") && home.has("shape.toml.imported"));
        assert!(!home.has("viewer/data/repos.json") && home.has("viewer/data/repos.json.imported"));
        // A second start finds nothing to import.
        assert_eq!(import_once(&db, &home.0).unwrap(), None);
        assert_eq!(settings_of(&db), expected);
    }

    #[test]
    fn the_settings_alone_are_imported() {
        let home = Home::new("alone");
        home.write("shape.toml", SETTINGS);
        let (_schema, db) = test_db("import-alone");
        let imported = import(&db, &home.0).unwrap().unwrap();
        assert_eq!(
            (imported.platforms, imported.repos, imported.results),
            (2, 3, 0)
        );
        assert_eq!(imported.files, [home.0.join("shape.toml")]);
        assert_eq!(
            imported.token_envs,
            [("work".to_string(), "WORK_TOKEN".to_string())]
        );
    }

    #[test]
    fn an_invalid_file_stops_the_import_and_nothing_is_renamed() {
        let home = Home::new("invalid");
        let (_schema, db) = test_db("import-invalid");
        home.write(
            "shape.toml",
            &format!("{SETTINGS}\n[[repo]]\nname = \"Bad\"\nsource = \"x\"\n"),
        );
        home.write("viewer/data/repos.json", REPOS);
        let refused = format!("{:#}", import_once(&db, &home.0).unwrap_err());
        assert!(refused.contains("shape.toml is not valid"), "{refused}");
        home.write("shape.toml", SETTINGS);
        home.write("viewer/data/repos.json", "{\"version\":");
        let refused = format!("{:#}", import_once(&db, &home.0).unwrap_err());
        assert!(refused.contains("repos.json is not valid"), "{refused}");
        assert!(settings::is_empty(&mut *db.conn().unwrap()).unwrap());
        assert!(home.has("shape.toml") && home.has("viewer/data/repos.json"));
        assert!(!home.has("shape.toml.imported"));
    }

    #[test]
    fn with_settings_in_the_database_the_files_are_left_alone() {
        let home = Home::new("ignored");
        let (_schema, db) = test_db("import-ignored");
        settings::change(&db, |s| {
            s.put_platform(
                crate::hosting::settings::Platform {
                    name: "plain".into(),
                    kind: crate::hosting::settings::PlatformKind::Git,
                    host: None,
                    cli: true,
                },
                false,
            )
        })
        .unwrap();
        // Even an invalid file: it is not read.
        home.write("shape.toml", "not toml at all [");
        home.write("viewer/data/repos.json", REPOS);
        assert_eq!(import_once(&db, &home.0).unwrap(), None);
        assert!(home.has("shape.toml") && home.has("viewer/data/repos.json"));
        assert_eq!(settings_of(&db).platforms.len(), 1);
        assert!(settings_of(&db).repos.is_empty());
    }

    #[test]
    fn two_programs_starting_together_import_once() {
        let home = Home::new("race");
        home.write("shape.toml", SETTINGS);
        home.write("viewer/data/repos.json", REPOS);
        let (schema, _) = test_db("import-race");
        let start = Barrier::new(4);
        let imported: Vec<Option<Imported>> = std::thread::scope(|s| {
            let racers: Vec<_> = (0..4)
                .map(|_| {
                    s.spawn(|| {
                        // A handle of its own, as another program would have.
                        let db =
                            Db::connect(schema.url(), std::time::Duration::from_secs(10)).unwrap();
                        start.wait();
                        import(&db, &home.0).unwrap()
                    })
                })
                .collect();
            racers.into_iter().map(|r| r.join().unwrap()).collect()
        });
        assert_eq!(imported.iter().filter(|i| i.is_some()).count(), 1);
        let db = Db::connect(schema.url(), std::time::Duration::from_secs(10)).unwrap();
        assert_eq!(settings_of(&db).repos.len(), 3);
    }

    /// An `auth.json` as `crate::service::auth::settings::State::to_json` wrote it: the settings
    /// of the page with their keys sorted, then the accounts oldest first, `u-2` having signed in
    /// again last.
    const AUTH: &str = r#"{
  "settings": {
    "adminRole": "boss",
    "clientId": "shape-review",
    "issuer": "http://127.0.0.1:9100/realms/shape",
    "sessionHours": 24
  },
  "accounts": {
    "u-1": {
      "name": "ann",
      "admin": false,
      "last": "2026-12-06T08:00:00Z"
    },
    "a@b": {
      "name": "mail",
      "admin": false,
      "last": "2026-12-06T08:30:00Z"
    },
    "u-2": {
      "name": "bob",
      "admin": true,
      "last": "2026-12-06T09:00:00Z"
    }
  }
}"#;

    /// The file of the account `a@b`, whose id is not a plain name.
    const HASHED: &str =
        "review.7508d8b5018ea640b85269861a101203f0c26900555268e930025dac844b0f35.json";

    /// The file of an account `auth.json` does not list, whose id was not a plain name.
    const UNKNOWN: &str =
        "review.0000000000000000000000000000000000000000000000000000000000000000.json";

    #[test]
    fn the_account_key_is_the_id_or_its_hash() {
        assert_eq!(account_key("abc-DEF_09"), "abc-DEF_09");
        let longest = "a".repeat(64);
        assert_eq!(account_key(&longest), longest);
        // Anything else is hashed: empty, too long, or not plain (an e-mail, a path).
        assert_eq!(
            account_key(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            account_key(&"a".repeat(65)),
            "635361c48bb9eab14198e76ea8ab7f1a41685d6ad62aa9146d301d4f17eb0ae0"
        );
        assert_eq!(format!("review.{}.json", account_key("a@b")), HASHED);
        for hostile in ["../x", "a/b", "a.b", "\u{e9}"] {
            let key = account_key(hostile);
            assert!(key.len() == 64 && key.chars().all(|c| c.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn the_sign_in_state_and_the_review_files_are_imported_with_the_settings() {
        let home = Home::new("review");
        home.write("shape.toml", SETTINGS);
        home.write("viewer/data/repos.json", REPOS);
        home.write("auth.json", AUTH);
        // As the service wrote them: pretty, with the keys sorted.
        home.write(
            "viewer/data/zulu/review.json",
            "{\n  \"marks\": {\n    \"mr-1\": \"abc\"\n  }\n}",
        );
        home.write(
            "viewer/data/zulu/review.u-1.json",
            r#"{"marks":{"mr-1":"def"},"note":"x"}"#,
        );
        home.write(&format!("viewer/data/zulu/{HASHED}"), r#"{"marks":{}}"#);
        home.write(&format!("viewer/data/alpha/{UNKNOWN}"), r#"{"lost":true}"#);
        // Left out: not valid, not an object; ignored: a temporary file, a layout, another name.
        home.write("viewer/data/alpha/review.u-2.json", "{\"marks\":");
        home.write("viewer/data/alpha/review.json", "[1]");
        home.write("viewer/data/alpha/review.json.7.0.tmp", "{}");
        home.write("viewer/data/alpha/review.a.b.json", "{}");
        home.write("viewer/data/alpha/index.json", "{}");
        // A folder that is not one of a repository of the settings is not looked at.
        home.write("viewer/data/gone/review.json", "{}");
        let (_schema, db) = test_db("import-review");
        let line = import_once(&db, &home.0).unwrap().unwrap();
        assert_eq!(line.lines().count(), 1);
        assert!(
            line.contains(&format!(
                "from {} and {} and {}; 3 accounts and the sign-in settings of the page; 4 review states from the repositories' folders; ",
                home.0.join("shape.toml").display(),
                home.0.join("viewer/data/repos.json").display(),
                home.0.join("auth.json").display(),
            )),
            "{line}"
        );
        assert!(line.contains("; left out and not renamed: "), "{line}");
        assert!(
            line.contains("review.u-2.json (it is not valid: "),
            "{line}"
        );
        assert!(
            line.contains("review.json (it is not a JSON object)"),
            "{line}"
        );
        assert!(
            line.ends_with("; renamed shape.toml.imported and repos.json.imported and auth.json.imported and 4 review files"),
            "{line}"
        );

        let mut conn = db.conn().unwrap();
        let listed = accounts::list(&mut *conn).unwrap();
        let subs: Vec<&str> = listed.iter().map(|(s, _)| s.as_str()).collect();
        assert_eq!(subs, ["u-1", "a@b", "u-2"]);
        assert_eq!(
            listed[2].1,
            Account {
                name: "bob".into(),
                admin: true,
                last: "2026-12-06T09:00:00Z".into()
            }
        );
        assert_eq!(
            accounts::settings(&mut *conn).unwrap(),
            Some(serde_json::json!({
                "issuer": "http://127.0.0.1:9100/realms/shape",
                "clientId": "shape-review",
                "adminRole": "boss",
                "sessionHours": 24,
            }))
        );
        let state = |repo: &str, account: Option<&str>| {
            marks::read(&mut *db.conn().unwrap(), repo, account).unwrap()
        };
        use serde_json::json;
        assert_eq!(
            state("zulu", None),
            Some(json!({ "marks": { "mr-1": "abc" } }))
        );
        assert_eq!(
            state("zulu", Some("u-1")),
            Some(json!({ "marks": { "mr-1": "def" }, "note": "x" }))
        );
        // The hash is undone with the ids of auth.json; an account without a file of its own
        // starts from the shared state, as before.
        assert_eq!(state("zulu", Some("a@b")), Some(json!({ "marks": {} })));
        assert_eq!(
            state("zulu", Some("u-2")),
            Some(json!({ "marks": { "mr-1": "abc" } }))
        );
        let unknown = UNKNOWN
            .trim_start_matches("review.")
            .trim_end_matches(".json");
        assert_eq!(state("alpha", Some(unknown)), Some(json!({ "lost": true })));
        assert_eq!(state("alpha", Some("u-2")), None);
        assert_eq!(state("gone", None), None);
        // Each state keeps when its file was written.
        let when: String = conn
            .query_one(
                "SELECT updated FROM review_state WHERE repo = 'zulu' AND account = 'u-1'",
                &[],
            )
            .unwrap()
            .get(0);
        assert!(when.starts_with("20") && when.ends_with('Z'), "{when}");

        for (gone, kept) in [
            ("auth.json", "auth.json.imported"),
            (
                "viewer/data/zulu/review.json",
                "viewer/data/zulu/review.json.imported",
            ),
            (
                "viewer/data/zulu/review.u-1.json",
                "viewer/data/zulu/review.u-1.json.imported",
            ),
        ] {
            assert!(!home.has(gone) && home.has(kept), "{gone}");
        }
        assert!(home.has(&format!("viewer/data/zulu/{HASHED}.imported")));
        assert!(home.has(&format!("viewer/data/alpha/{UNKNOWN}.imported")));
        for left in [
            "viewer/data/alpha/review.u-2.json",
            "viewer/data/alpha/review.json",
            "viewer/data/alpha/review.json.7.0.tmp",
            "viewer/data/alpha/review.a.b.json",
            "viewer/data/gone/review.json",
        ] {
            assert!(home.has(left), "{left}");
        }
    }

    #[test]
    fn an_auth_file_that_cannot_be_read_is_left_out() {
        let home = Home::new("auth-invalid");
        home.write("shape.toml", SETTINGS);
        home.write("auth.json", "{not json");
        home.write("viewer/data/zulu/review.u-1.json", r#"{"marks":1}"#);
        let (_schema, db) = test_db("import-auth-invalid");
        let line = import_once(&db, &home.0).unwrap().unwrap();
        assert!(!line.contains("accounts"), "{line}");
        assert!(
            line.contains(&format!(
                "; left out and not renamed: {} (it is not valid: ",
                home.0.join("auth.json").display()
            )),
            "{line}"
        );
        assert!(
            line.ends_with("; renamed shape.toml.imported and 1 review files"),
            "{line}"
        );
        assert!(home.has("auth.json") && !home.has("auth.json.imported"));
        let mut conn = db.conn().unwrap();
        assert!(accounts::list(&mut *conn).unwrap().is_empty());
        assert_eq!(accounts::settings(&mut *conn).unwrap(), None);
        assert_eq!(
            marks::read(&mut *conn, "zulu", Some("u-1")).unwrap(),
            Some(serde_json::json!({ "marks": 1 }))
        );
        // Without settings chosen on the page, there are none; without accounts, none.
        let home = Home::new("auth-empty");
        home.write("shape.toml", SETTINGS);
        home.write(
            "auth.json",
            "{\n  \"settings\": null,\n  \"accounts\": {}\n}",
        );
        let (_schema, db) = test_db("import-auth-empty");
        let line = import_once(&db, &home.0).unwrap().unwrap();
        assert!(line.contains("; 0 accounts; "), "{line}");
        assert_eq!(accounts::settings(&mut *db.conn().unwrap()).unwrap(), None);
        assert!(home.has("auth.json.imported"));
    }

    #[test]
    fn with_settings_in_the_database_the_review_and_auth_files_are_left_alone() {
        let home = Home::new("review-ignored");
        let (_schema, db) = test_db("import-review-ignored");
        settings::change(&db, |s| {
            s.add_repo(crate::hosting::settings::Repo {
                name: "zulu".into(),
                source: "https://example.com/zulu.git".into(),
                platform: None,
                project: None,
                target: None,
                lang: None,
                branches: true,
                enabled: true,
            })
        })
        .unwrap();
        home.write("shape.toml", SETTINGS);
        home.write("auth.json", AUTH);
        home.write("viewer/data/zulu/review.json", "{}");
        assert_eq!(import_once(&db, &home.0).unwrap(), None);
        assert!(home.has("auth.json") && home.has("viewer/data/zulu/review.json"));
        assert!(accounts::list(&mut *db.conn().unwrap()).unwrap().is_empty());
    }
}
