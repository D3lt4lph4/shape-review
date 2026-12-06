//! `GET` and `PUT /api/repos/{name}/review`: the reader's marks and notes of a repository, kept
//! in the database (`crate::review::state::marks`). Each account has its own; without an account
//! (no sign-in) there is the shared one, which an account without its own starts from.

use crate::review::mrs::index::INDEX_FILE;
use crate::review::state::marks;
use crate::service::http::{Answer, Incoming};
use crate::service::routes::repos;
use crate::service::store;
use crate::service::Context;
use serde_json::{json, Value};

/// The most a review state may weigh, in bytes.
pub const LIMIT: usize = 1 << 20;

/// Answers a request for the review state of the repository `name`, for `account`.
pub fn review(ctx: &Context, request: &mut Incoming, name: &str, account: Option<&str>) -> Answer {
    let dir = match repos::dir_of(ctx, name) {
        Ok(dir) => dir,
        Err(refused) => return refused,
    };
    match request.method.as_str() {
        "GET" => read(ctx, name, account),
        "PUT" => {
            if !dir.join(INDEX_FILE).is_file() {
                return Answer::error(404, "this repository has not been synced yet");
            }
            match request.json_body(&ctx.allowed, LIMIT) {
                Ok(state) => write(ctx, name, account, &Value::Object(state)),
                Err(refused) => refused,
            }
        }
        _ => Answer::error(405, "method not allowed"),
    }
}

/// The account's state, else the shared one, else `{}`.
fn read(ctx: &Context, name: &str, account: Option<&str>) -> Answer {
    let kept = ctx
        .db
        .conn()
        .and_then(|mut conn| marks::read(&mut *conn, name, account));
    match kept {
        Ok(state) => Answer::json(200, &state.unwrap_or_else(|| json!({}))),
        Err(e) => store::database_failed(&e),
    }
}

/// Keeps `state` whole as the account's state: 204. A NUL character cannot be stored: 400.
fn write(ctx: &Context, name: &str, account: Option<&str>, state: &Value) -> Answer {
    if marks::holds_nul(state) {
        return Answer::error(400, "refused: the body holds a NUL character");
    }
    let kept = ctx
        .db
        .conn()
        .and_then(|mut conn| marks::write(&mut *conn, name, account, state));
    match kept {
        Ok(()) => Answer::new(204, "application/json", Vec::new()),
        Err(e) => store::database_failed(&e),
    }
}
