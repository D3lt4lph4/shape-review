//! The reader's marks and notes of each repository, kept in the database (table `review_state`):
//! one JSON object per repository and account. Without sign-in there is no account: the state
//! is the shared one, kept with a null account, and an account without a state of its own starts
//! from it.
//!
//! A write replaces the whole state in one statement: of two written together, one wins whole.
//! Removing a repository keeps its marks, so that adding it again finds them; removing it with
//! purge removes them ([`remove_repo`]).

use crate::review::sync::repos_file;
use anyhow::{Context, Result};
use postgres::GenericClient;
use serde_json::Value;

/// The state of the repository called `repo` for `account`: its own, else the shared one, else
/// `None`. Without an account, the shared one.
pub fn read(
    client: &mut impl GenericClient,
    repo: &str,
    account: Option<&str>,
) -> Result<Option<Value>> {
    Ok(client
        .query_opt(
            "SELECT state FROM review_state WHERE repo = $1 AND (account = $2 OR account IS NULL) \
             ORDER BY account IS NULL LIMIT 1",
            &[&repo, &account],
        )?
        .map(|row| row.get(0)))
}

/// Keeps `state` (a JSON object) as the whole state of the repository called `repo` for
/// `account`, or as the shared one without an account.
pub fn write(
    client: &mut impl GenericClient,
    repo: &str,
    account: Option<&str>,
    state: &Value,
) -> Result<()> {
    write_at(client, repo, account, state, &repos_file::now())
}

/// Like [`write`], saying when it was written (UTC, ISO 8601): the import keeps the time of the
/// old file.
pub fn write_at(
    client: &mut impl GenericClient,
    repo: &str,
    account: Option<&str>,
    state: &Value,
    updated: &str,
) -> Result<()> {
    client
        .execute(
            "INSERT INTO review_state (repo, account, state, updated) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (repo, account) DO UPDATE SET state = EXCLUDED.state, \
             updated = EXCLUDED.updated",
            &[&repo, &account, state, &updated],
        )
        .context("could not keep the review state")?;
    Ok(())
}

/// Removes the states of every account of the repository called `repo`; returns how many there
/// were.
pub fn remove_repo(client: &mut impl GenericClient, repo: &str) -> Result<u64> {
    Ok(client.execute("DELETE FROM review_state WHERE repo = $1", &[&repo])?)
}

/// Whether `value` holds a NUL character in a string or a key: the database cannot store one.
pub fn holds_nul(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains('\0'),
        Value::Array(items) => items.iter().any(holds_nul),
        Value::Object(map) => map.iter().any(|(k, v)| k.contains('\0') || holds_nul(v)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hosting::db::Db;
    use crate::review::state::test_db;
    use serde_json::json;
    use std::sync::Barrier;

    fn state(db: &Db, repo: &str, account: Option<&str>) -> Option<Value> {
        read(&mut *db.conn().unwrap(), repo, account).unwrap()
    }

    fn put(db: &Db, repo: &str, account: Option<&str>, value: Value) {
        write(&mut *db.conn().unwrap(), repo, account, &value).unwrap();
    }

    #[test]
    fn an_account_starts_from_the_shared_state_then_has_its_own() {
        let (schema, db) = test_db("marks");
        assert_eq!(state(&db, "a", None), None);
        assert_eq!(state(&db, "a", Some("u-1")), None);
        put(&db, "a", None, json!({ "marks": 1 }));
        assert_eq!(state(&db, "a", None), Some(json!({ "marks": 1 })));
        assert_eq!(state(&db, "a", Some("u-1")), Some(json!({ "marks": 1 })));
        put(&db, "a", Some("u-1"), json!({ "marks": 2 }));
        assert_eq!(state(&db, "a", Some("u-1")), Some(json!({ "marks": 2 })));
        assert_eq!(state(&db, "a", None), Some(json!({ "marks": 1 })));
        assert_eq!(state(&db, "a", Some("u-2")), Some(json!({ "marks": 1 })));
        // Another repository has its own.
        assert_eq!(state(&db, "b", Some("u-1")), None);
        // A write replaces the whole state, the shared one too: one row each.
        put(&db, "a", None, json!({ "note": "x" }));
        put(&db, "a", Some("u-1"), json!({}));
        assert_eq!(state(&db, "a", None), Some(json!({ "note": "x" })));
        assert_eq!(state(&db, "a", Some("u-1")), Some(json!({})));
        let rows: i64 = schema
            .client()
            .query_one("SELECT count(*) FROM review_state", &[])
            .unwrap()
            .get(0);
        assert_eq!(rows, 2);
        let when: String = schema
            .client()
            .query_one(
                "SELECT updated FROM review_state WHERE account IS NULL",
                &[],
            )
            .unwrap()
            .get(0);
        assert!(when.ends_with('Z'), "{when}");
    }

    #[test]
    fn removing_a_repository_removes_the_states_of_every_account() {
        let (_schema, db) = test_db("marks-remove");
        put(&db, "a", None, json!({ "marks": 1 }));
        put(&db, "a", Some("u-1"), json!({ "marks": 2 }));
        put(&db, "b", Some("u-1"), json!({ "marks": 3 }));
        assert_eq!(remove_repo(&mut *db.conn().unwrap(), "a").unwrap(), 2);
        assert_eq!(state(&db, "a", Some("u-1")), None);
        assert_eq!(state(&db, "b", Some("u-1")), Some(json!({ "marks": 3 })));
    }

    #[test]
    fn of_two_states_written_together_one_wins_whole() {
        let (schema, _) = test_db("marks-race");
        let count = 8;
        let start = Barrier::new(count);
        // Each state is large and differs in every key, so that a mix would show.
        let written = |i: usize| {
            let marks: serde_json::Map<String, Value> = (0..200)
                .map(|k| {
                    (
                        format!("mr-{k}"),
                        json!({ "by": i, "note": "x".repeat(100) }),
                    )
                })
                .collect();
            json!({ "writer": i, "marks": marks })
        };
        for account in [None, Some("u-1")] {
            std::thread::scope(|s| {
                for i in 0..count {
                    let (start, schema, written) = (&start, &schema, &written);
                    s.spawn(move || {
                        let db =
                            Db::connect(schema.url(), std::time::Duration::from_secs(10)).unwrap();
                        let value = written(i);
                        start.wait();
                        put(&db, "a", account, value);
                    });
                }
            });
            let db = Db::connect(schema.url(), std::time::Duration::from_secs(10)).unwrap();
            let kept = state(&db, "a", account).unwrap();
            let winner = kept["writer"].as_u64().unwrap() as usize;
            assert_eq!(kept, written(winner));
        }
        let rows: i64 = schema
            .client()
            .query_one("SELECT count(*) FROM review_state", &[])
            .unwrap()
            .get(0);
        assert_eq!(rows, 2);
    }

    #[test]
    fn a_nul_character_is_found_anywhere() {
        assert!(!holds_nul(&json!({ "a": ["b", { "c": 1 }] })));
        assert!(holds_nul(&json!({ "a": ["b\u{0}"] })));
        assert!(holds_nul(&json!({ "a\u{0}": 1 })));
        assert!(!holds_nul(&json!({ "a": "\\u0000" })));
    }
}
