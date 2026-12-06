//! The program's own PostgreSQL database: connecting to it (waiting for it at start), a small
//! pool of connections shared by the threads of the service, running work in one transaction,
//! and the versions of its schema, applied in order at connect time from the SQL files in
//! `src/hosting/db/migrations/`.
//!
//! The database URL holds a password. No error and no `Debug` output of this module shows it:
//! they name the host, port and database only.
//!
//! A URL may choose the schema every connection works in, with
//! `?options=-csearch_path%3D<schema>`; the tests use it to keep apart from each other.

use anyhow::{anyhow, bail, Result};
use postgres::config::Host;
use postgres::error::SqlState;
use postgres::{Client, Config, NoTls};
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

/// A schema of its own in the test database for each test, shared by every unit test that
/// needs the database.
#[cfg(test)]
#[path = "../../../tests/common/test_db.rs"]
pub(crate) mod test_db;

/// The refusal of a command that needs the database when none is given.
pub const NO_DATABASE: &str = "no database: set SHAPE_DATABASE_URL or --database-url";

/// The most connections a [`Db`] keeps open at once.
pub const POOL_SIZE: usize = 8;

/// How long a caller waits for a connection when all [`POOL_SIZE`] are in use; past that it
/// gets an error.
pub const BUSY_WAIT: Duration = Duration::from_secs(10);

/// The longest one attempt to open a connection may take, unless the URL sets its own
/// `connect_timeout`.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// The longest the check of an idle connection may take before it is handed out.
const CHECK_TIMEOUT: Duration = Duration::from_secs(5);

/// The pause between two attempts to reach the database at start.
const RETRY_PAUSE: Duration = Duration::from_millis(500);

/// The changes of the schema, in order: version `n` is `MIGRATIONS[n - 1]`. A released one is
/// never changed; the next one is added at the end.
const MIGRATIONS: &[&str] = &[
    include_str!("migrations/0001_schema_version.sql"),
    include_str!("migrations/0002_settings.sql"),
    include_str!("migrations/0003_tokens.sql"),
    include_str!("migrations/0004_review_and_sign_in.sql"),
];

/// The version of the schema this program knows: the number of its migrations.
pub const SCHEMA_VERSION: i32 = MIGRATIONS.len() as i32;

/// The first key of the advisory lock held while the schema is brought up to date; the second
/// is derived from the schema's name, so that two schemas of one database do not wait on each
/// other.
const LOCK_CLASS: i32 = 0x5348_4150;

/// A failure of the database itself (it cannot be reached, it is busy, a transaction could not
/// start or commit), as opposed to a change it was asked for being refused. Its message names
/// the host, port and database only.
#[derive(Debug)]
pub struct Failure(pub String);

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Failure {}

/// Whether `error` comes from the database rather than from a refusal: a [`Failure`] or an
/// error of the `postgres` client anywhere in its chain.
pub fn is_failure(error: &anyhow::Error) -> bool {
    error
        .chain()
        .any(|cause| cause.is::<Failure>() || cause.is::<postgres::Error>())
}

/// A handle on the database: cheap to clone and shared by any number of threads. It keeps up
/// to [`POOL_SIZE`] connections open; one found broken is closed and another opened in its
/// place.
#[derive(Clone)]
pub struct Db(Arc<Pool>);

/// What every clone of a [`Db`] shares.
struct Pool {
    /// How to connect, the same for every connection (and so the same schema).
    config: Config,
    /// `host:port/database`: the only part of the URL a message names.
    place: String,
    /// The URL and its password, never written into a message.
    secrets: Vec<String>,
    state: Mutex<State>,
    /// Told when a connection is given back or closed.
    freed: Condvar,
}

/// The connections of the pool.
struct State {
    /// Open and not in use.
    idle: Vec<Client>,
    /// Open, in use or idle; never more than [`POOL_SIZE`].
    open: usize,
}

/// A connection of the pool, given back when dropped. It is a [`postgres::Client`] for
/// everything else.
pub struct Conn {
    client: Option<Client>,
    pool: Arc<Pool>,
}

impl std::fmt::Debug for Db {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Db({})", self.0.place)
    }
}

impl std::fmt::Debug for Conn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Conn({})", self.pool.place)
    }
}

impl Db {
    /// Connects to the database at `url`, trying again until `wait` has passed (the database
    /// may start after the program), and brings its schema up to date. Refuses a database
    /// whose schema is newer than this program knows ([`SCHEMA_VERSION`]). A wrong password
    /// or an unknown database is not tried again.
    pub fn connect(url: &str, wait: Duration) -> Result<Db> {
        let mut config: Config = url.parse().map_err(|_| {
            anyhow!(
                "the database URL is not valid: expected postgres://USER:PASSWORD@HOST:PORT/DATABASE"
            )
        })?;
        if config.get_connect_timeout().is_none() {
            config.connect_timeout(CONNECT_TIMEOUT);
        }
        let mut secrets = vec![url.to_string()];
        if let Some(password) = config.get_password() {
            secrets.push(String::from_utf8_lossy(password).into_owned());
        }
        secrets.retain(|s| !s.is_empty());
        let db = Db(Arc::new(Pool {
            place: place(&config),
            config,
            secrets,
            state: Mutex::new(State {
                idle: Vec::new(),
                open: 0,
            }),
            freed: Condvar::new(),
        }));
        let mut first = db.first_connection(wait)?;
        migrate(&mut first, MIGRATIONS).map_err(|e| {
            anyhow!(
                "the database at {}: {}",
                db.0.place,
                db.0.scrub(&format!("{e:#}"))
            )
        })?;
        Ok(db)
    }

    /// A connection, for statements outside a transaction. Waits up to [`BUSY_WAIT`] when all
    /// [`POOL_SIZE`] are in use. An idle connection is checked before it is handed out.
    pub fn conn(&self) -> Result<Conn> {
        let deadline = Instant::now() + BUSY_WAIT;
        let mut state = self.0.lock();
        loop {
            if let Some(mut client) = state.idle.pop() {
                drop(state);
                if client.is_valid(CHECK_TIMEOUT).is_ok() {
                    return Ok(self.hand_out(client));
                }
                drop(client);
                state = self.0.lock();
                state.open -= 1;
                continue;
            }
            if state.open < POOL_SIZE {
                state.open += 1;
                drop(state);
                return match self.0.config.connect(NoTls) {
                    Ok(client) => Ok(self.hand_out(client)),
                    Err(e) => {
                        self.0.lock().open -= 1;
                        self.0.freed.notify_one();
                        Err(Failure(format!(
                            "could not connect to the database at {}: {}",
                            self.0.place,
                            self.0.reason(&e)
                        ))
                        .into())
                    }
                };
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Failure(format!(
                    "the database at {} is busy: all {POOL_SIZE} connections were in use for {} s",
                    self.0.place,
                    BUSY_WAIT.as_secs()
                ))
                .into());
            }
            state = match self.0.freed.wait_timeout(state, left) {
                Ok((state, _)) => state,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
    }

    /// Runs `work` in one transaction: committed when it returns `Ok`, rolled back when it
    /// returns `Err` or panics (the panic then carries on).
    pub fn transaction<T>(
        &self,
        work: impl FnOnce(&mut postgres::Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        let mut conn = self.conn()?;
        let mut transaction = conn
            .transaction()
            .map_err(|e| self.0.failed("could not start a transaction", &e))?;
        let value = work(&mut transaction)?;
        transaction
            .commit()
            .map_err(|e| self.0.failed("could not commit", &e))?;
        Ok(value)
    }

    /// A connection of its own, outside the pool and not counted in it, closed when dropped:
    /// for a session-level lock that must last as long as one piece of work and end with it.
    pub fn dedicated(&self) -> Result<Client> {
        self.0.config.connect(NoTls).map_err(|e| {
            Failure(format!(
                "could not connect to the database at {}: {}",
                self.0.place,
                self.0.reason(&e)
            ))
            .into()
        })
    }

    /// Whether the database answers now; false, not an error, when it has gone away.
    pub fn ping(&self) -> bool {
        self.conn()
            .is_ok_and(|mut conn| conn.is_valid(CHECK_TIMEOUT).is_ok())
    }

    /// The first connection, tried until `wait` has passed while the database cannot be
    /// reached or is starting up.
    fn first_connection(&self, wait: Duration) -> Result<Client> {
        let started = Instant::now();
        let mut config = self.0.config.clone();
        if wait < CONNECT_TIMEOUT && config.get_connect_timeout() == Some(&CONNECT_TIMEOUT) {
            config.connect_timeout(wait.max(Duration::from_secs(1)));
        }
        loop {
            let e = match config.connect(NoTls) {
                Ok(client) => return Ok(client),
                Err(e) => e,
            };
            // A database error (wrong password, no such database) will not go away by waiting,
            // unless the server is still starting.
            let again = e
                .as_db_error()
                .is_none_or(|db| *db.code() == SqlState::CANNOT_CONNECT_NOW);
            if !again || started.elapsed() + RETRY_PAUSE >= wait {
                let within = if again {
                    format!(" within {} s", wait.as_secs())
                } else {
                    String::new()
                };
                bail!(
                    "could not connect to the database at {}{within}: {}",
                    self.0.place,
                    self.0.reason(&e)
                );
            }
            std::thread::sleep(RETRY_PAUSE);
        }
    }

    fn hand_out(&self, client: Client) -> Conn {
        Conn {
            client: Some(client),
            pool: Arc::clone(&self.0),
        }
    }
}

impl Pool {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// `text` on one line, with the URL and the password taken out.
    fn scrub(&self, text: &str) -> String {
        let mut text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for secret in &self.secrets {
            text = text.replace(secret.as_str(), "***");
        }
        text
    }

    /// Why a call failed, on one line, without the URL or the password.
    fn reason(&self, e: &postgres::Error) -> String {
        let text = match (e.as_db_error(), std::error::Error::source(e)) {
            (Some(db), _) => db.message().to_string(),
            (None, Some(cause)) => format!("{e}: {cause}"),
            (None, None) => e.to_string(),
        };
        self.scrub(&text)
    }

    /// The error of a failed step: what was being done, where and why.
    fn failed(&self, what: &str, e: &postgres::Error) -> anyhow::Error {
        Failure(format!(
            "the database at {}: {what}: {}",
            self.place,
            self.reason(e)
        ))
        .into()
    }
}

impl Deref for Conn {
    type Target = Client;

    fn deref(&self) -> &Client {
        self.client.as_ref().expect("a connection until dropped")
    }
}

impl DerefMut for Conn {
    fn deref_mut(&mut self) -> &mut Client {
        self.client.as_mut().expect("a connection until dropped")
    }
}

impl Drop for Conn {
    /// Gives the connection back, unless it is broken or was in use when a panic began: then it
    /// is closed, and the pool opens another when one is needed.
    fn drop(&mut self) {
        let Some(client) = self.client.take() else {
            return;
        };
        let keep = !client.is_closed() && !std::thread::panicking();
        let closed = {
            let mut state = self.pool.lock();
            if keep {
                state.idle.push(client);
                None
            } else {
                state.open -= 1;
                Some(client)
            }
        };
        drop(closed);
        self.pool.freed.notify_one();
    }
}

/// `host:port/database` of a connection's settings, for messages.
fn place(config: &Config) -> String {
    let host = match config.get_hosts().first() {
        Some(Host::Tcp(host)) => host.clone(),
        #[cfg(unix)]
        Some(Host::Unix(path)) => path.display().to_string(),
        None => "localhost".to_string(),
    };
    let port = config.get_ports().first().copied().unwrap_or(5432);
    let database = config
        .get_dbname()
        .or(config.get_user())
        .unwrap_or("postgres");
    format!("{host}:{port}/{database}")
}

/// Brings the schema the connection works in up to date with `migrations`: each one not yet
/// recorded in `schema_version` is applied and recorded in its own transaction. An advisory
/// lock is held throughout, so that two programs starting at once never both apply one.
fn migrate(client: &mut Client, migrations: &[&str]) -> Result<()> {
    client.execute(
        "SELECT pg_advisory_lock($1, hashtext(coalesce(current_schema(), '')))",
        &[&LOCK_CLASS],
    )?;
    let applied = apply(client, migrations);
    let unlocked = client.execute(
        "SELECT pg_advisory_unlock($1, hashtext(coalesce(current_schema(), '')))",
        &[&LOCK_CLASS],
    );
    applied?;
    unlocked?;
    Ok(())
}

/// The migrations not yet recorded, applied in order; the lock is held by the caller.
fn apply(client: &mut Client, migrations: &[&str]) -> Result<()> {
    let known = migrations.len() as i32;
    let recorded: bool = client
        .query_one("SELECT to_regclass('schema_version') IS NOT NULL", &[])?
        .get(0);
    let current: i32 = if recorded {
        client
            .query_one("SELECT coalesce(max(version), 0) FROM schema_version", &[])?
            .get(0)
    } else {
        0
    };
    if current > known {
        bail!("its schema is at version {current}, newer than this program knows ({known}): run a newer shape");
    }
    for (index, sql) in migrations.iter().enumerate().skip(current as usize) {
        let version = index as i32 + 1;
        let step = |client: &mut Client| -> std::result::Result<(), postgres::Error> {
            let mut transaction = client.transaction()?;
            transaction.batch_execute(sql)?;
            transaction.execute(
                "INSERT INTO schema_version (version) VALUES ($1)",
                &[&version],
            )?;
            transaction.commit()
        };
        step(client).map_err(|e| {
            let why = match e.as_db_error() {
                Some(db) => db.message().to_string(),
                None => e.to_string(),
            };
            anyhow!("schema version {version} could not be applied: {why}")
        })?;
    }
    Ok(())
}
