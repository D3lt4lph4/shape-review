//! Integration test: builds a git repository with a target branch and a few others, runs
//! `shape mrs` on it three times and checks the index and graph files it writes.

mod common;

use common::{git, git_available, read_json, run_shape, write, TempDir};
use serde_json::Value;
use std::path::Path;
use std::process::Command;

const CARGO: &str = "[package]\nname = \"tiny\"\nversion = \"0.1.0\"\n";

const LIB: &str = "//! Tiny.\n\n/// Counts.\npub fn count(x: usize) -> usize {\n    x\n}\n";

const LIB_MAIN: &str = "//! Tiny.\n\n/// Counts.\npub fn count(x: usize) -> usize {\n    x\n}\n\n/// Doubles.\npub fn twice(x: usize) -> usize {\n    x * 2\n}\n";

const LIB_STALE: &str = "//! Tiny.\n\n/// Counts.\npub fn count(x: usize) -> usize {\n    if x > 1 {\n        x\n    } else {\n        0\n    }\n}\n";

const LIB_FEATURE: &str = "//! Tiny.\n\npub mod store;\n\nuse store::Store;\n\n/// Counts.\npub fn count(x: usize) -> usize {\n    let store = Store::open();\n    store.size() + x\n}\n\n/// Doubles.\npub fn twice(x: usize) -> usize {\n    x * 2\n}\n";

const STORE: &str = "//! Where things are kept.\n\n/// A store.\npub struct Store {\n    items: Vec<String>,\n}\n\nimpl Store {\n    /// Opens it.\n    pub fn open() -> Self {\n        Store { items: vec![] }\n    }\n\n    /// How many items.\n    pub fn size(&self) -> usize {\n        self.items.iter().filter(|i| !i.is_empty() && i.len() > 1).count()\n    }\n}\n";

/// Commits everything with a fixed date, so that "newest first" is known.
fn commit(repo: &Path, message: &str, date: &str) {
    git(repo, &["add", "-A"]);
    let status = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(["commit", "-q", "-m", message])
        .env("GIT_AUTHOR_DATE", date)
        .env("GIT_COMMITTER_DATE", date)
        .status()
        .expect("git runs");
    assert!(status.success(), "commit {message} failed");
}

fn rev(repo: &Path, name: &str) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["rev-parse", name])
        .output()
        .expect("git runs");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// main: first, then twice; `done` merged into main; `old-fix` cut from the first commit and
/// never merged (main moved on since); `feature/store` ahead of main by two commits, also seen
/// as `origin/feature/store` at the same commit; `origin/HEAD` points at `origin/main`.
fn make_repo(repo: &Path) -> String {
    git(repo, &["init", "-q", "-b", "main"]);
    write(repo, "Cargo.toml", CARGO);
    write(repo, "src/lib.rs", LIB);
    commit(repo, "first", "2026-01-01T10:00:00+00:00");
    let first = rev(repo, "HEAD");

    git(repo, &["checkout", "-q", "-b", "old-fix"]);
    write(repo, "src/lib.rs", LIB_STALE);
    commit(repo, "Guard small counts", "2026-01-02T10:00:00+00:00");

    git(repo, &["checkout", "-q", "main"]);
    write(repo, "src/lib.rs", LIB_MAIN);
    commit(repo, "Add twice", "2026-01-03T10:00:00+00:00");

    git(repo, &["checkout", "-q", "-b", "done"]);
    write(repo, "README.md", "Tiny.\n");
    commit(repo, "Add a readme", "2026-01-04T10:00:00+00:00");
    git(repo, &["checkout", "-q", "main"]);
    git(repo, &["merge", "-q", "--ff-only", "done"]);

    git(repo, &["checkout", "-q", "-b", "feature/store"]);
    write(repo, "src/store.rs", STORE);
    commit(repo, "Add the store", "2026-01-05T10:00:00+00:00");
    write(repo, "src/lib.rs", LIB_FEATURE);
    commit(repo, "Count through the store", "2026-01-06T10:00:00+00:00");
    git(repo, &["checkout", "-q", "main"]);

    let feature = rev(repo, "feature/store");
    let main = rev(repo, "main");
    git(
        repo,
        &["update-ref", "refs/remotes/origin/feature/store", &feature],
    );
    git(repo, &["update-ref", "refs/remotes/origin/main", &main]);
    git(
        repo,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    first
}

fn mr<'a>(index: &'a Value, branch: &str) -> &'a Value {
    index["mrs"]
        .as_array()
        .expect("mrs is an array")
        .iter()
        .find(|m| m["branch"] == branch)
        .unwrap_or_else(|| panic!("no merge request {branch}"))
}

#[test]
fn lists_builds_reuses_and_removes_merge_requests() {
    if !git_available() {
        eprintln!("git is not available; skipping");
        return;
    }
    let dir = TempDir::new("mrs");
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo).expect("creates repo dir");
    let first = make_repo(&repo);
    let out = dir.path().join("out");
    let args = [
        "mrs",
        "--repo",
        repo.to_str().expect("utf-8 path"),
        "--out-dir",
        out.to_str().expect("utf-8 path"),
    ];

    // First run: the target is found from origin/HEAD; `done` is merged and `main` is the
    // target, so two merge requests are left, newest head commit first.
    let printed = run_shape(&args);
    assert!(printed.contains("built   feature/store"), "{printed}");
    assert!(printed.contains("built   old-fix"), "{printed}");
    let index = read_json(&out.join("index.json"));
    assert_eq!(index["version"], 4);
    assert_eq!(index["lang"], "rust");
    assert_eq!(index["graphVersion"], 14);
    assert_eq!(index["target"]["ref"], "main");
    let branches: Vec<&str> = index["mrs"]
        .as_array()
        .expect("mrs is an array")
        .iter()
        .map(|m| m["branch"].as_str().expect("branch"))
        .collect();
    assert_eq!(branches, ["feature/store", "old-fix"]);

    let feature = mr(&index, "feature/store");
    assert_eq!(feature["id"], "feature-store");
    assert_eq!(feature["graph"], "feature-store.json");
    assert_eq!(feature["ahead"], 2);
    assert_eq!(feature["subject"], "Count through the store");
    assert_eq!(feature["author"], "Test");
    assert!(feature["date"]
        .as_str()
        .expect("date")
        .starts_with("2026-01-06T10:00:00"));
    assert!(feature.get("title").is_none());
    let summary = &feature["summary"];
    assert_eq!(summary["classes"]["added"], 1);
    assert_eq!(summary["classes"]["changed"], 1);
    assert_eq!(summary["entryPoints"]["total"], 2);
    assert_eq!(summary["entryPoints"]["touched"], 1);
    assert_eq!(summary["heaviest"]["class"], "Store");
    assert_eq!(summary["heaviest"]["method"], "size");
    assert_eq!(summary["heaviest"]["status"], "added");

    // The stale branch is compared from where it left main, not from main's tip, so `twice`
    // (added to main later) does not show up as removed.
    let stale = mr(&index, "old-fix");
    assert_eq!(stale["base"], first);
    assert_eq!(stale["ahead"], 1);
    assert_eq!(stale["summary"]["heavier"]["count"], 1);
    assert_eq!(stale["summary"]["heavier"]["largest"]["method"], "count");
    assert_eq!(stale["summary"]["heavier"]["largest"]["before"], 0);
    assert_eq!(stale["summary"]["heavier"]["largest"]["after"], 1);
    let graph = read_json(&out.join("old-fix.json"));
    assert_eq!(graph["head"]["ref"], "old-fix");
    assert_eq!(graph["base"]["ref"], "merge-base main");
    let removed: Vec<&Value> = graph["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .flat_map(|n| n["methods"].as_array().into_iter().flatten())
        .filter(|m| m["status"] == "removed")
        .collect();
    assert!(removed.is_empty(), "nothing is removed: {removed:?}");
    // The changed method carries its lines at both sides.
    assert_eq!(index["source"], "changed");
    let count = graph["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .flat_map(|n| n["methods"].as_array().into_iter().flatten())
        .find(|m| m["name"] == "count")
        .expect("count");
    assert_eq!(count["status"], "changed");
    assert!(count["source"]
        .as_str()
        .expect("source")
        .contains("    if x > 1 {"));
    assert_eq!(
        count["sourceBefore"],
        "pub fn count(x: usize) -> usize {\n    x\n}"
    );

    // Second run: nothing moved, so everything is reused.
    std::fs::write(out.join("review.json"), "{}").expect("writes review state");
    let printed = run_shape(&args);
    assert!(printed.contains("reused  feature/store"), "{printed}");
    assert!(printed.contains("reused  old-fix"), "{printed}");
    assert!(!printed.contains("built"), "{printed}");
    assert_eq!(read_json(&out.join("index.json"))["mrs"], index["mrs"]);

    // Third run: the stale branch is gone, so its graph file goes too; the review state stays.
    git(&repo, &["branch", "-q", "-D", "old-fix"]);
    let printed = run_shape(&args);
    assert!(printed.contains("removed old-fix"), "{printed}");
    assert!(printed.contains("reused  feature/store"), "{printed}");
    assert!(!out.join("old-fix.json").exists());
    assert!(out.join("feature-store.json").exists());
    assert!(out.join("review.json").exists());
    assert_eq!(
        read_json(&out.join("index.json"))["mrs"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );

    // Fourth run: a graph built with source is not what `--source none` asks for.
    let mut without = args.to_vec();
    without.extend(["--source", "none"]);
    let printed = run_shape(&without);
    assert!(printed.contains("built   feature/store"), "{printed}");
    assert_eq!(read_json(&out.join("index.json"))["source"], "none");
    let graph = std::fs::read_to_string(out.join("feature-store.json")).expect("graph");
    assert!(!graph.contains("\"source\""), "no method carries source");
}

/// What `gh pr list --json ...` would print for the repository of `make_repo`: a draft pull
/// request for `feature/store` into `old-fix`, and one for `old-fix` into a branch that is not
/// known here.
const PULL_REQUESTS: &str = r#"[
  {"number": 7, "title": "Keep things in a store", "url": "https://github.com/o/tiny/pull/7",
   "state": "OPEN", "isDraft": true, "headRefName": "feature/store", "baseRefName": "old-fix",
   "author": {"login": "ann"}, "updatedAt": "2026-01-06T10:00:00Z"},
  {"number": 9, "title": "Guard small counts", "url": "https://github.com/o/tiny/pull/9",
   "state": "OPEN", "isDraft": false, "headRefName": "old-fix", "baseRefName": "nowhere",
   "author": {"login": "bob"}, "updatedAt": "2026-01-02T10:00:00Z"}
]"#;

#[test]
fn pull_requests_name_merge_requests_and_set_what_they_compare_against() {
    if !git_available() {
        eprintln!("git is not available; skipping");
        return;
    }
    let dir = TempDir::new("mrs-github");
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo).expect("creates repo dir");
    let first = make_repo(&repo);
    let out = dir.path().join("out");
    let json = dir.path().join("prs.json");
    std::fs::write(&json, PULL_REQUESTS).expect("writes the pull requests");
    let base_args = [
        "mrs",
        "--repo",
        repo.to_str().expect("utf-8 path"),
        "--out-dir",
        out.to_str().expect("utf-8 path"),
    ];
    let mut args = base_args.to_vec();
    args.extend(["--github-json", json.to_str().expect("utf-8 path")]);

    let printed = run_shape(&args);
    assert!(
        printed.contains("github: 2 open pull requests"),
        "{printed}"
    );
    assert!(
        printed.contains("note    old-fix  compared with main because its base branch `nowhere` is not known here"),
        "{printed}"
    );
    let index = read_json(&out.join("index.json"));
    let feature = mr(&index, "feature/store");
    assert_eq!(feature["title"], "Keep things in a store");
    assert_eq!(feature["url"], "https://github.com/o/tiny/pull/7");
    assert_eq!(feature["state"], "open");
    assert_eq!(feature["number"], 7);
    assert_eq!(feature["draft"], true);
    // Compared with the pull request's base branch: from where it left `old-fix`.
    assert_eq!(feature["baseRef"], "old-fix");
    assert_eq!(feature["base"], first);
    assert_eq!(feature["ahead"], 4);
    let graph = read_json(&out.join("feature-store.json"));
    assert_eq!(graph["base"]["ref"], "merge-base old-fix");
    let stale = mr(&index, "old-fix");
    assert_eq!(stale["title"], "Guard small counts");
    assert_eq!(stale["baseRef"], "main");
    assert!(stale.get("draft").is_none());

    // Without `gh` (here: no `origin` remote), one line says so and the titles stay.
    let printed = run_shape(&base_args);
    assert!(
        printed.contains("github: no pull requests read: the repository has no `origin` remote"),
        "{printed}"
    );
    let again = read_json(&out.join("index.json"));
    assert_eq!(
        mr(&again, "feature/store")["title"],
        "Keep things in a store"
    );
    // `--no-github` says nothing and keeps them too.
    let mut off = base_args.to_vec();
    off.push("--no-github");
    let printed = run_shape(&off);
    assert!(!printed.contains("github:"), "{printed}");
    assert_eq!(
        mr(&read_json(&out.join("index.json")), "feature/store")["number"],
        7
    );
}
