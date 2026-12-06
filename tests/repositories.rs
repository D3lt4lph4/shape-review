//! Integration test: settings commands and `shape sync` on two local repositories, one on a
//! (fixture) GitLab platform with a merge request from a fork, one plain git.

mod common;

use common::{git, git_available, read_json, write, TempDir};
use serde_json::Value;
use std::path::Path;
use std::process::Command;

const CARGO: &str = "[package]\nname = \"tiny\"\nversion = \"0.1.0\"\n";

const LIB: &str = "//! Tiny.\n\n/// Counts.\npub fn count(x: usize) -> usize {\n    x\n}\n";

const LIB_GUARD: &str = "//! Tiny.\n\n/// Counts.\npub fn count(x: usize) -> usize {\n    if x > 1 {\n        x\n    } else {\n        0\n    }\n}\n";

const LIB_TWICE: &str = "//! Tiny.\n\n/// Counts.\npub fn count(x: usize) -> usize {\n    x\n}\n\n/// Doubles.\npub fn twice(x: usize) -> usize {\n    x * 2\n}\n";

const STORE: &str = "//! Where things are kept.\n\n/// A store.\npub struct Store {\n    items: Vec<String>,\n}\n\nimpl Store {\n    /// How many items.\n    pub fn size(&self) -> usize {\n        self.items.len()\n    }\n}\n";

/// What GitLab's API returns for the open merge requests of the first repository: one from a
/// branch of the project, a draft one from a fork (its branch `main` is the fork's).
const GITLAB_MRS: &str = r#"[
  {"iid": 2, "title": "Keep things in a store", "web_url": "https://gitlab.example.com/team/alpha/-/merge_requests/2",
   "state": "opened", "draft": false, "source_branch": "feature/store", "target_branch": "main",
   "source_project_id": 5, "target_project_id": 5, "author": {"name": "Ann"}, "updated_at": "2026-01-06T10:00:00Z"},
  {"iid": 1, "title": "Guard small counts", "web_url": "https://gitlab.example.com/team/alpha/-/merge_requests/1",
   "state": "opened", "work_in_progress": true, "source_branch": "main", "target_branch": "main",
   "source_project_id": 9, "target_project_id": 5, "author": {"name": "Bob"}}
]"#;

fn commit(repo: &Path, message: &str) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", message]);
}

/// main; `feature/store` (an MR); `old-fix` (no MR); a fork's commit kept only as
/// `refs/merge-requests/1/head`.
fn make_alpha(repo: &Path) {
    git(repo, &["init", "-q", "-b", "main"]);
    write(repo, "Cargo.toml", CARGO);
    write(repo, "src/lib.rs", LIB);
    commit(repo, "first");
    git(repo, &["checkout", "-q", "-b", "fork-work"]);
    write(repo, "src/lib.rs", LIB_GUARD);
    commit(repo, "Guard small counts");
    git(
        repo,
        &["update-ref", "refs/merge-requests/1/head", "fork-work"],
    );
    git(repo, &["checkout", "-q", "main"]);
    git(repo, &["branch", "-q", "-D", "fork-work"]);
    git(repo, &["checkout", "-q", "-b", "feature/store"]);
    write(repo, "src/store.rs", STORE);
    write(repo, "src/lib.rs", &format!("{LIB}\npub mod store;\n"));
    commit(repo, "Add the store");
    git(repo, &["checkout", "-q", "-b", "old-fix", "main"]);
    write(repo, "src/lib.rs", LIB_TWICE);
    commit(repo, "Add twice");
    git(repo, &["checkout", "-q", "main"]);
}

/// main and one branch `fix`.
fn make_beta(repo: &Path) {
    git(repo, &["init", "-q", "-b", "main"]);
    write(repo, "Cargo.toml", CARGO);
    write(repo, "src/lib.rs", LIB);
    commit(repo, "first");
    git(repo, &["checkout", "-q", "-b", "fix"]);
    write(repo, "src/lib.rs", LIB_GUARD);
    commit(repo, "Guard");
    git(repo, &["checkout", "-q", "main"]);
}

/// Runs `shape` and returns its exit code and standard output.
fn shape(args: &[&str]) -> (i32, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_shape"))
        .args(args)
        .output()
        .expect("shape runs");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
    )
}

/// Runs `shape --home <home> ...` and fails the test unless it succeeds.
fn ok(home: &Path, args: &[&str]) -> String {
    let mut all = vec!["--home", home.to_str().expect("utf-8 path")];
    all.extend(args);
    let (code, out) = shape(&all);
    assert_eq!(code, 0, "shape {args:?} failed: {out}");
    out
}

fn entry<'a>(repos: &'a Value, name: &str) -> &'a Value {
    repos["repos"]
        .as_array()
        .expect("repos is a list")
        .iter()
        .find(|r| r["name"] == name)
        .unwrap_or_else(|| panic!("no repository {name}"))
}

fn mr<'a>(index: &'a Value, id: &str) -> &'a Value {
    index["mrs"]
        .as_array()
        .expect("mrs is a list")
        .iter()
        .find(|m| m["id"] == id)
        .unwrap_or_else(|| panic!("no merge request {id} in {index}"))
}

#[test]
fn syncs_two_repositories_reuses_counts_changes_and_survives_a_failure() {
    if !git_available() {
        eprintln!("git is not available; skipping");
        return;
    }
    let dir = TempDir::new("sync");
    let alpha = dir.path().join("source alpha");
    let beta = dir.path().join("beta");
    std::fs::create_dir_all(&alpha).expect("creates alpha");
    std::fs::create_dir_all(&beta).expect("creates beta");
    make_alpha(&alpha);
    make_beta(&beta);
    let home = dir.path().join("home");
    let fixture = dir.path().join("alpha-mrs.json");
    std::fs::write(&fixture, GITLAB_MRS).expect("writes the fixture");
    let api = format!("alpha={}", fixture.display());

    ok(
        &home,
        &[
            "platform",
            "add",
            "lab",
            "--kind",
            "gitlab",
            "--host",
            "gitlab.example.com",
            "--no-cli",
        ],
    );
    let added: Value = serde_json::from_str(&ok(
        &home,
        &[
            "repo",
            "add",
            "alpha",
            "--source",
            alpha.to_str().expect("utf-8"),
            "--platform",
            "lab",
            "--project",
            "team/alpha",
            "--json",
        ],
    ))
    .expect("JSON");
    assert_eq!(added["ok"], true);
    assert_eq!(added["repo"]["resolved"]["platform"]["kind"], "gitlab");
    ok(
        &home,
        &[
            "repo",
            "add",
            "beta",
            "--source",
            beta.to_str().expect("utf-8"),
        ],
    );
    // repos.json lists both before any sync.
    let repos = read_json(&home.join("viewer/data/repos.json"));
    assert!(entry(&repos, "beta")["lastSync"].is_null());

    // First sync.
    let sync = ["sync", "--no-layout", "--api-json", api.as_str()];
    let printed = ok(&home, &sync);
    assert!(
        printed.contains("alpha: ok, 3 open (2 merge requests, 1 branches), 3 changed"),
        "{printed}"
    );
    assert!(
        printed.contains("beta: ok, 1 open (0 merge requests, 1 branches), 1 changed"),
        "{printed}"
    );
    assert!(home.join("repos/alpha.git/HEAD").is_file());
    assert!(home.join("repos/beta.git/HEAD").is_file());

    let index = read_json(&home.join("viewer/data/alpha/index.json"));
    assert_eq!(index["repo"], "alpha");
    assert_eq!(index["platform"]["kind"], "gitlab");
    assert_eq!(index["platform"]["via"], "file");
    assert_eq!(index["platform"]["project"], "team/alpha");
    let store = mr(&index, "mr-2");
    assert_eq!(store["kind"], "mr");
    assert_eq!(store["branch"], "feature/store");
    assert_eq!(store["title"], "Keep things in a store");
    assert_eq!(store["number"], 2);
    assert_eq!(store["openedBy"], "Ann");
    assert!(store.get("headRef").is_none(), "read from its branch");
    // The fork's merge request is read from the platform's ref, not from our `main`.
    let fork = mr(&index, "mr-1");
    assert_eq!(fork["headRef"], "refs/merge-requests/1/head");
    assert_eq!(fork["draft"], true);
    assert_eq!(fork["ahead"], 1);
    assert_eq!(fork["subject"], "Guard small counts");
    assert!(home.join("viewer/data/alpha/mr-1.json").is_file());
    assert_eq!(mr(&index, "old-fix")["kind"], "branch");

    let beta_index = read_json(&home.join("viewer/data/beta/index.json"));
    assert_eq!(beta_index["platform"]["via"], "git");
    assert!(beta_index["platform"]["note"].is_string());
    assert_eq!(mr(&beta_index, "fix")["kind"], "branch");

    let repos = read_json(&home.join("viewer/data/repos.json"));
    let a = entry(&repos, "alpha");
    assert_eq!(a["outcome"], "ok");
    assert_eq!(a["folder"], "alpha");
    assert_eq!(a["target"], "main");
    assert_eq!(a["sourceKind"], "path");
    assert_eq!(a["platform"]["name"], "lab");
    assert_eq!(a["via"], "file");
    assert_eq!(
        (
            a["open"].as_u64(),
            a["mrs"].as_u64(),
            a["branches"].as_u64()
        ),
        (Some(3), Some(2), Some(1))
    );
    assert_eq!(a["layout"], "skipped: --no-layout");
    assert!(a["lastSync"].is_string() && a["lastOk"] == a["lastSync"]);

    // Second sync: nothing moved.
    let printed = ok(&home, &sync);
    assert!(!printed.contains("  built"), "{printed}");
    assert!(printed.contains("reused  feature/store"), "{printed}");
    let repos = read_json(&home.join("viewer/data/repos.json"));
    assert_eq!(entry(&repos, "alpha")["changed"], 0);
    assert_eq!(entry(&repos, "beta")["changed"], 0);

    // The branch of beta moves: one changed there, none in alpha.
    git(&beta, &["checkout", "-q", "fix"]);
    write(&beta, "src/lib.rs", LIB_TWICE);
    commit(&beta, "Twice instead");
    git(&beta, &["checkout", "-q", "main"]);
    ok(&home, &sync);
    let repos = read_json(&home.join("viewer/data/repos.json"));
    assert_eq!(entry(&repos, "beta")["changed"], 1);
    assert_eq!(entry(&repos, "alpha")["changed"], 0);

    // beta's source is gone: beta fails with one line, alpha still syncs, the exit code is 0.
    // Times are written to the second: wait one out, so that the failed sync is told from the last good one.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let moved = dir.path().join("beta-moved");
    std::fs::rename(&beta, &moved).expect("moves beta");
    let mut json_sync = sync.to_vec();
    json_sync.push("--json");
    let printed = ok(&home, &json_sync);
    let events: Vec<Value> = printed
        .lines()
        .map(|l| serde_json::from_str(l).expect("one JSON object per line"))
        .collect();
    assert_eq!(events[0]["event"], "start");
    let done: Vec<&Value> = events.iter().filter(|e| e["event"] == "done").collect();
    assert_eq!(done.len(), 2);
    let failed = done
        .iter()
        .find(|e| e["name"] == "beta")
        .expect("beta done");
    assert_eq!(failed["outcome"], "failed");
    assert!(
        failed["error"]
            .as_str()
            .expect("error")
            .contains("does not exist"),
        "{failed}"
    );
    assert_eq!(events.last().expect("end")["event"], "end");
    assert_eq!(events.last().expect("end")["failed"], 1);
    // The build step says how many merge requests follow, for a page to count them down.
    let build = events
        .iter()
        .position(|e| e["event"] == "step" && e["repo"] == "alpha" && e["step"] == "build")
        .expect("alpha's build step");
    let built = events[build + 1..]
        .iter()
        .take_while(|e| e["event"] != "step")
        .filter(|e| e["event"] == "mr" && e["outcome"] != "removed" && e["outcome"] != "note")
        .count();
    assert_eq!(events[build]["total"], built);
    let repos = read_json(&home.join("viewer/data/repos.json"));
    let b = entry(&repos, "beta");
    assert_eq!(b["outcome"], "failed");
    assert_eq!(b["open"], 1, "the last good index is still there");
    assert!(b["lastOk"] != b["lastSync"]);
    assert_eq!(entry(&repos, "alpha")["outcome"], "ok");

    // Every repository failing is a failure of the command.
    std::fs::rename(&alpha, dir.path().join("alpha-moved")).expect("moves alpha");
    let mut all = vec!["--home", home.to_str().expect("utf-8")];
    all.extend(sync);
    let (code, _) = shape(&all);
    assert_ne!(code, 0);
}

#[test]
fn settings_commands_check_their_input_and_round_trip() {
    if !git_available() {
        eprintln!("git is not available; skipping");
        return;
    }
    let dir = TempDir::new("settings");
    let home = dir.path().join("home");
    let source = dir.path().join("a clone with spaces");
    std::fs::create_dir_all(&source).expect("creates the clone");
    make_beta(&source);
    let h = home.to_str().expect("utf-8");

    // Values git could read as options, or other transports, are refused.
    for bad in [
        vec!["repo", "add", "x", "--source=-uhelp", "--json"],
        vec![
            "repo",
            "add",
            "x",
            "--source",
            "ext::sh -c touch% /tmp/x",
            "--json",
        ],
        vec!["repo", "add", "x", "--source", "file:///etc", "--json"],
        vec![
            "repo",
            "add",
            "Bad",
            "--source",
            "git@github.com:o/r.git",
            "--json",
        ],
        vec![
            "repo",
            "add",
            "x",
            "--source",
            "git@github.com:o/r.git",
            "--target=--orphan",
            "--json",
        ],
        vec![
            "platform",
            "add",
            "p",
            "--kind",
            "github",
            "--token-env",
            "ghp_not a name",
            "--json",
        ],
    ] {
        let mut args = vec!["--home", h];
        args.extend(bad.iter().copied());
        let (code, out) = shape(&args);
        assert_ne!(code, 0, "{bad:?} should fail");
        let reply: Value = serde_json::from_str(out.trim()).expect("JSON");
        assert_eq!(reply["ok"], false, "{out}");
        assert!(reply["error"].is_string());
    }
    assert!(!home.join("shape.toml").exists(), "nothing was written");

    ok(
        &home,
        &[
            "repo",
            "add",
            "beta",
            "--source",
            source.to_str().expect("utf-8"),
            "--disabled",
        ],
    );
    ok(
        &home,
        &[
            "repo",
            "add",
            "remote",
            "--source",
            "https://ann:secret@github.com/o/r.git",
            "--target",
            "develop",
        ],
    );
    let list: Value = serde_json::from_str(&ok(&home, &["repo", "list", "--json"])).expect("JSON");
    let remote = &list["repos"][1];
    assert_eq!(
        remote["source"], "https://github.com/o/r.git",
        "no password shown"
    );
    assert_eq!(remote["resolved"]["platform"]["kind"], "github");
    assert_eq!(remote["resolved"]["platformInferred"], true);
    assert_eq!(remote["resolved"]["project"], "o/r");
    assert_eq!(list["repos"][0]["enabled"], false);

    ok(
        &home,
        &[
            "repo",
            "set",
            "remote",
            "--clear",
            "target",
            "--branches",
            "false",
        ],
    );
    ok(&home, &["repo", "enable", "beta"]);
    let text = std::fs::read_to_string(home.join("shape.toml")).expect("settings");
    assert!(
        !text.contains("develop") && text.contains("branches = false"),
        "{text}"
    );
    let list: Value = serde_json::from_str(&ok(&home, &["repo", "list", "--json"])).expect("JSON");
    assert_eq!(list["repos"][0]["enabled"], true);

    // Sync only the local one (the other would need the network), then remove it with its files.
    let printed = ok(&home, &["sync", "beta", "--no-layout"]);
    assert!(printed.contains("beta: ok"), "{printed}");
    assert!(home.join("repos/beta.git").is_dir());
    let removed: Value =
        serde_json::from_str(&ok(&home, &["repo", "remove", "beta", "--purge", "--json"]))
            .expect("JSON");
    assert_eq!(removed["removed"].as_array().map(Vec::len), Some(2));
    assert!(!home.join("repos/beta.git").exists());
    assert!(!home.join("viewer/data/beta").exists());
    let repos = read_json(&home.join("viewer/data/repos.json"));
    assert_eq!(repos["repos"].as_array().map(Vec::len), Some(1));

    // Platforms: added, listed, refused while used, removed.
    ok(
        &home,
        &[
            "platform",
            "add",
            "gh",
            "--kind",
            "github",
            "--token-env",
            "SHAPE_TEST_GH_TOKEN",
        ],
    );
    ok(&home, &["repo", "set", "remote", "--platform", "gh"]);
    let list: Value =
        serde_json::from_str(&ok(&home, &["platform", "list", "--json"])).expect("JSON");
    assert_eq!(list["platforms"][0]["host"], "github.com");
    assert_eq!(list["platforms"][0]["tokenEnv"], "SHAPE_TEST_GH_TOKEN");
    assert_eq!(list["platforms"][0]["tokenSet"], false);
    let (code, _) = shape(&["--home", h, "platform", "remove", "gh"]);
    assert_ne!(code, 0, "used by remote");
    ok(&home, &["repo", "set", "remote", "--clear", "platform"]);
    ok(&home, &["platform", "remove", "gh"]);
}

#[test]
fn sync_builds_the_project_graph_of_the_target_and_reuses_it() {
    if !git_available() {
        eprintln!("git is not available; skipping");
        return;
    }
    let dir = TempDir::new("project");
    let source = dir.path().join("gamma");
    std::fs::create_dir_all(&source).expect("creates gamma");
    git(&source, &["init", "-q", "-b", "main"]);
    write(&source, "Cargo.toml", CARGO);
    write(&source, "src/lib.rs", &format!("{LIB}\npub mod store;\n"));
    write(&source, "src/store.rs", STORE);
    commit(&source, "first");
    git(&source, &["checkout", "-q", "-b", "fix"]);
    write(
        &source,
        "src/lib.rs",
        &format!("{LIB_GUARD}\npub mod store;\n"),
    );
    commit(&source, "Guard");
    git(&source, &["checkout", "-q", "main"]);
    let home = dir.path().join("home");
    ok(
        &home,
        &[
            "repo",
            "add",
            "gamma",
            "--source",
            source.to_str().expect("utf-8"),
        ],
    );

    let printed = ok(&home, &["sync", "--no-layout", "--json"]);
    let events: Vec<Value> = printed
        .lines()
        .map(|l| serde_json::from_str(l).expect("one JSON object per line"))
        .collect();
    let steps: Vec<&str> = events
        .iter()
        .filter(|e| e["event"] == "step")
        .filter_map(|e| e["step"].as_str())
        .collect();
    assert_eq!(steps, ["fetch", "list", "build", "project", "layout"]);

    let data = home.join("viewer/data/gamma");
    let file = data.join("project.json");
    let graph = read_json(&file);
    assert!(graph["base"].is_null(), "a snapshot");
    assert_eq!(graph["repo"], "gamma");
    assert_eq!(graph["head"]["ref"], "main");
    let classes: Vec<&Value> = graph["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .filter(|n| n["kind"] == "class")
        .collect();
    assert!(
        classes.iter().all(|c| c["project"] == "rust"),
        "{classes:?}"
    );
    assert_eq!(
        graph["projects"],
        serde_json::json!([{ "id": "rust", "path": "", "lang": "rust", "classes": classes.len() }])
    );
    // The merge request graphs carry projects too.
    let fix = read_json(&data.join("fix.json"));
    assert_eq!(fix["projects"][0]["id"], "rust");

    let index = read_json(&data.join("index.json"));
    assert_eq!(index["version"], 4);
    let project = &index["project"];
    assert_eq!(project["graph"], "project.json");
    let main = String::from_utf8(
        Command::new("git")
            .arg("-C")
            .arg(&source)
            .args(["rev-parse", "main"])
            .output()
            .expect("git runs")
            .stdout,
    )
    .expect("utf-8");
    assert_eq!(project["commit"], main.trim());
    assert!(project["date"].as_str().is_some_and(|d| d.contains('T')));
    let summary = &project["summary"];
    assert_eq!(summary["classes"], classes.len());
    assert_eq!(
        summary["modules"], 2,
        "crate.store, and crate for what sits right in it"
    );
    assert_eq!(summary["libraries"], 0);
    assert!(summary["links"].is_u64() && summary["entryPoints"].is_u64());
    assert_eq!(
        project["projects"],
        serde_json::json!([{ "id": "rust", "path": "", "lang": "rust", "modules": 2,
                             "classes": classes.len(), "entryPoints": summary["entryPoints"] }])
    );
    let repos = read_json(&home.join("viewer/data/repos.json"));
    assert_eq!(entry(&repos, "gamma")["classes"], classes.len());
    assert_eq!(entry(&repos, "gamma")["modules"], 2);

    // Nothing moved: the project graph is reused as it is.
    let written = std::fs::metadata(&file)
        .and_then(|m| m.modified())
        .expect("mtime");
    let text = std::fs::read_to_string(&file).expect("reads");
    ok(&home, &["sync", "--no-layout"]);
    assert_eq!(
        std::fs::metadata(&file)
            .and_then(|m| m.modified())
            .expect("mtime"),
        written
    );
    assert_eq!(std::fs::read_to_string(&file).expect("reads"), text);
    assert_eq!(read_json(&data.join("index.json"))["project"], *project);

    // The target moves: the project graph is built again.
    write(
        &source,
        "src/lib.rs",
        &format!("{LIB_TWICE}\npub mod store;\n"),
    );
    commit(&source, "Twice");
    ok(&home, &["sync", "--no-layout"]);
    let moved = read_json(&data.join("index.json"));
    assert_ne!(moved["project"]["commit"], project["commit"]);
    assert_ne!(std::fs::read_to_string(&file).expect("reads"), text);
}
