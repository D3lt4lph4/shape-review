//! Integration test: `shape serve` with sign-in on, against a stand-in OpenID Connect provider
//! served from this test process; the browser is a small client written here. Needs `curl`,
//! which the service calls the provider with; skipped when it is not installed.

#[path = "common/test_db.rs"]
mod test_db;
#[path = "common/test_key.rs"]
mod test_key;

use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use test_db::TestSchema;
use test_key::{b64, KEY};

/// How long any read, start or stop may take before the test fails.
const LIMIT: Duration = Duration::from_secs(20);
const CLIENT: &str = "shape-review";
const SECRET: &str = "integration-secret-never-shown";

fn curl_available() -> bool {
    Command::new("curl")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// A home folder under `target/tmp`, emptied when it goes out of scope.
struct Home(PathBuf);

impl Home {
    fn new(label: &str) -> Home {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("tmp")
            .join(format!("sign-in-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("creates the home");
        Home(path)
    }

    fn write(&self, relative: &str, content: &str) {
        let path = self.0.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What the stand-in provider puts in the tokens of the next sign-in.
#[derive(Debug, Clone, Default)]
struct Mode {
    sub: Option<String>,
    name: Option<String>,
    roles: Vec<String>,
    aud: Option<String>,
    nonce: Option<String>,
    expired: bool,
    tampered: bool,
    alg_none: bool,
}

/// The codes handed out: the PKCE challenge, the nonce and the return address of each.
type Codes = HashMap<String, (String, String, String)>;

/// The stand-in provider: a tiny HTTP server on a free port, stopped when dropped.
struct Provider {
    issuer: String,
    mode: Arc<Mutex<Mode>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Provider {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Provider {
    fn start() -> Provider {
        let listener = TcpListener::bind("127.0.0.1:0").expect("binds");
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let issuer = format!("http://127.0.0.1:{port}/realms/shape");
        let mode = Arc::new(Mutex::new(Mode::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (i, m, s) = (issuer.clone(), Arc::clone(&mode), Arc::clone(&stop));
        let thread = std::thread::spawn(move || {
            let mut codes = Codes::new();
            while !s.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let mode = m.lock().unwrap().clone();
                        let _ = serve_one(stream, &i, &mode, &mut codes);
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(10)),
                }
            }
        });
        Provider {
            issuer,
            mode,
            stop,
            thread: Some(thread),
        }
    }

    fn set(&self, mode: Mode) {
        *self.mode.lock().unwrap() = mode;
    }
}

/// A request as the stand-in reads it.
struct Asked {
    method: String,
    path: String,
    query: String,
    body: String,
}

/// Reads one request: its line, its headers and a body of `Content-Length` bytes.
fn read_request(stream: &mut TcpStream) -> std::io::Result<Asked> {
    // A stream accepted from a non-blocking listener may be non-blocking itself.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(LIMIT))?;
    stream.set_write_timeout(Some(LIMIT))?;
    let mut data = Vec::new();
    let mut chunk = [0u8; 4096];
    let end = loop {
        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break end;
        }
        let read = stream.read(&mut chunk)?;
        if read == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        data.extend_from_slice(&chunk[..read]);
    };
    let head = String::from_utf8_lossy(&data[..end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let method = first.next().unwrap_or("").to_string();
    let target = first.next().unwrap_or("").to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let length: usize = headers
        .iter()
        .find(|(n, _)| n == "content-length")
        .map_or(0, |(_, v)| v.parse().unwrap_or(0));
    if headers.iter().any(|(n, _)| n == "expect") {
        stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
    }
    let mut body = data[end + 4..].to_vec();
    while body.len() < length {
        let read = stream.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..read]);
    }
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    Ok(Asked {
        method,
        path: path.to_string(),
        query: query.to_string(),
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

/// One field of a query or form, decoded.
fn field(query: &str, name: &str) -> String {
    let decode = |text: &str| {
        let bytes = text.replace('+', " ").into_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            let hex = bytes
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok());
            match (bytes[i], hex) {
                (b'%', Some(b)) => {
                    out.push(b);
                    i += 3;
                }
                (b, _) => {
                    out.push(b);
                    i += 1;
                }
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    };
    query
        .split('&')
        .filter_map(|p| p.split_once('='))
        .find(|(n, _)| decode(n) == name)
        .map(|(_, v)| decode(v))
        .unwrap_or_default()
}

fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn challenge(verifier: &str) -> String {
    use sha2::{Digest, Sha256};
    b64(&Sha256::digest(verifier.as_bytes()))
}

/// Answers one request of the service or of the test's browser.
fn serve_one(
    mut stream: TcpStream,
    issuer: &str,
    mode: &Mode,
    codes: &mut Codes,
) -> std::io::Result<()> {
    let asked = read_request(&mut stream)?;
    let prefix = "/realms/shape";
    let path = asked.path.strip_prefix(prefix).unwrap_or("");
    let (status, location, body) = match (asked.method.as_str(), path) {
        ("GET", "/.well-known/openid-configuration") => (
            200,
            None,
            json!({
                "issuer": issuer,
                "authorization_endpoint": format!("{issuer}/auth"),
                "token_endpoint": format!("{issuer}/token"),
                "jwks_uri": format!("{issuer}/certs"),
                "end_session_endpoint": format!("{issuer}/logout"),
            }),
        ),
        ("GET", "/certs") => (200, None, json!({ "keys": [KEY.jwk("k1")] })),
        ("GET", "/auth") => {
            let code = format!("code-{}", codes.len() + 1);
            let redirect = field(&asked.query, "redirect_uri");
            let entry = (
                field(&asked.query, "code_challenge"),
                field(&asked.query, "nonce"),
                redirect.clone(),
            );
            codes.insert(code.clone(), entry);
            let state = encode(&field(&asked.query, "state"));
            (
                302,
                Some(format!("{redirect}?code={code}&state={state}")),
                json!({}),
            )
        }
        ("POST", "/token") => {
            let f = |n: &str| field(&asked.body, n);
            match codes.remove(&f("code")) {
                Some((wanted, nonce, redirect))
                    if challenge(&f("code_verifier")) == wanted
                        && f("client_id") == CLIENT
                        && f("client_secret") == SECRET
                        && f("redirect_uri") == redirect =>
                {
                    (200, None, tokens(issuer, mode, &nonce))
                }
                _ => (400, None, json!({ "error": "invalid_grant" })),
            }
        }
        _ => (404, None, json!({})),
    };
    let text = body.to_string();
    let mut head = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        text.len()
    );
    if let Some(location) = location {
        head.push_str(&format!("Location: {location}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(text.as_bytes())?;
    stream.flush()
}

fn tokens(issuer: &str, mode: &Mode, nonce: &str) -> Value {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let sub = mode.sub.clone().unwrap_or_else(|| "u-1".into());
    let id = json!({
        "iss": issuer,
        "aud": mode.aud.clone().unwrap_or_else(|| CLIENT.into()),
        "sub": sub,
        "exp": if mode.expired { now - 3600 } else { now + 300 },
        "iat": now,
        "nonce": mode.nonce.clone().unwrap_or_else(|| nonce.into()),
        "preferred_username": mode.name.clone().unwrap_or_else(|| "ann".into()),
    });
    let mut id_token = KEY.token(&id);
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
        "iss": issuer, "aud": "account", "azp": CLIENT, "sub": sub, "exp": now + 300,
        "realm_access": { "roles": mode.roles },
    });
    json!({ "token_type": "Bearer", "id_token": id_token, "access_token": KEY.token(&access) })
}

/// A running `shape serve`, killed when the test ends, with what it printed on its error output;
/// then its schema of the test database is dropped.
struct Server {
    child: Child,
    port: u16,
    stderr: Arc<Mutex<String>>,
    schema: TestSchema,
}

impl Server {
    /// The first column of every row `query` gives in the service's database, as text.
    fn rows(&self, query: &str) -> Vec<String> {
        let mut client = self.schema.client();
        let rows = client.query(query, &[]).expect("reads");
        rows.iter().map(|row| row.get(0)).collect()
    }

    /// Every row of every table of the service's database, as JSON text.
    fn all_rows(&self) -> String {
        let tables =
            self.rows("SELECT tablename::text FROM pg_tables WHERE schemaname = current_schema()");
        let mut text = String::new();
        for table in tables {
            let query = format!("SELECT row_to_json(t)::text FROM \"{table}\" t");
            text.push_str(&self.rows(&query).join("\n"));
            text.push('\n');
        }
        text
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `shape serve` with these environment variables, and none of the service's or sign-in's own.
fn shape(home: &Home, env: &[(&str, &str)]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_shape"));
    let folder = home.0.to_str().unwrap();
    // A small page: the real one is large, and this test is about sign-in.
    command
        .args(["serve", "--port", "0", "--home", folder, "--page"])
        .arg(home.0.join("page"))
        .current_dir(&home.0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for name in [
        "SHAPE_PORT",
        "SHAPE_BIND",
        "SHAPE_PUBLIC_URL",
        "OIDC_ISSUER",
        "OIDC_INTERNAL_ISSUER",
        "OIDC_CLIENT_ID",
        "OIDC_CLIENT_SECRET",
        "OIDC_ADMIN_ROLE",
        "SHAPE_DATABASE_URL",
    ] {
        command.env_remove(name);
    }
    for (name, value) in env {
        command.env(name, value);
    }
    command
}

fn start(home: &Home, issuer: &str) -> Server {
    let schema = TestSchema::new("sign-in");
    let env = [
        ("SHAPE_DATABASE_URL", schema.url()),
        ("OIDC_ISSUER", issuer),
        ("OIDC_CLIENT_ID", CLIENT),
        ("OIDC_CLIENT_SECRET", SECRET),
    ];
    let mut child = shape(home, &env).spawn().expect("shape starts");
    let stdout = child.stdout.take().unwrap();
    let mut pipe = child.stderr.take().unwrap();
    let stderr = Arc::new(Mutex::new(String::new()));
    let kept = Arc::clone(&stderr);
    std::thread::spawn(move || {
        let mut buffer = [0u8; 1024];
        while let Ok(read) = pipe.read(&mut buffer) {
            if read == 0 {
                break;
            }
            kept.lock()
                .unwrap()
                .push_str(&String::from_utf8_lossy(&buffer[..read]));
        }
    });
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = BufReader::new(stdout).read_line(&mut line);
        let _ = send.send(line);
    });
    let mut server = Server {
        child,
        port: 0,
        stderr,
        schema,
    };
    let line = receive
        .recv_timeout(LIMIT)
        .expect("shape serve prints its address");
    let line = line.trim();
    let address = line
        .strip_suffix("/ (sign-in on)")
        .unwrap_or_else(|| panic!("{line}"));
    server.port = address
        .strip_prefix("http://localhost:")
        .expect("an address")
        .parse()
        .expect("a port");
    server
}

/// An answer: its status, headers (names in lower case) and body.
struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// Everything the answer says, headers and body.
    fn everything(&self) -> String {
        let mut all = self.text();
        for (n, v) in &self.headers {
            all.push_str(&format!("\n{n}: {v}"));
        }
        all
    }
}

/// Sends one request to `127.0.0.1:port` and reads the answer (its length is always given).
fn send(
    port: u16,
    method: &str,
    path: &str,
    host: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Reply {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connects");
    stream.set_read_timeout(Some(LIMIT)).unwrap();
    stream.set_write_timeout(Some(LIMIT)).unwrap();
    let mut request = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
    stream.write_all(request.as_bytes()).expect("sends");
    stream.write_all(body).expect("sends the body");
    let started = Instant::now();
    let mut data = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        assert!(started.elapsed() < LIMIT, "no full answer in time");
        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&data[..end]).into_owned();
            let mut lines = head.split("\r\n");
            let status = lines
                .next()
                .unwrap()
                .split(' ')
                .nth(1)
                .unwrap()
                .parse()
                .unwrap();
            let headers: Vec<(String, String)> = lines
                .filter_map(|l| l.split_once(':'))
                .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_string()))
                .collect();
            let length: usize = headers
                .iter()
                .find(|(n, _)| n == "content-length")
                .map_or(0, |(_, v)| v.parse().unwrap());
            if data.len() >= end + 4 + length {
                let body = data[end + 4..end + 4 + length].to_vec();
                return Reply {
                    status,
                    headers,
                    body,
                };
            }
        }
        let read = stream
            .read(&mut chunk)
            .expect("reads within the time limit");
        assert!(read > 0, "the connection closed before the whole answer");
        data.extend_from_slice(&chunk[..read]);
    }
}

/// A browser in small: keeps the service's cookies, follows the sign-in by hand, and keeps
/// every answer it got from the service.
struct Browser<'a> {
    server: &'a Server,
    provider: &'a Provider,
    jar: Vec<(String, String)>,
    seen: Vec<String>,
}

impl<'a> Browser<'a> {
    fn new(server: &'a Server, provider: &'a Provider) -> Browser<'a> {
        Browser {
            server,
            provider,
            jar: Vec::new(),
            seen: Vec::new(),
        }
    }

    fn has(&self, name: &str) -> bool {
        self.jar.iter().any(|(n, _)| n == name)
    }

    fn cookie(&self, name: &str) -> Option<String> {
        self.jar
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
    }

    fn request(&mut self, method: &str, path: &str, extra: &[(&str, &str)], body: &[u8]) -> Reply {
        let port = self.server.port;
        let mut headers: Vec<(String, String)> = extra
            .iter()
            .map(|(n, v)| (n.to_string(), v.to_string()))
            .collect();
        if !self.jar.is_empty() {
            let cookies: Vec<String> = self.jar.iter().map(|(n, v)| format!("{n}={v}")).collect();
            headers.push(("Cookie".into(), cookies.join("; ")));
        }
        let reply = send(
            port,
            method,
            path,
            &format!("localhost:{port}"),
            &headers,
            body,
        );
        for (name, value) in &reply.headers {
            if name == "set-cookie" {
                let pair = value.split(';').next().unwrap();
                let (n, v) = pair.split_once('=').unwrap();
                self.jar.retain(|(k, _)| k != n);
                if !value.contains("Max-Age=0") {
                    self.jar.push((n.to_string(), v.to_string()));
                }
            }
        }
        self.seen.push(reply.everything());
        reply
    }

    fn get(&mut self, path: &str) -> Reply {
        self.request("GET", path, &[], b"")
    }

    /// A write from the service's own page.
    fn write(&mut self, method: &str, path: &str, body: &Value) -> Reply {
        let origin = format!("http://localhost:{}", self.server.port);
        let headers = [
            ("Origin", origin.as_str()),
            ("Content-Type", "application/json"),
        ];
        self.request(method, path, &headers, body.to_string().as_bytes())
    }

    /// What the provider's authorize page answers to the address the service sent to: the
    /// address of the callback, as a path of the service.
    fn authorize(&self, location: &str) -> String {
        let path = location
            .strip_prefix(&format!("http://{}", provider_host(self.provider)))
            .expect("the provider");
        let port: u16 = provider_host(self.provider)
            .rsplit(':')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let reply = send(port, "GET", path, &provider_host(self.provider), &[], b"");
        assert_eq!(reply.status, 302);
        let back = reply.header("location").unwrap().to_string();
        let app = format!("http://localhost:{}", self.server.port);
        back.strip_prefix(&app)
            .expect("back to the service")
            .to_string()
    }

    /// From `/`, through the provider, to where the redirections end.
    fn sign_in(&mut self, mode: Mode) -> Reply {
        self.provider.set(mode);
        let mut reply = self.get("/");
        for _ in 0..6 {
            if reply.status != 302 {
                break;
            }
            let to = reply.header("location").unwrap().to_string();
            let next = if to.starts_with(&self.provider.issuer) {
                self.authorize(&to)
            } else {
                to
            };
            reply = self.get(&next);
        }
        reply
    }
}

fn provider_host(provider: &Provider) -> String {
    provider
        .issuer
        .strip_prefix("http://")
        .unwrap()
        .split('/')
        .next()
        .unwrap()
        .to_string()
}

fn roles(list: &[&str]) -> Vec<String> {
    list.iter().map(|r| r.to_string()).collect()
}

const REPOS: &str = r#"{"version":1,"updated":"2026-12-06T08:00:00Z","repos":[
  {"name":"demo","enabled":true,"platform":null,"project":null,"source":"https://example.com/team/demo.git",
   "sourceKind":"url","target":"main","folder":"demo","lastSync":null,"lastOk":null,"outcome":null,
   "error":null,"via":null,"note":null,"open":0,"mrs":0,"branches":0,"changed":0,"failed":0,"layout":null,"seconds":0.0}
]}"#;

const SETTINGS: &str =
    "[[repo]]\nname = \"demo\"\nsource = \"https://example.com/team/demo.git\"\n";

#[test]
fn signs_in_through_the_provider() {
    if !curl_available() {
        eprintln!("skipped: curl is not installed");
        return;
    }
    let home = Home::new("flow");
    home.write("shape.toml", SETTINGS);
    home.write("viewer/data/repos.json", REPOS);
    home.write("viewer/data/demo/index.json", "{}");
    home.write(
        "page/review-app.html",
        "<!doctype html><title>Shape Review</title>",
    );
    let provider = Provider::start();
    let server = start(&home, &provider.issuer);
    let mut seen = Vec::new();

    // Without a session: the page sends to sign-in, everything else is refused.
    let mut nobody = Browser::new(&server, &provider);
    let page = nobody.get("/");
    assert_eq!(
        (page.status, page.header("location")),
        (302, Some("/auth/login"))
    );
    let status = nobody.get("/api/status");
    assert_eq!(
        (status.status, status.json()),
        (401, json!({ "ok": false, "error": "sign in first" }))
    );
    seen.append(&mut nobody.seen);

    // An admin signs in.
    let mut admin = Browser::new(&server, &provider);
    let shown = admin.sign_in(Mode {
        sub: Some("u-9".into()),
        name: Some("root".into()),
        roles: roles(&["shape-admin"]),
        ..Mode::default()
    });
    assert_eq!(shown.status, 200, "{}", shown.text());
    assert_eq!(
        shown.header("content-type"),
        Some("text/html; charset=utf-8")
    );
    assert!(shown.text().contains("Shape Review"));
    assert!(admin.has("shape_sid") && !admin.has("shape_login"));
    assert_eq!(
        admin.get("/api/status").json()["user"],
        json!({ "name": "root", "admin": true })
    );
    let listed = admin.get("/api/repos").json();
    assert!(listed["repos"][0].get("settings").is_some(), "{listed}");
    let platform = admin.write(
        "POST",
        "/api/platforms",
        &json!({ "name": "g", "kind": "git" }),
    );
    assert_eq!(platform.status, 200, "{}", platform.text());
    let sync = admin.write("POST", "/api/sync", &json!({ "names": ["nope"] }));
    assert_eq!(sync.status, 202, "{}", sync.text());
    let info = admin.get("/api/auth").json();
    assert_eq!(
        (&info["on"], &info["reachable"]),
        (&json!(true), &json!(true))
    );

    // An account without the admin role.
    let mut reader = Browser::new(&server, &provider);
    reader.sign_in(Mode {
        sub: Some("u-2".into()),
        name: Some("bob".into()),
        roles: roles(&["other"]),
        ..Mode::default()
    });
    assert_eq!(
        reader.get("/api/status").json()["user"],
        json!({ "name": "bob", "admin": false })
    );
    for (method, path, body) in [
        (
            "POST",
            "/api/platforms",
            json!({ "name": "h", "kind": "git" }),
        ),
        ("PATCH", "/api/repos/demo", json!({ "target": "dev" })),
        (
            "PUT",
            "/api/platforms/h/token",
            json!({ "token": "made-up-reader-marker" }),
        ),
        ("DELETE", "/api/platforms/h/token", json!({})),
        ("POST", "/api/sync", json!({})),
        ("POST", "/api/auth", json!({})),
    ] {
        let refused = reader.write(method, path, &body);
        assert_eq!(refused.status, 403, "{method} {path}");
    }
    assert_eq!(reader.get("/api/auth").status, 403);
    let listed = reader.get("/api/repos");
    assert_eq!(listed.status, 200);
    assert!(listed.json()["repos"][0].get("settings").is_none());
    let put = reader.write("PUT", "/api/repos/demo/review", &json!({ "marks": 1 }));
    assert_eq!(put.status, 204, "{}", put.text());
    assert_eq!(server.rows("SELECT repo || ' ' || coalesce(account, '<shared>') || ' ' || state::text FROM review_state"), ["demo u-2 {\"marks\": 1}"]);
    assert!(!home.0.join("viewer/data/demo/review.u-2.json").exists());
    assert_eq!(admin.get("/api/repos/demo/review").json(), json!({}));
    assert_eq!(
        reader.get("/api/repos/demo/review").json(),
        json!({ "marks": 1 })
    );

    // Callbacks that must open no session.
    let refusals = [
        Mode {
            aud: Some("another-client".into()),
            ..Mode::default()
        },
        Mode {
            nonce: Some("replayed".into()),
            ..Mode::default()
        },
        Mode {
            expired: true,
            ..Mode::default()
        },
        Mode {
            tampered: true,
            ..Mode::default()
        },
        Mode {
            alg_none: true,
            ..Mode::default()
        },
    ];
    for mode in refusals {
        let mut b = Browser::new(&server, &provider);
        let answer = b.sign_in(mode.clone());
        assert_eq!(answer.status, 403, "{mode:?}: {}", answer.text());
        assert!(
            answer.text().starts_with("Sign-in failed: "),
            "{}",
            answer.text()
        );
        assert!(!b.has("shape_sid"), "{mode:?}");
        assert_eq!(b.get("/api/status").status, 401);
        seen.append(&mut b.seen);
    }
    // The wrong state, and no login cookie.
    let mut b = Browser::new(&server, &provider);
    provider.set(Mode::default());
    let start = b.get("/auth/login");
    let back = b.authorize(start.header("location").unwrap());
    let state = b.cookie("shape_login").unwrap();
    let wrong = back.replace(&format!("state={}", encode(&state)), "state=made-up");
    assert_ne!(wrong, back);
    assert_eq!(b.get(&wrong).header("location"), Some("/auth/login"));
    assert!(!b.has("shape_sid"));
    let start = b.get("/auth/login");
    let back = b.authorize(start.header("location").unwrap());
    b.jar.clear();
    assert_eq!(b.get(&back).header("location"), Some("/auth/login"));
    assert!(!b.has("shape_sid"));
    seen.append(&mut b.seen);

    // Signing out ends the session.
    let out = reader.get("/auth/logout");
    assert_eq!(out.status, 302);
    assert!(out
        .header("location")
        .unwrap()
        .starts_with(&format!("{}/logout?id_token_hint=", provider.issuer)));
    assert_eq!(reader.get("/api/status").status, 401);
    assert_eq!(reader.get("/").status, 302);

    // The client secret is in no answer, no log line and not in the database.
    seen.append(&mut admin.seen);
    seen.append(&mut reader.seen);
    for answer in &seen {
        assert!(!answer.contains(SECRET), "{answer}");
    }
    let state = server
        .rows("SELECT row_to_json(t)::text FROM account t")
        .join("\n");
    assert!(state.contains("\"u-9\""), "{state}");
    let all = server.all_rows();
    assert!(all.contains("\"u-9\"") && !all.contains(SECRET));
    let started = Instant::now();
    let log = loop {
        let log = server.stderr.lock().unwrap().clone();
        if log.contains("sign-in failed: the token has expired") || started.elapsed() > LIMIT {
            break log;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(
        log.contains("sign-in failed: the token has expired"),
        "{log}"
    );
    assert!(!log.contains(SECRET), "{log}");
}

#[test]
fn a_half_set_configuration_stops_the_service() {
    let home = Home::new("half");
    for env in [
        vec![("OIDC_ISSUER", "http://127.0.0.1:9/realms/shape")],
        vec![
            ("OIDC_ISSUER", "http://127.0.0.1:9/realms/shape"),
            ("OIDC_CLIENT_ID", CLIENT),
        ],
    ] {
        let mut child = shape(&home, &env).spawn().expect("shape starts");
        let started = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().expect("waits") {
                break status;
            }
            if started.elapsed() > LIMIT {
                let _ = child.kill();
                panic!("shape serve did not stop");
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        assert!(!status.success());
        let mut stderr = String::new();
        child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        assert_eq!(stderr.trim().lines().count(), 1, "{stderr}");
        assert!(
            stderr.contains("sign-in settings: OIDC_CLIENT_"),
            "{stderr}"
        );
    }
}
