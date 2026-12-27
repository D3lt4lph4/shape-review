//! Helpers shared by the integration tests: temporary git repositories, running `shape`, and a
//! schema of its own in the test database ([`test_db`]).

#![allow(dead_code)] // each test file uses its own subset

pub mod test_db;

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Runs a git command in `dir` and fails the test if it does not succeed.
pub fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "core.autocrlf=false",
        ])
        .args(args)
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?} failed");
}

/// A temporary folder that is deleted when it goes out of scope (a tiny stand-in for the
/// `tempfile` crate, which needs a C toolchain on this machine).
pub struct TempDir(std::path::PathBuf);

impl TempDir {
    pub fn new(label: &str) -> TempDir {
        let path = std::env::temp_dir().join(format!("shape-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("creates temp dir");
        TempDir(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn git_available() -> bool {
    Command::new("git")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn write(dir: &Path, relative: &str, content: &str) {
    let path = dir.join(relative);
    std::fs::create_dir_all(path.parent().expect("has a parent")).expect("creates folders");
    std::fs::write(path, content).expect("writes file");
}

pub fn node<'a>(graph: &'a Value, id: &str) -> &'a Value {
    graph["nodes"]
        .as_array()
        .expect("nodes is an array")
        .iter()
        .find(|n| n["id"] == id)
        .unwrap_or_else(|| panic!("no node {id}"))
}

pub fn link_status<'a>(graph: &'a Value, from: &str, to: &str) -> Option<&'a str> {
    graph["links"]
        .as_array()
        .expect("links is an array")
        .iter()
        .find(|l| l["from"] == from && l["to"] == to)
        .and_then(|l| l["status"].as_str())
}

pub fn run_shape(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_shape"))
        .args(args)
        .output()
        .expect("shape runs");
    assert!(
        output.status.success(),
        "shape failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// The whole schema of `schema` (its tables and their rows) as `pg_dump` writes it. Fails the
/// test when `pg_dump` does not run: the development container has it.
pub fn pg_dump(schema: &test_db::TestSchema) -> String {
    let output = Command::new("pg_dump")
        .arg(format!("--dbname={}", schema.url()))
        .arg(format!("--schema={}", schema.name()))
        .arg("--no-owner")
        .output()
        .expect("pg_dump runs");
    assert!(
        output.status.success(),
        "pg_dump failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Every file under `dir`, at any depth, whose bytes hold `needle`.
pub fn files_holding(dir: &Path, needle: &str) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).expect("reads the folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                folders.push(path);
            } else if std::fs::read(&path)
                .expect("reads the file")
                .windows(needle.len())
                .any(|w| w == needle.as_bytes())
            {
                found.push(path);
            }
        }
    }
    found
}

pub fn read_json(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).expect("graph file exists"))
        .expect("graph file is JSON")
}

/// Commits everything in the folder of `repo`.
pub fn commit(repo: &Path) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "a commit"]);
}

/// The graph of the last commit.
pub fn snapshot(folder: &TempDir, repo: &Path) -> Value {
    let graph_file: PathBuf = folder.path().join("snapshot.json");
    run_shape(&[
        "snapshot",
        "--repo",
        repo.to_str().expect("utf-8 path"),
        "--rev",
        "HEAD",
        "--out",
        graph_file.to_str().expect("utf-8 path"),
    ]);
    read_json(&graph_file)
}

/// Commits what is in the folder on a branch, and compares the branch with `main`.
pub fn diff_of_new_commit(folder: &TempDir, repo: &Path) -> Value {
    git(repo, &["checkout", "-q", "-b", "feature"]);
    commit(repo);
    let graph_file: PathBuf = folder.path().join("diff.json");
    run_shape(&[
        "diff",
        "--repo",
        repo.to_str().expect("utf-8 path"),
        "--base",
        "main",
        "--head",
        "feature",
        "--out",
        graph_file.to_str().expect("utf-8 path"),
    ]);
    read_json(&graph_file)
}

/// The first finding of a kind.
pub fn finding<'a>(graph: &'a Value, kind: &str) -> Option<&'a Value> {
    graph["findings"]
        .as_array()
        .expect("findings is an array")
        .iter()
        .find(|finding| finding["kind"] == kind)
}
