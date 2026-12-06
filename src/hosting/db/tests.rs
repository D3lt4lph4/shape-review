//! Tests of the database handle against the test database, each in a schema of its own.

#[path = "../../../tests/common/test_db.rs"]
mod test_db;

use super::*;
use std::sync::Barrier;
use std::thread;
use test_db::TestSchema;

const WAIT: Duration = Duration::from_secs(10);

/// The versions recorded in the schema, with when each was applied.
fn recorded(schema: &TestSchema) -> Vec<(i32, std::time::SystemTime)> {
    schema
        .client()
        .query(
            "SELECT version, applied_at FROM schema_version ORDER BY version",
            &[],
        )
        .unwrap()
        .iter()
        .map(|row| (row.get(0), row.get(1)))
        .collect()
}

/// The test database's URL with `password` in place of its own.
fn with_password(url: &str, password: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap();
    let (credentials, address) = rest.split_once('@').unwrap();
    let user = credentials.split(':').next().unwrap();
    format!("{scheme}://{user}:{password}@{address}")
}

#[test]
fn migrations_are_applied_once_and_recorded() {
    let schema = TestSchema::new("once");
    let db = Db::connect(schema.url(), WAIT).unwrap();
    let first = recorded(&schema);
    assert_eq!(
        first.iter().map(|r| r.0).collect::<Vec<_>>(),
        (1..=SCHEMA_VERSION).collect::<Vec<_>>()
    );
    drop(db);
    Db::connect(schema.url(), WAIT).unwrap();
    assert_eq!(recorded(&schema), first, "nothing applied the second time");
}

#[test]
fn two_programs_starting_at_once_apply_each_migration_once() {
    // A slow migration, so that both are surely at it together; without the lock the second
    // would fail on the table the first created, or record the version twice.
    let migrations = [
        "CREATE TABLE schema_version (version integer PRIMARY KEY, applied_at timestamptz NOT NULL DEFAULT now())",
        "CREATE TABLE applied (n integer); INSERT INTO applied VALUES (1); SELECT pg_sleep(0.3)",
    ];
    let schema = TestSchema::new("race");
    let start = Barrier::new(4);
    thread::scope(|s| {
        let racers: Vec<_> = (0..4)
            .map(|_| {
                s.spawn(|| {
                    let mut client = schema.client();
                    start.wait();
                    migrate(&mut client, &migrations)
                })
            })
            .collect();
        for racer in racers {
            racer.join().unwrap().unwrap();
        }
    });
    let mut client = schema.client();
    let applied: i64 = client
        .query_one("SELECT count(*) FROM applied", &[])
        .unwrap()
        .get(0);
    assert_eq!(applied, 1);
    assert_eq!(
        recorded(&schema).iter().map(|r| r.0).collect::<Vec<_>>(),
        [1, 2]
    );

    // The same through `Db::connect`, on an empty schema.
    let schema = TestSchema::new("race-connect");
    let start = Barrier::new(4);
    thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                start.wait();
                Db::connect(schema.url(), WAIT).unwrap();
            });
        }
    });
    assert_eq!(recorded(&schema).len(), SCHEMA_VERSION as usize);
}

#[test]
fn a_newer_schema_is_refused() {
    let schema = TestSchema::new("newer");
    Db::connect(schema.url(), WAIT).unwrap();
    schema
        .client()
        .execute("INSERT INTO schema_version (version) VALUES (99)", &[])
        .unwrap();
    let refused = Db::connect(schema.url(), WAIT).unwrap_err().to_string();
    assert!(
        refused.ends_with(&format!(
            "its schema is at version 99, newer than this program knows ({SCHEMA_VERSION}): run a newer shape"
        )),
        "{refused}"
    );
    assert!(
        refused.starts_with("the database at test-db:5432/"),
        "{refused}"
    );
}

#[test]
fn a_failed_migration_leaves_no_trace() {
    let schema = TestSchema::new("failed");
    let mut client = schema.client();
    let migrations = [
        MIGRATIONS[0],
        "CREATE TABLE half (n integer); SELECT nothing_at_all",
    ];
    let failed = migrate(&mut client, &migrations).unwrap_err().to_string();
    assert!(
        failed.starts_with("schema version 2 could not be applied: "),
        "{failed}"
    );
    assert_eq!(recorded(&schema).len(), 1);
    let half: bool = client
        .query_one("SELECT to_regclass('half') IS NOT NULL", &[])
        .unwrap()
        .get(0);
    assert!(!half);
    // The lock was given back: another connection gets it at once.
    migrate(&mut schema.client(), &migrations[..1]).unwrap();
}

#[test]
fn a_transaction_is_kept_whole_or_not_at_all() {
    let schema = TestSchema::new("transaction");
    let db = Db::connect(schema.url(), WAIT).unwrap();
    db.transaction(|t| {
        t.batch_execute("CREATE TABLE note (text text)")?;
        Ok(())
    })
    .unwrap();
    let count = || -> i64 {
        db.conn()
            .unwrap()
            .query_one("SELECT count(*) FROM note", &[])
            .unwrap()
            .get(0)
    };

    let kept = db
        .transaction(|t| {
            t.execute("INSERT INTO note VALUES ('kept')", &[])?;
            Ok(7)
        })
        .unwrap();
    assert_eq!((kept, count()), (7, 1));

    let refused: Result<()> = db.transaction(|t| {
        t.execute("INSERT INTO note VALUES ('lost')", &[])?;
        bail!("changed my mind")
    });
    assert_eq!(refused.unwrap_err().to_string(), "changed my mind");
    assert_eq!(count(), 1);

    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _: Result<()> = db.transaction(|t| {
            t.execute("INSERT INTO note VALUES ('lost')", &[])?;
            panic!("a broken step");
        });
    }));
    assert!(panicked.is_err());
    assert_eq!(count(), 1);
    assert!(db.0.lock().open <= POOL_SIZE);
}

#[test]
fn more_callers_than_connections_are_all_served_in_their_schema() {
    let schema = TestSchema::new("pool");
    let other = TestSchema::new("pool-other");
    let db = Db::connect(schema.url(), WAIT).unwrap();
    let _elsewhere = Db::connect(other.url(), WAIT).unwrap();
    thread::scope(|s| {
        let callers: Vec<_> = (0..POOL_SIZE * 3)
            .map(|_| {
                s.spawn(|| {
                    let mut conn = db.conn().unwrap();
                    let row = conn
                        .query_one("SELECT current_schema(), pg_sleep(0.05)::text", &[])
                        .unwrap();
                    row.get::<_, String>(0)
                })
            })
            .collect();
        for caller in callers {
            assert_eq!(caller.join().unwrap(), schema.name());
        }
    });
    let state = db.0.lock();
    assert!(state.open <= POOL_SIZE && state.idle.len() == state.open);
}

#[test]
fn a_killed_connection_is_replaced() {
    let schema = TestSchema::new("killed");
    let db = Db::connect(schema.url(), WAIT).unwrap();
    // Two connections open, then both killed from outside while idle.
    let (mut a, mut b) = (db.conn().unwrap(), db.conn().unwrap());
    let pids = [conn_pid(&mut a), conn_pid(&mut b)];
    drop((a, b));
    let mut admin = schema.client();
    for pid in pids {
        admin
            .execute("SELECT pg_terminate_backend($1)", &[&pid])
            .unwrap();
    }
    assert!(db.ping());
    let mut conn = db.conn().unwrap();
    assert!(!pids.contains(&conn_pid(&mut conn)));
    drop(conn);
    // The one in use when it was killed is closed when given back.
    let mut conn = db.conn().unwrap();
    admin
        .execute("SELECT pg_terminate_backend($1)", &[&conn_pid(&mut conn)])
        .unwrap();
    assert!(conn.simple_query("SELECT 1").is_err());
    drop(conn);
    db.transaction(|t| Ok(t.simple_query("SELECT 1").map(|_| ())?))
        .unwrap();
    assert!(db.0.lock().open <= 2);
}

fn conn_pid(conn: &mut Conn) -> i32 {
    conn.query_one("SELECT pg_backend_pid()", &[])
        .unwrap()
        .get(0)
}

#[test]
fn the_password_is_in_no_error() {
    let base = std::env::var(test_db::TEST_DATABASE).unwrap_or_default();
    let password = "never-shown-0f9e";
    let wrong = Db::connect(&with_password(&base, password), WAIT)
        .unwrap_err()
        .to_string();
    assert!(
        wrong.starts_with("could not connect to the database at test-db:5432/shape_test: "),
        "{wrong}"
    );
    assert!(wrong.contains("password authentication failed"), "{wrong}");

    let quick = Duration::from_secs(1);
    let started = Instant::now();
    let refused = Db::connect(
        &format!("postgres://shape:{password}@127.0.0.1:1/shape"),
        quick,
    )
    .unwrap_err()
    .to_string();
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(
        refused.starts_with("could not connect to the database at 127.0.0.1:1/shape within 1 s: "),
        "{refused}"
    );
    let unknown = Db::connect(
        &format!("postgres://shape:{password}@no-such-host.invalid:5432/shape"),
        quick,
    )
    .unwrap_err()
    .to_string();
    assert!(
        unknown.starts_with("could not connect to the database at no-such-host.invalid:5432/shape"),
        "{unknown}"
    );
    let bad = Db::connect(
        &format!("postgres://shape:{password}@host:port/shape"),
        quick,
    )
    .unwrap_err()
    .to_string();
    assert_eq!(
        bad,
        "the database URL is not valid: expected postgres://USER:PASSWORD@HOST:PORT/DATABASE"
    );

    let schema = TestSchema::new("debug");
    let db = Db::connect(schema.url(), WAIT).unwrap();
    let shown = format!("{db:?} {:?}", db.conn().unwrap());
    assert_eq!(
        shown,
        "Db(test-db:5432/shape_test) Conn(test-db:5432/shape_test)"
    );

    for text in [&wrong, &refused, &unknown, &bad, &shown] {
        assert!(!text.contains(password), "{text}");
        assert!(!text.contains('\n'), "{text}");
    }
}
