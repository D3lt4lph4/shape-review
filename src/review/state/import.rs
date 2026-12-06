//! The one-time import of the files the settings and the sync results were kept in before the
//! database: `<home>/shape.toml` and `<home>/viewer/data/repos.json`.
//!
//! When a program that uses the database starts (`shape serve`, `shape platform ...`,
//! `shape repo ...`, `shape sync`), the database holds no platform and no repository, and
//! `shape.toml` exists, both files are read and written into the database in one transaction,
//! under the settings lock so that two programs starting together import once; then they are
//! renamed `shape.toml.imported` and `repos.json.imported`. Once the database holds settings the
//! files are left alone.
//!
//! A platform of the old file may name a `token_env`, the environment variable its token was read
//! from. It is not imported and the variable is never read: the line shown about the import names
//! those platforms, whose token must be set again (`crate::review::state::tokens`).

use crate::hosting::db::Db;
use crate::hosting::settings::{Settings, SETTINGS_FILE};
use crate::review::state::settings;
use crate::review::sync::{data_dir, repos_file};
use anyhow::Result;
use std::path::{Path, PathBuf};

/// The end added to the name of an imported file.
pub const IMPORTED: &str = ".imported";

/// What was imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    pub platforms: usize,
    pub repos: usize,
    /// How many repositories got their last sync result from `repos.json`.
    pub results: usize,
    /// The files read, renamed once the import was committed.
    pub files: Vec<PathBuf>,
    /// The platforms that named a `token_env`, with the variable's name: their token must be set
    /// again.
    pub token_envs: Vec<(String, String)>,
}

/// Imports the old files of `home` when the database holds no settings and `shape.toml` exists,
/// and returns the line to show about it; `None` when there was nothing to import. An invalid
/// file stops the import: nothing is written and nothing renamed.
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
    let mut renamed = Vec::new();
    for file in &imported.files {
        let mut name = file.as_os_str().to_owned();
        name.push(IMPORTED);
        match std::fs::rename(file, &name) {
            Ok(()) => renamed.push(format!(
                "{}{IMPORTED}",
                file.file_name().unwrap_or_default().to_string_lossy()
            )),
            Err(e) => line.push_str(&format!("; could not rename {}: {e}", file.display())),
        }
    }
    if !renamed.is_empty() {
        line.push_str(&format!("; renamed {}", renamed.join(" and ")));
    }
    Ok(Some(line))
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
        Ok(Some(Imported {
            platforms: read.platforms.len(),
            repos: read.repos.len(),
            results,
            files,
            token_envs,
        }))
    })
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
            std::fs::write(self.0.join(relative), text).unwrap();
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
}
