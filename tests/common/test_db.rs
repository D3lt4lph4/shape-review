//! A schema of its own in the test database for each test, dropped when the test ends, so that
//! tests run in parallel without seeing each other's tables. The test database is the one named
//! by `SHAPE_TEST_DATABASE_URL`, which the development container sets (`scripts/dev.sh`).
//!
//! Shared by the integration tests (`tests/common/mod.rs`, or `#[path]`) and by the unit tests
//! in `src/` (`#[path = ".../tests/common/test_db.rs"]`), so it uses only the `postgres` crate.
//! A test that needs a `shape::hosting::db::Db` connects it to [`TestSchema::url`].

#![allow(dead_code)] // each test uses its own subset

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// The environment variable holding the address of the test database.
pub const TEST_DATABASE: &str = "SHAPE_TEST_DATABASE_URL";

/// A freshly created schema in the test database, dropped with everything in it when this
/// value is dropped.
pub struct TestSchema {
    name: String,
    url: String,
    base: String,
}

impl TestSchema {
    /// Creates a schema whose name starts with `label` and is unique to this test. Fails the
    /// test when `SHAPE_TEST_DATABASE_URL` is not set: it is never skipped silently.
    pub fn new(label: &str) -> TestSchema {
        let base = std::env::var(TEST_DATABASE)
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| {
                panic!(
                    "{TEST_DATABASE} is not set: run the tests in the development container, \
                     `bash scripts/dev.sh cargo test` (see docs/docker.md)"
                )
            });
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let label: String = label
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(20)
            .collect::<String>()
            .to_ascii_lowercase();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let name = format!(
            "test_{label}_{}_{}_{nanos:x}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        );
        connect(&base)
            .batch_execute(&format!("CREATE SCHEMA \"{name}\""))
            .unwrap_or_else(|e| panic!("could not create the test schema {name}: {e:?}"));
        let joint = if base.contains('?') { '&' } else { '?' };
        let url = format!("{base}{joint}options=-csearch_path%3D{name}");
        TestSchema { name, url, base }
    }

    /// The schema's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The URL of the test database with every connection working in this schema.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// A connection of its own, working in this schema, for a test to look at or change tables.
    pub fn client(&self) -> postgres::Client {
        connect(&self.url)
    }
}

impl Drop for TestSchema {
    fn drop(&mut self) {
        let drop = format!("DROP SCHEMA IF EXISTS \"{}\" CASCADE", self.name);
        if let Ok(mut client) = postgres::Client::connect(&self.base, postgres::NoTls) {
            let _ = client.batch_execute(&drop);
        }
    }
}

fn connect(url: &str) -> postgres::Client {
    postgres::Client::connect(url, postgres::NoTls)
        .unwrap_or_else(|e| panic!("could not reach the test database: {e:?}"))
}
