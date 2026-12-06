//! `POST /api/sync` starts a sync in the background, `GET /api/sync/events` follows it: the lines
//! `shape sync --json` prints, one JSON object per line, then `{"event":"exit","code":n}`.

use crate::review::sync::lock::{SyncLock, ALREADY_RUNNING};
use crate::service::http::{Answer, Incoming};
use crate::service::jobs::Work;
use crate::service::routes::fields;
use crate::service::routes::settings::LIMIT;
use crate::service::store;
use crate::service::Context;
use serde_json::json;

/// The content type of the events: newline-delimited JSON.
pub const EVENTS_TYPE: &str = "application/x-ndjson";

/// `POST /api/sync` with `{names?: [name]}`: starts a sync of those repositories (every enabled
/// one without names) with the options `shape sync` has by default and the service's key, and
/// answers 202 at once; 409 while one runs, in the service or in another program: the lock of the
/// sync is taken here, before answering, and handed to the sync.
pub fn start(ctx: &Context, request: &mut Incoming) -> Answer {
    let body = match request.json_body(&ctx.allowed, LIMIT) {
        Ok(body) => body,
        Err(refused) => return refused,
    };
    let names = match fields::only(&body, &["names"]).and_then(|_| fields::names(&body)) {
        Ok(names) => names,
        Err(refused) => return Answer::error(400, &refused),
    };
    let lock = match SyncLock::take(&ctx.db) {
        Ok(Some(lock)) => lock,
        Ok(None) => return Answer::error(409, ALREADY_RUNNING),
        Err(e) => return store::database_failed(&e),
    };
    let home = ctx.home.clone();
    let db = ctx.db.clone();
    let key = std::sync::Arc::clone(&ctx.key);
    let work: Work = Box::new(move |line| {
        let options = crate::review::sync::Options {
            key: Some(key),
            ..crate::review::sync::Options::default()
        };
        crate::review::sync::sync_json(&db, lock, &home, &names, &options, line)
    });
    match ctx.jobs.start(work) {
        Ok(true) => Answer::json(202, &json!({ "ok": true })),
        Ok(false) => Answer::error(409, ALREADY_RUNNING),
        Err(_) => Answer::error(500, "the sync could not be started"),
    }
}

/// `GET /api/sync/events`: every line of the running or last sync so far, then the new ones as
/// they come, until its exit line. With no sync since the service started, `{"event":"idle"}`.
pub fn events(ctx: &Context) -> Answer {
    Answer::stream(200, EVENTS_TYPE, ctx.jobs.follow())
}
