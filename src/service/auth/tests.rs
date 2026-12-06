//! The tests of sign-in through the routes of the service, against a stand-in provider: the
//! cases of `mockups/test/auth.test.mjs`, and the rules of `mockups/auth.mjs` one by one.

use super::provider::{Call, Fetch};
use super::sessions::challenge;
use super::settings::Settings;
use super::test_key::{b64, KEY, OTHER};
use super::*;
use crate::hosting::web::Reply;
use crate::service::http::{Answer, Incoming};
use crate::service::page::Page;
use crate::service::sealing_key;
use crate::service::Context;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::Arc;

const ISSUER: &str = "http://127.0.0.1:9100/realms/shape";
const CLIENT: &str = "shape-review";
const SECRET: &str = "test-secret-do-not-show";
const APP: &str = "http://localhost:8777";
/// The time the tests start at, in ms.
const START: u64 = 1_800_000_000_000;

/// What the stand-in provider does at the next sign-in.
#[derive(Debug, Clone, Default)]
struct Mode {
    sub: Option<String>,
    name: Option<String>,
    roles: Vec<String>,
    aud: Option<Value>,
    azp: Option<String>,
    iss: Option<String>,
    expired: bool,
    nonce: Option<String>,
    bad_key: bool,
    tampered: bool,
    alg_none: bool,
    kid: Option<String>,
    /// The access token: `None` signed for this client, else `"opaque"` or another `azp`.
    access: Option<String>,
    /// The roles in the ID token itself.
    id_roles: Vec<String>,
    /// A second key published under `k2`.
    second_key: bool,
}

/// The stand-in provider: its mode, the codes it handed out, and the calls it got.
#[derive(Default)]
struct Provider {
    mode: Mode,
    up: bool,
    codes: HashMap<String, (String, String, String)>,
    calls: Vec<String>,
    count: u64,
}

type Shared = Arc<Mutex<Provider>>;

fn document() -> Value {
    json!({
        "issuer": ISSUER,
        "authorization_endpoint": format!("{ISSUER}/auth"),
        "token_endpoint": format!("{ISSUER}/token"),
        "jwks_uri": format!("{ISSUER}/certs"),
        "end_session_endpoint": format!("{ISSUER}/logout"),
    })
}

fn reply(status: u16, body: Value) -> Result<Reply> {
    Ok(Reply {
        status,
        body: body.to_string().into_bytes(),
    })
}

/// The tokens the provider gives for a valid code.
fn tokens(mode: &Mode, nonce: &str, now_s: u64) -> Value {
    let sub = mode.sub.clone().unwrap_or_else(|| "u-1".into());
    let mut id = json!({
        "iss": mode.iss.clone().unwrap_or_else(|| ISSUER.into()),
        "aud": mode.aud.clone().unwrap_or_else(|| json!(CLIENT)),
        "sub": sub,
        "exp": if mode.expired { now_s - 3600 } else { now_s + 300 },
        "iat": now_s,
        "nonce": mode.nonce.clone().unwrap_or_else(|| nonce.into()),
        "preferred_username": mode.name.clone().unwrap_or_else(|| "ann".into()),
    });
    if let Some(azp) = &mode.azp {
        id["azp"] = json!(azp);
    }
    if !mode.id_roles.is_empty() {
        id["roles"] = json!(mode.id_roles);
    }
    let kid = mode.kid.clone().unwrap_or_else(|| "k1".into());
    let header = json!({ "alg": "RS256", "kid": kid, "typ": "JWT" });
    let key = if mode.bad_key { &OTHER } else { &KEY };
    let mut id_token = key.sign(&header, &id);
    if mode.tampered {
        let parts: Vec<&str> = id_token.split('.').collect();
        let mut changed = id.clone();
        changed["sub"] = json!("someone-else");
        id_token = format!(
            "{}.{}.{}",
            parts[0],
            b64(changed.to_string().as_bytes()),
            parts[2]
        );
    }
    if mode.alg_none {
        let head = b64(json!({ "alg": "none", "kid": "k1" }).to_string().as_bytes());
        id_token = format!("{head}.{}.", b64(id.to_string().as_bytes()));
    }
    let access = json!({
        "iss": ISSUER, "aud": "account", "sub": sub, "exp": now_s + 300,
        "azp": match mode.access.as_deref() { None | Some("opaque") => CLIENT, Some(other) => other },
        "realm_access": { "roles": mode.roles },
    });
    let access_token = match mode.access.as_deref() {
        Some("opaque") => "an-opaque-access-token".to_string(),
        _ => KEY.token(&access),
    };
    json!({ "token_type": "Bearer", "id_token": id_token, "access_token": access_token })
}

/// The stand-in as the calls of [`Auth`] see it. Addresses outside its issuer do not answer.
fn fetch(shared: Shared, clock: Arc<AtomicU64>) -> Fetch {
    Box::new(move |call| {
        let mut p = shared.lock().unwrap();
        p.calls.push(match call {
            Call::Get(url) => format!("GET {url}"),
            Call::PostForm(url, _) => format!("POST {url}"),
        });
        let url = match call {
            Call::Get(url) | Call::PostForm(url, _) => url,
        };
        if !p.up || !url.starts_with(ISSUER) {
            anyhow::bail!("curl: (7) Failed to connect");
        }
        match (call, &url[ISSUER.len()..]) {
            (Call::Get(_), "/.well-known/openid-configuration") => reply(200, document()),
            (Call::Get(_), "/certs") => {
                let mut keys = vec![KEY.jwk("k1")];
                if p.mode.second_key {
                    keys.push(OTHER.jwk("k2"));
                }
                reply(200, json!({ "keys": keys }))
            }
            (Call::PostForm(_, form), "/token") => {
                let field = |n: &str| flow::query_value(form, n).unwrap_or_default();
                let Some((wanted, nonce, redirect)) = p.codes.remove(&field("code")) else {
                    return reply(400, json!({ "error": "invalid_grant" }));
                };
                let good = challenge(&field("code_verifier")) == wanted
                    && field("client_id") == CLIENT
                    && field("client_secret") == SECRET
                    && field("redirect_uri") == redirect
                    && field("grant_type") == "authorization_code";
                if !good {
                    return reply(400, json!({ "error": "invalid_grant" }));
                }
                let now_s = clock.load(Ordering::SeqCst) / 1000;
                reply(200, tokens(&p.mode, &nonce, now_s))
            }
            _ => reply(404, json!({})),
        }
    })
}

/// A service with sign-in on, its home, the stand-in provider, the clock, and its schema of the
/// test database.
struct Service {
    ctx: Context,
    provider: Shared,
    clock: Arc<AtomicU64>,
    home: PathBuf,
    _schema: crate::hosting::db::test_db::TestSchema,
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

fn env() -> Settings {
    let var = |name: &str| match name {
        "OIDC_ISSUER" => Some(ISSUER.to_string()),
        "OIDC_CLIENT_ID" => Some(CLIENT.to_string()),
        "OIDC_CLIENT_SECRET" => Some(SECRET.to_string()),
        _ => None,
    };
    Settings::from_env(var).unwrap().unwrap()
}

fn service(label: &str, public_url: &str) -> Service {
    let home = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("tmp")
        .join(format!("auth-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let data = crate::review::sync::data_dir(&home);
    std::fs::create_dir_all(data.join("demo")).unwrap();
    std::fs::write(data.join("demo").join("index.json"), "{}").unwrap();
    let entry = crate::review::sync::repos_file::RepoEntry {
        name: "demo".into(),
        folder: "demo".into(),
        ..Default::default()
    };
    let file = crate::review::sync::repos_file::ReposFile {
        version: 1,
        updated: String::new(),
        repos: vec![entry],
    };
    std::fs::write(
        data.join("repos.json"),
        serde_json::to_string(&file).unwrap(),
    )
    .unwrap();
    let settings = "[[repo]]
name = \"demo\"
source = \"https://example.com/team/demo.git\"
";
    std::fs::write(home.join("shape.toml"), settings).unwrap();
    let (schema, db) = crate::review::state::test_db("auth");
    crate::review::state::import::import(&db, &home).unwrap();
    let provider: Shared = Arc::new(Mutex::new(Provider {
        up: true,
        ..Default::default()
    }));
    let clock = Arc::new(AtomicU64::new(START));
    let time = Arc::clone(&clock);
    let auth = Auth::with(
        env(),
        public_url,
        Some(db.clone()),
        fetch(Arc::clone(&provider), Arc::clone(&clock)),
        Box::new(move || time.load(Ordering::SeqCst)),
    );
    let mut ctx = Context::new(
        home.clone(),
        8777,
        Some(public_url),
        Page::Built,
        db,
        sealing_key(),
    )
    .unwrap();
    ctx.auth = Some(Arc::new(auth));
    Service {
        ctx,
        provider,
        clock,
        home,
        _schema: schema,
    }
}

impl Service {
    fn set_mode(&self, mode: Mode) {
        self.provider.lock().unwrap().mode = mode;
    }

    fn later(&self, ms: u64) {
        self.clock.fetch_add(ms, Ordering::SeqCst);
    }

    fn calls(&self, prefix: &str) -> usize {
        let p = self.provider.lock().unwrap();
        p.calls.iter().filter(|c| c.starts_with(prefix)).count()
    }

    fn auth(&self) -> &Auth {
        self.ctx.auth.as_ref().unwrap()
    }

    /// What the database keeps of sign-in, in the shape `auth.json` had: the settings of the
    /// page (null without), and the accounts by id, oldest first.
    fn kept(&self) -> Value {
        let mut conn = self.ctx.db.conn().unwrap();
        let settings = crate::review::state::accounts::settings(&mut *conn).unwrap();
        let accounts: serde_json::Map<String, Value> =
            crate::review::state::accounts::list(&mut *conn)
                .unwrap()
                .into_iter()
                .map(|(sub, a)| (sub, serde_json::to_value(a).unwrap()))
                .collect();
        json!({ "settings": settings, "accounts": accounts })
    }

    /// Every row of the sign-in tables, as text.
    fn kept_rows(&self) -> String {
        let mut conn = self.ctx.db.conn().unwrap();
        let mut text = String::new();
        for table in ["auth_settings", "account"] {
            let query = format!("SELECT row_to_json(t)::text FROM {table} t");
            for row in conn.query(query.as_str(), &[]).unwrap() {
                text.push_str(row.get::<_, &str>(0));
                text.push('\n');
            }
        }
        text
    }

    /// What the provider's authorize page does: notes the challenge, nonce and return address,
    /// and sends the browser back with a code.
    fn authorize(&self, location: &str) -> String {
        let query = location.split_once('?').unwrap().1;
        let field = |n: &str| flow::query_value(query, n).unwrap_or_default();
        assert_eq!(field("response_type"), "code");
        assert_eq!(field("client_id"), CLIENT);
        assert_eq!(field("scope"), "openid profile");
        assert_eq!(field("code_challenge_method"), "S256");
        let mut p = self.provider.lock().unwrap();
        p.count += 1;
        let code = format!("code-{}", p.count);
        let entry = (
            field("code_challenge"),
            field("nonce"),
            field("redirect_uri"),
        );
        p.codes.insert(code.clone(), entry);
        let back = field("redirect_uri");
        let back = back.strip_prefix(APP).unwrap_or(&back).to_string();
        format!("{back}?code={code}&state={}", flow::encode(&field("state")))
    }
}

/// A browser in small: keeps cookies, sends requests to the routes.
#[derive(Default, Clone)]
struct Browser {
    jar: Vec<(String, String)>,
}

/// The values of a header of an answer.
fn headers<'a>(answer: &'a Answer, name: &str) -> Vec<&'a str> {
    answer
        .extra
        .iter()
        .filter(|(n, _)| *n == name)
        .map(|(_, v)| v.as_str())
        .collect()
}

fn location(answer: &Answer) -> String {
    headers(answer, "location")
        .first()
        .map(|l| l.to_string())
        .unwrap_or_default()
}

fn json_of(answer: &Answer) -> Value {
    serde_json::from_slice(&answer.body).unwrap_or(Value::Null)
}

impl Browser {
    fn has(&self, name: &str) -> bool {
        self.jar.iter().any(|(n, _)| n == name)
    }

    fn cookie(&self, name: &str) -> String {
        let found = self.jar.iter().find(|(n, _)| n == name);
        found.map(|(_, v)| v.clone()).unwrap_or_default()
    }

    /// Sends a request with these extra headers and body, and keeps the cookies it sets.
    fn send(
        &mut self,
        s: &Service,
        method: &str,
        url: &str,
        extra: &[(&str, &str)],
        body: &str,
    ) -> Answer {
        let mut all = vec![("Host".to_string(), "localhost:8777".to_string())];
        if !self.jar.is_empty() {
            let cookies: Vec<String> = self.jar.iter().map(|(n, v)| format!("{n}={v}")).collect();
            all.push(("Cookie".to_string(), cookies.join("; ")));
        }
        all.extend(extra.iter().map(|(n, v)| (n.to_string(), v.to_string())));
        let mut bytes = body.as_bytes();
        let mut request = Incoming::accept(&s.ctx.allowed, method, url, all, &mut bytes).unwrap();
        let answer = crate::service::routes::handle(&s.ctx, &mut request);
        for cookie in headers(&answer, "set-cookie") {
            let pair = cookie.split(';').next().unwrap();
            let (name, value) = pair.split_once('=').unwrap();
            self.jar.retain(|(n, _)| n != name);
            if !cookie.contains("Max-Age=0") {
                self.jar.push((name.to_string(), value.to_string()));
            }
        }
        answer
    }

    fn get(&mut self, s: &Service, url: &str) -> Answer {
        self.send(s, "GET", url, &[], "")
    }

    /// A write from the service's own page.
    fn write(&mut self, s: &Service, method: &str, url: &str, body: &Value) -> Answer {
        let headers = [("Origin", APP), ("Content-Type", "application/json")];
        self.send(s, method, url, &headers, &body.to_string())
    }

    /// Follows redirections from `url`, through the provider's authorize page, as a browser
    /// does; the last answer.
    fn follow(&mut self, s: &Service, url: &str) -> Answer {
        let mut answer = self.get(s, url);
        for _ in 0..6 {
            if answer.status != 302 {
                break;
            }
            let to = location(&answer);
            let next = if to.starts_with(ISSUER) {
                s.authorize(&to)
            } else {
                to
            };
            answer = self.get(s, &next);
        }
        answer
    }

    fn sign_in(&mut self, s: &Service, mode: Mode) -> Answer {
        s.set_mode(mode);
        self.follow(s, "/")
    }
}

fn roles(list: &[&str]) -> Vec<String> {
    list.iter().map(|r| r.to_string()).collect()
}

fn admin_mode() -> Mode {
    Mode {
        roles: roles(&["shape-admin"]),
        ..Mode::default()
    }
}

// The cases of mockups/test/auth.test.mjs.

#[test]
fn nothing_is_served_without_signing_in() {
    let s = service("nothing", APP);
    let mut b = Browser::default();
    let page = b.get(&s, "/");
    assert_eq!(
        (page.status, location(&page).as_str()),
        (302, "/auth/login")
    );
    for path in [
        "/api/status",
        "/api/repos",
        "/api/repos/demo/review",
        "/data/repos.json",
        "/api/auth",
        "/nothing",
    ] {
        let refused = b.get(&s, path);
        assert_eq!(
            (refused.status, json_of(&refused)),
            (401, json!({ "ok": false, "error": "sign in first" })),
            "{path}"
        );
    }
    let post = b.write(&s, "POST", "/api/sync", &json!({}));
    assert_eq!(post.status, 401);
    // A cookie that is no session is not one.
    b.jar.push(("shape_sid".into(), "made-up".into()));
    assert_eq!(b.get(&s, "/api/status").status, 401);
}

#[test]
fn signing_in_opens_a_session_and_shows_the_page() {
    let s = service("session", APP);
    let mut b = Browser::default();
    let page = b.sign_in(&s, admin_mode());
    assert_eq!(
        (page.status, page.content_type),
        (200, "text/html; charset=utf-8")
    );
    assert!(b.has("shape_sid") && !b.has("shape_login"));
    let status = json_of(&b.get(&s, "/api/status"));
    assert_eq!(status["user"], json!({ "name": "ann", "admin": true }));
    assert_eq!(b.get(&s, "/api/repos").status, 200);
}

#[test]
fn an_account_without_the_admin_role_reads_but_cannot_change_settings_or_sync() {
    let s = service("reader", APP);
    let mut b = Browser::default();
    let mode = Mode {
        sub: Some("u-2".into()),
        name: Some("bob".into()),
        roles: roles(&["other"]),
        ..Mode::default()
    };
    b.sign_in(&s, mode);
    assert_eq!(
        json_of(&b.get(&s, "/api/status"))["user"],
        json!({ "name": "bob", "admin": false })
    );
    // Unlike serve.mjs, the list of repositories is open to every account, without the settings.
    let repos = b.get(&s, "/api/repos");
    assert_eq!(repos.status, 200);
    assert!(json_of(&repos)["repos"][0].get("settings").is_none());
    for (method, url) in [
        ("POST", "/api/sync"),
        ("GET", "/api/sync/events"),
        ("POST", "/api/repos"),
        ("GET", "/api/platforms"),
        ("GET", "/api/auth"),
        ("POST", "/api/auth"),
        ("POST", "/api/auth/check"),
    ] {
        let refused = b.write(&s, method, url, &json!({}));
        assert_eq!(refused.status, 403, "{method} {url}");
        assert_eq!(
            json_of(&refused)["error"],
            crate::service::routes::NOT_ADMIN
        );
    }
    // An admin gets past the same checks.
    let mut admin = Browser::default();
    admin.sign_in(&s, admin_mode());
    let listed = admin.get(&s, "/api/repos");
    assert!(
        json_of(&listed)["repos"][0].get("settings").is_some(),
        "{}",
        json_of(&listed)
    );
    assert_eq!(admin.get(&s, "/api/platforms").status, 200);
}

#[test]
fn review_marks_are_kept_per_account() {
    let s = service("review", APP);
    let (mut a, mut b) = (Browser::default(), Browser::default());
    a.sign_in(
        &s,
        Mode {
            sub: Some("u-1".into()),
            ..Mode::default()
        },
    );
    b.sign_in(
        &s,
        Mode {
            sub: Some("u-2".into()),
            ..Mode::default()
        },
    );
    let put = a.write(
        &s,
        "PUT",
        "/api/repos/demo/review",
        &json!({ "mr-1": { "reviewed": "abc" } }),
    );
    assert_eq!(put.status, 204);
    assert_eq!(
        json_of(&a.get(&s, "/api/repos/demo/review")),
        json!({ "mr-1": { "reviewed": "abc" } })
    );
    assert_eq!(json_of(&b.get(&s, "/api/repos/demo/review")), json!({}));
    let mut conn = s.ctx.db.conn().unwrap();
    let kept = |account: Option<&str>| {
        crate::review::state::marks::read(&mut *s.ctx.db.conn().unwrap(), "demo", account).unwrap()
    };
    assert_eq!(
        kept(Some("u-1")),
        Some(json!({ "mr-1": { "reviewed": "abc" } }))
    );
    assert_eq!(kept(None), None);
    let rows: i64 = conn
        .query_one("SELECT count(*) FROM review_state", &[])
        .unwrap()
        .get(0);
    assert_eq!(rows, 1);
}

/// Signs in with `mode` and expects a refusal: 403, the reason, and no session.
fn refused(s: &Service, mode: Mode, reason: &str) {
    let mut b = Browser::default();
    let answer = b.sign_in(s, mode.clone());
    assert_eq!(answer.status, 403, "{mode:?}");
    let text = String::from_utf8_lossy(&answer.body).into_owned();
    assert_eq!(text, format!("Sign-in failed: {reason}"), "{mode:?}");
    assert!(!b.has("shape_sid") && !b.has("shape_login"), "{mode:?}");
    assert_eq!(b.get(s, "/api/status").status, 401);
}

#[test]
fn a_token_that_is_forged_for_someone_else_expired_or_replayed_is_refused() {
    let s = service("forged", APP);
    let m = Mode::default;
    refused(
        &s,
        Mode {
            bad_key: true,
            ..m()
        },
        "the token signature is wrong",
    );
    refused(
        &s,
        Mode {
            aud: Some(json!("another-client")),
            ..m()
        },
        "the token is for another client",
    );
    refused(
        &s,
        Mode {
            iss: Some("http://evil.example/realms/shape".into()),
            ..m()
        },
        "the token is from another issuer",
    );
    refused(
        &s,
        Mode {
            expired: true,
            ..m()
        },
        "the token has expired",
    );
    refused(
        &s,
        Mode {
            nonce: Some("replayed".into()),
            ..m()
        },
        "the token answers another sign-in",
    );
    // And more than the Node test checks.
    refused(
        &s,
        Mode {
            tampered: true,
            ..m()
        },
        "the token signature is wrong",
    );
    refused(
        &s,
        Mode {
            alg_none: true,
            ..m()
        },
        "the token is not signed with RS256",
    );
    refused(
        &s,
        Mode {
            kid: Some("k9".into()),
            ..m()
        },
        "the token is signed with an unknown key",
    );
    refused(
        &s,
        Mode {
            aud: Some(json!(["account", CLIENT])),
            ..m()
        },
        "the token is for another client",
    );
    refused(
        &s,
        Mode {
            sub: Some(String::new()),
            ..m()
        },
        "the token names nobody",
    );
    let mut b = Browser::default();
    let both = Mode {
        aud: Some(json!(["account", CLIENT])),
        azp: Some(CLIENT.into()),
        ..m()
    };
    assert_eq!(
        b.sign_in(&s, both).status,
        200,
        "several audiences, handed to this client"
    );
}

#[test]
fn an_answer_for_a_sign_in_this_browser_did_not_start_is_not_accepted() {
    let s = service("csrf", APP);
    let (mut victim, mut attacker) = (Browser::default(), Browser::default());
    // The attacker starts a sign-in and hands its callback address to the victim.
    let start = attacker.get(&s, "/auth/login");
    let back = s.authorize(&location(&start));
    let answer = victim.get(&s, &back);
    assert_eq!(
        (answer.status, location(&answer).as_str()),
        (302, "/auth/login")
    );
    assert!(!victim.has("shape_sid"));
    // The state is used up, even by a refused answer: the attacker cannot use it either.
    let late = attacker.get(&s, &back);
    assert_eq!(location(&late), "/auth/login");
    assert!(!attacker.has("shape_sid"));
}

#[test]
fn signing_out_ends_the_session_here_and_at_the_provider() {
    let s = service("logout", APP);
    let mut b = Browser::default();
    b.sign_in(&s, Mode::default());
    // Not from another site.
    let cross = b.send(
        &s,
        "GET",
        "/auth/logout",
        &[("Sec-Fetch-Site", "cross-site")],
        "",
    );
    assert_eq!((cross.status, &*cross.body), (403, &b"refused"[..]));
    assert_eq!(b.get(&s, "/api/status").status, 200);
    let out = b.send(
        &s,
        "GET",
        "/auth/logout",
        &[("Sec-Fetch-Site", "same-origin")],
        "",
    );
    assert_eq!(out.status, 302);
    let to = location(&out);
    assert!(
        to.starts_with(&format!("{ISSUER}/logout?id_token_hint=")),
        "{to}"
    );
    assert!(
        to.ends_with("&post_logout_redirect_uri=http%3A%2F%2Flocalhost%3A8777%2F"),
        "{to}"
    );
    assert!(!b.has("shape_sid"));
    assert_eq!(b.get(&s, "/api/status").status, 401);
    // Without a session, back to the page only.
    let again = b.get(&s, "/auth/logout");
    assert_eq!(location(&again), "/");
}

#[test]
fn a_write_from_another_site_is_refused_even_when_signed_in() {
    let s = service("cross", APP);
    let mut b = Browser::default();
    b.sign_in(&s, admin_mode());
    let headers = [
        ("Origin", "http://evil.example"),
        ("Content-Type", "application/json"),
    ];
    assert_eq!(b.send(&s, "POST", "/api/sync", &headers, "{}").status, 403);
}

#[test]
fn the_sign_in_settings_are_shown_checked_and_changed_by_an_admin_only() {
    let s = service("settings", APP);
    let (mut admin, mut other) = (Browser::default(), Browser::default());
    admin.sign_in(
        &s,
        Mode {
            sub: Some("u-9".into()),
            name: Some("root".into()),
            roles: roles(&["shape-admin"]),
            ..Mode::default()
        },
    );
    other.sign_in(
        &s,
        Mode {
            sub: Some("u-2".into()),
            name: Some("bob".into()),
            ..Mode::default()
        },
    );
    assert_eq!(other.get(&s, "/api/auth").status, 403);
    let info = json_of(&admin.get(&s, "/api/auth"));
    assert_eq!(
        (&info["on"], &info["reachable"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(
        info["provider"],
        json!({ "issuer": ISSUER, "clientId": CLIENT, "adminRole": "shape-admin", "sessionHours": 8,
                "console": "http://127.0.0.1:9100/admin/shape/console/" })
    );
    let you: Vec<&Value> = info["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["you"] == true)
        .collect();
    assert_eq!(you.len(), 1);
    assert_eq!(you[0]["name"], "root");
    // Newest first.
    assert_eq!(info["accounts"][0]["name"], "bob");
    assert!(!info.to_string().contains(SECRET));
    let now = json!({ "issuer": ISSUER, "clientId": CLIENT, "adminRole": "shape-admin", "sessionHours": 8 });
    assert_eq!(other.write(&s, "POST", "/api/auth", &now).status, 403);
    // A provider that does not answer, or a field that is not what it should be, changes nothing.
    let with = |key: &str, value: Value| {
        let mut v = now.clone();
        v[key] = value;
        v
    };
    for bad in [
        with("issuer", json!("http://127.0.0.1:9/realms/none")),
        with("issuer", json!("ftp://x/realms/shape")),
        with("adminRole", json!("two words")),
        with("sessionHours", json!(5)),
    ] {
        let update = admin.write(&s, "POST", "/api/auth", &bad);
        assert_eq!(update.status, 400, "{bad}");
        assert_eq!(admin.write(&s, "POST", "/api/auth/check", &bad).status, 400);
    }
    let answered = admin.write(
        &s,
        "POST",
        "/api/auth",
        &with("issuer", json!("http://127.0.0.1:9/realms/none")),
    );
    assert_eq!(
        json_of(&answered)["error"],
        "the provider does not answer as http://127.0.0.1:9/realms/none: curl: (7) Failed to connect"
    );
    assert!(s.kept()["settings"].is_null());
    let checked = admin.write(&s, "POST", "/api/auth/check", &now);
    assert_eq!(
        (checked.status, json_of(&checked)),
        (200, json!({ "ok": true, "issuer": ISSUER }))
    );
    // Another admin role applies from the next sign-in; the open session keeps what it had.
    let mut boss_settings = with("adminRole", json!("boss"));
    boss_settings["sessionHours"] = json!(24);
    let changed = admin.write(&s, "POST", "/api/auth", &boss_settings);
    assert_eq!(
        (changed.status, json_of(&changed)),
        (200, json!({ "ok": true, "issuer": ISSUER }))
    );
    assert_eq!(s.kept()["settings"]["adminRole"], "boss");
    assert_eq!(
        json_of(&admin.get(&s, "/api/status"))["user"]["admin"],
        true
    );
    let mut next = Browser::default();
    next.sign_in(
        &s,
        Mode {
            sub: Some("u-9".into()),
            name: Some("root".into()),
            roles: roles(&["shape-admin"]),
            ..Mode::default()
        },
    );
    assert_eq!(
        json_of(&next.get(&s, "/api/status"))["user"]["admin"],
        false
    );
    let mut boss = Browser::default();
    let signed = boss.sign_in(
        &s,
        Mode {
            sub: Some("u-7".into()),
            name: Some("eve".into()),
            roles: roles(&["boss"]),
            ..Mode::default()
        },
    );
    assert_eq!(signed.status, 200);
    let sid = headers(&signed, "set-cookie").len();
    assert_eq!(sid, 0, "the page itself sets no cookie");
    assert_eq!(json_of(&boss.get(&s, "/api/status"))["user"]["admin"], true);
    assert_eq!(boss.write(&s, "POST", "/api/auth", &now).status, 200);
    assert!(!s.kept_rows().contains(SECRET));
}

// The rules of mockups/auth.mjs that the Node test does not reach.

#[test]
fn the_login_sends_the_browser_to_the_provider_with_pkce_a_state_and_a_nonce() {
    let s = service("login", APP);
    let mut b = Browser::default();
    let start = b.get(&s, "/auth/login");
    assert_eq!(start.status, 302);
    let to = location(&start);
    assert!(to.starts_with(&format!("{ISSUER}/auth?response_type=code&client_id=shape-review&redirect_uri=http%3A%2F%2Flocalhost%3A8777%2Fauth%2Fcallback&scope=openid+profile&state=")), "{to}");
    let query = to.split_once('?').unwrap().1;
    let field = |n: &str| flow::query_value(query, n).unwrap();
    let (state, nonce, challenge) = (field("state"), field("nonce"), field("code_challenge"));
    for value in [&state, &nonce, &challenge] {
        assert_eq!(value.len(), 43, "32 bytes in base64url");
    }
    assert!(state != nonce);
    assert_eq!(field("code_challenge_method"), "S256");
    let cookie = headers(&start, "set-cookie");
    assert_eq!(
        cookie,
        [format!(
            "shape_login={state}; Path=/; HttpOnly; SameSite=Lax; Max-Age=600"
        )]
    );
    assert_eq!(b.cookie("shape_login"), state);
    // The secret is not in the address.
    assert!(!to.contains(SECRET));
}

#[test]
fn cookies_are_secure_when_the_public_address_is_https() {
    let s = service("secure", "https://review.example.com");
    let mut b = Browser::default();
    let start = b.get(&s, "/auth/login");
    assert!(headers(&start, "set-cookie")[0].ends_with("; Max-Age=600; Secure"));
    let to = location(&start);
    assert!(
        to.contains("redirect_uri=https%3A%2F%2Freview.example.com%2Fauth%2Fcallback"),
        "{to}"
    );
}

#[test]
fn the_session_cookie_and_its_length() {
    let s = service("cookie", APP);
    let mut b = Browser::default();
    s.set_mode(Mode::default());
    let start = b.get(&s, "/auth/login");
    let back = s.authorize(&location(&start));
    let done = b.get(&s, &back);
    assert_eq!((done.status, location(&done).as_str()), (302, "/"));
    let cookies = headers(&done, "set-cookie");
    assert_eq!(
        cookies[0],
        "shape_login=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0"
    );
    assert!(cookies[1].starts_with("shape_sid="));
    assert!(cookies[1].ends_with("; Path=/; HttpOnly; SameSite=Lax; Max-Age=28800"));
    // The session ends after 8 hours.
    s.later(8 * 3600 * 1000 - 1);
    assert_eq!(b.get(&s, "/api/status").status, 200);
    s.later(2);
    assert_eq!(b.get(&s, "/api/status").status, 401);
}

#[test]
fn a_callback_needs_a_pending_unexpired_state_equal_to_the_cookie() {
    let s = service("state", APP);
    s.set_mode(Mode::default());
    let start_and_back = |b: &mut Browser| {
        let start = b.get(&s, "/auth/login");
        s.authorize(&location(&start))
    };
    // A wrong state, with this browser's cookie.
    let mut b = Browser::default();
    let back = start_and_back(&mut b);
    let code = back
        .split("code=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_string();
    let wrong = b.get(&s, &format!("/auth/callback?code={code}&state=made-up"));
    assert_eq!(location(&wrong), "/auth/login");
    assert!(!b.has("shape_sid") && !b.has("shape_login"));
    // The cookie of another sign-in of the same browser.
    let mut b = Browser::default();
    let first = start_and_back(&mut b);
    let _second = start_and_back(&mut b);
    assert_eq!(location(&b.get(&s, &first)), "/auth/login");
    // Expired: more than 600 s after the login.
    let mut b = Browser::default();
    let back = start_and_back(&mut b);
    s.later(600_001);
    assert_eq!(location(&b.get(&s, &back)), "/auth/login");
    // No state at all.
    let mut b = Browser::default();
    assert_eq!(location(&b.get(&s, "/auth/callback?code=x")), "/auth/login");
    // A good one, then the same answer again.
    let mut b = Browser::default();
    let back = start_and_back(&mut b);
    let cookie = b.cookie("shape_login");
    assert_eq!(location(&b.get(&s, &back)), "/");
    b.jar.push(("shape_login".into(), cookie));
    assert_eq!(
        location(&b.get(&s, &back)),
        "/auth/login",
        "a state is used once"
    );
}

#[test]
fn a_refusal_of_the_provider_is_shown() {
    let s = service("refusal", APP);
    let mut b = Browser::default();
    let start = b.get(&s, "/auth/login");
    let state = flow::encode(&b.cookie("shape_login"));
    let _ = start;
    let answer = b.get(
        &s,
        &format!("/auth/callback?state={state}&error=access_denied&error_description=No+way"),
    );
    assert_eq!(
        (answer.status, &*answer.body),
        (403, &b"Sign-in was refused: No way"[..])
    );
    assert_eq!(answer.content_type, "text/plain; charset=utf-8");
    assert!(!b.has("shape_login"));
    b.get(&s, "/auth/login");
    let state = flow::encode(&b.cookie("shape_login"));
    let none = b.get(&s, &format!("/auth/callback?state={state}"));
    assert_eq!(&*none.body, b"Sign-in was refused: no code");
    b.get(&s, "/auth/login");
    let state = flow::encode(&b.cookie("shape_login"));
    let long = b.get(
        &s,
        &format!("/auth/callback?state={state}&error={}", "x".repeat(300)),
    );
    assert_eq!(long.body.len(), "Sign-in was refused: ".len() + 200);
}

#[test]
fn the_code_exchange_carries_the_secret_and_the_verifier() {
    let s = service("exchange", APP);
    let mut b = Browser::default();
    s.set_mode(Mode::default());
    let start = b.get(&s, "/auth/login");
    let back = s.authorize(&location(&start));
    // Another code than the one handed out: the provider refuses it.
    let forged = back.replace("code=code-", "code=forged-");
    let refused = b.get(&s, &forged);
    assert_eq!(
        (refused.status, &*refused.body),
        (403, &b"Sign-in failed: HTTP 400: invalid_grant"[..])
    );
    assert_eq!(s.calls("POST "), 1);
}

#[test]
fn the_provider_is_discovered_once_it_answers() {
    let s = service("discovery", APP);
    s.provider.lock().unwrap().up = false;
    let mut b = Browser::default();
    let down = b.get(&s, "/auth/login");
    assert_eq!(down.status, 503);
    assert_eq!(headers(&down, "retry-after"), ["5"]);
    assert_eq!(
        &*down.body,
        &b"Sign-in is not reachable yet (curl: (7) Failed to connect). Try again in a moment."[..]
    );
    assert!(!b.has("shape_login"));
    assert_eq!(s.auth().info(None)["reachable"], false);
    s.provider.lock().unwrap().up = true;
    assert_eq!(b.sign_in(&s, Mode::default()).status, 200);
    let read = s.calls("GET http://127.0.0.1:9100/realms/shape/.well-known");
    // Once read, the endpoints are kept.
    b.get(&s, "/auth/login");
    assert_eq!(
        s.calls("GET http://127.0.0.1:9100/realms/shape/.well-known"),
        read
    );
}

#[test]
fn the_keys_are_read_again_at_most_every_30_seconds() {
    let s = service("keys", APP);
    let mut b = Browser::default();
    b.sign_in(&s, Mode::default());
    let certs = || s.calls("GET http://127.0.0.1:9100/realms/shape/certs");
    assert_eq!(certs(), 1);
    // A key the provider does not have: read again at most every 30 s.
    let mut c = Browser::default();
    c.sign_in(
        &s,
        Mode {
            kid: Some("k2".into()),
            ..Mode::default()
        },
    );
    assert_eq!(certs(), 1, "read less than 30 s ago");
    s.later(30_001);
    let mut d = Browser::default();
    let found = d.sign_in(
        &s,
        Mode {
            kid: Some("k2".into()),
            bad_key: true,
            second_key: true,
            ..Mode::default()
        },
    );
    assert_eq!(
        found.status,
        200,
        "{}",
        String::from_utf8_lossy(&found.body)
    );
    assert_eq!(certs(), 2);
}

#[test]
fn roles_from_the_access_token_only_when_it_is_for_this_client_and_account() {
    let s = service("roles", APP);
    let admin = |mode: Mode| {
        let mut b = Browser::default();
        b.sign_in(&s, mode);
        json_of(&b.get(&s, "/api/status"))["user"]["admin"].clone()
    };
    assert_eq!(admin(admin_mode()), true);
    assert_eq!(
        admin(Mode {
            access: Some("another-client".into()),
            ..admin_mode()
        }),
        false
    );
    assert_eq!(
        admin(Mode {
            access: Some("opaque".into()),
            ..admin_mode()
        }),
        false
    );
    assert_eq!(
        admin(Mode {
            access: Some("opaque".into()),
            id_roles: roles(&["shape-admin"]),
            ..Mode::default()
        }),
        true
    );
}

#[test]
fn only_get_is_answered_below_auth() {
    let s = service("methods", APP);
    let mut b = Browser::default();
    let post = b.send(&s, "POST", "/auth/login", &[], "");
    assert_eq!(
        (post.status, &*post.body),
        (405, &b"method not allowed"[..])
    );
    let other = b.get(&s, "/auth/other");
    assert_eq!((other.status, &*other.body), (404, &b"not found"[..]));
}

#[test]
fn the_secret_is_in_no_answer_and_not_in_the_database() {
    let s = service("secret", APP);
    let mut b = Browser::default();
    let mut answers = vec![b.get(&s, "/"), b.get(&s, "/auth/login")];
    s.set_mode(admin_mode());
    let back = s.authorize(&location(&answers[1]));
    answers.push(b.get(&s, &back));
    answers.push(b.get(&s, "/api/status"));
    answers.push(b.get(&s, "/api/auth"));
    answers.push(b.write(
        &s,
        "POST",
        "/api/auth/check",
        &json!({ "issuer": ISSUER, "clientId": CLIENT, "adminRole": "a", "sessionHours": 8 }),
    ));
    answers.push(b.get(&s, "/auth/logout"));
    for answer in &answers {
        let mut all = String::from_utf8_lossy(&answer.body).into_owned();
        for (_, v) in &answer.extra {
            all.push_str(v);
        }
        assert!(!all.contains(SECRET), "{all}");
    }
    assert!(s.kept_rows().contains("\"u-1\""));
    assert!(!s.kept_rows().contains(SECRET));
    assert!(!format!("{:?}", s.auth()).contains(SECRET));
}

#[test]
fn invalid_settings_in_the_database_leave_the_environment_in_force() {
    let s = service("invalid-state", APP);
    let keep = |settings: Value| {
        crate::review::state::accounts::set_settings(&mut *s.ctx.db.conn().unwrap(), &settings)
            .unwrap()
    };
    let restarted = || {
        let clock = Arc::new(AtomicU64::new(START));
        Auth::with(
            env(),
            APP,
            Some(s.ctx.db.clone()),
            fetch(Arc::clone(&s.provider), clock),
            Box::new(now_ms),
        )
    };
    keep(json!({"issuer":"ftp://x","clientId":"c","adminRole":"r","sessionHours":8}));
    assert_eq!(restarted().settings().issuer, ISSUER);
    // Settings kept valid override the environment.
    keep(
        json!({"issuer":"http://127.0.0.1:9100/realms/two","clientId":"c2","adminRole":"r","sessionHours":24}),
    );
    let settings = restarted().settings();
    assert_eq!(
        (
            settings.issuer.as_str(),
            settings.client_id.as_str(),
            settings.session_hours
        ),
        ("http://127.0.0.1:9100/realms/two", "c2", 24)
    );
}

#[test]
fn after_a_restart_the_accounts_and_settings_are_kept_and_the_sessions_are_not() {
    let s = service("restart", APP);
    let mut admin = Browser::default();
    admin.sign_in(&s, admin_mode());
    let mut reader = Browser::default();
    reader.sign_in(
        &s,
        Mode {
            sub: Some("u-2".into()),
            name: Some("bob".into()),
            roles: roles(&["other"]),
            ..Mode::default()
        },
    );
    let boss =
        json!({ "issuer": ISSUER, "clientId": CLIENT, "adminRole": "boss", "sessionHours": 24 });
    assert_eq!(admin.write(&s, "POST", "/api/auth", &boss).status, 200);
    let before = json_of(&admin.get(&s, "/api/auth"));
    // The same database, a new service: what was kept in memory only is gone.
    let clock = Arc::new(AtomicU64::new(START));
    let time = Arc::clone(&clock);
    let auth = Auth::with(
        env(),
        APP,
        Some(s.ctx.db.clone()),
        fetch(Arc::clone(&s.provider), Arc::clone(&clock)),
        Box::new(move || time.load(Ordering::SeqCst)),
    );
    let cookie = format!("shape_sid={}", admin.cookie("shape_sid"));
    assert_eq!(s.auth().user(&[&cookie]).map(|u| u.sub), Some("u-1".into()));
    assert_eq!(auth.user(&[&cookie]), None);
    let settings = auth.settings();
    assert_eq!(
        (settings.admin_role.as_str(), settings.session_hours),
        ("boss", 24)
    );
    // The accounts, newest first, as the page listed them before.
    let after = auth.info(None);
    let accounts = after["accounts"].as_array().unwrap();
    let names: Vec<&str> = accounts
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["bob", "ann"]);
    let mut listed = before["accounts"].clone();
    for account in listed.as_array_mut().unwrap() {
        account["you"] = json!(false);
    }
    assert_eq!(after["accounts"], listed);
    assert_eq!(after["provider"], before["provider"]);
}

#[test]
fn without_sign_in_the_auth_endpoints_say_it_is_off() {
    let home = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("tmp")
        .join(format!("auth-off-{}", std::process::id()));
    let (_schema, db) = crate::review::state::test_db("auth-off");
    let ctx = Context::new(home, 8777, None, Page::Built, db, sealing_key()).unwrap();
    let ask = |method: &str, url: &str| {
        let headers = vec![
            ("Host".to_string(), "localhost:8777".to_string()),
            ("Origin".to_string(), APP.to_string()),
            ("Content-Type".to_string(), "application/json".to_string()),
        ];
        let mut body: &[u8] = b"{}";
        let mut request = Incoming::accept(&ctx.allowed, method, url, headers, &mut body).unwrap();
        crate::service::routes::handle(&ctx, &mut request)
    };
    let info = ask("GET", "/api/auth");
    assert_eq!(
        (info.status, json_of(&info)),
        (200, json!({ "ok": true, "on": false }))
    );
    for url in ["/api/auth", "/api/auth/check"] {
        let off = ask("POST", url);
        assert_eq!(
            (off.status, json_of(&off)["error"].clone()),
            (
                400,
                json!("sign-in is off: it is turned on where the server is started")
            )
        );
    }
    let status = json_of(&ask("GET", "/api/status"));
    assert!(status.get("user").is_none());
    // `/auth/...` is nothing without sign-in.
    assert_eq!(ask("GET", "/auth/login").status, 404);
}
