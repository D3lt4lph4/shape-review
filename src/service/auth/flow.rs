//! Sign-in itself, below `/auth/`:
//! - `GET /auth/login` sends the browser to the provider, with a state, a nonce and a PKCE
//!   challenge, and the state in the `shape_login` cookie;
//! - `GET /auth/callback` is the provider's answer: the state must be one this very browser
//!   started; the code is exchanged, the ID token checked, a session opened (`shape_sid`);
//! - `GET /auth/logout` closes the session, here and at the provider.

use crate::review::state::accounts::Account;
use crate::review::sync::repos_file;
use crate::service::auth::provider::Call;
use crate::service::auth::sessions::{self, challenge, random, same, set_cookie};
use crate::service::auth::{lock, provider, token, Auth, Pending, Session, User};
use crate::service::http::{Answer, Incoming};
use anyhow::Result;

/// How long a sign-in may take, from `/auth/login` to `/auth/callback`, in seconds.
pub const LOGIN_S: u64 = 600;

/// The cookie holding the state of the sign-in the browser started.
pub const LOGIN_COOKIE: &str = "shape_login";

/// The cookie holding the session id.
pub const SESSION_COOKIE: &str = "shape_sid";

/// The longest message of the provider shown when it refuses a sign-in, in characters.
const REFUSAL_LIMIT: usize = 200;

/// Answers a request below `/auth/`.
pub fn handle(auth: &Auth, request: &Incoming) -> Answer {
    if request.method != "GET" {
        return page(405, "method not allowed");
    }
    match request.path.as_str() {
        "/auth/login" => login(auth),
        "/auth/callback" => callback(auth, request),
        "/auth/logout" => logout(auth, request),
        _ => page(404, "not found"),
    }
}

/// A short plain text page.
fn page(status: u16, text: &str) -> Answer {
    Answer::new(
        status,
        "text/plain; charset=utf-8",
        text.as_bytes().to_vec(),
    )
}

/// A redirection to `to`, setting `cookies`.
fn go(to: &str, cookies: &[String]) -> Answer {
    let mut answer = Answer::new(302, "text/plain; charset=utf-8", Vec::new())
        .with_header("location", to.to_string());
    for cookie in cookies {
        answer = answer.with_header("set-cookie", cookie.clone());
    }
    answer
}

/// The `Cookie` headers of a request.
fn cookie_headers<'a>(request: &'a Incoming) -> Vec<&'a str> {
    request.headers_named("cookie")
}

/// `GET /auth/login`: a new pending sign-in, and the browser sent to the provider.
fn login(auth: &Auth) -> Answer {
    let d = match auth.discover() {
        Ok(d) => d,
        Err(e) => {
            let text = format!("Sign-in is not reachable yet ({e:#}). Try again in a moment.");
            return page(503, &text).with_header("retry-after", "5".to_string());
        }
    };
    let (Ok(state), Ok(nonce), Ok(verifier)) = (random(), random(), random()) else {
        return page(500, "error");
    };
    let settings = auth.settings();
    let now = auth.now();
    let pending = Pending {
        nonce: nonce.clone(),
        verifier: verifier.clone(),
    };
    let expires = now + LOGIN_S * 1000;
    lock(&auth.live)
        .pending
        .insert(&state, pending, expires, now);
    let to = with_query(
        &d.authorize,
        &[
            ("response_type", "code"),
            ("client_id", &settings.client_id),
            ("redirect_uri", &auth.redirect_uri()),
            ("scope", "openid profile"),
            ("state", &state),
            ("nonce", &nonce),
            ("code_challenge", &challenge(&verifier)),
            ("code_challenge_method", "S256"),
        ],
    );
    go(
        &to,
        &[set_cookie(LOGIN_COOKIE, &state, LOGIN_S, auth.secure())],
    )
}

/// `GET /auth/callback`: the provider's answer to a sign-in.
fn callback(auth: &Auth, request: &Incoming) -> Answer {
    let clear = set_cookie(LOGIN_COOKIE, "", 0, auth.secure());
    let param = |name: &str| query_value(&request.query, name).unwrap_or_default();
    let state = param("state");
    let now = auth.now();
    let pending = lock(&auth.live).pending.take(&state);
    let browser = sessions::cookie(&cookie_headers(request), LOGIN_COOKIE);
    // The answer must belong to a sign-in this very browser started.
    let started_here = browser.is_some_and(|b| same(&b, &state));
    let pending = match pending {
        Some((pending, expires)) if expires >= now && started_here => pending,
        _ => return go("/auth/login", &[clear]),
    };
    let (error, code) = (param("error"), param("code"));
    if !error.is_empty() || code.is_empty() {
        let why = [param("error_description"), error, "no code".to_string()]
            .into_iter()
            .find(|w| !w.is_empty())
            .unwrap_or_default();
        let why: String = why.chars().take(REFUSAL_LIMIT).collect();
        return page(403, &format!("Sign-in was refused: {why}")).with_header("set-cookie", clear);
    }
    match finish(auth, &pending, &code) {
        Ok(cookie) => go("/", &[clear, cookie]),
        Err(e) => {
            eprintln!("sign-in failed: {e:#}");
            page(403, &format!("Sign-in failed: {e:#}")).with_header("set-cookie", clear)
        }
    }
}

/// Exchanges `code` for tokens, checks them and opens a session: the session cookie.
fn finish(auth: &Auth, pending: &Pending, code: &str) -> Result<String> {
    let settings = auth.settings();
    let d = auth.discover()?;
    let form = encode_form(&[
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", &auth.redirect_uri()),
        ("code_verifier", &pending.verifier),
        ("client_id", &settings.client_id),
        ("client_secret", settings.client_secret.expose()),
    ]);
    let t = provider::get_json(&auth.fetch, Call::PostForm(&d.token, &form))?;
    let text = |key: &str| {
        t.get(key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let id_token = text("id_token");
    let id = auth.verified(&id_token, &settings)?;
    token::check_id(&id, &settings.client_id, &pending.nonce)?;
    let sub = id["sub"].as_str().unwrap_or_default().to_string();
    // Roles: from the ID token, and from the access token when it is one of the provider's
    // signed tokens for this client and this account.
    let mut roles = token::roles(&id, &settings.client_id);
    if let Ok(access) = auth.verified(&text("access_token"), &settings) {
        let for_us = access.get("azp").and_then(|v| v.as_str()) == Some(&settings.client_id);
        if for_us && access.get("sub").and_then(|v| v.as_str()) == Some(&sub) {
            roles.extend(token::roles(&access, &settings.client_id));
        }
    }
    let name = token::display_name(&id);
    let admin = roles.contains(&settings.admin_role);
    let sid = random()?;
    let lasts = u64::from(settings.session_hours) * 3600;
    let now = auth.now();
    let user = User {
        sub: sub.clone(),
        name: name.clone(),
        admin,
    };
    let mut live = lock(&auth.live);
    let session = Session { user, id_token };
    live.sessions.insert(&sid, session, now + lasts * 1000, now);
    // Who has signed in, for the settings page.
    let account = Account {
        name,
        admin,
        last: repos_file::now(),
    };
    auth.keep_account(&sub, &account);
    live.kept.seen(&sub, account);
    Ok(set_cookie(SESSION_COOKIE, &sid, lasts, auth.secure()))
}

/// `GET /auth/logout`: refused from another site; else the session ends here, and the browser
/// goes to the provider's sign-out when there is one and a session.
fn logout(auth: &Auth, request: &Incoming) -> Answer {
    if let Some(site) = request.header("sec-fetch-site").filter(|s| !s.is_empty()) {
        if site != "same-origin" && site != "none" {
            return page(403, "refused");
        }
    }
    let sid = sessions::cookie(&cookie_headers(request), SESSION_COOKIE).unwrap_or_default();
    let session = lock(&auth.live).sessions.take(&sid);
    let mut to = "/".to_string();
    // The provider away: signed out here only.
    if let (Ok(d), Some((session, _))) = (auth.discover(), session) {
        if let Some(end) = d.end {
            let back = format!("{}/", auth.public_url);
            to = with_query(
                &end,
                &[
                    ("id_token_hint", &session.id_token),
                    ("post_logout_redirect_uri", &back),
                ],
            );
        }
    }
    go(&to, &[set_cookie(SESSION_COOKIE, "", 0, auth.secure())])
}

/// `value` encoded as a browser encodes a form field: letters, digits and `*-._` as they are,
/// a space as `+`, every other byte as `%XX`.
pub fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The fields encoded as a form body, `name=value&...`.
pub fn encode_form(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(name, value)| format!("{}={}", encode(name), encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// One query field decoded: `+` is a space, `%XX` a byte; a broken escape stays as it is.
pub fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (b'+', _) => {
                out.push(b' ');
                i += 1;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The first value of the field `name` in a query, decoded.
pub fn query_value(query: &str, name: &str) -> Option<String> {
    query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| p.split_once('=').unwrap_or((p, "")))
        .find(|(n, _)| decode(n) == name)
        .map(|(_, v)| decode(v))
}

/// `url` with the fields `set` in its query, in place of any field of the same name it had;
/// its other fields and its fragment are kept.
pub fn with_query(url: &str, set: &[(&str, &str)]) -> String {
    let (url, fragment) = match url.split_once('#') {
        Some((url, fragment)) => (url, Some(fragment)),
        None => (url, None),
    };
    let (base, query) = url.split_once('?').unwrap_or((url, ""));
    let mut fields: Vec<String> = query
        .split('&')
        .filter(|p| !p.is_empty())
        .filter(|p| {
            let name = decode(p.split_once('=').map_or(*p, |(n, _)| n));
            !set.iter().any(|(n, _)| *n == name)
        })
        .map(str::to_string)
        .collect();
    fields.extend(
        set.iter()
            .map(|(n, v)| format!("{}={}", encode(n), encode(v))),
    );
    let mut out = format!("{base}?{}", fields.join("&"));
    if let Some(fragment) = fragment {
        out.push('#');
        out.push_str(fragment);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_encoded_as_a_browser_does() {
        assert_eq!(encode("a b+c/d?e=f&g~h*i"), "a+b%2Bc%2Fd%3Fe%3Df%26g%7Eh*i");
        assert_eq!(encode("é"), "%C3%A9");
        assert_eq!(
            encode_form(&[
                ("code", "x&client_secret=evil"),
                ("scope", "openid profile")
            ]),
            "code=x%26client_secret%3Devil&scope=openid+profile"
        );
    }

    #[test]
    fn query_fields_are_decoded() {
        let q = "code=a%2Bb+c&state=s1&state=s2&x&error_description=bad%zzthing";
        assert_eq!(query_value(q, "code").as_deref(), Some("a+b c"));
        assert_eq!(query_value(q, "state").as_deref(), Some("s1"));
        assert_eq!(query_value(q, "x").as_deref(), Some(""));
        assert_eq!(
            query_value(q, "error_description").as_deref(),
            Some("bad%zzthing")
        );
        assert_eq!(query_value(q, "nope"), None);
        assert_eq!(query_value("", "a"), None);
        assert_eq!(decode("%C3%A9%"), "é%");
    }

    #[test]
    fn fields_are_set_in_a_query() {
        assert_eq!(
            with_query("http://kc/auth", &[("a", "1 2"), ("b", "x")]),
            "http://kc/auth?a=1+2&b=x"
        );
        assert_eq!(
            with_query("http://kc/auth?kc_idp_hint=x&a=old#f", &[("a", "new")]),
            "http://kc/auth?kc_idp_hint=x&a=new#f"
        );
    }
}
