//! The endpoints: which function answers which method and path. A route reads what it needs
//! from the shared [`Context`] and returns an [`Answer`]; the checks every request goes through
//! are already done by [`crate::service::http::Incoming::accept`].

mod auth;
mod compare;
mod fields;
mod repos;
mod review;
mod settings;
mod sync;

use crate::service::auth::User;
use crate::service::http::{plain_name, Answer, Incoming};
use crate::service::page;
use crate::service::Context;
use serde_json::json;

/// The refusal of a route kept for admins, to an account that is not one.
pub const NOT_ADMIN: &str = "refused: your account may not change the settings";

/// An endpoint under `/api/`, with the names its path holds.
#[derive(Debug, PartialEq, Eq)]
enum Route<'a> {
    Status,
    Repos,
    Repo(&'a str),
    Branches(&'a str),
    BranchGraph(&'a str, &'a str),
    ProjectGraph(&'a str),
    Compare(&'a str),
    Review(&'a str),
    Platforms,
    Platform(&'a str),
    PlatformToken(&'a str),
    Sync,
    SyncEvents,
    Auth,
    AuthCheck,
}

impl Route<'_> {
    /// Whether the route, with this method, is kept for admins: every change of the settings,
    /// the platforms, the sync, and the sign-in settings.
    fn admin_only(&self, method: &str) -> bool {
        match self {
            Route::Repos => method != "GET",
            Route::Repo(_)
            | Route::Platforms
            | Route::Platform(_)
            | Route::PlatformToken(_)
            | Route::Sync
            | Route::SyncEvents
            | Route::Auth
            | Route::AuthCheck => true,
            Route::Status
            | Route::Branches(_)
            | Route::BranchGraph(..)
            | Route::ProjectGraph(_)
            | Route::Compare(_)
            | Route::Review(_) => false,
        }
    }
}

/// What a path under `/api/` is.
#[derive(Debug, PartialEq, Eq)]
enum Parsed<'a> {
    Route(Route<'a>),
    /// It has the shape of an endpoint, but a name in it is not a plain name.
    BadName,
    Unknown,
}

/// Matches a path under `/api/` (the part after it) to an endpoint. Every name taken from the
/// path must be a plain name.
fn parse(route: &str) -> Parsed<'_> {
    let segments: Vec<&str> = route.split('/').collect();
    let found = match segments.as_slice() {
        ["status"] => Route::Status,
        ["repos"] => Route::Repos,
        ["repos", name] => Route::Repo(name),
        ["repos", name, "branches"] => Route::Branches(name),
        ["repos", name, "branches", id, "graph"] => Route::BranchGraph(name, id),
        ["repos", name, "project", "graph"] => Route::ProjectGraph(name),
        ["repos", name, "compare"] => Route::Compare(name),
        ["repos", name, "review"] => Route::Review(name),
        ["platforms"] => Route::Platforms,
        ["platforms", name] => Route::Platform(name),
        ["platforms", name, "token"] => Route::PlatformToken(name),
        ["sync"] => Route::Sync,
        ["sync", "events"] => Route::SyncEvents,
        ["auth"] => Route::Auth,
        ["auth", "check"] => Route::AuthCheck,
        _ => return Parsed::Unknown,
    };
    let names: &[&str] = match &found {
        Route::Repo(n)
        | Route::Branches(n)
        | Route::ProjectGraph(n)
        | Route::Compare(n)
        | Route::Review(n)
        | Route::Platform(n)
        | Route::PlatformToken(n) => &[n],
        Route::BranchGraph(n, i) => &[n, i],
        Route::Status
        | Route::Repos
        | Route::Platforms
        | Route::Sync
        | Route::SyncEvents
        | Route::Auth
        | Route::AuthCheck => &[],
    };
    if names.iter().all(|n| plain_name(n)) {
        Parsed::Route(found)
    } else {
        Parsed::BadName
    }
}

/// Answers one accepted request. With sign-in, `/auth/...` is sign-in itself, and anything else
/// needs a session: without one, the page sends the browser to sign in and every other request
/// is answered 401.
pub fn handle(ctx: &Context, request: &mut Incoming) -> Answer {
    let mut user = None;
    if let Some(auth) = &ctx.auth {
        if request.path.starts_with("/auth/") {
            return crate::service::auth::flow::handle(auth, request);
        }
        user = auth.user(&request.headers_named("cookie"));
        if user.is_none() {
            if request.method == "GET" && request.path == "/" {
                return Answer::new(302, "text/plain; charset=utf-8", Vec::new())
                    .with_header("location", "/auth/login".to_string());
            }
            return Answer::error(401, "sign in first");
        }
    }
    if let Some(route) = request.path.strip_prefix("/api/") {
        let route = route.to_string();
        return api(ctx, request, &route, user.as_ref());
    }
    if request.method != "GET" {
        return Answer::text(405, "method not allowed");
    }
    match request.path.as_str() {
        "/" => match ctx.page.html() {
            Some(html) => Answer::html(html),
            None => Answer::text(404, "no page"),
        },
        "/layout-worker.js" => worker(ctx, request),
        _ => Answer::text(404, "not found"),
    }
}

/// The content type of the layout worker.
pub const SCRIPT_TYPE: &str = "text/javascript; charset=utf-8";

/// `GET /layout-worker.js`: the script the page lays out its maps with, in a Web Worker. A
/// browser keeps it and asks each time whether it changed (`no-cache` and an `ETag` of its
/// content): 304 while it is the same.
fn worker(ctx: &Context, request: &Incoming) -> Answer {
    let Some(file) = ctx.page.worker() else {
        return Answer::text(404, "no layout worker");
    };
    let answer = if page::still_fresh(&request.headers_named("if-none-match"), &file.etag) {
        Answer::new(304, SCRIPT_TYPE, Vec::new())
    } else {
        Answer::new(200, SCRIPT_TYPE, file.body)
    };
    answer.with_cache("no-cache").with_header("etag", file.etag)
}

/// The endpoints under `/api/`: called only from the service's own page or by a program, and a
/// write always from the page. `user` is the signed-in user, `None` without sign-in.
fn api(ctx: &Context, request: &mut Incoming, route: &str, user: Option<&User>) -> Answer {
    if !ctx.allowed.same_origin(request, request.method != "GET") {
        return Answer::error(403, "refused: not from this page");
    }
    let found = match parse(route) {
        Parsed::Route(found) => found,
        Parsed::BadName => return Answer::error(400, "bad name in the path"),
        Parsed::Unknown => return Answer::error(404, "no such route"),
    };
    // Without sign-in there is no user: nobody is held back from the settings, and the review
    // state is the shared one. With sign-in, the user's role and account id.
    let (admin, account) = match user {
        Some(user) => (user.admin, Some(user.sub.as_str())),
        None => (true, None),
    };
    dispatch(ctx, request, found, admin, account, user)
}

/// The one check of the routes kept for admins: refused unless `admin`.
fn admin_check(admin: bool) -> Result<(), Answer> {
    if admin {
        Ok(())
    } else {
        Err(Answer::error(403, NOT_ADMIN))
    }
}

/// Calls the function of the route for the request's method, for an account that is `admin` or
/// not, called `account`, signed in as `user` (both none without sign-in).
fn dispatch(
    ctx: &Context,
    request: &mut Incoming,
    found: Route,
    admin: bool,
    account: Option<&str>,
    user: Option<&User>,
) -> Answer {
    let method = request.method.clone();
    if found.admin_only(&method) {
        if let Err(refused) = admin_check(admin) {
            return refused;
        }
    }
    match (method.as_str(), found) {
        (_, Route::Review(name)) => review::review(ctx, request, name, account),
        ("GET", Route::Status) => status(ctx, user),
        ("GET", Route::Repos) => repos::list(ctx, admin),
        ("POST", Route::Repos) => settings::add_repo(ctx, request),
        ("PATCH", Route::Repo(name)) => settings::set_repo(ctx, request, name),
        ("DELETE", Route::Repo(name)) => settings::remove_repo(ctx, request, name),
        ("GET", Route::Branches(name)) => repos::branches(ctx, name),
        ("GET", Route::BranchGraph(name, id)) => repos::branch_graph(ctx, name, id),
        ("GET", Route::ProjectGraph(name)) => repos::project_graph(ctx, name),
        ("GET", Route::Compare(name)) => compare::compare(ctx, request, name),
        ("GET", Route::Platforms) => settings::list_platforms(ctx),
        ("POST", Route::Platforms) => settings::add_platform(ctx, request),
        ("DELETE", Route::Platform(name)) => settings::remove_platform(ctx, name),
        ("PUT", Route::PlatformToken(name)) => settings::set_token(ctx, request, name),
        ("DELETE", Route::PlatformToken(name)) => settings::remove_token(ctx, name),
        ("POST", Route::Sync) => sync::start(ctx, request),
        ("GET", Route::SyncEvents) => sync::events(ctx),
        ("GET", Route::Auth) => auth::info(ctx, user),
        ("POST", Route::Auth) => auth::update(ctx, request),
        ("POST", Route::AuthCheck) => auth::check(ctx, request),
        _ => Answer::error(405, "method not allowed"),
    }
}

/// `GET /api/status`: the service answers, whether a sync runs, and whether the database answers
/// now (`database`, false when it has gone away). `shape` names what runs the settings and the
/// sync: the service itself (the page warns only when it is `cargo`). With sign-in, `user` is who
/// is signed in.
fn status(ctx: &Context, user: Option<&User>) -> Answer {
    let running = ctx.jobs.running();
    let database = ctx.db.ping();
    let mut status = json!({
        "ok": true, "shape": "serve", "sync": { "running": running }, "database": database,
    });
    if let Some(user) = user {
        status["user"] = json!({ "name": user.name, "admin": user.admin });
    }
    Answer::json(200, &status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hosting::db::test_db::TestSchema;
    use crate::review::state;
    use crate::service::page::Page;
    use crate::service::sealing_key;
    use crate::service::store::TestDir;
    use serde_json::Value;
    use std::io::Read;

    fn ask(method: &str, url: &str, headers: &[(&str, &str)]) -> Answer {
        let (_schema, db) = state::test_db("routes-ask");
        let ctx = Context::new(".".into(), 8777, None, Page::Built, db, sealing_key()).unwrap();
        let mut all = vec![("Host".to_string(), "127.0.0.1:8777".to_string())];
        all.extend(headers.iter().map(|(n, v)| (n.to_string(), v.to_string())));
        let mut body: &[u8] = b"";
        let mut request = Incoming::accept(&ctx.allowed, method, url, all, &mut body).unwrap();
        handle(&ctx, &mut request)
    }

    fn error(answer: &Answer) -> String {
        let v: Value = serde_json::from_slice(&answer.body).unwrap();
        v["error"].as_str().unwrap().to_string()
    }

    #[test]
    fn the_page_and_the_status() {
        let page = ask("GET", "/", &[]);
        assert_eq!(
            (page.status, page.content_type),
            (200, "text/html; charset=utf-8")
        );
        let status = ask("GET", "/api/status", &[]);
        let v: Value = serde_json::from_slice(&status.body).unwrap();
        assert_eq!(
            v,
            json!({ "ok": true, "shape": "serve", "sync": { "running": false }, "database": true })
        );
    }

    #[test]
    fn the_layout_worker_is_kept_until_it_changes() {
        let worker = ask("GET", "/layout-worker.js", &[]);
        assert_eq!((worker.status, worker.content_type), (200, SCRIPT_TYPE));
        let tag = worker
            .extra
            .iter()
            .find(|(name, _)| *name == "etag")
            .map(|(_, value)| value.clone())
            .unwrap();
        assert_eq!(tag, page::etag_of(&worker.body));
        let headers = worker.headers();
        assert!(headers.contains(&("cache-control", "no-cache")));
        assert!(headers.contains(&("x-content-type-options", "nosniff")));
        assert!(headers.contains(&("x-frame-options", "DENY")));
        // The same tag back: not sent again.
        let again = ask("GET", "/layout-worker.js", &[("If-None-Match", &tag)]);
        assert_eq!(again.status, 304);
        assert!(again.body.is_empty());
        assert!(again.extra.contains(&("etag", tag.clone())));
        let other = ask("GET", "/layout-worker.js", &[("If-None-Match", "\"old\"")]);
        assert_eq!((other.status, other.body.len()), (200, worker.body.len()));
        // Nothing else beside the page is served, and the worker is only read.
        assert_eq!(ask("GET", "/layout-worker.js.map", &[]).status, 404);
        assert_eq!(ask("GET", "/placed-layout.mjs", &[]).status, 404);
        assert_eq!(ask("POST", "/layout-worker.js", &[]).status, 405);
    }

    #[test]
    fn paths_are_matched_to_endpoints() {
        use Parsed::{BadName, Route as R, Unknown};
        assert_eq!(parse("status"), R(Route::Status));
        assert_eq!(parse("repos"), R(Route::Repos));
        assert_eq!(parse("repos/a/branches"), R(Route::Branches("a")));
        assert_eq!(
            parse("repos/a/branches/b-1/graph"),
            R(Route::BranchGraph("a", "b-1"))
        );
        assert_eq!(parse("repos/a/project/graph"), R(Route::ProjectGraph("a")));
        assert_eq!(parse("repos/a/compare"), R(Route::Compare("a")));
        assert_eq!(parse("repos/../compare"), BadName);
        assert_eq!(parse("repos/a.b/review"), R(Route::Review("a.b")));
        assert_eq!(parse("repos/a"), R(Route::Repo("a")));
        assert_eq!(parse("platforms"), R(Route::Platforms));
        assert_eq!(parse("platforms/lab"), R(Route::Platform("lab")));
        assert_eq!(parse("platforms/lab/token"), R(Route::PlatformToken("lab")));
        assert_eq!(parse("platforms/.x/token"), BadName);
        assert_eq!(parse("sync"), R(Route::Sync));
        assert_eq!(parse("sync/events"), R(Route::SyncEvents));
        for unknown in [
            "",
            "repos/a/",
            "platforms/a/b",
            "sync/x",
            "sync/events/x",
            "repos/a/branches/",
            "repos/a/branches/b",
            "repos/a/project",
            "repos/a/review/x",
            "repos/a/compare/x",
            "nothing",
            "status/x",
            "repos//review",
        ] {
            let expected = if unknown == "repos//review" {
                BadName
            } else {
                Unknown
            };
            assert_eq!(parse(unknown), expected, "{unknown}");
        }
        for bad in [
            "repos/../branches",
            "repos/.hidden/review",
            "repos/a/branches/../graph",
            "repos/a/branches/.x/graph",
            "repos/a b/project/graph",
            r"repos/a\b/review",
            "repos/./review",
            "repos/",
            "repos/..",
            "platforms/.x",
            "platforms/",
        ] {
            assert_eq!(parse(bad), BadName, "{bad}");
        }
    }

    #[test]
    fn what_is_not_a_route() {
        let unknown = ask("GET", "/api/nothing", &[]);
        assert_eq!(
            (unknown.status, error(&unknown).as_str()),
            (404, "no such route")
        );
        assert_eq!(ask("GET", "/data/repos.json", &[]).status, 404);
        assert_eq!(ask("POST", "/", &[]).status, 405);
        let origin = ("Origin", "http://localhost:8777");
        assert_eq!(ask("POST", "/api/status", &[origin]).status, 405);
        assert_eq!(ask("POST", "/api/nothing", &[origin]).status, 404);
    }

    #[test]
    fn the_api_answers_only_its_own_page() {
        let cross = ask("GET", "/api/status", &[("Sec-Fetch-Site", "cross-site")]);
        assert_eq!(
            (cross.status, error(&cross).as_str()),
            (403, "refused: not from this page")
        );
        assert_eq!(
            ask("GET", "/api/status", &[("Origin", "https://evil.example")]).status,
            403
        );
        // A write must name its origin.
        assert_eq!(ask("POST", "/api/status", &[]).status, 403);
    }

    /// A context on a temporary home and a schema of its own, kept as long as the context.
    fn on(home: &TestDir) -> (TestSchema, Context) {
        let (schema, db) = state::test_db("routes");
        let ctx = Context::new(home.0.clone(), 8777, None, Page::Built, db, sealing_key()).unwrap();
        (schema, ctx)
    }

    /// The settings the context's database holds.
    fn settings_of(ctx: &Context) -> crate::hosting::settings::Settings {
        state::settings::read(&mut *ctx.db.conn().unwrap()).unwrap()
    }

    /// Sends a request from the service's own page, with a JSON body, as an admin or not.
    fn send(ctx: &Context, method: &str, url: &str, body: &str, admin: bool) -> Answer {
        let headers = vec![
            ("Host".to_string(), "127.0.0.1:8777".to_string()),
            ("Origin".to_string(), "http://127.0.0.1:8777".to_string()),
            ("Content-Type".to_string(), "application/json".to_string()),
        ];
        let mut bytes = body.as_bytes();
        let mut request = Incoming::accept(&ctx.allowed, method, url, headers, &mut bytes).unwrap();
        let route = request.path.strip_prefix("/api/").unwrap().to_string();
        let Parsed::Route(found) = parse(&route) else {
            panic!("not a route: {url}");
        };
        dispatch(ctx, &mut request, found, admin, None, None)
    }

    fn json_of(answer: &Answer) -> Value {
        serde_json::from_slice(&answer.body).unwrap()
    }

    /// The whole body of a streamed answer.
    fn streamed(answer: Answer) -> String {
        let mut text = String::new();
        answer.stream.unwrap().0.read_to_string(&mut text).unwrap();
        text
    }

    const ADMIN_ROUTES: [(&str, &str); 11] = [
        ("POST", "/api/repos"),
        ("PATCH", "/api/repos/a"),
        ("DELETE", "/api/repos/a"),
        ("GET", "/api/platforms"),
        ("POST", "/api/platforms"),
        ("DELETE", "/api/platforms/a"),
        ("POST", "/api/sync"),
        ("GET", "/api/sync/events"),
        ("PUT", "/api/platforms"),
        ("PUT", "/api/platforms/a/token"),
        ("DELETE", "/api/platforms/a/token"),
    ];

    #[test]
    fn only_an_admin_changes_the_settings_and_syncs() {
        let home = TestDir::new("routes-admin");
        let (_schema, ctx) = on(&home);
        for (method, url) in ADMIN_ROUTES {
            let refused = send(&ctx, method, url, "{}", false);
            assert_eq!(
                (refused.status, error(&refused).as_str()),
                (403, NOT_ADMIN),
                "{method} {url}"
            );
        }
        assert_eq!(settings_of(&ctx), Default::default());
        // The reading routes stay open.
        for url in [
            "/api/status",
            "/api/repos",
            "/api/repos/a/branches",
            "/api/repos/a/compare?base=main&head=x",
        ] {
            assert_ne!(send(&ctx, "GET", url, "", false).status, 403, "{url}");
        }
        // And an admin gets past the check.
        assert_eq!(send(&ctx, "GET", "/api/platforms", "", true).status, 200);
    }

    #[test]
    fn repositories_and_platforms_are_changed_through_the_routes() {
        let home = TestDir::new("routes-settings");
        let (_schema, ctx) = on(&home);
        let added = send(
            &ctx,
            "POST",
            "/api/platforms",
            r#"{"name":"lab","kind":"gitlab","host":"gitlab.example.com"}"#,
            true,
        );
        assert_eq!(added.status, 200);
        assert_eq!(json_of(&added)["platform"]["tokenSet"], false);
        assert!(json_of(&added)["platform"].get("tokenEnv").is_none());
        let source = "https://gitlab.example.com/team/a.git";
        let body = format!(r#"{{"name":"a","source":"{source}","platform":"lab"}}"#);
        let repo = send(&ctx, "POST", "/api/repos", &body, true);
        assert_eq!(repo.status, 200, "{:?}", json_of(&repo));
        assert_eq!(json_of(&repo)["ok"], true);
        assert_eq!(json_of(&repo)["repo"]["resolved"]["project"], "team/a");
        let again = send(&ctx, "POST", "/api/repos", &body, true);
        assert_eq!(
            (again.status, error(&again).as_str()),
            (400, "there is already a repository called `a`")
        );
        let unknown = send(
            &ctx,
            "POST",
            "/api/repos",
            &format!(r#"{{"name":"b","source":"{source}","platform":"nope"}}"#),
            true,
        );
        assert_eq!(
            (unknown.status, error(&unknown).as_str()),
            (400, "there is no platform called `nope`")
        );
        let changed = send(
            &ctx,
            "PATCH",
            "/api/repos/a",
            r#"{"target":"dev","enabled":false}"#,
            true,
        );
        assert_eq!(changed.status, 200);
        assert_eq!(json_of(&changed)["repo"]["target"], "dev");
        assert_eq!(json_of(&changed)["repo"]["enabled"], false);
        let cleared = send(
            &ctx,
            "PATCH",
            "/api/repos/a",
            r#"{"clear":["target"]}"#,
            true,
        );
        assert!(json_of(&cleared)["repo"]["target"].is_null());
        let missing = send(&ctx, "PATCH", "/api/repos/zz", "{}", true);
        assert_eq!(
            (missing.status, error(&missing).as_str()),
            (400, "there is no repository called `zz`")
        );
        let used = send(&ctx, "DELETE", "/api/platforms/lab", "", true);
        assert_eq!(used.status, 400);
        assert!(error(&used).contains("used by a"), "{}", error(&used));
        let listed = send(&ctx, "GET", "/api/platforms", "", true);
        assert_eq!(json_of(&listed)["platforms"][0]["tokenSet"], false);
        // Removing a repository keeps the reader's marks, and adding it again finds them;
        // removing it with purge removes them, as it removed its data folder with the files.
        let marks = |ctx: &Context| {
            state::marks::read(&mut *ctx.db.conn().unwrap(), "a", Some("u-1")).unwrap()
        };
        state::marks::write(
            &mut *ctx.db.conn().unwrap(),
            "a",
            Some("u-1"),
            &json!({ "m": 1 }),
        )
        .unwrap();
        let kept = send(&ctx, "DELETE", "/api/repos/a", "", true);
        assert_eq!(kept.status, 200);
        assert_eq!(marks(&ctx), Some(json!({ "m": 1 })));
        assert_eq!(send(&ctx, "POST", "/api/repos", &body, true).status, 200);
        let bad_query = send(&ctx, "DELETE", "/api/repos/a?purge=yes", "", true);
        assert_eq!(bad_query.status, 400);
        assert_eq!(marks(&ctx), Some(json!({ "m": 1 })));
        let removed = send(&ctx, "DELETE", "/api/repos/a?purge=true", "", true);
        assert_eq!(removed.status, 200);
        assert_eq!(json_of(&removed)["removed"], json!([]));
        assert_eq!(marks(&ctx), None);
        assert_eq!(
            send(&ctx, "DELETE", "/api/platforms/lab", "", true).status,
            200
        );
        let bad_name = send(&ctx, "DELETE", "/api/platforms/con", "", true);
        assert_eq!(bad_name.status, 400);
        // No refusal names an option of the command line.
        for answer in [again, unknown, missing, used, bad_query, bad_name] {
            let message = error(&answer);
            assert!(
                !message.contains("--") && !message.contains("`shape "),
                "{message}"
            );
        }
    }

    const MARKER: &str = "made-up-routes-marker-5e0a";

    #[test]
    fn tokens_are_set_and_removed_through_the_routes() {
        let home = TestDir::new("routes-tokens");
        let (schema, ctx) = on(&home);
        for body in [
            r#"{"name":"hub","kind":"github","cli":false}"#,
            r#"{"name":"plain","kind":"git"}"#,
        ] {
            assert_eq!(send(&ctx, "POST", "/api/platforms", body, true).status, 200);
        }
        let body = format!(r#"{{"token":" {MARKER}\n"}}"#);
        let set = send(&ctx, "PUT", "/api/platforms/hub/token", &body, true);
        assert_eq!(set.status, 200);
        let answer = json_of(&set);
        assert_eq!(answer["ok"], true);
        assert_eq!(answer["platform"]["name"], "hub");
        assert_eq!(answer["platform"]["tokenSet"], true);
        assert!(answer["platform"]["cliInstalled"].is_boolean());
        let listed = json_of(&send(&ctx, "GET", "/api/platforms", "", true));
        assert_eq!(listed["platforms"][0]["tokenSet"], true);
        assert_eq!(listed["platforms"][1]["tokenSet"], false);
        // Sealed with the service's key: it opens with it, and the row does not hold it.
        let token = state::tokens::read(&mut *ctx.db.conn().unwrap(), &ctx.key, "hub").unwrap();
        assert!(
            matches!(&token, state::tokens::Token::Set(t) if t.expose() == MARKER),
            "{token:?}"
        );
        let row: Vec<u8> = schema
            .client()
            .query_one("SELECT token FROM platform WHERE name = 'hub'", &[])
            .unwrap()
            .get(0);
        assert!(!row.windows(MARKER.len()).any(|w| w == MARKER.as_bytes()));

        let long = format!(r#"{{"token":"{MARKER}{}"}}"#, "x".repeat(4096));
        let refusals = [
            (
                "hub",
                r#"{"token":""}"#.to_string(),
                400,
                "the token is empty",
            ),
            ("hub", long, 400, "the token is longer than 4096 bytes"),
            (
                "hub",
                format!(r#"{{"token":"{MARKER} x"}}"#),
                400,
                "the token holds a space, a control character or a character that is not ASCII",
            ),
            (
                "hub",
                format!(r#"{{"token":"{MARKER}\u0007"}}"#),
                400,
                "the token holds a space, a control character or a character that is not ASCII",
            ),
            (
                "hub",
                format!(r#"{{"token":"{MARKER}","x":1}}"#),
                400,
                "unknown field: x",
            ),
            (
                "plain",
                format!(r#"{{"token":"{MARKER}"}}"#),
                400,
                "a git platform has no API: it takes no token",
            ),
            (
                "nope",
                format!(r#"{{"token":"{MARKER}"}}"#),
                404,
                "there is no platform called `nope`",
            ),
            (
                "con",
                format!(r#"{{"token":"{MARKER}"}}"#),
                400,
                "`con` is not a valid name: use lower-case letters, digits, `-` and `_`",
            ),
        ];
        for (name, body, status, expected) in refusals {
            let url = format!("/api/platforms/{name}/token");
            let refused = send(&ctx, "PUT", &url, &body, true);
            assert_eq!(
                (refused.status, error(&refused).as_str()),
                (status, expected),
                "{name}"
            );
            assert!(!String::from_utf8_lossy(&refused.body).contains(MARKER));
        }
        let unknown = send(&ctx, "DELETE", "/api/platforms/nope/token", "", true);
        assert_eq!(unknown.status, 404);
        // The token set before the refusals is still the one.
        let token = state::tokens::read(&mut *ctx.db.conn().unwrap(), &ctx.key, "hub").unwrap();
        assert!(matches!(&token, state::tokens::Token::Set(t) if t.expose() == MARKER));
        // A platform of another host loses it; removing it removes it.
        let moved = send(
            &ctx,
            "POST",
            "/api/platforms",
            r#"{"name":"hub","kind":"github","host":"ghe.example.com","replace":true}"#,
            true,
        );
        assert_eq!(json_of(&moved)["tokenCleared"], true);
        assert_eq!(json_of(&moved)["platform"]["tokenSet"], false);
        send(&ctx, "PUT", "/api/platforms/hub/token", &body, true);
        let removed = send(&ctx, "DELETE", "/api/platforms/hub/token", "", true);
        assert_eq!(removed.status, 200);
        assert_eq!(json_of(&removed)["platform"]["tokenSet"], false);
        assert!(matches!(
            state::tokens::read(&mut *ctx.db.conn().unwrap(), &ctx.key, "hub").unwrap(),
            state::tokens::Token::None
        ));
        // No answer names an option of the command line.
        for answer in [set, moved, removed] {
            let text = String::from_utf8_lossy(&answer.body).into_owned();
            assert!(!text.contains("--") && !text.contains(MARKER), "{text}");
        }
        let old = send(
            &ctx,
            "POST",
            "/api/platforms",
            r#"{"name":"lab","kind":"gitlab","tokenEnv":"LAB_TOKEN"}"#,
            true,
        );
        assert_eq!(
            (old.status, error(&old).as_str()),
            (400, "unknown field: tokenEnv")
        );
    }

    #[test]
    fn a_token_sealed_with_another_key_is_shown_unreadable() {
        let home = TestDir::new("routes-unreadable");
        let (_schema, ctx) = on(&home);
        for body in [
            r#"{"name":"hub","kind":"github","cli":false}"#,
            r#"{"name":"lab","kind":"gitlab","cli":false}"#,
        ] {
            assert_eq!(send(&ctx, "POST", "/api/platforms", body, true).status, 200);
        }
        let body = format!(r#"{{"token":"{MARKER}"}}"#);
        send(&ctx, "PUT", "/api/platforms/hub/token", &body, true);
        let listed = json_of(&send(&ctx, "GET", "/api/platforms", "", true));
        assert!(listed["platforms"][0].get("tokenReadable").is_none());
        // The same database, another key: as when the key file was lost and a new one made.
        let other = Context::new(
            home.0.clone(),
            8777,
            None,
            Page::Built,
            ctx.db.clone(),
            sealing_key(),
        )
        .unwrap();
        let listed = json_of(&send(&other, "GET", "/api/platforms", "", true));
        assert_eq!(listed["platforms"][0]["tokenSet"], true);
        assert_eq!(listed["platforms"][0]["tokenReadable"], false);
        assert!(listed["platforms"][1].get("tokenReadable").is_none());
        let replaced = send(
            &other,
            "POST",
            "/api/platforms",
            r#"{"name":"hub","kind":"github","cli":true,"replace":true}"#,
            true,
        );
        assert_eq!(json_of(&replaced)["platform"]["tokenReadable"], false);
        let text = crate::review::manage::list_platforms(&other.db, Some(&other.key))
            .unwrap()
            .text;
        assert!(text.contains("token: set, unreadable"), "{text}");
        let text = crate::review::manage::list_platforms(&ctx.db, Some(&ctx.key))
            .unwrap()
            .text;
        assert!(
            text.contains("token: set") && !text.contains("unreadable"),
            "{text}"
        );
        // Set again with the new key, it opens.
        let set = send(&other, "PUT", "/api/platforms/hub/token", &body, true);
        assert_eq!(json_of(&set)["platform"]["tokenSet"], true);
        assert!(json_of(&set)["platform"].get("tokenReadable").is_none());
    }

    #[test]
    fn nothing_changes_while_a_sync_runs() {
        let home = TestDir::new("routes-busy");
        let (_schema, ctx) = on(&home);
        let (go, wait) = std::sync::mpsc::channel::<()>();
        assert!(ctx
            .jobs
            .start(Box::new(move |line| {
                line("{\"event\":\"start\",\"repos\":[]}".to_string());
                let _ = wait.recv_timeout(std::time::Duration::from_secs(10));
                0
            }))
            .unwrap());
        assert_eq!(
            json_of(&send(&ctx, "GET", "/api/status", "", true))["sync"]["running"],
            true
        );
        let writes = [
            (
                "POST",
                "/api/repos",
                r#"{"name":"a","source":"https://example.com/o/a.git"}"#,
            ),
            ("PATCH", "/api/repos/a", "{}"),
            ("DELETE", "/api/repos/a", ""),
            ("POST", "/api/platforms", r#"{"name":"g","kind":"git"}"#),
            ("DELETE", "/api/platforms/g", ""),
            ("PUT", "/api/platforms/g/token", r#"{"token":"made-up"}"#),
            ("DELETE", "/api/platforms/g/token", ""),
        ];
        for (method, url, body) in writes {
            let refused = send(&ctx, method, url, body, true);
            assert_eq!(
                (refused.status, error(&refused).as_str()),
                (409, "a sync is running: change the settings once it ends"),
                "{method} {url}"
            );
        }
        let second = send(&ctx, "POST", "/api/sync", "{}", true);
        assert_eq!(
            (second.status, error(&second).as_str()),
            (409, "a sync is already running")
        );
        assert_eq!(settings_of(&ctx), Default::default());
        go.send(()).unwrap();
        let events = send(&ctx, "GET", "/api/sync/events", "", true);
        assert_eq!(events.content_type, "application/x-ndjson");
        assert_eq!(
            streamed(events),
            "{\"event\":\"start\",\"repos\":[]}\n{\"event\":\"exit\",\"code\":0}\n"
        );
        assert_eq!(
            json_of(&send(&ctx, "GET", "/api/status", "", true))["sync"]["running"],
            false
        );
    }

    #[test]
    fn a_sync_of_an_unknown_repository_is_refused_in_its_events() {
        let home = TestDir::new("routes-sync");
        let (_schema, ctx) = on(&home);
        let idle = send(&ctx, "GET", "/api/sync/events", "", true);
        assert_eq!(streamed(idle), "{\"event\":\"idle\"}\n");
        for (body, expected) in [
            (r#"{"names":"a"}"#, "names is a list of repository names"),
            (
                r#"{"names":["A"]}"#,
                "`A` is not a valid name: use lower-case letters, digits, `-` and `_`",
            ),
            (r#"{"repos":[]}"#, "unknown field: repos"),
        ] {
            let refused = send(&ctx, "POST", "/api/sync", body, true);
            assert_eq!((refused.status, error(&refused).as_str()), (400, expected));
        }
        let started = send(&ctx, "POST", "/api/sync", r#"{"names":["nope"]}"#, true);
        assert_eq!(
            (started.status, json_of(&started)),
            (202, json!({ "ok": true }))
        );
        let lines = streamed(send(&ctx, "GET", "/api/sync/events", "", true));
        assert_eq!(
            lines,
            "{\"error\":\"there is no repository called `nope`\",\"ok\":false}\n{\"event\":\"exit\",\"code\":1}\n"
        );
    }

    #[test]
    fn changes_made_together_are_all_kept() {
        let home = TestDir::new("routes-together");
        let (_schema, ctx) = on(&home);
        let ctx = std::sync::Arc::new(ctx);
        let threads: Vec<_> = (0..12)
            .map(|i| {
                let ctx = std::sync::Arc::clone(&ctx);
                std::thread::spawn(move || {
                    let body =
                        format!(r#"{{"name":"r{i}","source":"https://example.com/o/r{i}.git"}}"#);
                    send(&ctx, "POST", "/api/repos", &body, true).status
                })
            })
            .collect();
        for thread in threads {
            assert_eq!(thread.join().unwrap(), 200);
        }
        let settings = settings_of(&ctx);
        assert_eq!(settings.repos.len(), 12);
        let listed = state::settings::results(&mut *ctx.db.conn().unwrap()).unwrap();
        assert_eq!(listed.len(), 12);
    }

    #[test]
    fn nothing_changes_while_another_program_syncs() {
        let home = TestDir::new("routes-other-sync");
        let (_schema, ctx) = on(&home);
        // Another program's sync: its lock, held on a connection of its own.
        let lock = crate::review::sync::lock::SyncLock::take(&ctx.db)
            .unwrap()
            .unwrap();
        let body = r#"{"name":"a","source":"https://example.com/o/a.git"}"#;
        let refused = send(&ctx, "POST", "/api/repos", body, true);
        assert_eq!(
            (refused.status, error(&refused).as_str()),
            (409, "a sync is running: change the settings once it ends")
        );
        let second = send(&ctx, "POST", "/api/sync", "{}", true);
        assert_eq!(
            (second.status, error(&second).as_str()),
            (409, "a sync is already running")
        );
        assert_eq!(settings_of(&ctx), Default::default());
        drop(lock);
        assert_eq!(send(&ctx, "POST", "/api/repos", body, true).status, 200);
    }

    #[test]
    fn a_database_failure_is_answered_500_without_its_details() {
        let home = TestDir::new("routes-db-down");
        let (schema, ctx) = on(&home);
        // The tables are gone: every statement fails.
        schema
            .client()
            .batch_execute("DROP TABLE repo; DROP TABLE platform")
            .unwrap();
        for (method, url, body) in [
            ("GET", "/api/repos", ""),
            ("GET", "/api/platforms", ""),
            ("GET", "/api/repos/a/branches", ""),
            (
                "POST",
                "/api/repos",
                r#"{"name":"a","source":"https://example.com/o/a.git"}"#,
            ),
            ("POST", "/api/platforms", r#"{"name":"g","kind":"git"}"#),
        ] {
            let failed = send(&ctx, method, url, body, true);
            assert_eq!(
                (failed.status, json_of(&failed)),
                (
                    500,
                    json!({ "ok": false, "error": "the database is not reachable" })
                ),
                "{method} {url}"
            );
        }
    }
}
