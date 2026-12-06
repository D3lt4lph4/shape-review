//! The read endpoints of the repositories: the list, the branches of one, and the graphs, sent
//! as they are stored.

use crate::review::manage;
use crate::review::mrs::index::{self, Index, INDEX_FILE};
use crate::review::mrs::PROJECT_FILE;
use crate::review::sync::data_dir;
use crate::service::http::Answer;
use crate::service::store;
use crate::service::Context;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// The fields of a repository's settings that `repos.json` already has, with the same value.
const IN_THE_ENTRY: [&str; 6] = ["name", "enabled", "source", "sourceKind", "folder", "home"];

/// `GET /api/repos`: the entries of `repos.json` as they are stored, each with its `settings`
/// when `with_settings` (for accounts that may see them).
pub fn list(ctx: &Context, with_settings: bool) -> Answer {
    let Some(file) = crate::review::sync::repos_file::read(&data_dir(&ctx.home)) else {
        return Answer::json(200, &json!({ "ok": true, "repos": [] }));
    };
    let mut entries: Vec<Value> = file
        .repos
        .iter()
        .filter_map(|e| serde_json::to_value(e).ok())
        .collect();
    let mut answer = json!({ "ok": true, "updated": file.updated });
    if with_settings {
        match manage::list_repos(&ctx.home) {
            Ok(listed) => add_settings(&mut entries, listed.json["repos"].as_array()),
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
    let data = data_dir(&ctx.home);
    let Some(entry) = store::entry(&data, name) else {
        return no_repository();
    };
    let dir = match store::repo_dir(&data, &entry) {
        Ok(dir) => dir,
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
    let Some(entry) = store::entry(&data, name) else {
        return no_repository();
    };
    let dir = match store::repo_dir(&data, &entry) {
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
    let Some(entry) = store::entry(&data, name) else {
        return no_repository();
    };
    let dir = match store::repo_dir(&data, &entry) {
        Ok(dir) => dir,
        Err(refused) => return refused,
    };
    match store::file_in(&data, &dir, PROJECT_FILE) {
        Some(file) => json_file(&file),
        None => Answer::error(404, "no graph of the project"),
    }
}

/// 404 for a name that is not in `repos.json`.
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

/// The folder of the repository `name`, or the answer to give when there is none.
pub fn dir_of(ctx: &Context, name: &str) -> Result<PathBuf, Answer> {
    let data = data_dir(&ctx.home);
    let entry = store::entry(&data, name).ok_or_else(no_repository)?;
    store::repo_dir(&data, &entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::page::Page;
    use crate::service::store::TestDir;

    fn ctx(home: &TestDir) -> Context {
        Context::new(home.0.clone(), 8777, None, Page::Built).unwrap()
    }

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
            body(&list(&ctx(&home), true)),
            json!({ "ok": true, "repos": [] })
        );
        home.write("viewer/data/repos.json", REPOS);
        let plain = body(&list(&ctx(&home), false));
        assert_eq!(plain["updated"], "2026-12-06T00:00:00Z");
        assert_eq!(plain["repos"][0]["name"], "a");
        assert!(plain["repos"][0].get("settings").is_none());
        // No shape.toml: no repository in the settings, and nothing to say about it.
        let full = body(&list(&ctx(&home), true));
        assert!(full["repos"][0].get("settings").is_none());
        assert!(full.get("settingsError").is_none());
    }

    #[test]
    fn a_repository_not_synced_yet_has_no_branches() {
        let home = TestDir::new("branches");
        home.write("viewer/data/repos.json", REPOS);
        let answer = branches(&ctx(&home), "a");
        assert_eq!(
            body(&answer),
            json!({ "ok": true, "repo": "a", "target": { "ref": "main", "commit": "" }, "mrs": [] })
        );
        assert_eq!(branches(&ctx(&home), "nope").status, 404);
        assert_eq!(project_graph(&ctx(&home), "a").status, 404);
        assert_eq!(branch_graph(&ctx(&home), "a", "x").status, 404);
    }
}
