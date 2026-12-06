//! The calls to the sign-in provider: reading its discovery document, its keys, and exchanging a
//! code for tokens. They go through `curl` ([`crate::hosting::web`]); the tests put a stand-in
//! in its place.

use crate::hosting::web::{self, Reply};
use crate::service::auth::settings::Settings;
use anyhow::{bail, Result};
use serde_json::Value;

/// One call to the provider.
#[derive(Debug, Clone, Copy)]
pub enum Call<'a> {
    /// A GET of this address.
    Get(&'a str),
    /// A POST of an encoded form (second) to an address (first).
    PostForm(&'a str, &'a str),
}

/// What makes the calls: `curl` in the service.
pub type Fetch = Box<dyn Fn(Call) -> Result<Reply> + Send + Sync>;

/// The calls made through `curl`.
pub fn curl() -> Fetch {
    Box::new(|call| match call {
        Call::Get(url) => web::get(url),
        Call::PostForm(url, form) => web::post_form(url, form),
    })
}

/// The longest message of a provider kept in an error, in characters.
const MESSAGE_LIMIT: usize = 200;

/// The JSON answer of a call: an error with the status, and the provider's own message when it
/// gives one, unless the status is 2xx; an error when the body is not a JSON object or list.
pub fn get_json(fetch: &Fetch, call: Call) -> Result<Value> {
    let reply = fetch(call)?;
    let value: Option<Value> = serde_json::from_slice(&reply.body).ok();
    if !(200..300).contains(&reply.status) {
        let message = value.as_ref().and_then(|v| {
            ["error_description", "error"]
                .iter()
                .filter_map(|k| v.get(*k).and_then(Value::as_str))
                .find(|m| !m.is_empty())
        });
        match message {
            Some(m) => bail!(
                "HTTP {}: {}",
                reply.status,
                m.chars().take(MESSAGE_LIMIT).collect::<String>()
            ),
            None => bail!("HTTP {}", reply.status),
        }
    }
    match value {
        Some(v) if v.is_object() || v.is_array() => Ok(v),
        _ => bail!("not JSON"),
    }
}

/// The provider's endpoints the service uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    /// Where the browser is sent to sign in.
    pub authorize: String,
    /// Where the service exchanges a code, at the address the service reaches.
    pub token: String,
    /// The provider's keys, at the address the service reaches.
    pub jwks: String,
    /// Where the browser is sent to sign out there too, when the provider has one.
    pub end: Option<String>,
}

/// Whether an address from the provider can be used as it is: `http` or `https`, printable
/// ASCII with no space, so that it cannot be read as an option or break a header.
fn usable(url: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://"))
        && url.chars().all(|c| c.is_ascii_graphic())
}

/// Reads the endpoints of the provider of `settings` from its discovery document, at the inner
/// address. The provider must call itself by the configured issuer; the token and keys
/// addresses are rewritten to the inner address.
pub fn endpoints(fetch: &Fetch, settings: &Settings) -> Result<Endpoints> {
    let url = format!("{}/.well-known/openid-configuration", settings.internal);
    let d = get_json(fetch, Call::Get(&url))?;
    let issuer = d.get("issuer").and_then(Value::as_str);
    if issuer != Some(settings.issuer.as_str()) {
        let named = match d.get("issuer") {
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
            None => "undefined".to_string(),
        };
        bail!(
            "the provider calls itself {}, not {}",
            named.chars().take(MESSAGE_LIMIT).collect::<String>(),
            settings.issuer
        );
    }
    let mut found = Vec::new();
    for key in ["authorization_endpoint", "token_endpoint", "jwks_uri"] {
        match d.get(key).and_then(Value::as_str) {
            None => bail!("no {key}"),
            Some(url) if !usable(url) => bail!("the {key} is not a plain http or https address"),
            Some(url) => found.push(url.to_string()),
        }
    }
    let inner = |url: &str| {
        if settings.internal != settings.issuer && url.starts_with(&settings.issuer) {
            format!("{}{}", settings.internal, &url[settings.issuer.len()..])
        } else {
            url.to_string()
        }
    };
    let end = d
        .get("end_session_endpoint")
        .and_then(Value::as_str)
        .filter(|u| usable(u))
        .map(str::to_string);
    Ok(Endpoints {
        authorize: found[0].clone(),
        token: inner(&found[1]),
        jwks: inner(&found[2]),
        end,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    /// A stand-in that answers every call with `status` and `body`, and notes the calls.
    fn answering(status: u16, body: Value) -> (Fetch, Arc<Mutex<Vec<String>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let noted = Arc::clone(&calls);
        let fetch: Fetch = Box::new(move |call| {
            noted.lock().unwrap().push(format!("{call:?}"));
            Ok(Reply {
                status,
                body: body.to_string().into_bytes(),
            })
        });
        (fetch, calls)
    }

    fn settings(issuer: &str, internal: &str) -> Settings {
        let env = |name: &str| match name {
            "OIDC_ISSUER" => Some(issuer.to_string()),
            "OIDC_INTERNAL_ISSUER" => Some(internal.to_string()),
            "OIDC_CLIENT_ID" => Some("c".to_string()),
            "OIDC_CLIENT_SECRET" => Some("s".to_string()),
            _ => None,
        };
        Settings::from_env(env).unwrap().unwrap()
    }

    fn document(issuer: &str) -> Value {
        json!({
            "issuer": issuer,
            "authorization_endpoint": format!("{issuer}/protocol/openid-connect/auth"),
            "token_endpoint": format!("{issuer}/protocol/openid-connect/token"),
            "jwks_uri": format!("{issuer}/protocol/openid-connect/certs"),
            "end_session_endpoint": format!("{issuer}/protocol/openid-connect/logout"),
        })
    }

    #[test]
    fn the_endpoints_are_read_at_the_inner_address() {
        let s = settings(
            "http://localhost:8080/realms/shape",
            "http://keycloak:8080/realms/shape",
        );
        let (fetch, calls) = answering(200, document("http://localhost:8080/realms/shape"));
        let e = endpoints(&fetch, &s).unwrap();
        assert_eq!(
            calls.lock().unwrap()[0],
            "Get(\"http://keycloak:8080/realms/shape/.well-known/openid-configuration\")"
        );
        assert_eq!(
            e.authorize,
            "http://localhost:8080/realms/shape/protocol/openid-connect/auth"
        );
        assert_eq!(
            e.token,
            "http://keycloak:8080/realms/shape/protocol/openid-connect/token"
        );
        assert_eq!(
            e.jwks,
            "http://keycloak:8080/realms/shape/protocol/openid-connect/certs"
        );
        assert_eq!(
            e.end.as_deref(),
            Some("http://localhost:8080/realms/shape/protocol/openid-connect/logout")
        );
    }

    #[test]
    fn a_provider_must_call_itself_by_the_issuer_and_list_its_endpoints() {
        let s = settings("http://kc/realms/shape", "http://kc/realms/shape");
        let refused = |body: Value| {
            let (fetch, _) = answering(200, body);
            endpoints(&fetch, &s).unwrap_err().to_string()
        };
        assert_eq!(
            refused(document("http://evil.example/realms/shape")),
            "the provider calls itself http://evil.example/realms/shape, not http://kc/realms/shape"
        );
        for key in ["authorization_endpoint", "token_endpoint", "jwks_uri"] {
            let mut d = document("http://kc/realms/shape");
            d.as_object_mut().unwrap().remove(key);
            assert_eq!(refused(d.clone()), format!("no {key}"));
            d[key] = json!(3);
            assert_eq!(refused(d.clone()), format!("no {key}"));
            for bad in [
                "-K/etc/passwd",
                "file:///etc/passwd",
                "http://kc/a b",
                "javascript:alert(1)",
            ] {
                d[key] = json!(bad);
                assert_eq!(
                    refused(d.clone()),
                    format!("the {key} is not a plain http or https address")
                );
            }
        }
        let mut no_end = document("http://kc/realms/shape");
        no_end["end_session_endpoint"] = json!("ftp://x");
        let (fetch, _) = answering(200, no_end);
        assert_eq!(endpoints(&fetch, &s).unwrap().end, None);
    }

    #[test]
    fn errors_carry_the_status_and_the_providers_message() {
        let call = Call::Get("http://kc/x");
        let error = |status, body: Value| {
            let (fetch, _) = answering(status, body);
            get_json(&fetch, call).unwrap_err().to_string()
        };
        assert_eq!(
            error(400, json!({ "error": "invalid_grant" })),
            "HTTP 400: invalid_grant"
        );
        assert_eq!(
            error(
                401,
                json!({ "error": "a", "error_description": "Invalid client credentials" })
            ),
            "HTTP 401: Invalid client credentials"
        );
        assert_eq!(error(302, json!(null)), "HTTP 302");
        assert_eq!(error(200, json!("text")), "not JSON");
        let (fetch, _) = answering(200, json!({ "a": 1 }));
        assert_eq!(get_json(&fetch, call).unwrap(), json!({ "a": 1 }));
        let failing: Fetch = Box::new(|_| bail!("curl: (7) Failed to connect"));
        assert_eq!(
            get_json(&failing, call).unwrap_err().to_string(),
            "curl: (7) Failed to connect"
        );
    }
}
