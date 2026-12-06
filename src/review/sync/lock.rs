//! One sync at a time, across every program using the database: the service and the command
//! line. A sync holds a session-level advisory lock, on a connection of its own, for as long as it
//! runs. The lock is given back when the sync ends, and the database drops it by itself when the
//! sync's connection drops or its program dies.

use crate::hosting::db::Db;
use anyhow::Result;

/// The refusal of a sync while another one runs.
pub const ALREADY_RUNNING: &str = "a sync is already running";

/// The first key of the lock; the second is derived from the schema's name, so that two schemas
/// of one database (the tests) do not wait on each other.
pub const LOCK_CLASS: i32 = 0x5359_4E43;

/// Tries the lock, without waiting.
const TRY: &str = "SELECT pg_try_advisory_lock($1, hashtext(coalesce(current_schema(), '')))";

/// Gives the lock back.
const UNLOCK: &str = "SELECT pg_advisory_unlock($1, hashtext(coalesce(current_schema(), '')))";

/// The lock of the sync, held until dropped, also when the sync panics.
pub struct SyncLock {
    client: postgres::Client,
}

impl std::fmt::Debug for SyncLock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SyncLock")
    }
}

impl SyncLock {
    /// Takes the lock on a connection of its own; `None`, at once, when another sync holds it.
    pub fn take(db: &Db) -> Result<Option<SyncLock>> {
        let mut client = db.dedicated()?;
        let taken: bool = client.query_one(TRY, &[&LOCK_CLASS])?.get(0);
        Ok(taken.then_some(SyncLock { client }))
    }
}

impl Drop for SyncLock {
    /// Gives the lock back before the connection closes, so that it is free once this returns.
    fn drop(&mut self) {
        let _ = self.client.execute(UNLOCK, &[&LOCK_CLASS]);
    }
}

/// Whether a sync runs now, in this program or another: the lock is tried and, when taken, given
/// back at once.
pub fn running(db: &Db) -> Result<bool> {
    let mut conn = db.conn()?;
    let taken: bool = conn.query_one(TRY, &[&LOCK_CLASS])?.get(0);
    if taken {
        conn.execute(UNLOCK, &[&LOCK_CLASS])?;
    }
    Ok(!taken)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn one_sync_at_a_time_and_the_lock_always_ends() {
        let (_schema, db) = crate::review::state::test_db("sync-lock");
        assert!(!running(&db).unwrap());
        let lock = SyncLock::take(&db).unwrap().expect("free");
        assert!(running(&db).unwrap());
        assert!(SyncLock::take(&db).unwrap().is_none(), "refused at once");
        drop(lock);
        assert!(!running(&db).unwrap(), "given back when the sync ends");

        // A sync that panics gives it back too.
        let held = std::thread::scope(|s| {
            s.spawn(|| {
                let _lock = SyncLock::take(&db).unwrap().expect("free");
                assert!(running(&db).unwrap());
                panic!("the sync failed");
            })
            .join()
        });
        assert!(held.is_err());
        assert!(!running(&db).unwrap(), "given back after a panic");

        // Its connection drops: the database lets the lock go by itself.
        let mut lock = SyncLock::take(&db).unwrap().expect("free");
        let pid: i32 = lock
            .client
            .query_one("SELECT pg_backend_pid()", &[])
            .unwrap()
            .get(0);
        db.conn()
            .unwrap()
            .execute("SELECT pg_terminate_backend($1)", &[&pid])
            .unwrap();
        let started = Instant::now();
        while running(&db).unwrap() {
            assert!(started.elapsed() < Duration::from_secs(10), "still held");
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(lock);
    }
}
