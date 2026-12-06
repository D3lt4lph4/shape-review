//! Integration test: settings commands and `shape sync` on two local repositories, one on a
//! (fixture) GitLab platform with a merge request from a fork, one plain git.

mod common;

use common::test_db::TestSchema;
use common::{git, git_available, read_json, write, TempDir};
use serde_json::Value;
use shape::hosting::db::Db;
use shape::hosting::settings::Settings;
use shape::review::state;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Duration;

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

/// A home folder inside a temporary folder, and the schema of the test database its commands
/// keep their settings in. It is the `Path` of the folder for everything else.
struct Home {
    path: PathBuf,
    schema: TestSchema,
}

impl Home {
    fn new(dir: &TempDir) -> Home {
        Home {
            path: dir.path().join("home"),
            schema: TestSchema::new("repositories"),
        }
    }

    fn url(&self) -> &str {
        self.schema.url()
    }
}

impl std::ops::Deref for Home {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

/// `shape` with `args`, keeping its settings in the database at `url` (none when empty).
fn command(url: &str, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_shape"));
    command.args(args).env_remove("SHAPE_DATABASE_URL");
    if !url.is_empty() {
        command.env("SHAPE_DATABASE_URL", url);
    }
    command
}

/// Runs `shape` against the database at `url` and returns its exit code and standard output.
fn shape(url: &str, args: &[&str]) -> (i32, String) {
    let output = command(url, args).output().expect("shape runs");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
    )
}

/// Runs `shape --home <home> ...` and fails the test unless it succeeds.
fn ok(home: &Home, args: &[&str]) -> String {
    let mut all = vec!["--home", home.to_str().expect("utf-8 path")];
    all.extend(args);
    let (code, out) = shape(home.url(), &all);
    assert_eq!(code, 0, "shape {args:?} failed: {out}");
    out
}

/// The database of the home's commands.
fn db(home: &Home) -> Db {
    Db::connect(home.url(), Duration::from_secs(10)).expect("connects")
}

/// The settings the home's commands keep.
fn settings_of(home: &Home) -> Settings {
    state::settings::read(&mut *db(home).conn().expect("a connection")).expect("reads")
}

/// The last sync result of every repository, as `{"repos": [...]}`, the shape `repos.json` had.
fn repos_of(home: &Home) -> Value {
    let results =
        state::settings::results(&mut *db(home).conn().expect("a connection")).expect("reads");
    serde_json::json!({ "repos": results })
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
    let home = Home::new(&dir);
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
    // Both are listed before any sync.
    let repos = repos_of(&home);
    assert!(entry(&repos, "beta")["lastSync"].is_null());

    // First sync.
    let sync = ["sync", "--api-json", api.as_str()];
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

    let repos = repos_of(&home);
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
    assert!(a["lastSync"].is_string() && a["lastOk"] == a["lastSync"]);

    // Second sync: nothing moved.
    let printed = ok(&home, &sync);
    assert!(!printed.contains("  built"), "{printed}");
    assert!(printed.contains("reused  feature/store"), "{printed}");
    let repos = repos_of(&home);
    assert_eq!(entry(&repos, "alpha")["changed"], 0);
    assert_eq!(entry(&repos, "beta")["changed"], 0);

    // The branch of beta moves: one changed there, none in alpha.
    git(&beta, &["checkout", "-q", "fix"]);
    write(&beta, "src/lib.rs", LIB_TWICE);
    commit(&beta, "Twice instead");
    git(&beta, &["checkout", "-q", "main"]);
    ok(&home, &sync);
    let repos = repos_of(&home);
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
    let repos = repos_of(&home);
    let b = entry(&repos, "beta");
    assert_eq!(b["outcome"], "failed");
    assert_eq!(b["open"], 1, "the last good index is still there");
    assert!(b["lastOk"] != b["lastSync"]);
    assert_eq!(entry(&repos, "alpha")["outcome"], "ok");

    // Every repository failing is a failure of the command.
    std::fs::rename(&alpha, dir.path().join("alpha-moved")).expect("moves alpha");
    let mut all = vec!["--home", home.to_str().expect("utf-8")];
    all.extend(sync);
    let (code, _) = shape(home.url(), &all);
    assert_ne!(code, 0);
}

#[test]
fn settings_commands_check_their_input_and_round_trip() {
    if !git_available() {
        eprintln!("git is not available; skipping");
        return;
    }
    let dir = TempDir::new("settings");
    let home = Home::new(&dir);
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
    ] {
        let mut args = vec!["--home", h];
        args.extend(bad.iter().copied());
        let (code, out) = shape(home.url(), &args);
        assert_ne!(code, 0, "{bad:?} should fail");
        let reply: Value = serde_json::from_str(out.trim()).expect("JSON");
        assert_eq!(reply["ok"], false, "{out}");
        assert!(reply["error"].is_string());
    }
    assert_eq!(
        settings_of(&home),
        Settings::default(),
        "nothing was written"
    );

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
    let remote = settings_of(&home).repo("remote").cloned().expect("listed");
    assert!(remote.target.is_none() && !remote.branches, "{remote:?}");
    let list: Value = serde_json::from_str(&ok(&home, &["repo", "list", "--json"])).expect("JSON");
    assert_eq!(list["repos"][0]["enabled"], true);

    // Sync only the local one (the other would need the network), then remove it with its files.
    let printed = ok(&home, &["sync", "beta"]);
    assert!(printed.contains("beta: ok"), "{printed}");
    assert!(home.join("repos/beta.git").is_dir());
    let removed: Value =
        serde_json::from_str(&ok(&home, &["repo", "remove", "beta", "--purge", "--json"]))
            .expect("JSON");
    assert_eq!(removed["removed"].as_array().map(Vec::len), Some(2));
    assert!(!home.join("repos/beta.git").exists());
    assert!(!home.join("viewer/data/beta").exists());
    let repos = repos_of(&home);
    assert_eq!(repos["repos"].as_array().map(Vec::len), Some(1));

    // Platforms: added, listed, refused while used, removed.
    ok(&home, &["platform", "add", "gh", "--kind", "github"]);
    // The option that named an environment variable is gone.
    let old = output(command(
        home.url(),
        &[
            "--home",
            h,
            "platform",
            "add",
            "p",
            "--kind",
            "github",
            "--token-env",
            "X",
        ],
    ));
    assert_eq!(old.status.code(), Some(2), "{old:?}");
    ok(&home, &["repo", "set", "remote", "--platform", "gh"]);
    let list: Value =
        serde_json::from_str(&ok(&home, &["platform", "list", "--json"])).expect("JSON");
    assert_eq!(list["platforms"][0]["host"], "github.com");
    assert!(list["platforms"][0].get("tokenEnv").is_none());
    assert_eq!(list["platforms"][0]["tokenSet"], false);
    let (code, _) = shape(home.url(), &["--home", h, "platform", "remove", "gh"]);
    assert_ne!(code, 0, "used by remote");
    ok(&home, &["repo", "set", "remote", "--clear", "platform"]);
    ok(&home, &["platform", "remove", "gh"]);
    // An unknown platform is refused as its token is: the same line, exit code 1.
    let gone = command(home.url(), &["--home", h, "platform", "remove", "gh"])
        .output()
        .expect("shape runs");
    assert_eq!(gone.status.code(), Some(1), "{gone:?}");
    assert_eq!(
        String::from_utf8_lossy(&gone.stderr),
        "error: there is no platform called `gh`\n"
    );
    let (code, out) = shape(
        home.url(),
        &["--home", h, "platform", "remove", "gh", "--json"],
    );
    assert_eq!(code, 1);
    assert_eq!(
        serde_json::from_str::<Value>(&out).expect("JSON"),
        serde_json::json!({ "ok": false, "error": "there is no platform called `gh`" })
    );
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
    let home = Home::new(&dir);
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

    let printed = ok(&home, &["sync", "--json"]);
    let events: Vec<Value> = printed
        .lines()
        .map(|l| serde_json::from_str(l).expect("one JSON object per line"))
        .collect();
    let steps: Vec<&str> = events
        .iter()
        .filter(|e| e["event"] == "step")
        .filter_map(|e| e["step"].as_str())
        .collect();
    assert_eq!(steps, ["fetch", "list", "build", "project"]);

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
    let repos = repos_of(&home);
    assert_eq!(entry(&repos, "gamma")["classes"], classes.len());
    assert_eq!(entry(&repos, "gamma")["modules"], 2);

    // The map layouts older versions wrote beside the graphs are deleted by the next sync; other
    // files, and a folder whose name looks like one, stay.
    for old in ["fix.layout.json", "project.layout.json"] {
        write(&data, old, "{}");
    }
    write(&data, "notes.txt", "kept");
    std::fs::create_dir_all(data.join("kept.layout.json")).expect("creates a folder");

    // Nothing moved: the project graph is reused as it is.
    let written = std::fs::metadata(&file)
        .and_then(|m| m.modified())
        .expect("mtime");
    let text = std::fs::read_to_string(&file).expect("reads");
    ok(&home, &["sync"]);
    assert_eq!(
        std::fs::metadata(&file)
            .and_then(|m| m.modified())
            .expect("mtime"),
        written
    );
    assert_eq!(std::fs::read_to_string(&file).expect("reads"), text);
    assert_eq!(read_json(&data.join("index.json"))["project"], *project);
    assert!(!data.join("fix.layout.json").exists() && !data.join("project.layout.json").exists());
    assert!(data.join("notes.txt").is_file() && data.join("kept.layout.json").is_dir());
    assert!(data.join("fix.json").is_file());

    // The target moves: the project graph is built again.
    write(
        &source,
        "src/lib.rs",
        &format!("{LIB_TWICE}\npub mod store;\n"),
    );
    commit(&source, "Twice");
    ok(&home, &["sync"]);
    let moved = read_json(&data.join("index.json"));
    assert_ne!(moved["project"]["commit"], project["commit"]);
    assert_ne!(std::fs::read_to_string(&file).expect("reads"), text);
}

/// Runs `shape` and returns its whole output.
fn output(mut command: Command) -> Output {
    command.output().expect("shape runs")
}

#[test]
fn the_settings_commands_and_the_sync_need_a_database() {
    let dir = TempDir::new("no-database");
    let home = dir.path().join("home");
    let h = home.to_str().expect("utf-8");
    let line = "no database: set SHAPE_DATABASE_URL or --database-url";
    for args in [
        vec!["repo", "list"],
        vec!["platform", "list"],
        vec!["repo", "add", "x", "--source", "git@github.com:o/r.git"],
        vec!["sync"],
    ] {
        let mut all = vec!["--home", h];
        all.extend(&args);
        let plain = output(command("", &all));
        assert_eq!(plain.status.code(), Some(1), "{args:?}");
        assert!(plain.stdout.is_empty(), "{args:?}");
        assert_eq!(
            String::from_utf8_lossy(&plain.stderr),
            format!("error: {line}\n"),
            "{args:?}"
        );
        all.push("--json");
        let json = output(command("", &all));
        assert_eq!(json.status.code(), Some(1), "{args:?}");
        let reply: Value = serde_json::from_slice(&json.stdout).expect("JSON");
        assert_eq!(reply, serde_json::json!({ "ok": false, "error": line }));
    }
    assert!(!home.exists(), "nothing was written");
}

/// Holds the lock of the sync as another program's sync would, on a connection of its own.
fn hold_sync_lock(home: &Home) -> postgres::Client {
    let mut client = home.schema.client();
    client
        .execute(
            "SELECT pg_advisory_lock($1, hashtext(current_schema()))",
            &[&shape::review::sync::lock::LOCK_CLASS],
        )
        .expect("locks");
    client
}

#[test]
fn a_sync_is_refused_while_another_runs() {
    let dir = TempDir::new("sync-lock");
    let home = Home::new(&dir);
    ok(&home, &["repo", "list"]);
    let h = home.to_str().expect("utf-8");
    let held = hold_sync_lock(&home);
    let (code, out) = shape(home.url(), &["--home", h, "sync", "--json"]);
    assert_eq!(code, 1);
    assert_eq!(
        out,
        "{\"error\":\"a sync is already running\",\"ok\":false}\n"
    );
    let plain = output(command(home.url(), &["--home", h, "sync"]));
    assert_eq!(plain.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&plain.stderr),
        "error: a sync is already running\n"
    );
    // The other program's connection drops: its lock goes with it.
    drop(held);
    let started = std::time::Instant::now();
    loop {
        let (code, out) = shape(home.url(), &["--home", h, "sync", "--json"]);
        if code == 0 {
            assert!(
                out.ends_with("{\"event\":\"end\",\"ok\":0,\"failed\":0}\n"),
                "{out}"
            );
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(10), "{out}");
        std::thread::sleep(Duration::from_millis(50));
    }
    // A sync that ended gave its lock back.
    let (code, _) = shape(home.url(), &["--home", h, "sync"]);
    assert_eq!(code, 0);
}

#[test]
fn two_commands_starting_together_import_the_old_files_once() {
    let dir = TempDir::new("import-race");
    let home = Home::new(&dir);
    write(
        &home,
        "shape.toml",
        "[[platform]]\nname = \"plain\"\nkind = \"git\"\n\n\
         [[repo]]\nname = \"b\"\nsource = \"git@example.com:o/b.git\"\nplatform = \"plain\"\n\n\
         [[repo]]\nname = \"a\"\nsource = \"git@example.com:o/a.git\"\nenabled = false\n",
    );
    write(
        &home,
        "viewer/data/repos.json",
        r#"{"version":1,"updated":"2026-12-06T08:00:00Z","repos":[
  {"name":"a","enabled":false,"platform":null,"project":null,"source":"x","sourceKind":"url",
   "target":"main","folder":"a","lastSync":"2026-12-06T08:00:00Z","lastOk":null,"outcome":"failed",
   "error":"fetch failed","via":null,"note":null,"open":0,"mrs":0,"branches":0,"changed":0,
   "failed":0,"layout":null,"seconds":0.5}]}"#,
    );
    let h = home.to_str().expect("utf-8");
    let commands: Vec<_> = (0..3)
        .map(|_| {
            command(home.url(), &["--home", h, "repo", "list", "--json"])
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .expect("shape starts")
        })
        .collect();
    let done: Vec<Output> = commands
        .into_iter()
        .map(|c| c.wait_with_output().expect("shape ends"))
        .collect();
    let mut imported = 0;
    for out in &done {
        assert!(out.status.success(), "{out:?}");
        let listed: Value = serde_json::from_slice(&out.stdout).expect("JSON");
        let names: Vec<&str> = listed["repos"]
            .as_array()
            .expect("a list")
            .iter()
            .filter_map(|r| r["name"].as_str())
            .collect();
        assert_eq!(names, ["b", "a"]);
        let stderr = String::from_utf8_lossy(&out.stderr);
        if stderr.contains("imported") {
            imported += 1;
            assert!(
                stderr.starts_with("imported 1 platforms, 2 repositories and 1 sync results"),
                "{stderr}"
            );
            assert_eq!(stderr.lines().count(), 1, "{stderr}");
        } else {
            assert!(stderr.is_empty(), "{stderr}");
        }
    }
    assert_eq!(imported, 1);
    assert!(!home.join("shape.toml").exists());
    assert!(home.join("shape.toml.imported").is_file());
    assert!(home.join("viewer/data/repos.json.imported").is_file());
    let repos = repos_of(&home);
    assert_eq!(entry(&repos, "a")["error"], "fetch failed");
    assert_eq!(entry(&repos, "a")["enabled"], false);
    // Started again, nothing more is imported.
    let again = output(command(home.url(), &["--home", h, "platform", "list"]));
    assert!(
        again.status.success() && again.stderr.is_empty(),
        "{again:?}"
    );
}

/// Runs `shape --home <home> ...` with `input` on its standard input.
fn with_input(home: &Home, args: &[&str], input: &str) -> Output {
    use std::io::Write;
    let mut all = vec!["--home", home.to_str().expect("utf-8 path")];
    all.extend(args);
    let mut child = command(home.url(), &all)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("shape starts");
    let mut stdin = child.stdin.take().expect("piped");
    stdin.write_all(input.as_bytes()).expect("writes");
    drop(stdin);
    child.wait_with_output().expect("shape ends")
}

/// The JSON events a `shape sync --json` printed.
fn events_of(printed: &[u8]) -> Vec<Value> {
    String::from_utf8_lossy(printed)
        .lines()
        .map(|l| serde_json::from_str(l).expect("one JSON object per line"))
        .collect()
}

#[test]
fn a_platform_token_is_read_from_standard_input_and_kept_sealed() {
    if !git_available() {
        eprintln!("git is not available; skipping");
        return;
    }
    let marker = "made-up-cli-marker-73b2";
    let dir = TempDir::new("token");
    let home = Home::new(&dir);
    let source = dir.path().join("beta");
    std::fs::create_dir_all(&source).expect("creates the clone");
    make_beta(&source);
    let h = home.to_str().expect("utf-8").to_string();
    // Everything the commands print, searched for the token at the end.
    let mut printed: Vec<u8> = Vec::new();
    let mut keep = |out: &Output| {
        printed.extend_from_slice(&out.stdout);
        printed.extend_from_slice(&out.stderr);
    };

    // `.invalid` never resolves: the API is tried and fails without leaving the computer.
    for args in [
        vec![
            "platform",
            "add",
            "hub",
            "--kind",
            "github",
            "--host",
            "ghe.invalid",
            "--no-cli",
        ],
        vec!["platform", "add", "plain", "--kind", "git"],
    ] {
        ok(&home, &args);
    }
    let set = with_input(&home, &["platform", "token", "hub"], &format!("{marker}\n"));
    keep(&set);
    assert!(set.status.success(), "{set:?}");
    assert_eq!(
        String::from_utf8_lossy(&set.stdout),
        "token of platform hub set\n"
    );
    assert!(set.stderr.is_empty(), "{set:?}");
    assert!(home.join("secret.key").is_file());
    let json = with_input(
        &home,
        &["platform", "token", "hub", "--json"],
        &format!("  {marker}\r\n"),
    );
    keep(&json);
    let reply: Value = serde_json::from_slice(&json.stdout).expect("JSON");
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["platform"]["name"], "hub");
    assert_eq!(reply["platform"]["tokenSet"], true);

    let list = output(command(home.url(), &["--home", &h, "platform", "list"]));
    keep(&list);
    let text = String::from_utf8_lossy(&list.stdout).into_owned();
    assert!(
        text.starts_with("hub  github ghe.invalid  cli: off  token: set\nplain  git   cli: "),
        "{text}"
    );
    assert!(text.ends_with("  token: none\n"), "{text}");
    let list = output(command(
        home.url(),
        &["--home", &h, "platform", "list", "--json"],
    ));
    keep(&list);
    let list: Value = serde_json::from_slice(&list.stdout).expect("JSON");
    assert_eq!(list["platforms"][0]["tokenSet"], true);
    assert_eq!(list["platforms"][1]["tokenSet"], false);
    assert!(list["platforms"][0].get("tokenEnv").is_none());

    // The row holds the sealed token: format byte, nonce, ciphertext and tag, and when it was set.
    let row = home
        .schema
        .client()
        .query_one(
            "SELECT token, token_set FROM platform WHERE name = 'hub'",
            &[],
        )
        .expect("reads");
    let sealed: Vec<u8> = row.get(0);
    let when: String = row.get(1);
    assert_eq!(sealed[0], 1, "the format byte");
    assert_eq!(sealed.len(), 1 + 24 + marker.len() + 16);
    assert!(when.ends_with('Z'), "{when}");

    // Refusals, none of which repeats what was given.
    for (args, input, expected) in [
        (
            vec!["platform", "token", "hub"],
            String::new(),
            "the token is empty",
        ),
        (
            vec!["platform", "token", "hub"],
            "\n".to_string(),
            "the token is empty",
        ),
        (
            vec!["platform", "token", "hub"],
            format!("{marker} x\n"),
            "the token holds a space, a control character or a character that is not ASCII",
        ),
        (
            vec!["platform", "token", "hub"],
            format!("{marker}{}\n", "x".repeat(4096)),
            "the token is longer than 4096 bytes",
        ),
        (
            vec!["platform", "token", "plain"],
            format!("{marker}\n"),
            "a git platform has no API: it takes no token",
        ),
        (
            vec!["platform", "token", "nope"],
            format!("{marker}\n"),
            "there is no platform called `nope`",
        ),
    ] {
        let refused = with_input(&home, &args, &input);
        keep(&refused);
        assert_eq!(refused.status.code(), Some(1), "{args:?}");
        assert_eq!(
            String::from_utf8_lossy(&refused.stderr),
            format!("error: {expected}\n"),
            "{args:?}"
        );
    }

    // The sync opens it with the key file and hands it to the API reader.
    ok(
        &home,
        &[
            "repo",
            "add",
            "beta",
            "--source",
            source.to_str().expect("utf-8"),
            "--platform",
            "hub",
            "--project",
            "o/beta",
        ],
    );
    let synced = output(command(home.url(), &["--home", &h, "sync", "--json"]));
    keep(&synced);
    assert!(synced.status.success(), "{synced:?}");
    let events = events_of(&synced.stdout);
    let notes: Vec<&str> = events
        .iter()
        .filter(|e| e["event"] == "note")
        .filter_map(|e| e["message"].as_str())
        .collect();
    assert!(
        notes
            .iter()
            .any(|n| n.starts_with("no merge request titles: token: ")),
        "{notes:?}"
    );

    // Another key: the token cannot be read, the sync says so and carries on.
    std::fs::write(home.join("secret.key"), [9u8; 32]).expect("writes");
    let synced = output(command(home.url(), &["--home", &h, "sync", "--json"]));
    keep(&synced);
    assert!(synced.status.success(), "{synced:?}");
    let events = events_of(&synced.stdout);
    assert!(
        events.iter().any(|e| e["event"] == "note"
            && e["message"] == "the stored token of platform `hub` cannot be read: set it again"),
        "{events:?}"
    );
    let done = events.iter().find(|e| e["event"] == "done").expect("done");
    assert_eq!(done["outcome"], "ok");
    // The listing says so too, as text and as JSON.
    let list = output(command(home.url(), &["--home", &h, "platform", "list"]));
    keep(&list);
    let text = String::from_utf8_lossy(&list.stdout).into_owned();
    assert!(
        text.starts_with("hub  github ghe.invalid  cli: off  token: set, unreadable\n"),
        "{text}"
    );
    let list = output(command(
        home.url(),
        &["--home", &h, "platform", "list", "--json"],
    ));
    keep(&list);
    let list: Value = serde_json::from_slice(&list.stdout).expect("JSON");
    assert_eq!(list["platforms"][0]["tokenSet"], true);
    assert_eq!(list["platforms"][0]["tokenReadable"], false);
    assert!(list["platforms"][1].get("tokenReadable").is_none());

    // Cleared, then cleared again.
    for expected in [
        "token of platform hub removed\n",
        "platform hub had no token\n",
    ] {
        let cleared = output(command(
            home.url(),
            &["--home", &h, "platform", "token", "hub", "--clear"],
        ));
        keep(&cleared);
        assert_eq!(String::from_utf8_lossy(&cleared.stdout), expected);
    }
    // Set again, then the platform moves to another host: the token goes.
    keep(&with_input(&home, &["platform", "token", "hub"], marker));
    let moved = output(command(
        home.url(),
        &[
            "--home",
            &h,
            "platform",
            "add",
            "hub",
            "--kind",
            "github",
            "--host",
            "ghe2.invalid",
            "--no-cli",
            "--replace",
        ],
    ));
    keep(&moved);
    assert_eq!(
        String::from_utf8_lossy(&moved.stdout),
        "platform hub saved; its token was removed, as it was set for another kind or host\n"
    );
    assert_eq!(settings_of(&home).platforms.len(), 2);
    keep(&with_input(&home, &["platform", "token", "hub"], marker));

    // The token is nowhere: not in what was printed, the files of the home or the database.
    assert!(!String::from_utf8_lossy(&printed).contains(marker));
    assert_eq!(common::files_holding(&home, marker), Vec::<PathBuf>::new());
    let dump = common::pg_dump(&home.schema);
    assert!(dump.contains("CREATE TABLE"), "{dump}");
    assert!(!dump.contains(marker));
}
