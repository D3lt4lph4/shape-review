//! Integration test: `shape serve` started for real on a free port, called over plain TCP.

mod common;

use common::test_db::TestSchema;
use common::{git, git_available, write, TempDir};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// How long any read, start or stop may take before the test fails.
const LIMIT: Duration = Duration::from_secs(20);

/// A running `shape serve`, killed when the test ends, whether it passed or not; then its schema
/// of the test database is dropped.
struct Server {
    child: Child,
    port: u16,
    schema: Option<TestSchema>,
    /// What it printed on its standard and error output so far.
    printed: Arc<Mutex<Vec<u8>>>,
}

impl Server {
    /// The URL of the service's database.
    fn database(&self) -> &str {
        self.schema.as_ref().expect("a schema").url()
    }

    /// Every review state the service keeps, as `repo account state`, `<shared>` without an
    /// account.
    fn review_states(&self) -> Vec<String> {
        let mut client = self.schema.as_ref().expect("a schema").client();
        let query = "SELECT repo || ' ' || coalesce(account, '<shared>') || ' ' || state::text                      FROM review_state ORDER BY repo, account";
        client
            .query(query, &[])
            .expect("reads")
            .iter()
            .map(|row| row.get(0))
            .collect()
    }

    /// Every row of the service's settings tables, as text.
    fn dump(&self) -> String {
        let mut client = self.schema.as_ref().expect("a schema").client();
        let mut text = String::new();
        for table in ["platform", "repo"] {
            let query = format!("SELECT row_to_json(t)::text FROM {table} t ORDER BY position");
            for row in client.query(query.as_str(), &[]).expect("reads") {
                text.push_str(row.get::<_, &str>(0));
                text.push('\n');
            }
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

/// `shape` with `args`, its output piped, and no setting of the service from the environment.
fn shape(args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_shape"));
    command
        .args(args)
        .env_remove("SHAPE_PORT")
        .env_remove("SHAPE_BIND")
        .env_remove("SHAPE_PUBLIC_URL")
        .env_remove("OIDC_ISSUER")
        .env_remove("SHAPE_DATABASE_URL")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// Starts `shape serve --port 0 --home <home>` with `extra` options, and reads the port from the
/// address it prints.
fn start(home: &TempDir, extra: &[&str]) -> Server {
    start_with(home, extra, &[])
}

/// Like [`start`], with these environment variables set. The service runs in the home folder,
/// so that nothing is looked for in the project's folder (such as the layout script), and in a
/// schema of its own in the test database.
fn start_with(home: &TempDir, extra: &[&str], env: &[(&str, &str)]) -> Server {
    let folder = home.path();
    let home = folder.to_str().expect("a UTF-8 path");
    let mut args = vec!["serve", "--port", "0", "--home", home];
    args.extend(extra);
    let mut command = shape(&args);
    command.current_dir(folder);
    let schema = TestSchema::new("serve");
    command.env("SHAPE_DATABASE_URL", schema.url());
    for (name, value) in env {
        command.env(name, value);
    }
    let mut server = Server {
        child: command.spawn().expect("shape starts"),
        port: 0,
        schema: Some(schema),
        printed: Arc::default(),
    };
    let stdout = server.child.stdout.take().expect("piped");
    let stderr = server.child.stderr.take().expect("piped");
    let (send, receive) = mpsc::channel();
    let printed = Arc::clone(&server.printed);
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        let _ = reader.read_line(&mut line);
        printed.lock().unwrap().extend_from_slice(line.as_bytes());
        let _ = send.send(line);
        let mut rest = Vec::new();
        let _ = reader.read_to_end(&mut rest);
        printed.lock().unwrap().extend_from_slice(&rest);
    });
    let printed = Arc::clone(&server.printed);
    std::thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        let mut stderr = stderr;
        while let Ok(read) = stderr.read(&mut chunk) {
            if read == 0 {
                break;
            }
            printed.lock().unwrap().extend_from_slice(&chunk[..read]);
        }
    });
    let line = receive
        .recv_timeout(LIMIT)
        .expect("shape serve prints its address");
    let address = line.trim();
    assert!(
        address.starts_with("http://localhost:") && address.ends_with('/'),
        "{address}"
    );
    server.port = address["http://localhost:".len()..address.len() - 1]
        .parse()
        .expect("a port");
    assert_ne!(server.port, 0);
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
        serde_json::from_slice(&self.body).expect("a JSON body")
    }
}

/// Sends one request with `Host: <host>` and the `headers` given, and reads the answer.
fn call(port: u16, method: &str, path: &str, host: &str, headers: &[(&str, &str)]) -> Reply {
    send(port, method, path, host, headers, b"")
}

/// Like [`call`], with a body.
fn send(
    port: u16,
    method: &str,
    path: &str,
    host: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Reply {
    let address = ("127.0.0.1", port);
    let mut stream = TcpStream::connect(address).expect("connects");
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

fn get(server: &Server, path: &str) -> Reply {
    call(
        server.port,
        "GET",
        path,
        &format!("localhost:{}", server.port),
        &[],
    )
}

fn assert_safety_headers(reply: &Reply) {
    assert_eq!(reply.header("cache-control"), Some("no-store"));
    assert_eq!(reply.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(reply.header("x-frame-options"), Some("DENY"));
}

#[test]
fn serves_the_page_and_the_status() {
    let home = TempDir::new("serve-page");
    let server = start(&home, &[]);

    let page = get(&server, "/");
    assert_eq!(page.status, 200);
    assert_eq!(
        page.header("content-type"),
        Some("text/html; charset=utf-8")
    );
    assert_safety_headers(&page);
    let html = String::from_utf8_lossy(&page.body);
    assert!(html
        .trim_start()
        .to_ascii_lowercase()
        .starts_with("<!doctype html"));

    let status = get(&server, "/api/status");
    assert_eq!(status.status, 200);
    assert_eq!(status.header("content-type"), Some("application/json"));
    assert_safety_headers(&status);
    assert_eq!(
        status.json(),
        serde_json::json!({ "ok": true, "shape": "serve", "sync": { "running": false }, "database": true })
    );

    // Also reached as 127.0.0.1, and from its own page.
    let origin = format!("http://127.0.0.1:{}", server.port);
    let host = format!("127.0.0.1:{}", server.port);
    let own = call(
        server.port,
        "GET",
        "/api/status",
        &host,
        &[("Origin", &origin)],
    );
    assert_eq!(own.status, 200);
}

#[test]
fn reads_the_page_from_a_folder() {
    let home = TempDir::new("serve-folder");
    write(
        home.path(),
        "page/review-app.html",
        "<p>from the folder</p>",
    );
    let folder = home.path().join("page");
    let server = start(&home, &["--page", folder.to_str().unwrap()]);
    assert_eq!(get(&server, "/").body, b"<p>from the folder</p>");
    write(home.path(), "page/review-app.html", "<p>changed</p>");
    assert_eq!(get(&server, "/").body, b"<p>changed</p>");
    // The layout worker comes from the same folder, with a tag that follows its content.
    assert_eq!(get(&server, "/layout-worker.js").status, 404);
    write(
        home.path(),
        "page/layout-worker.js",
        "self.onmessage = null;",
    );
    let first = get(&server, "/layout-worker.js");
    assert_eq!(first.body, b"self.onmessage = null;");
    write(
        home.path(),
        "page/layout-worker.js",
        "self.onmessage = undefined;",
    );
    let second = get(&server, "/layout-worker.js");
    assert_eq!(second.body, b"self.onmessage = undefined;");
    assert_ne!(first.header("etag"), second.header("etag"));
}

#[test]
fn serves_the_layout_worker_for_the_browser_to_keep() {
    let home = TempDir::new("serve-worker");
    let server = start(&home, &[]);
    let worker = get(&server, "/layout-worker.js");
    assert_eq!(worker.status, 200);
    assert_eq!(
        worker.header("content-type"),
        Some("text/javascript; charset=utf-8")
    );
    assert_eq!(worker.header("cache-control"), Some("no-cache"));
    assert_eq!(worker.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(worker.header("x-frame-options"), Some("DENY"));
    let text = String::from_utf8_lossy(&worker.body);
    assert!(text.contains("Eclipse Public License 2.0"));
    assert!(text.contains("self.onmessage = function (e)"));
    let tag = worker.header("etag").expect("an etag").to_string();
    let host = format!("localhost:{}", server.port);
    let again = call(
        server.port,
        "GET",
        "/layout-worker.js",
        &host,
        &[("If-None-Match", &tag)],
    );
    assert_eq!(again.status, 304);
    assert!(again.body.is_empty());
    assert_eq!(again.header("etag"), Some(tag.as_str()));
    // The page asks for it by this name, and for nothing else but the endpoints.
    let page = String::from_utf8_lossy(&get(&server, "/").body).into_owned();
    assert!(page.contains("new Worker('layout-worker.js')"));
    for old in ["'data/", ".layout.json", "'review/"] {
        assert!(!page.contains(old), "the page still asks for {old}");
    }
}

#[test]
fn refuses_what_is_not_for_it() {
    let home = TempDir::new("serve-refusals");
    let server = start(&home, &[]);
    let port = server.port;

    let wrong_host = call(port, "GET", "/", &format!("evil.example:{port}"), &[]);
    assert_eq!(
        (wrong_host.status, &wrong_host.body[..]),
        (421, &b"wrong host"[..])
    );
    assert_safety_headers(&wrong_host);

    let unknown = get(&server, "/api/nothing");
    assert_eq!(unknown.status, 404);
    assert_eq!(unknown.header("content-type"), Some("application/json"));
    assert_eq!(
        unknown.json(),
        serde_json::json!({ "ok": false, "error": "no such route" })
    );

    let host = format!("localhost:{port}");
    assert_eq!(call(port, "POST", "/", &host, &[]).status, 405);
    assert_eq!(get(&server, "/nothing").status, 404);
    assert_eq!(get(&server, "/%zz").status, 400);

    let cross = call(
        port,
        "GET",
        "/api/status",
        &host,
        &[("Sec-Fetch-Site", "cross-site")],
    );
    assert_eq!(cross.status, 403);
    assert_eq!(cross.json()["error"], "refused: not from this page");

    // Still answering after all that.
    assert_eq!(get(&server, "/api/status").status, 200);
}

#[test]
fn refuses_a_public_address_without_sign_in() {
    let home = TempDir::new("serve-public");
    let home = home.path().to_str().unwrap();
    let mut server = Server {
        child: shape(&["serve", "--bind", "0.0.0.0", "--port", "0", "--home", home])
            .spawn()
            .expect("shape starts"),
        port: 0,
        schema: None,
        printed: Arc::default(),
    };
    let started = Instant::now();
    let status = loop {
        if let Some(status) = server.child.try_wait().expect("waits") {
            break status;
        }
        assert!(started.elapsed() < LIMIT, "shape serve did not stop");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(!status.success());
    let mut stderr = String::new();
    let mut pipe = server.child.stderr.take().unwrap();
    pipe.read_to_string(&mut stderr).unwrap();
    assert_eq!(stderr.trim().lines().count(), 1, "{stderr}");
    assert!(stderr.contains("refusing to listen on 0.0.0.0"), "{stderr}");
    assert!(
        stderr.contains("without sign-in: set OIDC_ISSUER, OIDC_CLIENT_ID and OIDC_CLIENT_SECRET"),
        "{stderr}"
    );
}

/// What `command` printed on its error output, once it has stopped on its own and failed.
fn stops_failing(mut command: Command) -> String {
    let mut child = command.spawn().expect("shape starts");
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
    let mut pipe = child.stderr.take().unwrap();
    pipe.read_to_string(&mut stderr).unwrap();
    assert_eq!(stderr.trim().lines().count(), 1, "{stderr}");
    stderr
}

#[test]
fn does_not_start_without_its_database() {
    let home = TempDir::new("serve-no-database");
    let home = home.path().to_str().unwrap();
    let serve = ["serve", "--port", "0", "--home", home];

    let mut empty = shape(&serve);
    empty.env("SHAPE_DATABASE_URL", "");
    for command in [shape(&serve), empty] {
        let stderr = stops_failing(command);
        assert!(
            stderr.contains("no database: set SHAPE_DATABASE_URL or --database-url"),
            "{stderr}"
        );
    }

    let password = "never-shown-7c1d";
    let url = format!("postgres://shape:{password}@127.0.0.1:1/shape");
    let started = Instant::now();
    let mut unreachable = shape(&[&serve[..], &["--database-wait", "1"]].concat());
    unreachable.env("SHAPE_DATABASE_URL", &url);
    let mut given = shape(
        &[
            &serve[..],
            &["--database-wait", "1", "--database-url", &url],
        ]
        .concat(),
    );
    given.env("SHAPE_DATABASE_URL", "postgres://unused@127.0.0.1:1/unused");
    for command in [unreachable, given] {
        let stderr = stops_failing(command);
        assert!(
            stderr.contains("could not connect to the database at 127.0.0.1:1/shape within 1 s: "),
            "{stderr}"
        );
        assert!(!stderr.contains(password), "{stderr}");
    }
    assert!(started.elapsed() < Duration::from_secs(10));
}

const REPOS: &str = r#"{"version":1,"updated":"2026-12-06T08:00:00Z","repos":[
  {"name":"alpha","enabled":true,"platform":null,"project":null,"source":"https://example.com/team/alpha.git",
   "sourceKind":"url","target":"main","folder":"alpha","lastSync":"2026-12-06T08:00:00Z","lastOk":"2026-12-06T08:00:00Z",
   "outcome":"ok","error":null,"via":"git","note":null,"open":1,"mrs":0,"branches":1,"changed":0,"failed":0,
   "classes":3,"modules":1,"layout":"ok","seconds":1.5},
  {"name":"beta","enabled":true,"platform":null,"project":null,"source":"https://example.com/team/beta.git",
   "sourceKind":"url","target":"develop","folder":"beta","lastSync":null,"lastOk":null,"outcome":null,
   "error":null,"via":null,"note":null,"open":0,"mrs":0,"branches":0,"changed":0,"failed":0,"layout":null,"seconds":0.0}
]}"#;

const SETTINGS: &str = r#"[[repo]]
name = "alpha"
source = "https://example.com/team/alpha.git"
lang = "rust"
target = "main"

[[repo]]
name = "beta"
source = "https://example.com/team/beta.git"
"#;

const INDEX: &str = r#"{"version":4,"repo":"alpha","lang":"rust","graphVersion":4,"source":"changed",
 "target":{"ref":"main","commit":"aaaaaaaa"},
 "platform":{"kind":"git","via":"git","note":"no platform"},
 "mrs":[{"id":"feat-x","branch":"feat/x","graph":"feat-x.json","base":"aaaaaaaa","head":"bbbbbbbb",
  "subject":"Add x","author":"Ann","date":"2026-12-05T10:00:00+01:00","ahead":1,
  "summary":{"classes":{"added":1,"changed":0,"removed":0},"links":{"added":0,"removed":0},
   "entryPoints":{"total":0,"touched":0},"heavier":{"count":0,"largest":null},"heaviest":null,"findings":0},
  "kind":"branch"}]}"#;

/// A graph file with spacing no serialiser would produce, to see that it is sent as it is.
const GRAPH: &str = "{ \"version\" :4,\n  \"nodes\": [ ] }";

/// A home with the settings and the data of two repositories: `alpha` synced (index, project
/// graph, one branch graph, a layout file), `beta` not synced.
fn make_home(label: &str) -> TempDir {
    let home = TempDir::new(label);
    write(home.path(), "shape.toml", SETTINGS);
    let data = "viewer/data";
    write(home.path(), &format!("{data}/repos.json"), REPOS);
    write(home.path(), &format!("{data}/alpha/index.json"), INDEX);
    write(home.path(), &format!("{data}/alpha/project.json"), GRAPH);
    write(home.path(), &format!("{data}/alpha/feat-x.json"), GRAPH);
    write(
        home.path(),
        &format!("{data}/alpha/feat-x.layout.json"),
        "{\"layout\":true}",
    );
    write(
        home.path(),
        &format!("{data}/alpha/project.layout.json"),
        "{}",
    );
    write(
        home.path(),
        &format!("{data}/secret.json"),
        "{\"secret\":true}",
    );
    home
}

fn error_of(reply: &Reply) -> String {
    reply.json()["error"]
        .as_str()
        .expect("an error")
        .to_string()
}

#[test]
fn lists_the_repositories_with_their_settings() {
    let home = make_home("serve-repos");
    let server = start(&home, &[]);
    // The old files were imported at start, and renamed.
    assert!(home.path().join("shape.toml.imported").is_file());
    assert!(!home.path().join("viewer/data/repos.json").exists());
    let reply = get(&server, "/api/repos");
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("content-type"), Some("application/json"));
    assert_safety_headers(&reply);
    let list = reply.json();
    assert_eq!(list["ok"], true);
    assert_eq!(list["updated"], "2026-12-06T08:00:00Z");
    let repos = list["repos"].as_array().unwrap();
    assert_eq!(repos.len(), 2);
    let alpha = &repos[0];
    assert_eq!(alpha["name"], "alpha");
    assert_eq!(alpha["open"], 1);
    assert_eq!(alpha["classes"], 3);
    assert_eq!(alpha["source"], "https://example.com/team/alpha.git");
    assert_eq!(alpha["settings"]["lang"], "rust");
    assert_eq!(alpha["settings"]["mirror"], "repos/alpha.git");
    assert_eq!(alpha["settings"]["mirrorExists"], false);
    assert_eq!(alpha["settings"]["branches"], true);
    assert!(alpha["settings"]["resolved"].is_object());
    for repeated in ["name", "enabled", "source", "sourceKind", "folder", "home"] {
        assert!(alpha["settings"].get(repeated).is_none(), "{repeated}");
    }
    assert!(!String::from_utf8_lossy(&reply.body).contains(home.path().to_str().unwrap()));
    assert!(repos[1]["settings"]["lang"].is_null());

    let empty = TempDir::new("serve-no-repos");
    let server = start(&empty, &[]);
    assert_eq!(
        get(&server, "/api/repos").json(),
        serde_json::json!({ "ok": true, "repos": [] })
    );
}

#[test]
fn serves_the_branches_and_the_graphs() {
    let home = make_home("serve-graphs");
    let server = start(&home, &[]);

    let branches = get(&server, "/api/repos/alpha/branches");
    assert_eq!(branches.status, 200);
    let index = branches.json();
    assert_eq!(index["ok"], true);
    assert_eq!(index["target"]["ref"], "main");
    assert_eq!(index["platform"]["kind"], "git");
    assert_eq!(index["mrs"][0]["id"], "feat-x");

    // Not synced yet: an empty list in the shape of an index.
    let beta = get(&server, "/api/repos/beta/branches");
    assert_eq!(beta.status, 200);
    assert_eq!(
        beta.json(),
        serde_json::json!({ "ok": true, "repo": "beta", "target": { "ref": "develop", "commit": "" }, "mrs": [] })
    );

    // The files go out as they are stored.
    for path in [
        "/api/repos/alpha/branches/feat-x/graph",
        "/api/repos/alpha/project/graph",
    ] {
        let graph = get(&server, path);
        assert_eq!(graph.status, 200, "{path}");
        assert_eq!(graph.header("content-type"), Some("application/json"));
        assert_safety_headers(&graph);
        assert_eq!(graph.body, GRAPH.as_bytes(), "{path}");
    }

    let not_found = [
        ("/api/repos/nope/branches", "no such repository"),
        ("/api/repos/nope/project/graph", "no such repository"),
        ("/api/repos/nope/review", "no such repository"),
        ("/api/repos/alpha/branches/nope/graph", "no such branch"),
        ("/api/repos/beta/branches/feat-x/graph", "no such branch"),
        ("/api/repos/beta/project/graph", "no such graph"),
    ];
    for (path, error) in not_found {
        let reply = get(&server, path);
        assert_eq!(
            (reply.status, error_of(&reply).as_str()),
            (404, error),
            "{path}"
        );
    }
}

#[test]
fn a_path_cannot_reach_other_files() {
    let home = make_home("serve-paths");
    let server = start(&home, &[]);
    for path in [
        "/api/repos/..%2f/branches",
        "/api/repos/%2e%2e/branches",
        "/api/repos/%2E%2E/review",
        "/api/repos/alpha/branches/%2e%2e/graph",
        "/api/repos/alpha/branches/..%2fsecret/graph",
        "/api/repos/alpha/branches/..%5csecret/graph",
        "/api/repos/.alpha/project/graph",
        "/api/repos/alpha%2f..%2fbeta/project/graph",
    ] {
        let reply = get(&server, path);
        assert!(
            reply.status == 400 || reply.status == 404,
            "{path}: {}",
            reply.status
        );
        assert!(!String::from_utf8_lossy(&reply.body).contains("secret\":true"));
    }
    assert_eq!(get(&server, "/api/repos/%2e%2e/branches").status, 400);
    assert_eq!(
        get(&server, "/api/repos/alpha/branches/..%2fsecret/graph").status,
        404
    );

    // The layout files are not reachable by any URL, and nothing is served as a file.
    for path in [
        "/api/repos/alpha/branches/feat-x.layout/graph",
        "/api/repos/alpha/branches/feat-x.layout.json/graph",
        "/api/repos/alpha/project.layout/graph",
        "/api/repos/alpha/feat-x.layout.json",
        "/data/alpha/feat-x.layout.json",
        "/data/repos.json",
        "/data/alpha/index.json",
        "/viewer/data/repos.json",
        "/shape.toml",
    ] {
        let reply = get(&server, path);
        assert_eq!(reply.status, 404, "{path}");
        assert!(!String::from_utf8_lossy(&reply.body).contains("layout\":true"));
    }
}

#[test]
fn keeps_the_review_state() {
    let home = make_home("serve-review");
    let server = start(&home, &[]);
    let port = server.port;
    let host = format!("localhost:{port}");
    let origin = format!("http://localhost:{port}");
    let json = ("Content-Type", "application/json");
    let url = "/api/repos/alpha/review";
    let put = |headers: &[(&str, &str)], body: &[u8]| send(port, "PUT", url, &host, headers, body);

    let none = get(&server, url);
    assert_eq!((none.status, none.json()), (200, serde_json::json!({})));
    assert_eq!(none.header("content-type"), Some("application/json"));

    let saved = put(
        &[json, ("Origin", &origin)],
        br#"{"marks":{"a":1},"note":"x"}"#,
    );
    assert_eq!(saved.status, 204);
    assert!(saved.body.is_empty());
    assert_eq!(
        get(&server, url).json(),
        serde_json::json!({ "marks": { "a": 1 }, "note": "x" })
    );
    assert!(!home.path().join("viewer/data/alpha/review.json").exists());
    assert_eq!(
        server.review_states(),
        ["alpha <shared> {\"note\": \"x\", \"marks\": {\"a\": 1}}"]
    );

    // A write must name its origin, even from a program.
    let refused = put(&[json], br#"{"marks":{"z":1}}"#);
    assert_eq!(
        (refused.status, error_of(&refused).as_str()),
        (403, "refused: not from this page")
    );
    let own = [json, ("Origin", origin.as_str())];
    assert_eq!(put(&own, br#"{"marks":{}}"#).status, 204);
    assert_eq!(get(&server, url).json(), serde_json::json!({ "marks": {} }));

    let refused = put(
        &[("Content-Type", "text/plain"), ("Origin", &origin)],
        b"{}",
    );
    assert_eq!(
        (refused.status, error_of(&refused).as_str()),
        (415, "refused: the body must be application/json")
    );
    let refused = put(&own, b"not json");
    assert_eq!(
        (refused.status, error_of(&refused).as_str()),
        (400, "refused: the body is not JSON")
    );
    let refused = put(&own, b"[1]");
    assert_eq!(refused.status, 400);
    let refused = put(&[json, ("Origin", "https://evil.example")], b"{}");
    assert_eq!(
        (refused.status, error_of(&refused).as_str()),
        (403, "refused: not from this page")
    );
    let refused = put(&[json, ("Sec-Fetch-Site", "cross-site")], b"{}");
    assert_eq!(refused.status, 403);
    let big = format!("{{\"a\":\"{}\"}}", "x".repeat(1 << 20));
    assert_eq!(put(&own, big.as_bytes()).status, 413);
    // The database cannot store a NUL character: refused.
    let refused = put(&own, br#"{"note":"a\u0000b"}"#);
    assert_eq!(
        (refused.status, error_of(&refused).as_str()),
        (400, "refused: the body holds a NUL character")
    );
    // None of the refusals changed the state.
    assert_eq!(get(&server, url).json(), serde_json::json!({ "marks": {} }));

    // Two clients writing together: one state wins whole, never a mix.
    let state_of = |writer: usize| {
        let marks: serde_json::Map<String, Value> = (0..300)
            .map(|k| (format!("mr-{k}"), serde_json::json!({ "by": writer })))
            .collect();
        serde_json::json!({ "writer": writer, "marks": marks })
    };
    let start = std::sync::Barrier::new(2);
    std::thread::scope(|s| {
        for writer in 0..2 {
            let (start, host, origin, state_of) = (&start, &host, &origin, &state_of);
            s.spawn(move || {
                let body = state_of(writer).to_string();
                let headers = [json, ("Origin", origin.as_str())];
                start.wait();
                let saved = send(port, "PUT", url, host, &headers, body.as_bytes());
                assert_eq!(saved.status, 204);
            });
        }
    });
    let kept = get(&server, url).json();
    let writer = kept["writer"].as_u64().expect("a writer") as usize;
    assert_eq!(kept, state_of(writer));
    assert_eq!(server.review_states().len(), 1);

    // A repository not synced yet has no state to keep; an unknown one does not exist.
    let beta = send(port, "PUT", "/api/repos/beta/review", &host, &own, b"{}");
    assert_eq!(beta.status, 404);
    assert_eq!(
        get(&server, "/api/repos/beta/review").json(),
        serde_json::json!({})
    );
    let nope = send(port, "PUT", "/api/repos/nope/review", &host, &own, b"{}");
    assert_eq!(nope.status, 404);
    assert!(!home.path().join("viewer/data/beta").exists());
    let left: Vec<_> = std::fs::read_dir(home.path().join("viewer/data/alpha"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(left.iter().all(|n| !n.ends_with(".tmp")), "{left:?}");
}

#[test]
fn only_the_right_methods_are_answered() {
    let home = make_home("serve-methods");
    let server = start(&home, &[]);
    let port = server.port;
    let host = format!("localhost:{port}");
    let origin = format!("http://localhost:{port}");
    for (method, path) in [
        ("DELETE", "/api/repos"),
        ("PUT", "/api/repos/alpha"),
        ("POST", "/api/repos/alpha"),
        ("PATCH", "/api/platforms"),
        ("GET", "/api/platforms/lab"),
        ("GET", "/api/sync"),
        ("POST", "/api/sync/events"),
        ("PUT", "/api/repos/alpha/branches"),
        ("POST", "/api/repos/alpha/branches/feat-x/graph"),
        ("PUT", "/api/repos/alpha/project/graph"),
        ("DELETE", "/api/repos/alpha/review"),
        ("POST", "/api/repos/alpha/review"),
    ] {
        let reply = call(port, method, path, &host, &[("Origin", &origin)]);
        assert_eq!(reply.status, 405, "{method} {path}");
    }
    // The same-origin rule of /api/ still holds on the new routes.
    for path in [
        "/api/repos",
        "/api/repos/alpha/branches",
        "/api/repos/alpha/review",
    ] {
        let reply = call(
            port,
            "GET",
            path,
            &host,
            &[("Sec-Fetch-Site", "cross-site")],
        );
        assert_eq!(reply.status, 403, "{path}");
    }
}

/// Sends a write from the service's own page with a JSON body.
fn write_json(server: &Server, method: &str, path: &str, body: &Value) -> Reply {
    let origin = format!("http://localhost:{}", server.port);
    send(
        server.port,
        method,
        path,
        &format!("localhost:{}", server.port),
        &[("Content-Type", "application/json"), ("Origin", &origin)],
        body.to_string().as_bytes(),
    )
}

/// How long following a whole sync may take.
const SYNC_LIMIT: Duration = Duration::from_secs(180);

/// Follows `GET /api/sync/events` to its end and returns its lines; fails if it takes longer than
/// [`SYNC_LIMIT`] or the answer is not a stream of JSON lines.
fn follow_events(port: u16) -> Vec<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connects");
    stream.set_read_timeout(Some(LIMIT)).unwrap();
    stream.set_write_timeout(Some(LIMIT)).unwrap();
    let request = format!(
        "GET /api/sync/events HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).expect("sends");
    let started = Instant::now();
    let mut data = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        assert!(
            started.elapsed() < SYNC_LIMIT,
            "the sync did not end in time"
        );
        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&data[..end]).to_ascii_lowercase();
            assert!(head.starts_with("http/1.1 200"), "{head}");
            assert!(
                head.contains("content-type: application/x-ndjson"),
                "{head}"
            );
            assert!(head.contains("transfer-encoding: chunked"), "{head}");
            assert!(head.contains("cache-control: no-store"), "{head}");
            assert!(head.contains("x-content-type-options: nosniff"), "{head}");
            if let Some(body) = unchunk(&data[end + 4..]) {
                let text = String::from_utf8(body).expect("UTF-8");
                assert!(text.ends_with('\n'), "{text}");
                return text.lines().map(str::to_string).collect();
            }
        }
        let read = stream
            .read(&mut chunk)
            .expect("reads within the time limit");
        assert!(read > 0, "the connection closed before the last chunk");
        data.extend_from_slice(&chunk[..read]);
    }
}

/// The body of a chunked answer, once its last chunk has come.
fn unchunk(mut data: &[u8]) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    loop {
        let line_end = data.windows(2).position(|w| w == b"\r\n")?;
        let size = usize::from_str_radix(std::str::from_utf8(&data[..line_end]).ok()?, 16)
            .expect("a chunk size");
        let rest = &data[line_end + 2..];
        if size == 0 {
            return rest.starts_with(b"\r\n").then_some(body);
        }
        if rest.len() < size + 2 {
            return None;
        }
        body.extend_from_slice(&rest[..size]);
        data = &rest[size + 2..];
    }
}

fn events_of(lines: &[String]) -> Vec<Value> {
    lines
        .iter()
        .map(|l| serde_json::from_str(l).expect("one JSON object per line"))
        .collect()
}

/// The event names and steps of a sync, the part that is the same each time.
fn outline(events: &[Value]) -> Vec<String> {
    events
        .iter()
        .filter(|e| e["event"] != "mr")
        .map(|e| match e["step"].as_str() {
            Some(step) => format!("step {step}"),
            None => e["event"].as_str().unwrap_or("?").to_string(),
        })
        .collect()
}

const LIB: &str = "//! Tiny.\n\n/// Counts.\npub fn count(x: usize) -> usize {\n    x\n}\n";

const LIB_GUARD: &str = "//! Tiny.\n\n/// Counts.\npub fn count(x: usize) -> usize {\n    if x > 1 {\n        x\n    } else {\n        0\n    }\n}\n";

/// A repository with `main` and one branch `fix`, made the way `tests/repositories.rs` does.
fn make_source(repo: &std::path::Path) {
    git(repo, &["init", "-q", "-b", "main"]);
    write(
        repo,
        "Cargo.toml",
        "[package]\nname = \"tiny\"\nversion = \"0.1.0\"\n",
    );
    write(repo, "src/lib.rs", LIB);
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "first"]);
    git(repo, &["checkout", "-q", "-b", "fix"]);
    write(repo, "src/lib.rs", LIB_GUARD);
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "Guard"]);
    git(repo, &["checkout", "-q", "main"]);
}

#[test]
fn configures_and_syncs_a_local_repository() {
    if !git_available() {
        eprintln!("git is not available; skipping");
        return;
    }
    let sources = TempDir::new("serve-flow-source");
    let source = sources.path().join("alpha");
    std::fs::create_dir_all(&source).unwrap();
    make_source(&source);
    let source = source.to_str().unwrap().to_string();
    let home = TempDir::new("serve-flow");
    let server = start(&home, &[]);
    use serde_json::json;

    // Before any sync there is nothing to follow.
    assert_eq!(follow_events(server.port), [r#"{"event":"idle"}"#]);

    let platform = write_json(
        &server,
        "POST",
        "/api/platforms",
        &json!({ "name": "plain", "kind": "git" }),
    );
    assert_eq!(platform.status, 200, "{:?}", platform.json());
    assert_eq!(platform.json()["platform"]["kind"], "git");
    let added = write_json(
        &server,
        "POST",
        "/api/repos",
        &json!({ "name": "alpha", "source": source, "platform": "plain" }),
    );
    assert_eq!(added.status, 200, "{:?}", added.json());
    assert_eq!(added.json()["ok"], true);
    assert_eq!(added.json()["repo"]["sourceKind"], "path");

    let listed = get(&server, "/api/repos").json();
    assert_eq!(listed["repos"][0]["name"], "alpha");
    assert_eq!(listed["repos"][0]["settings"]["platform"], "plain");
    let platforms = get(&server, "/api/platforms").json();
    assert_eq!(platforms["platforms"][0]["name"], "plain");

    let edited = write_json(
        &server,
        "PATCH",
        "/api/repos/alpha",
        &json!({ "target": "main" }),
    );
    assert_eq!(edited.json()["repo"]["target"], "main");
    let disabled = write_json(
        &server,
        "PATCH",
        "/api/repos/alpha",
        &json!({ "enabled": false }),
    );
    assert_eq!(disabled.json()["repo"]["enabled"], false);
    assert_eq!(
        get(&server, "/api/repos").json()["repos"][0]["enabled"],
        false
    );
    let enabled = write_json(
        &server,
        "PATCH",
        "/api/repos/alpha",
        &json!({ "enabled": true }),
    );
    assert_eq!(enabled.json()["repo"]["enabled"], true);

    // The refusals change nothing.
    let refusals = [
        (
            "POST",
            "/api/repos",
            json!({ "name": "beta", "source": source, "x": 1 }),
            400,
            "unknown field: x",
        ),
        (
            "POST",
            "/api/repos",
            json!({ "name": "Beta", "source": source }),
            400,
            "`Beta` is not a valid name: use lower-case letters, digits, `-` and `_`",
        ),
        (
            "POST",
            "/api/repos",
            json!({ "name": "beta" }),
            400,
            "source is needed",
        ),
        (
            "POST",
            "/api/repos",
            json!({ "name": "alpha", "source": source }),
            400,
            "there is already a repository called `alpha`",
        ),
        (
            "PATCH",
            "/api/repos/alpha",
            json!({ "target": "dev", "clear": ["target"] }),
            400,
            "target is both set and cleared",
        ),
        (
            "POST",
            "/api/platforms",
            json!({ "name": "plain", "kind": "git" }),
            400,
            "there is already a platform called `plain`",
        ),
    ];
    for (method, path, body, status, error) in refusals {
        let reply = write_json(&server, method, path, &body);
        assert_eq!(
            (reply.status, error_of(&reply).as_str()),
            (status, error),
            "{body}"
        );
    }
    let used = call(
        server.port,
        "DELETE",
        "/api/platforms/plain",
        &format!("localhost:{}", server.port),
        &[("Origin", &format!("http://localhost:{}", server.port))],
    );
    assert_eq!(used.status, 400);
    assert!(
        error_of(&used).contains("is used by alpha"),
        "{}",
        error_of(&used)
    );
    let host = format!("localhost:{}", server.port);
    let body = json!({ "name": "beta", "source": source }).to_string();
    let other = send(
        server.port,
        "POST",
        "/api/repos",
        &host,
        &[
            ("Content-Type", "application/json"),
            ("Origin", "https://evil.example"),
        ],
        body.as_bytes(),
    );
    assert_eq!(
        (other.status, error_of(&other).as_str()),
        (403, "refused: not from this page")
    );
    let no_origin = send(
        server.port,
        "POST",
        "/api/sync",
        &host,
        &[("Content-Type", "application/json")],
        b"{}",
    );
    assert_eq!(no_origin.status, 403);
    let origin = format!("http://localhost:{}", server.port);
    let wrong_type = send(
        server.port,
        "POST",
        "/api/repos",
        &host,
        &[("Content-Type", "text/plain"), ("Origin", &origin)],
        body.as_bytes(),
    );
    assert_eq!(wrong_type.status, 415);
    let listed = get(&server, "/api/repos").json();
    assert_eq!(listed["repos"].as_array().unwrap().len(), 1);

    // The sync: started at once, followed to its end.
    let started = write_json(&server, "POST", "/api/sync", &json!({}));
    assert_eq!(
        (started.status, started.json()),
        (202, json!({ "ok": true }))
    );
    let lines = follow_events(server.port);
    let events = events_of(&lines);
    assert_eq!(events[0], json!({ "event": "start", "repos": ["alpha"] }));
    assert_eq!(
        outline(&events),
        [
            "start",
            "step fetch",
            "step list",
            "step build",
            "step project",
            "note",
            "step layout",
            "done",
            "end",
            "exit"
        ],
        "{lines:#?}"
    );
    let done = &events[events.len() - 3];
    assert_eq!(done["outcome"], "ok", "{done}");
    assert_eq!(done["open"], 1);
    assert!(
        done["layout"].as_str().unwrap().starts_with("skipped"),
        "{done}"
    );
    assert_eq!(
        events[events.len() - 2],
        json!({ "event": "end", "ok": 1, "failed": 0 })
    );
    assert_eq!(lines.last().unwrap(), r#"{"event":"exit","code":0}"#);
    assert_eq!(get(&server, "/api/status").json()["sync"]["running"], false);

    // What it built is served.
    let branches = get(&server, "/api/repos/alpha/branches").json();
    assert_eq!(branches["target"]["ref"], "main");
    assert_eq!(branches["mrs"][0]["id"], "fix");
    let graph = get(&server, "/api/repos/alpha/branches/fix/graph");
    assert_eq!(graph.status, 200);
    assert!(!graph.json()["nodes"].as_array().unwrap().is_empty());
    let project = get(&server, "/api/repos/alpha/project/graph");
    assert_eq!(project.status, 200);
    assert_eq!(project.json()["repo"], "alpha");

    let kept_dir = home.path().join("viewer/data/alpha/compare");
    compares_on_request(&server, &branches, &graph, &kept_dir);

    // Coming back gets the same lines.
    assert_eq!(follow_events(server.port), lines);

    // The command line prints lines of the same form.
    let printed = shape(&["--home", home.path().to_str().unwrap(), "sync", "--json"])
        .env("SHAPE_DATABASE_URL", server.database())
        .current_dir(home.path())
        .output()
        .expect("shape sync runs");
    assert!(printed.status.success());
    let printed: Vec<String> = String::from_utf8(printed.stdout)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    let mut served = outline(&events);
    served.pop();
    assert_eq!(outline(&events_of(&printed)), served);
    assert_eq!(printed[0], lines[0]);

    // Removed with its files.
    let removed = call(
        server.port,
        "DELETE",
        "/api/repos/alpha?purge=true",
        &host,
        &[("Origin", &origin)],
    );
    assert_eq!(removed.status, 200, "{:?}", removed.json());
    assert_eq!(
        removed.json()["removed"],
        json!(["repos/alpha.git", "viewer/data/alpha"])
    );
    assert!(!home.path().join("repos/alpha.git").exists());
    assert!(!home.path().join("viewer/data/alpha").exists());
    assert!(!kept_dir.exists());
    assert!(get(&server, "/api/repos").json()["repos"]
        .as_array()
        .unwrap()
        .is_empty());
    let gone = call(
        server.port,
        "DELETE",
        "/api/platforms/plain",
        &host,
        &[("Origin", &origin)],
    );
    assert_eq!(gone.status, 200);
}

/// The files of the folder of the kept comparisons, sorted, with their modification times.
fn kept_files(dir: &std::path::Path) -> Vec<(String, std::time::SystemTime)> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .expect("the folder of the comparisons")
        .map(|e| {
            let e = e.unwrap();
            let modified = e.metadata().unwrap().modified().unwrap();
            (e.file_name().to_string_lossy().into_owned(), modified)
        })
        .collect();
    files.sort();
    files
}

/// After the sync of `alpha` (the branch `fix` on `main`), whose index is `branches` and whose
/// synced graph of `fix` is `synced`: comparisons on request, kept in `kept_dir`.
fn compares_on_request(
    server: &Server,
    branches: &Value,
    synced: &Reply,
    kept_dir: &std::path::Path,
) {
    let url = |query: &str| format!("/api/repos/alpha/compare?{query}");
    let by_names = get(server, &url("base=main&head=fix"));
    assert_eq!(
        by_names.status,
        200,
        "{}",
        String::from_utf8_lossy(&by_names.body)
    );
    assert_eq!(by_names.header("content-type"), Some("application/json"));
    assert_safety_headers(&by_names);
    let graph = by_names.json();
    let target = branches["target"]["commit"].as_str().unwrap();
    let base = branches["mrs"][0]["base"].as_str().unwrap();
    let head = branches["mrs"][0]["head"].as_str().unwrap();
    assert!(graph["base"].is_object() && graph["head"].is_object());
    assert_eq!(graph["base"]["ref"], base);
    assert_eq!(graph["head"]["ref"], head);
    assert!(!graph["nodes"].as_array().unwrap().is_empty());
    // The graph sync wrote for the branch, but for the names of its two sides.
    let (mut ours, mut theirs) = (graph.clone(), synced.json());
    for side in ["base", "head"] {
        ours[side]["ref"] = Value::Null;
        theirs[side]["ref"] = Value::Null;
    }
    assert_eq!(ours, theirs);
    let kept = kept_files(kept_dir);
    assert_eq!(
        kept.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
        [format!("{base}-{head}.v{}.rust.json", graph["version"])]
    );

    // The same two commits, by full or short ids or by name again: the same bytes, read from
    // the kept file, which is not written again.
    for query in [
        format!("base={target}&head={head}"),
        format!("head={}&base={}", &head[..12], &target[..7]),
        "base=main&head=fix".to_string(),
    ] {
        let again = get(server, &url(&query));
        assert_eq!(again.status, 200, "{query}");
        assert_eq!(again.body, by_names.body, "{query}");
    }
    assert_eq!(kept_files(kept_dir), kept);

    for (query, side) in [
        ("base=nope&head=fix", "base"),
        ("base=main&head=deadbeef", "head"),
        ("base=main&head=origin%2Ffix", "head"),
        ("base=main&head=refs%2Fheads%2Ffix", "head"),
    ] {
        let reply = get(server, &url(query));
        assert_eq!(
            (reply.status, error_of(&reply)),
            (
                404,
                format!("{side} names no branch or commit of this repository")
            ),
            "{query}"
        );
    }
    for query in [
        "base=-x&head=fix",
        "base=main&head=a..b",
        "base=HEAD~1&head=fix",
        "base=x:y&head=fix",
        "base=main&head=fix%5E",
        "base=&head=fix",
        "head=fix",
        "base=main",
        "base=main&head=fix&extra=1",
        "",
    ] {
        let reply = get(server, &url(query));
        assert_eq!(reply.status, 400, "{query}");
    }
    assert_eq!(get(server, "/api/repos/alpha/compare").status, 400);

    // The kept file is reached by no other route.
    let name = kept[0].0.as_str();
    let stem = name.trim_end_matches(".json");
    for id in [
        name.to_string(),
        stem.to_string(),
        "compare".to_string(),
        format!("compare%2F{stem}"),
        format!("compare%2F{name}"),
        format!("compare%5C{stem}"),
        format!("..%2Fcompare%2F{stem}"),
        "fix%2F..%2Fcompare".to_string(),
    ] {
        let reply = get(server, &format!("/api/repos/alpha/branches/{id}/graph"));
        assert!(
            reply.status == 400 || reply.status == 404,
            "{id}: {}",
            reply.status
        );
        assert_ne!(reply.body, by_names.body, "{id}");
    }
    assert_eq!(kept_files(kept_dir), kept);
}

#[test]
fn a_comparison_needs_a_synced_repository() {
    let home = make_home("serve-compare");
    let server = start(&home, &[]);
    let never = get(&server, "/api/repos/alpha/compare?base=main&head=feat%2Fx");
    assert_eq!(
        (never.status, error_of(&never).as_str()),
        (
            409,
            "this repository has not been synced yet: there is nothing to compare"
        )
    );
    let unknown = get(&server, "/api/repos/nope/compare?base=main&head=x");
    assert_eq!(
        (unknown.status, error_of(&unknown).as_str()),
        (404, "no such repository")
    );
    let refused = get(&server, "/api/repos/alpha/compare?base=-x&head=main");
    assert_eq!(refused.status, 400);
    let host = format!("localhost:{}", server.port);
    let cross = call(
        server.port,
        "GET",
        "/api/repos/alpha/compare?base=main&head=x",
        &host,
        &[("Sec-Fetch-Site", "cross-site")],
    );
    assert_eq!(cross.status, 403);
    let origin = format!("http://localhost:{}", server.port);
    let post = call(
        server.port,
        "POST",
        "/api/repos/alpha/compare?base=main&head=x",
        &host,
        &[("Origin", &origin)],
    );
    assert_eq!(post.status, 405);
    assert!(!home.path().join("viewer/data/alpha/compare").exists());
}

/// Tokens made up for the tests, unlike any real one: one set through the service, one through
/// the command line, one only ever refused.
const MARKER: &str = "made-up-serve-marker-9c4f";
const CLI_MARKER: &str = "made-up-cli-marker-2a7e";
const REFUSED_MARKER: &str = "made-up-refused-marker-d81b";

/// Runs `shape --home <home> ...` against the service's database, in the home folder, with
/// `input` on its standard input.
fn shape_with_input(
    server: &Server,
    home: &TempDir,
    args: &[&str],
    input: &str,
) -> std::process::Output {
    let mut all = vec!["--home", home.path().to_str().unwrap()];
    all.extend(args);
    let mut command = shape(&all);
    command
        .env("SHAPE_DATABASE_URL", server.database())
        .current_dir(home.path())
        .stdin(Stdio::piped());
    let mut child = command.spawn().expect("shape starts");
    let mut stdin = child.stdin.take().expect("piped");
    stdin.write_all(input.as_bytes()).expect("writes");
    drop(stdin);
    child.wait_with_output().expect("shape ends")
}

/// Stops the service and returns all it printed, once its output has been read to the end.
fn stop(server: &mut Server) -> Vec<u8> {
    let _ = server.child.kill();
    let _ = server.child.wait();
    let started = Instant::now();
    while Arc::strong_count(&server.printed) > 1 && started.elapsed() < LIMIT {
        std::thread::sleep(Duration::from_millis(20));
    }
    server.printed.lock().unwrap().clone()
}

/// An answer as text: its status line, headers and body.
fn whole(reply: &Reply) -> String {
    let mut text = format!("{}\n", reply.status);
    for (name, value) in &reply.headers {
        text.push_str(&format!("{name}: {value}\n"));
    }
    text.push_str(&String::from_utf8_lossy(&reply.body));
    text
}

#[test]
fn a_token_is_nowhere_to_be_found() {
    if !git_available() {
        eprintln!("git is not available; skipping");
        return;
    }
    use serde_json::json;
    let sources = TempDir::new("serve-token-source");
    let source = sources.path().join("alpha");
    std::fs::create_dir_all(&source).unwrap();
    make_source(&source);
    let home = TempDir::new("serve-token");
    let mut server = start(&home, &[]);
    let mut answers: Vec<Reply> = Vec::new();
    let mut seen = String::new();

    // `.invalid` never resolves: the API is tried and fails without leaving the computer.
    for body in [
        json!({ "name": "hub", "kind": "github", "host": "ghe.invalid", "cli": false }),
        json!({ "name": "lab", "kind": "gitlab", "host": "gitlab.invalid", "cli": false }),
    ] {
        let added = write_json(&server, "POST", "/api/platforms", &body);
        assert_eq!(added.status, 200);
        answers.push(added);
    }
    let set = write_json(
        &server,
        "PUT",
        "/api/platforms/hub/token",
        &json!({ "token": MARKER }),
    );
    assert_eq!(set.status, 200, "{}", whole(&set));
    assert_eq!(set.json()["platform"]["tokenSet"], true);
    answers.push(set);
    for token in [
        format!("{REFUSED_MARKER} x"),
        format!("{REFUSED_MARKER}\u{7}"),
        format!("{REFUSED_MARKER}{}", "y".repeat(4096)),
    ] {
        let refused = write_json(
            &server,
            "PUT",
            "/api/platforms/hub/token",
            &json!({ "token": token }),
        );
        assert_eq!(refused.status, 400);
        answers.push(refused);
    }
    let cli = shape_with_input(
        &server,
        &home,
        &["platform", "token", "lab"],
        &format!("{CLI_MARKER}\n"),
    );
    assert!(cli.status.success(), "{cli:?}");
    seen.push_str(&String::from_utf8_lossy(&cli.stdout));
    seen.push_str(&String::from_utf8_lossy(&cli.stderr));
    let repo = write_json(
        &server,
        "POST",
        "/api/repos",
        &json!({ "name": "alpha", "source": source, "platform": "hub", "project": "o/alpha" }),
    );
    assert_eq!(repo.status, 200);
    answers.push(repo);

    let started = write_json(&server, "POST", "/api/sync", &json!({}));
    assert_eq!(started.status, 202);
    answers.push(started);
    let lines = follow_events(server.port);
    // The token was opened and the API asked with it (which failed: the host does not resolve).
    assert!(
        lines
            .iter()
            .any(|l| l.contains("no merge request titles: token: ")),
        "{lines:#?}"
    );
    seen.push_str(&lines.join("\n"));
    seen.push_str(&follow_events(server.port).join("\n"));
    for path in [
        "/api/platforms",
        "/api/repos",
        "/api/status",
        "/api/auth",
        "/api/repos/alpha/branches",
    ] {
        answers.push(get(&server, path));
    }
    for args in [
        &["platform", "list"][..],
        &["platform", "list", "--json"],
        &["repo", "list", "--json"],
        &["sync", "--no-layout", "--json"],
        &["sync", "--no-layout"],
    ] {
        let out = shape_with_input(&server, &home, args, "");
        assert!(out.status.success(), "{args:?}: {out:?}");
        seen.push_str(&String::from_utf8_lossy(&out.stdout));
        seen.push_str(&String::from_utf8_lossy(&out.stderr));
    }
    let listed = get(&server, "/api/platforms").json();
    assert_eq!(listed["platforms"][0]["tokenSet"], true);
    assert_eq!(listed["platforms"][1]["tokenSet"], true);
    assert!(listed["platforms"][0].get("tokenEnv").is_none());

    let dump = common::pg_dump(server.schema.as_ref().unwrap());
    assert!(dump.contains("CREATE TABLE"), "{dump}");
    let printed = String::from_utf8_lossy(&stop(&mut server)).into_owned();
    assert!(printed.starts_with("http://localhost:"), "{printed}");
    for reply in &answers {
        seen.push_str(&whole(reply));
    }
    for marker in [MARKER, CLI_MARKER, REFUSED_MARKER] {
        assert!(
            !seen.contains(marker),
            "{marker} in what was answered or printed"
        );
        assert!(
            !printed.contains(marker),
            "{marker} in the service's output"
        );
        assert!(!dump.contains(marker), "{marker} in the database");
        assert_eq!(
            common::files_holding(home.path(), marker),
            Vec::<std::path::PathBuf>::new()
        );
    }
}

#[test]
fn token_writes_follow_the_rules_of_the_other_writes() {
    use serde_json::json;
    let home = TempDir::new("serve-token-rules");
    let server = start(&home, &[]);
    let port = server.port;
    let host = format!("localhost:{port}");
    let origin = format!("http://localhost:{port}");
    let added = write_json(
        &server,
        "POST",
        "/api/platforms",
        &json!({ "name": "hub", "kind": "github", "cli": false }),
    );
    assert_eq!(added.status, 200);
    let path = "/api/platforms/hub/token";
    let body = json!({ "token": MARKER }).to_string();
    let mut refusals = vec![
        (
            send(
                port,
                "PUT",
                path,
                &host,
                &[
                    ("Content-Type", "application/json"),
                    ("Origin", "https://evil.example"),
                ],
                body.as_bytes(),
            ),
            403,
            "refused: not from this page",
        ),
        (
            send(
                port,
                "PUT",
                path,
                &host,
                &[("Content-Type", "application/json")],
                body.as_bytes(),
            ),
            403,
            "refused: not from this page",
        ),
        (
            send(
                port,
                "PUT",
                path,
                &host,
                &[("Content-Type", "text/plain"), ("Origin", &origin)],
                body.as_bytes(),
            ),
            415,
            "refused: the body must be application/json",
        ),
        (
            write_json(
                &server,
                "PUT",
                "/api/platforms/nope/token",
                &json!({ "token": MARKER }),
            ),
            404,
            "there is no platform called `nope`",
        ),
        (
            call(
                port,
                "DELETE",
                "/api/platforms/nope/token",
                &host,
                &[("Origin", &origin)],
            ),
            404,
            "there is no platform called `nope`",
        ),
        (
            write_json(
                &server,
                "POST",
                "/api/platforms",
                &json!({ "name": "old", "kind": "github", "tokenEnv": "OLD_TOKEN" }),
            ),
            400,
            "unknown field: tokenEnv",
        ),
    ];
    // While another program syncs, nothing changes.
    let mut other = server.schema.as_ref().unwrap().client();
    let lock = shape::review::sync::lock::LOCK_CLASS;
    other
        .execute(
            "SELECT pg_advisory_lock($1, hashtext(current_schema()))",
            &[&lock],
        )
        .unwrap();
    refusals.push((
        write_json(&server, "PUT", path, &json!({ "token": MARKER })),
        409,
        "a sync is running: change the settings once it ends",
    ));
    refusals.push((
        call(port, "DELETE", path, &host, &[("Origin", &origin)]),
        409,
        "a sync is running: change the settings once it ends",
    ));
    other
        .execute(
            "SELECT pg_advisory_unlock($1, hashtext(current_schema()))",
            &[&lock],
        )
        .unwrap();
    for (reply, status, error) in &refusals {
        assert_eq!((reply.status, error_of(reply).as_str()), (*status, *error));
        assert!(!whole(reply).contains(MARKER));
    }
    assert_eq!(
        get(&server, "/api/platforms").json()["platforms"][0]["tokenSet"],
        false
    );
    let set = write_json(&server, "PUT", path, &json!({ "token": MARKER }));
    assert_eq!(set.status, 200);
    assert_eq!(set.json()["platform"]["tokenSet"], true);
    let removed = call(port, "DELETE", path, &host, &[("Origin", &origin)]);
    assert_eq!(removed.status, 200);
    assert_eq!(removed.json()["ok"], true);
    assert_eq!(removed.json()["platform"]["tokenSet"], false);
    for reply in [set, removed] {
        assert!(!whole(&reply).contains(MARKER));
    }
}

#[test]
fn a_bad_key_file_stops_the_service() {
    let home = TempDir::new("serve-bad-key");
    write(home.path(), "secret.key", "short");
    let schema = TestSchema::new("serve-bad-key");
    let folder = home.path().to_str().unwrap();
    let mut command = shape(&["serve", "--port", "0", "--home", folder]);
    command.env("SHAPE_DATABASE_URL", schema.url());
    let stderr = stops_failing(command);
    assert!(
        stderr.contains("secret.key holds 5 bytes, not 32: put the right file back"),
        "{stderr}"
    );
    assert_eq!(
        std::fs::read(home.path().join("secret.key")).unwrap(),
        b"short"
    );
}

/// What [`recorded`] was asked: each URL with its headers.
static ASKED: Mutex<Vec<(String, Vec<String>)>> = Mutex::new(Vec::new());

/// A stand-in for the request `curl` makes (`shape::hosting::platform::Fetch`): keeps what it is
/// asked and answers an empty list of pull requests.
fn recorded(url: &str, headers: &[&str]) -> anyhow::Result<String> {
    let headers = headers.iter().map(|h| h.to_string()).collect();
    ASKED.lock().unwrap().push((url.to_string(), headers));
    Ok("[]".to_string())
}

#[test]
fn the_token_set_through_the_service_is_the_one_its_platform_is_sent() {
    if !git_available() {
        eprintln!("git is not available; skipping");
        return;
    }
    use serde_json::json;
    use shape::review::sync;
    let marker = "made-up-seam-marker-61c3";
    let sources = TempDir::new("serve-seam-source");
    let source = sources.path().join("alpha");
    std::fs::create_dir_all(&source).unwrap();
    make_source(&source);
    let home = TempDir::new("serve-seam");
    let server = start(&home, &[]);
    for (method, path, body) in [
        (
            "POST",
            "/api/platforms",
            json!({ "name": "hub", "kind": "github", "host": "ghe.example.test", "cli": false }),
        ),
        (
            "PUT",
            "/api/platforms/hub/token",
            json!({ "token": marker }),
        ),
        (
            "POST",
            "/api/repos",
            json!({ "name": "alpha", "source": source, "platform": "hub", "project": "o/alpha" }),
        ),
    ] {
        let reply = write_json(&server, method, path, &body);
        assert_eq!(reply.status, 200, "{path}: {}", whole(&reply));
    }
    let db = shape::hosting::db::Db::connect(server.database(), Duration::from_secs(10)).unwrap();
    let expected = vec![(
        "https://ghe.example.test/api/v3/repos/o/alpha/pulls?state=open&per_page=100&page=1"
            .to_string(),
        vec![
            format!("Authorization: Bearer {marker}"),
            "Accept: application/json".to_string(),
            "User-Agent: shape".to_string(),
        ],
    )];
    // As the command line does: the key read from the home folder, where the service made it.
    // Then as the service does: its key handed in.
    let key = shape::hosting::secrets::Key::load(home.path())
        .unwrap()
        .unwrap();
    for key in [None, Some(Arc::new(key))] {
        let options = sync::Options {
            layout: false,
            key,
            fetch: recorded,
            ..sync::Options::default()
        };
        let counts = sync::sync(&db, home.path(), &[], &options, &mut |_| {}).unwrap();
        assert_eq!(counts, (1, 0));
        assert_eq!(std::mem::take(&mut *ASKED.lock().unwrap()), expected);
    }
    let listed = get(&server, "/api/repos").json();
    assert_eq!(listed["repos"][0]["via"], "token");
}

#[test]
fn changes_sent_together_are_all_kept() {
    let home = TempDir::new("serve-together");
    let server = start(&home, &[]);
    let port = server.port;
    let threads: Vec<_> = (0..8)
        .map(|i| {
            std::thread::spawn(move || {
                let body = serde_json::json!({ "name": format!("r{i}"), "source": format!("https://example.com/o/r{i}.git") });
                let origin = format!("http://localhost:{port}");
                send(
                    port,
                    "POST",
                    "/api/repos",
                    &format!("localhost:{port}"),
                    &[("Content-Type", "application/json"), ("Origin", &origin)],
                    body.to_string().as_bytes(),
                )
                .status
            })
        })
        .collect();
    for thread in threads {
        assert_eq!(thread.join().unwrap(), 200);
    }
    let listed = get(&server, "/api/repos").json();
    assert_eq!(listed["repos"].as_array().unwrap().len(), 8);
    assert_eq!(server.dump().lines().count(), 8);
}

#[test]
fn changes_from_the_service_and_the_command_line_together_are_all_kept() {
    let home = TempDir::new("serve-and-cli");
    let server = start(&home, &[]);
    let port = server.port;
    let folder = home.path().to_str().unwrap().to_string();
    let database = server.database().to_string();
    let count = 6;
    let mut threads = Vec::new();
    for i in 0..count {
        threads.push(std::thread::spawn(move || {
            let body = serde_json::json!({ "name": format!("s{i}"), "source": format!("https://example.com/o/s{i}.git") });
            let origin = format!("http://localhost:{port}");
            let reply = send(
                port,
                "POST",
                "/api/repos",
                &format!("localhost:{port}"),
                &[("Content-Type", "application/json"), ("Origin", &origin)],
                body.to_string().as_bytes(),
            );
            reply.status == 200
        }));
        let (folder, database) = (folder.clone(), database.clone());
        threads.push(std::thread::spawn(move || {
            let name = format!("c{i}");
            let source = format!("https://example.com/o/c{i}.git");
            shape(&["--home", &folder, "repo", "add", &name, "--source", &source])
                .env("SHAPE_DATABASE_URL", &database)
                .output()
                .expect("shape runs")
                .status
                .success()
        }));
    }
    for thread in threads {
        assert!(thread.join().unwrap());
    }
    let listed = get(&server, "/api/repos").json();
    let mut names: Vec<String> = listed["repos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap().to_string())
        .collect();
    names.sort();
    let mut expected: Vec<String> = (0..count)
        .flat_map(|i| [format!("c{i}"), format!("s{i}")])
        .collect();
    expected.sort();
    assert_eq!(names, expected);
}

#[test]
fn a_sync_in_another_program_holds_back_the_service() {
    let home = TempDir::new("serve-other-sync");
    let server = start(&home, &[]);
    // Another program's sync holds the lock, on a connection of its own.
    let mut other = server.schema.as_ref().unwrap().client();
    other
        .execute(
            "SELECT pg_advisory_lock($1, hashtext(current_schema()))",
            &[&shape::review::sync::lock::LOCK_CLASS],
        )
        .unwrap();
    let sync = write_json(&server, "POST", "/api/sync", &serde_json::json!({}));
    assert_eq!(
        (sync.status, error_of(&sync).as_str()),
        (409, "a sync is already running")
    );
    let change = write_json(
        &server,
        "POST",
        "/api/platforms",
        &serde_json::json!({ "name": "plain", "kind": "git" }),
    );
    assert_eq!(
        (change.status, error_of(&change).as_str()),
        (409, "a sync is running: change the settings once it ends")
    );
    other
        .execute(
            "SELECT pg_advisory_unlock($1, hashtext(current_schema()))",
            &[&shape::review::sync::lock::LOCK_CLASS],
        )
        .unwrap();
    let change = write_json(
        &server,
        "POST",
        "/api/platforms",
        &serde_json::json!({ "name": "plain", "kind": "git" }),
    );
    assert_eq!(change.status, 200);
    let sync = write_json(&server, "POST", "/api/sync", &serde_json::json!({}));
    assert_eq!(sync.status, 202);
    let lines = follow_events(server.port);
    assert_eq!(lines.last().unwrap(), r#"{"event":"exit","code":0}"#);
}
