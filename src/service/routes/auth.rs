//! The sign-in settings, for the settings page: `GET /api/auth` shows the provider in force and
//! who has signed in, `POST /api/auth/check` checks other settings against their provider, and
//! `POST /api/auth` checks then keeps them. All three are kept for admins.

use crate::service::auth::User;
use crate::service::http::{Answer, Incoming};
use crate::service::routes::settings::LIMIT;
use crate::service::Context;
use serde_json::{json, Value};

/// The refusal of a change of the sign-in settings while sign-in is off.
pub const OFF: &str = "sign-in is off: it is turned on where the server is started";

/// `GET /api/auth`: `{"ok":true,"on":false}` without sign-in.
pub fn info(ctx: &Context, user: Option<&User>) -> Answer {
    match &ctx.auth {
        Some(auth) => Answer::json(200, &auth.info(user)),
        None => Answer::json(200, &json!({ "ok": true, "on": false })),
    }
}

/// `POST /api/auth/check` with `{issuer, clientId, adminRole, sessionHours}`: does that provider
/// answer? `{"ok":true,"issuer":...}`, or 400 with the reason.
pub fn check(ctx: &Context, request: &mut Incoming) -> Answer {
    with_settings(ctx, request, |auth, v| auth.check(v))
}

/// `POST /api/auth` with the same fields: checked, then kept in `<home>/auth.json` for the next
/// sign-in.
pub fn update(ctx: &Context, request: &mut Incoming) -> Answer {
    with_settings(ctx, request, |auth, v| auth.update(v))
}

fn with_settings(
    ctx: &Context,
    request: &mut Incoming,
    act: impl Fn(&crate::service::auth::Auth, &Value) -> Result<String, String>,
) -> Answer {
    let Some(auth) = &ctx.auth else {
        return Answer::error(400, OFF);
    };
    let body = match request.json_body(&ctx.allowed, LIMIT) {
        Ok(body) => Value::Object(body),
        Err(refused) => return refused,
    };
    match act(auth, &body) {
        Ok(issuer) => Answer::json(200, &json!({ "ok": true, "issuer": issuer })),
        Err(why) => Answer::error(400, &why),
    }
}
