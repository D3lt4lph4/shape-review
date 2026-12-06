//! The HTTP service `shape serve`: the review page and the endpoints it calls, on this computer.
//! The plumbing and its protections are in [`http`], the endpoints in [`routes`], the page in
//! [`page`], the sync it runs in [`jobs`], the comparisons it computes in [`compare`], sign-in in
//! [`auth`]. Without sign-in the service listens only on a local address. It does not start
//! without its database ([`crate::hosting::db`]).

pub mod auth;
pub mod compare;
pub mod http;
pub mod jobs;
pub mod page;
pub mod routes;
pub mod store;

use anyhow::{anyhow, bail, Result};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// The addresses the service may listen on without sign-in.
pub const LOCAL_BINDS: [&str; 3] = ["127.0.0.1", "::1", "localhost"];

/// The most requests answered at once, besides the followers of the sync; past that a request
/// is answered 503 at once.
pub const MAX_BUSY: usize = 64;

/// The most followers of the sync's events at once (`GET /api/sync/events`, which lasts as long
/// as the sync); counted apart, so that they cannot hold back the other requests.
pub const MAX_FOLLOWERS: usize = 16;

/// The path of the long-lived requests counted in [`MAX_FOLLOWERS`].
pub const FOLLOW_PATH: &str = "/api/sync/events";

/// How long the service waits for its database at start, unless told otherwise.
pub const DATABASE_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// How the service is started. Its `Debug` output leaves out the database URL, which holds a
/// password.
#[derive(Clone)]
pub struct Options {
    /// The home folder holding the mirrors and the data.
    pub home: PathBuf,
    /// The address to listen on: one of [`LOCAL_BINDS`] without sign-in, any with it.
    pub bind: String,
    /// The port; 0 lets the system pick a free one.
    pub port: u16,
    /// The address browsers use; `None` is `http://localhost:<port>`.
    pub public_url: Option<String>,
    pub page: page::Page,
    /// The sign-in settings of the environment; `None` without sign-in.
    pub sign_in: Option<auth::settings::Settings>,
    /// The database the service keeps its state in (`postgres://USER:PASSWORD@HOST:PORT/DATABASE`);
    /// the service does not start without it.
    pub database_url: Option<String>,
    /// How long to wait at start for the database to answer ([`DATABASE_WAIT`] unless changed).
    pub database_wait: std::time::Duration,
}

impl std::fmt::Debug for Options {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Options")
            .field("home", &self.home)
            .field("bind", &self.bind)
            .field("port", &self.port)
            .field("public_url", &self.public_url)
            .field("page", &self.page)
            .field("sign_in", &self.sign_in)
            .field(
                "database_url",
                &self.database_url.as_ref().map(|_| "(hidden)"),
            )
            .field("database_wait", &self.database_wait)
            .finish()
    }
}

/// What every request handler shares: the settings the service was started with, and the sync.
#[derive(Debug)]
pub struct Context {
    pub home: PathBuf,
    /// The host names and page origins requests are accepted from.
    pub allowed: http::Allowed,
    pub page: page::Page,
    /// The running or last sync, and the lock of the settings.
    pub jobs: Arc<jobs::Jobs>,
    /// The comparisons computed on request.
    pub compare: Arc<compare::Comparisons>,
    /// How long a request waits for its comparison ([`compare::LIMIT`] unless changed).
    pub compare_limit: std::time::Duration,
    /// Sign-in, when it is on.
    pub auth: Option<Arc<auth::Auth>>,
    /// The database: the settings and the last sync results.
    pub db: crate::hosting::db::Db,
    /// The key that seals the platforms' tokens, loaded or created once at start.
    pub key: Arc<crate::hosting::secrets::Key>,
}

impl Context {
    /// The context of a service listening on `port`, reached by browsers at `public_url`, keeping
    /// its state in `db` with its tokens sealed by `key`.
    pub fn new(
        home: PathBuf,
        port: u16,
        public_url: Option<&str>,
        page: page::Page,
        db: crate::hosting::db::Db,
        key: Arc<crate::hosting::secrets::Key>,
    ) -> Result<Context> {
        Ok(Context {
            home,
            allowed: http::Allowed::new(port, public_url)?,
            page,
            jobs: Arc::new(jobs::Jobs::new()),
            compare: Arc::new(compare::Comparisons::new()),
            compare_limit: compare::LIMIT,
            auth: None,
            db,
            key,
        })
    }
}

/// A new key kept nowhere, for the tests of the service.
#[cfg(test)]
pub(crate) fn sealing_key() -> Arc<crate::hosting::secrets::Key> {
    Arc::new(crate::hosting::secrets::Key::generate().expect("random bytes"))
}

/// The address to listen on, if the service may listen there: without sign-in, only a local one.
pub fn bind_address(bind: &str, sign_in: bool) -> Result<IpAddr> {
    if !sign_in && !LOCAL_BINDS.contains(&bind) {
        bail!(
            "refusing to listen on {bind} without sign-in: set OIDC_ISSUER, OIDC_CLIENT_ID and OIDC_CLIENT_SECRET"
        );
    }
    if bind == "localhost" {
        return Ok(IpAddr::V4(Ipv4Addr::LOCALHOST));
    }
    bind.parse().map_err(|_| anyhow!("not an address: {bind}"))
}

/// Starts the service and answers requests until the program is stopped. It first connects to
/// the database, waiting for it up to `database_wait`, and stops if it cannot; then imports the
/// old settings files of the home folder into it, once (`crate::review::state::import`), and
/// stops if they are not valid; then loads the key of the home folder, creating it the first time
/// (`crate::hosting::secrets::Key::load_or_create`), and stops if the file is not a key; a key
/// made while the database holds tokens is warned about ([`load_key`]). Once
/// listening it prints the public address followed by `/`, with the real port when it was 0, and
/// ` (sign-in on)` with sign-in.
pub fn serve(options: Options) -> Result<()> {
    let ip = bind_address(&options.bind, options.sign_in.is_some())?;
    let Some(url) = options.database_url.as_deref() else {
        bail!(crate::hosting::db::NO_DATABASE);
    };
    let db = crate::hosting::db::Db::connect(url, options.database_wait)?;
    if let Some(line) = crate::review::state::import::import_once(&db, &options.home)? {
        eprintln!("{line}");
    }
    let key = Arc::new(load_key(&db, &options.home)?);
    let server = tiny_http::Server::http(SocketAddr::new(ip, options.port))
        .map_err(|e| anyhow!("could not listen on {}:{}: {e}", options.bind, options.port))?;
    let port = server
        .server_addr()
        .to_ip()
        .map_or(options.port, |a| a.port());
    let mut ctx = Context::new(
        options.home,
        port,
        options.public_url.as_deref(),
        options.page,
        db,
        key,
    )?;
    if let Some(settings) = options.sign_in {
        let file = ctx.home.join(auth::settings::STATE_FILE);
        let origin = ctx.allowed.public_origin.clone();
        ctx.auth = Some(Arc::new(auth::Auth::new(settings, &origin, Some(file))));
    }
    let ctx = Arc::new(ctx);
    let on = if ctx.auth.is_some() {
        " (sign-in on)"
    } else {
        ""
    };
    println!("{}/{on}", ctx.allowed.public_origin);
    let busy = Slots::new(MAX_BUSY);
    let followers = Slots::new(MAX_FOLLOWERS);
    for request in server.incoming_requests() {
        let path = request.url().split('?').next().unwrap_or("");
        let slots = if path == FOLLOW_PATH {
            &followers
        } else {
            &busy
        };
        let Some(slot) = slots.take() else {
            let refused = http::Answer::error(503, "the service is busy: try again in a moment")
                .with_header("retry-after", "5".to_string());
            let _ = http::respond(request, refused);
            continue;
        };
        let ctx = Arc::clone(&ctx);
        // A thread that cannot start drops the request, which tiny_http answers 500.
        let _ = std::thread::Builder::new().spawn(move || {
            let _slot = slot;
            answer(&ctx, request);
        });
    }
    Ok(())
}

/// The key of the home folder (`crate::hosting::secrets::Key::load_or_create`). When there was
/// no key file and the database holds tokens the new key cannot open, prints one warning line
/// naming those platforms ([`lost_key_warning`]) and starts all the same: the admin needs the
/// page to set the tokens again, and the listings show each such token as unreadable.
fn load_key(
    db: &crate::hosting::db::Db,
    home: &std::path::Path,
) -> Result<crate::hosting::secrets::Key> {
    use crate::hosting::secrets::Key;
    if let Some(key) = Key::load(home)? {
        return Ok(key);
    }
    let key = Key::load_or_create(home)?;
    let mut lost: Vec<String> =
        crate::review::state::tokens::unreadable(&mut *db.conn()?, Some(&key))?
            .into_iter()
            .collect();
    lost.sort();
    if let Some(line) = lost_key_warning(&home.join(crate::hosting::secrets::KEY_FILE), &lost) {
        eprintln!("{line}");
    }
    Ok(key)
}

/// The warning printed when the key file at `path` was missing and a new one was made, naming
/// the platforms whose stored token it cannot open; `None` when there are none.
pub fn lost_key_warning(path: &std::path::Path, platforms: &[String]) -> Option<String> {
    if platforms.is_empty() {
        return None;
    }
    let (noun, them) = match platforms {
        [_] => ("token of platform", "it"),
        _ => ("tokens of platforms", "them"),
    };
    Some(format!(
        "warning: the key file {} was missing, so a new one was made: the stored {noun} {} cannot be opened with it; set {them} again (or stop and put the old key file back)",
        path.display(),
        platforms.join(", ")
    ))
}

/// A count of the requests being answered, up to a most.
#[derive(Debug)]
pub struct Slots {
    taken: AtomicUsize,
    most: usize,
}

/// One request being answered: its place is given back when it is dropped.
#[derive(Debug)]
pub struct Slot(Arc<Slots>);

impl Slots {
    /// No request yet, at most `most` at once.
    pub fn new(most: usize) -> Arc<Slots> {
        Arc::new(Slots {
            taken: AtomicUsize::new(0),
            most,
        })
    }

    /// A place for one more request, unless all are taken.
    pub fn take(self: &Arc<Self>) -> Option<Slot> {
        let taken = self.taken.fetch_add(1, Ordering::SeqCst);
        if taken >= self.most {
            self.taken.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        Some(Slot(Arc::clone(self)))
    }

    /// How many places are taken.
    pub fn taken(&self) -> usize {
        self.taken.load(Ordering::SeqCst)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.taken.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Answers one request; a route that panics is answered 500 and the service carries on.
fn answer(ctx: &Context, mut request: tiny_http::Request) {
    let method = request.method().as_str().to_string();
    let url = request.url().to_string();
    let headers = request
        .headers()
        .iter()
        .map(|h| (h.field.as_str().to_string(), h.value.as_str().to_string()))
        .collect();
    let answer = reply(
        ctx,
        &method,
        &url,
        headers,
        request.as_reader(),
        routes::handle,
    );
    let _ = http::respond(request, answer);
}

/// The answer of `route` to a request, once accepted; 500 if `route` panics.
fn reply(
    ctx: &Context,
    method: &str,
    url: &str,
    headers: Vec<(String, String)>,
    body: &mut dyn std::io::Read,
    route: fn(&Context, &mut http::Incoming) -> http::Answer,
) -> http::Answer {
    match http::Incoming::accept(&ctx.allowed, method, url, headers, body) {
        Err(refused) => refused,
        Ok(mut incoming) => {
            std::panic::catch_unwind(AssertUnwindSafe(|| route(ctx, &mut incoming)))
                .unwrap_or_else(|_| http::Answer::error(500, "the service failed on this request"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_local_address_without_sign_in() {
        assert_eq!(
            bind_address("127.0.0.1", false).unwrap(),
            Ipv4Addr::LOCALHOST
        );
        assert_eq!(
            bind_address("localhost", false).unwrap(),
            Ipv4Addr::LOCALHOST
        );
        assert!(bind_address("::1", false).unwrap().is_loopback());
        for public in ["0.0.0.0", "::", "192.168.1.2", "example.com", ""] {
            let refused = bind_address(public, false).unwrap_err().to_string();
            assert_eq!(
                refused,
                format!("refusing to listen on {public} without sign-in: set OIDC_ISSUER, OIDC_CLIENT_ID and OIDC_CLIENT_SECRET")
            );
        }
    }

    #[test]
    fn any_address_with_sign_in() {
        assert!(bind_address("0.0.0.0", true).unwrap().is_unspecified());
        assert!(bind_address("::", true).unwrap().is_unspecified());
        assert_eq!(
            bind_address("192.168.1.2", true).unwrap().to_string(),
            "192.168.1.2"
        );
        assert_eq!(
            bind_address("localhost", true).unwrap(),
            Ipv4Addr::LOCALHOST
        );
        assert!(bind_address("example.com", true).is_err(), "not an address");
    }

    #[test]
    fn requests_are_counted_up_to_a_most() {
        let slots = Slots::new(2);
        let first = slots.take().unwrap();
        let second = slots.take().unwrap();
        assert!(slots.take().is_none());
        assert_eq!(slots.taken(), 2);
        drop(first);
        let third = slots.take().unwrap();
        assert!(slots.take().is_none());
        drop((second, third));
        assert_eq!(slots.taken(), 0);
    }

    #[test]
    fn a_lost_key_is_warned_about_by_platform() {
        let path = std::path::Path::new("/h/secret.key");
        assert_eq!(lost_key_warning(path, &[]), None);
        assert_eq!(
            lost_key_warning(path, &["hub".into()]).unwrap(),
            "warning: the key file /h/secret.key was missing, so a new one was made: the stored token of platform hub cannot be opened with it; set it again (or stop and put the old key file back)"
        );
        let both = lost_key_warning(path, &["hub".into(), "lab".into()]).unwrap();
        assert!(
            both.contains(
                "the stored tokens of platforms hub, lab cannot be opened with it; set them again"
            ),
            "{both}"
        );
        assert!(!both.contains('\n'));
    }

    #[test]
    fn a_new_key_made_over_stored_tokens_leaves_them_unreadable() {
        use crate::hosting::secrets::{Key, KEY_FILE};
        use crate::hosting::settings::{Platform, PlatformKind};
        use crate::review::state::{settings, tokens};
        let home = store::TestDir::new("lost-key");
        let (_schema, db) = crate::review::state::test_db("lost-key");
        // No token yet: the key is made without a warning, then read back as it is.
        let first = load_key(&db, &home.0).unwrap();
        let hub = Platform {
            name: "hub".into(),
            kind: PlatformKind::Github,
            host: None,
            cli: false,
        };
        settings::put_platform(&db, hub, false).unwrap();
        tokens::set(&db, &first, "hub", "made-up-lost-key-marker").unwrap();
        let unreadable =
            |key: &Key| tokens::unreadable(&mut *db.conn().unwrap(), Some(key)).unwrap();
        assert!(unreadable(&load_key(&db, &home.0).unwrap()).is_empty());
        // The key file is lost: a new key, which opens nothing stored.
        std::fs::remove_file(home.0.join(KEY_FILE)).unwrap();
        let second = load_key(&db, &home.0).unwrap();
        assert!(home.0.join(KEY_FILE).exists());
        assert_eq!(unreadable(&second).into_iter().collect::<Vec<_>>(), ["hub"]);
        assert!(unreadable(&first).is_empty());
    }

    #[test]
    fn a_route_that_panics_is_answered_500() {
        let (_schema, db) = crate::review::state::test_db("panics");
        let ctx =
            Context::new(".".into(), 8777, None, page::Page::Built, db, sealing_key()).unwrap();
        let ask = |route: fn(&Context, &mut http::Incoming) -> http::Answer| {
            let headers = vec![("host".to_string(), "localhost:8777".to_string())];
            reply(&ctx, "GET", "/", headers, &mut &b""[..], route).status
        };
        assert_eq!(ask(|_, _| panic!("a broken route")), 500);
        assert_eq!(ask(routes::handle), 200);
    }
}
