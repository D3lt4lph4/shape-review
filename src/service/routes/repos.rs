//! The read endpoints of the repositories: the list, the branches of one, and the graphs, sent
//! as they are stored.

use crate::hosting::db::is_failure;
use crate::review::manage;
use crate::review::mrs::index::{self, Index, INDEX_FILE};
use crate::review::mrs::PROJECT_FILE;
use crate::review::state;
use crate::review::sync::data_dir;
use crate::review::sync::repos_file::RepoEntry;
use crate::service::http::Answer;
use crate::service::store;
use crate::service::Context;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// The fields of a repository's settings that its last sync result already has, with the same
/// value.
const IN_THE_ENTRY: [&str; 6] = ["name", "enabled", "source", "sourceKind", "folder", "home"];

/// `GET /api/repos`: the last sync result of every repository, in the order of the settings,
/// with when one was last written (`updated`), each with its `settings` when `with_settings`
/// (for accounts that may see them).
pub fn list(ctx: &Context, with_settings: bool) -> Answer {
    let read = ctx.db.conn().and_then(|mut conn| {
        Ok((
            state::settings::results(&mut *conn)?,
            state::settings::updated(&mut *conn)?,
        ))
    });
    let (results, updated) = match read {
        Ok(read) => read,
        Err(e) => return store::database_failed(&e),
    };
    if results.is_empty() {
        return Answer::json(200, &json!({ "ok": true, "repos": [] }));
    }
    let mut entries: Vec<Value> = results
        .iter()
        .filter_map(|e| serde_json::to_value(e).ok())
        .collect();
    let mut answer = json!({ "ok": true, "updated": updated });
    if with_settings {
        match manage::list_repos(&ctx.db, &ctx.home) {
            Ok(listed) => add_settings(&mut entries, listed.json["repos"].as_array()),
            Err(e) if is_failure(&e) => return store::database_failed(&e),
            Err(e) => answer["settingsError"] = json!(format!("{e:#}")),
        }
    }
    answer["repos"] = Value::Array(entries);
    Answer::json(200, &answer)
}

/// Adds to each entry the `settings` of the repository of the same name in `listed` (what
/// `review::manage::list_repos` gives), without what the entry has already.
pub fn add_settings(entries: &mut [Value], listed: Option<&Vec<Value>>) {
    for entry in entries {
        let found = listed.and_then(|l| l.iter().find(|r| r["name"] == entry["name"]));
        if let (Some(Value::Object(found)), Some(entry)) = (found, entry.as_object_mut()) {
            entry.insert("settings".into(), Value::Object(settings_part(found)));
        }
    }
}

/// A listed repository without the fields the entry has.
fn settings_part(listed: &Map<String, Value>) -> Map<String, Value> {
    listed
        .iter()
        .filter(|(name, _)| !IN_THE_ENTRY.contains(&name.as_str()))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

/// `GET /api/repos/{name}/branches`: the repository's index. Before its first sync there is none:
/// the answer then has the same shape with no merge requests.
pub fn branches(ctx: &Context, name: &str) -> Answer {
    let (entry, dir) = match found(ctx, name) {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    if !dir.join(INDEX_FILE).is_file() {
        let target = json!({ "ref": entry.target.unwrap_or_default(), "commit": "" });
        return Answer::json(
            200,
            &json!({ "ok": true, "repo": entry.name, "target": target, "mrs": [] }),
        );
    }
    let Some(index) = index::read(&dir) else {
        return Answer::error(500, "the index of the repository cannot be read");
    };
    match serde_json::to_value(&index) {
        Ok(mut value) => {
            value["ok"] = json!(true);
            Answer::json(200, &value)
        }
        Err(_) => Answer::error(500, "the index of the repository cannot be sent"),
    }
}

/// `GET /api/repos/{name}/branches/{id}/graph`: the graph file of a branch listed in the index.
pub fn branch_graph(ctx: &Context, name: &str, id: &str) -> Answer {
    let data = data_dir(&ctx.home);
    let dir = match dir_of(ctx, name) {
        Ok(dir) => dir,
        Err(refused) => return refused,
    };
    let listed: Option<Index> = index::read(&dir);
    let file = listed
        .and_then(|i| i.mrs.into_iter().find(|m| m.id == id))
        .and_then(|mr| store::file_in(&data, &dir, &mr.graph));
    match file {
        Some(file) => json_file(&file),
        None => Answer::error(404, "no such branch"),
    }
}

/// `GET /api/repos/{name}/project/graph`: the graph of the target branch.
pub fn project_graph(ctx: &Context, name: &str) -> Answer {
    let data = data_dir(&ctx.home);
    let dir = match dir_of(ctx, name) {
        Ok(dir) => dir,
        Err(refused) => return refused,
    };
    match store::file_in(&data, &dir, PROJECT_FILE) {
        Some(file) => json_file(&file),
        None => Answer::error(404, "no graph of the project"),
    }
}

/// 404 for a name that is not a repository of the settings.
pub fn no_repository() -> Answer {
    Answer::error(404, "no such repository")
}

/// The file as it is stored, sent as JSON; 404 when it is not there.
fn json_file(path: &Path) -> Answer {
    match std::fs::read(path) {
        Ok(bytes) => Answer::new(200, "application/json", bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Answer::error(404, "no such graph"),
        Err(_) => Answer::error(500, "the graph cannot be read"),
    }
}

/// The last sync result and the folder of the repository `name`, or the answer to give when
/// there is none.
pub fn found(ctx: &Context, name: &str) -> Result<(RepoEntry, PathBuf), Answer> {
    let entry = store::entry(&ctx.db, name)?.ok_or_else(no_repository)?;
    let dir = store::repo_dir(&data_dir(&ctx.home), &entry)?;
    Ok((entry, dir))
}

/// The folder of the repository `name`, or the answer to give when there is none.
pub fn dir_of(ctx: &Context, name: &str) -> Result<PathBuf, Answer> {
    found(ctx, name).map(|(_, dir)| dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hosting::db::test_db::TestSchema;
    use crate::service::page::Page;
    use crate::service::sealing_key;
    use crate::service::store::TestDir;

    /// A context on `home` and a schema of its own, into which the old files of `home`, if any,
    /// are imported.
    fn ctx(home: &TestDir) -> (TestSchema, Context) {
        let (schema, db) = crate::review::state::test_db("repos");
        crate::review::state::import::import(&db, &home.0).unwrap();
        let ctx = Context::new(home.0.clone(), 8777, None, Page::Built, db, sealing_key()).unwrap();
        (schema, ctx)
    }

    const SETTINGS: &str = "[[repo]]\nname = \"a\"\nsource = \"/x/a\"\ntarget = \"main\"\n\n\
                            [[repo]]\nname = \"gone\"\nsource = \"/x/g\"\n";

    fn body(answer: &Answer) -> Value {
        serde_json::from_slice(&answer.body).unwrap()
    }

    const REPOS: &str = r#"{"version":1,"updated":"2026-12-06T00:00:00Z","repos":[
        {"name":"a","enabled":true,"platform":null,"project":null,"source":"/x/a","sourceKind":"path",
         "target":"main","folder":"a","lastSync":null,"lastOk":null,"outcome":null,"error":null,
         "via":null,"note":null,"open":0,"mrs":0,"branches":0,"changed":0,"failed":0,
         "layout":null,"seconds":0.0},
        {"name":"gone","enabled":true,"platform":null,"project":null,"source":"/x/g","sourceKind":"path",
         "target":null,"folder":"gone","lastSync":null,"lastOk":null,"outcome":null,"error":null,
         "via":null,"note":null,"open":0,"mrs":0,"branches":0,"changed":0,"failed":0,
         "layout":null,"seconds":0.0}]}"#;

    #[test]
    fn settings_are_added_without_what_the_entry_has() {
        let mut entries = vec![
            json!({ "name": "a", "branches": 3 }),
            json!({ "name": "z" }),
        ];
        let listed = vec![json!({
            "name": "a", "enabled": true, "source": "/x/a", "sourceKind": "path", "folder": "a",
            "home": "/h", "lang": "rust", "branches": true, "mirror": "mirrors/a.git",
            "mirrorExists": false, "resolved": { "project": null },
        })];
        add_settings(&mut entries, Some(&listed));
        assert_eq!(
            entries[0],
            json!({
                "name": "a", "branches": 3,
                "settings": {
                    "lang": "rust", "branches": true, "mirror": "mirrors/a.git",
                    "mirrorExists": false, "resolved": { "project": null },
                },
            })
        );
        // A repository the settings do not know has no settings.
        assert_eq!(entries[1], json!({ "name": "z" }));
    }

    #[test]
    fn the_list_has_the_entries_and_leaves_the_settings_out_on_request() {
        let home = TestDir::new("list");
        assert_eq!(
            body(&list(&ctx(&home).1, true)),
            json!({ "ok": true, "repos": [] })
        );
        home.write("shape.toml", SETTINGS);
        home.write("viewer/data/repos.json", REPOS);
        let (_schema, ctx) = ctx(&home);
        let plain = body(&list(&ctx, false));
        assert_eq!(plain["updated"], "2026-12-06T00:00:00Z");
        assert_eq!(plain["repos"][0]["name"], "a");
        assert!(plain["repos"][0].get("settings").is_none());
        // Every repository listed is one of the settings, with nothing to say about them.
        let full = body(&list(&ctx, true));
        assert_eq!(full["repos"][0]["settings"]["target"], "main");
        assert!(full.get("settingsError").is_none());
    }

    #[test]
    fn a_repository_not_synced_yet_has_no_branches() {
        let home = TestDir::new("branches");
        home.write("shape.toml", SETTINGS);
        home.write("viewer/data/repos.json", REPOS);
        let (_schema, ctx) = ctx(&home);
        let answer = branches(&ctx, "a");
        assert_eq!(
            body(&answer),
            json!({ "ok": true, "repo": "a", "target": { "ref": "main", "commit": "" }, "mrs": [] })
        );
        assert_eq!(branches(&ctx, "nope").status, 404);
        assert_eq!(project_graph(&ctx, "a").status, 404);
        assert_eq!(branch_graph(&ctx, "a", "x").status, 404);
    }
}
