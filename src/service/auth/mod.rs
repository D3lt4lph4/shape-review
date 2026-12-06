//! Sign-in through an OpenID Connect provider such as Keycloak: the authorization code flow with
//! PKCE, a signed ID token checked against the provider's keys, and a session cookie.
//!
//! - [`settings`]: the settings of the environment and of the page, and the state kept in the
//!   database;
//! - [`provider`]: the calls to the provider (discovery, keys, the code exchange);
//! - [`token`]: the check of a signed token and the roles it gives;
//! - [`sessions`]: the pending sign-ins and the sessions in memory, and the cookies;
//! - [`flow`]: `/auth/login`, `/auth/callback` and `/auth/logout`.
//!
//! [`Auth`] holds it all for the service; the settings page reads and changes it through
//! [`Auth::info`], [`Auth::check`] and [`Auth::update`].

pub mod flow;
pub mod provider;
pub mod sessions;
pub mod settings;
pub mod token;

#[cfg(test)]
#[path = "../../../tests/common/test_key.rs"]
pub mod test_key;

use crate::hosting::db::Db;
use crate::review::state::accounts::{self, Account};
use crate::service::auth::provider::{Call, Endpoints, Fetch};
use crate::service::auth::sessions::Table;
use crate::service::auth::settings::{Chosen, Settings, State, ACCOUNTS_KEPT};
use anyhow::{anyhow, Result};
use rsa::PublicKey;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

/// How long the keys are kept before an unknown key id may make them read again, in ms.
pub const KEYS_REFRESH_MS: u64 = 30_000;

/// The signed-in user of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    /// The account's id at the provider (the token's `sub`).
    pub sub: String,
    /// The name shown.
    pub name: String,
    /// Whether it has the admin role.
    pub admin: bool,
}

/// What a session holds.
#[derive(Debug)]
struct Session {
    user: User,
    /// The ID token, sent back to the provider at sign-out.
    id_token: String,
}

/// What a pending sign-in holds.
#[derive(Debug)]
struct Pending {
    nonce: String,
    verifier: String,
}

/// What changes while the service runs.
#[derive(Debug)]
struct Live {
    /// The settings in force: the environment's with the page's on top.
    settings: Settings,
    /// What the database keeps, as read at start and changed since.
    kept: State,
    sessions: Table<Session>,
    pending: Table<Pending>,
}

/// The provider's endpoints once read, or the error of the last reading when it failed.
#[derive(Debug, Default)]
struct Found {
    endpoints: Option<Endpoints>,
    failed: Option<String>,
}

/// The provider's keys, and when they were last read.
#[derive(Default)]
struct Keys {
    keys: HashMap<String, PublicKey>,
    read_at: Option<u64>,
}

/// The time now in milliseconds since 1970.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Sign-in for the service.
pub struct Auth {
    /// The settings of the environment.
    env: Settings,
    /// The address browsers use, `scheme://host[:port]`.
    public_url: String,
    /// Where the state is kept; `None` keeps it in memory only.
    db: Option<Db>,
    fetch: Fetch,
    clock: Box<dyn Fn() -> u64 + Send + Sync>,
    live: Mutex<Live>,
    /// Held while the endpoints are read, so that one reading serves those waiting.
    found: Mutex<Found>,
    /// How many readings of the endpoints were made.
    attempts: AtomicU64,
    /// Held while the keys are read.
    keys: Mutex<Keys>,
}

impl std::fmt::Debug for Auth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Auth")
            .field("issuer", &self.env.issuer)
            .field("public_url", &self.public_url)
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Auth {
    /// Sign-in with the settings of the environment `env`, for a service browsers reach at
    /// `public_url`, keeping its state (the settings of the page, the accounts seen) in `db`;
    /// the provider is called through `curl`. The warnings about the state are printed.
    pub fn new(env: Settings, public_url: &str, db: Option<Db>) -> Auth {
        Auth::with(env, public_url, db, provider::curl(), Box::new(now_ms))
    }

    /// Like [`Auth::new`], with the calls to the provider made by `fetch` and the time in
    /// milliseconds given by `clock`.
    pub fn with(
        env: Settings,
        public_url: &str,
        db: Option<Db>,
        fetch: Fetch,
        clock: Box<dyn Fn() -> u64 + Send + Sync>,
    ) -> Auth {
        let kept = match &db {
            Some(db) => {
                let (kept, warnings) = State::load(db);
                for warning in warnings {
                    eprintln!("{warning}");
                }
                kept
            }
            None => State::default(),
        };
        let settings = env.with_chosen(kept.settings.as_ref());
        Auth {
            env,
            public_url: public_url.trim_end_matches('/').to_string(),
            db,
            fetch,
            clock,
            live: Mutex::new(Live {
                settings,
                kept,
                sessions: Table::new(),
                pending: Table::new(),
            }),
            found: Mutex::new(Found::default()),
            attempts: AtomicU64::new(0),
            keys: Mutex::new(Keys::default()),
        }
    }

    fn now(&self) -> u64 {
        (self.clock)()
    }

    /// The settings in force.
    pub fn settings(&self) -> Settings {
        lock(&self.live).settings.clone()
    }

    /// Whether the cookies must say `Secure`: the public address is HTTPS.
    pub fn secure(&self) -> bool {
        self.public_url.starts_with("https://")
    }

    /// Where the provider sends the browser back.
    pub fn redirect_uri(&self) -> String {
        format!("{}/auth/callback", self.public_url)
    }

    /// The signed-in user of a request with these `Cookie` headers, or `None`.
    pub fn user(&self, cookie_headers: &[&str]) -> Option<User> {
        let sid = sessions::cookie(cookie_headers, flow::SESSION_COOKIE).unwrap_or_default();
        let now = self.now();
        let mut live = lock(&self.live);
        live.sessions.get(&sid, now).map(|s| s.user.clone())
    }

    /// The endpoints of the provider in force, read once it answers (it may start after the
    /// service). A failed reading is tried again by the next call; calls waiting for a reading
    /// that fails get its error.
    pub fn discover(&self) -> Result<Endpoints> {
        let seen = self.attempts.load(Ordering::SeqCst);
        let mut found = lock(&self.found);
        if let Some(endpoints) = &found.endpoints {
            return Ok(endpoints.clone());
        }
        if let Some(error) = &found.failed {
            if self.attempts.load(Ordering::SeqCst) != seen {
                return Err(anyhow!("{error}"));
            }
        }
        let settings = self.settings();
        let result = provider::endpoints(&self.fetch, &settings);
        self.attempts.fetch_add(1, Ordering::SeqCst);
        match &result {
            Ok(endpoints) => {
                *found = Found {
                    endpoints: Some(endpoints.clone()),
                    failed: None,
                }
            }
            Err(e) => found.failed = Some(format!("{e:#}")),
        }
        result
    }

    /// The provider's key `kid`. The keys are read again when `kid` is unknown, at most every
    /// [`KEYS_REFRESH_MS`].
    fn key(&self, kid: &str) -> Result<Option<PublicKey>> {
        let mut keys = lock(&self.keys);
        let now = self.now();
        let stale = keys
            .read_at
            .is_none_or(|at| now.saturating_sub(at) > KEYS_REFRESH_MS);
        if !keys.keys.contains_key(kid) && stale {
            keys.read_at = Some(now);
            let jwks = self.discover()?.jwks;
            let set = provider::get_json(&self.fetch, Call::Get(&jwks))?;
            keys.keys = token::signing_keys(&set).into_iter().collect();
        }
        Ok(keys.keys.get(kid).cloned())
    }

    /// The claims of a token signed by the provider of `settings` with RS256, from its issuer
    /// and not expired; an error saying why otherwise.
    fn verified(&self, text: &str, settings: &Settings) -> Result<Value> {
        let token = token::read(text)?;
        let kid = token.rs256_kid()?;
        let Some(key) = self.key(kid)? else {
            anyhow::bail!("the token is signed with an unknown key");
        };
        if !token.signed_by(&key) {
            anyhow::bail!("the token signature is wrong");
        }
        token::check_claims(&token.claims, &settings.issuer, self.now() as f64 / 1000.0)?;
        Ok(token.claims)
    }

    /// Keeps the settings chosen on the page in the database, if there is one; a failure is
    /// printed.
    fn keep_settings(&self, chosen: &Chosen) {
        let Some(db) = &self.db else {
            return;
        };
        let kept = serde_json::to_value(chosen)
            .map_err(anyhow::Error::from)
            .and_then(|value| accounts::set_settings(&mut *db.conn()?, &value));
        if let Err(e) = kept {
            eprintln!("could not keep the sign-in settings: {e:#}");
        }
    }

    /// Notes in the database, if there is one, that `sub` has signed in as `account`; a failure
    /// is printed.
    fn keep_account(&self, sub: &str, account: &Account) {
        let Some(db) = &self.db else {
            return;
        };
        if let Err(e) = accounts::seen(db, sub, account, ACCOUNTS_KEPT) {
            eprintln!("could not keep the account that signed in: {e:#}");
        }
    }

    /// What the settings page shows: the provider in force, whether it answers, and who has
    /// signed in, newest first, `you` marking `me`.
    pub fn info(&self, me: Option<&User>) -> Value {
        let reachable = self.discover().is_ok();
        let live = lock(&self.live);
        let s = &live.settings;
        let console = s.issuer.rsplit_once("/realms/").and_then(|(base, realm)| {
            (!realm.is_empty() && !realm.contains('/'))
                .then(|| format!("{base}/admin/{realm}/console/"))
        });
        let accounts: Vec<Value> = live
            .kept
            .accounts
            .iter()
            .rev()
            .map(|(sub, a)| {
                json!({
                    "name": a.name,
                    "admin": a.admin,
                    "last": a.last,
                    "you": me.is_some_and(|me| me.sub == *sub),
                })
            })
            .collect();
        json!({
            "ok": true,
            "on": true,
            "reachable": reachable,
            "provider": {
                "issuer": s.issuer,
                "clientId": s.client_id,
                "adminRole": s.admin_role,
                "sessionHours": s.session_hours,
                "console": console,
            },
            "accounts": accounts,
        })
    }

    /// Checks settings sent by the page against their provider without changing anything: the
    /// issuer, or the one line saying what is wrong.
    pub fn check(&self, v: &Value) -> Result<String, String> {
        let chosen = settings::checked(v)?;
        let candidate = self.env.with_chosen(Some(&chosen));
        if let Err(e) = provider::endpoints(&self.fetch, &candidate) {
            return Err(format!(
                "the provider does not answer as {}: {e:#}",
                candidate.issuer
            ));
        }
        Ok(candidate.issuer)
    }

    /// Checks, then keeps the settings sent by the page: they apply from the next sign-in, and
    /// open sessions stay open.
    pub fn update(&self, v: &Value) -> Result<String, String> {
        self.check(v)?;
        let chosen = settings::checked(v)?;
        let issuer = {
            let mut live = lock(&self.live);
            self.keep_settings(&chosen);
            live.kept.settings = Some(chosen);
            live.settings = self.env.with_chosen(live.kept.settings.as_ref());
            live.settings.issuer.clone()
        };
        *lock(&self.found) = Found::default();
        *lock(&self.keys) = Keys::default();
        Ok(issuer)
    }
}

#[cfg(test)]
mod tests;
