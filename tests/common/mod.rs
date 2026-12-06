//! Helpers shared by the integration tests: temporary git repositories, running `shape`, and a
//! schema of its own in the test database ([`test_db`]).

#![allow(dead_code)] // each test file uses its own subset

pub mod test_db;

use serde_json::Value;
use std::path::Path;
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

pub fn read_json(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).expect("graph file exists"))
        .expect("graph file is JSON")
}
