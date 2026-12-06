//! The sign-in settings: those the environment gives when the service starts, those changed from
//! the settings page (checked here), and the state that keeps the latter with the accounts seen,
//! in the database (`crate::review::state::accounts`). The settings of the page override those of
//! the environment. The client secret only ever comes from the environment: it is never written,
//! printed or returned.

use crate::hosting::db::Db;
use crate::hosting::secrets::Secret;
use crate::review::state::accounts::{self, Account};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The role that may change the settings and sync, unless `OIDC_ADMIN_ROLE` names another.
pub const ADMIN_ROLE: &str = "shape-admin";

/// How long a session lasts, in hours, unless the page chose another of [`SESSION_HOURS`].
pub const DEFAULT_HOURS: u32 = 8;

/// The session lengths the page may choose, in hours.
pub const SESSION_HOURS: [u32; 3] = [8, 24, 168];

/// How many accounts the state keeps: the newest.
pub const ACCOUNTS_KEPT: usize = 500;

/// The longest issuer the page may send.
pub const ISSUER_LIMIT: usize = 300;

/// The sign-in settings in force.
#[derive(Debug, Clone)]
pub struct Settings {
    /// The provider's issuer as browsers reach it, without a trailing `/`.
    pub issuer: String,
    /// The same realm as the service reaches it.
    pub internal: String,
    pub client_id: String,
    pub client_secret: Secret,
    /// The role that makes an account an admin.
    pub admin_role: String,
    pub session_hours: u32,
}

impl Settings {
    /// The settings `var` gives (the environment, in the service), or `None` when
    /// `OIDC_ISSUER` is unset or empty: sign-in is then off. A half-set configuration is an
    /// error of one line.
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Result<Option<Settings>, String> {
        let var = |name: &str| var(name).filter(|v| !v.is_empty());
        let Some(issuer) = var("OIDC_ISSUER") else {
            return Ok(None);
        };
        let client_id = var("OIDC_CLIENT_ID").ok_or("OIDC_CLIENT_ID is not set")?;
        let client_secret = var("OIDC_CLIENT_SECRET").ok_or("OIDC_CLIENT_SECRET is not set")?;
        let clean = |name: &str, text: &str| {
            Address::parse(text)
                .map(|a| a.href())
                .map_err(|_| format!("{name} is not a plain http or https address"))
        };
        let issuer = clean("OIDC_ISSUER", &issuer)?;
        let internal = match var("OIDC_INTERNAL_ISSUER") {
            Some(internal) => clean("OIDC_INTERNAL_ISSUER", &internal)?,
            None => issuer.clone(),
        };
        Ok(Some(Settings {
            issuer,
            internal,
            client_id,
            client_secret: Secret::new(client_secret),
            admin_role: var("OIDC_ADMIN_ROLE").unwrap_or_else(|| ADMIN_ROLE.to_string()),
            session_hours: DEFAULT_HOURS,
        }))
    }

    /// These settings (the environment's) with what the page chose on top. The same provider
    /// under another realm keeps the inner address the environment gave; another provider is
    /// reached at its issuer.
    pub fn with_chosen(&self, chosen: Option<&Chosen>) -> Settings {
        let mut settings = self.clone();
        let Some(chosen) = chosen else {
            return settings;
        };
        settings.issuer = chosen.issuer.clone();
        settings.client_id = chosen.client_id.clone();
        settings.admin_role = chosen.admin_role.clone();
        settings.session_hours = chosen.session_hours;
        if settings.issuer != self.issuer {
            let (new, env, internal) = (
                Address::parse(&settings.issuer),
                Address::parse(&self.issuer),
                Address::parse(&self.internal),
            );
            settings.internal = match (new, env, internal) {
                (Ok(new), Ok(env), Ok(internal)) if new.origin() == env.origin() => {
                    format!("{}{}", internal.origin(), new.path.trim_end_matches('/'))
                }
                _ => settings.issuer.clone(),
            };
        }
        settings
    }
}

/// What the settings page may change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chosen {
    pub issuer: String,
    pub client_id: String,
    pub admin_role: String,
    pub session_hours: u32,
}

/// Whether a client id or a role is 1 to 100 letters, digits, `.`, `_`, `:` and `-`.
fn plain(value: &str) -> bool {
    (1..=100).contains(&value.len())
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-'))
}

/// The settings as the page sends them, checked; else the one line saying what is wrong. Other
/// fields are ignored.
pub fn checked(v: &Value) -> Result<Chosen, String> {
    let issuer = match v.get("issuer").and_then(Value::as_str) {
        None => Err(Bad::NotAnAddress),
        Some(text) if text.chars().count() > ISSUER_LIMIT => Err(Bad::NotPlain),
        Some(text) => Address::parse(text),
    };
    let issuer = match issuer {
        Ok(address) => address.href(),
        Err(Bad::NotAnAddress) => {
            return Err("the issuer is the address of the realm, such as https://keycloak.example.com/realms/shape".into())
        }
        Err(Bad::NotPlain) => return Err("the issuer is a plain http or https address".into()),
    };
    let text = |key: &str| v.get(key).and_then(Value::as_str).filter(|t| plain(t));
    let Some(client_id) = text("clientId") else {
        return Err("the client id is letters, digits, . _ : and -".into());
    };
    let Some(admin_role) = text("adminRole") else {
        return Err("the role is letters, digits, . _ : and -".into());
    };
    let hours = v.get("sessionHours").and_then(Value::as_f64);
    let Some(session_hours) = SESSION_HOURS
        .into_iter()
        .find(|&h| hours == Some(f64::from(h)))
    else {
        return Err("the session lasts 8, 24 or 168 hours".into());
    };
    Ok(Chosen {
        issuer,
        client_id: client_id.to_string(),
        admin_role: admin_role.to_string(),
        session_hours,
    })
}

/// Why a text is not an issuer.
#[derive(Debug, PartialEq, Eq)]
pub enum Bad {
    /// It is not an address at all.
    NotAnAddress,
    /// It is an address, but not a plain `http` or `https` one: another scheme, a user or
    /// password, a query, a fragment, a `.` or `..` segment, or characters that need escaping.
    NotPlain,
}

/// A plain `http` or `https` address, split.
#[derive(Debug, PartialEq, Eq)]
pub struct Address {
    /// `http` or `https`.
    pub scheme: String,
    /// `host[:port]`, in lower case, without the default port.
    pub authority: String,
    /// The path, `/` when there is none.
    pub path: String,
}

impl Address {
    /// Reads `text` as a plain `http` or `https` address.
    pub fn parse(text: &str) -> Result<Address, Bad> {
        let Some((scheme, rest)) = text.split_once(':') else {
            return Err(Bad::NotAnAddress);
        };
        let mut letters = scheme.chars();
        let scheme_ok = letters.next().is_some_and(|c| c.is_ascii_alphabetic())
            && letters.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        if !scheme_ok {
            return Err(Bad::NotAnAddress);
        }
        let scheme = scheme.to_ascii_lowercase();
        let default_port = match scheme.as_str() {
            "http" => "80",
            "https" => "443",
            _ => return Err(Bad::NotPlain),
        };
        let Some(rest) = rest.strip_prefix("//") else {
            return Err(Bad::NotAnAddress);
        };
        let safe = |c: char| c.is_ascii_graphic() && !"\"<>\\^`{|}".contains(c);
        if !rest.chars().all(safe) || rest.contains(['?', '#', '@']) {
            return Err(Bad::NotPlain);
        }
        let (authority, path) = match rest.find('/') {
            Some(at) => (&rest[..at], &rest[at..]),
            None => (rest, "/"),
        };
        let authority = authority.to_ascii_lowercase();
        let (host, port) = match authority.rfind(':') {
            Some(at) if !authority[at..].contains(']') => (&authority[..at], &authority[at + 1..]),
            _ => (authority.as_str(), ""),
        };
        if host.is_empty() || host == "[]" {
            return Err(Bad::NotAnAddress);
        }
        if !port.is_empty() && port.parse::<u16>().is_err() {
            return Err(Bad::NotAnAddress);
        }
        if path.split('/').any(|s| s == "." || s == "..") {
            return Err(Bad::NotPlain);
        }
        let authority = if port.is_empty() || port == default_port {
            host.to_string()
        } else {
            format!("{host}:{port}")
        };
        Ok(Address {
            scheme,
            authority,
            path: path.to_string(),
        })
    }

    /// `scheme://authority`.
    pub fn origin(&self) -> String {
        format!("{}://{}", self.scheme, self.authority)
    }

    /// The whole address without trailing slashes, as issuers are kept.
    pub fn href(&self) -> String {
        format!("{}{}", self.origin(), self.path)
            .trim_end_matches('/')
            .to_string()
    }
}

/// What the state keeps: the settings chosen on the page, and the accounts seen, oldest first.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct State {
    pub settings: Option<Chosen>,
    pub accounts: Vec<(String, Account)>,
}

impl State {
    /// The state kept in the database, with the warnings to print: an empty state when it
    /// cannot be read (then with a warning); the settings alone are dropped, with a warning, when
    /// they are not valid.
    pub fn load(db: &Db) -> (State, Vec<String>) {
        let read = db.conn().and_then(|mut conn| {
            Ok((accounts::settings(&mut *conn)?, accounts::list(&mut *conn)?))
        });
        let (settings, accounts) = match read {
            Ok(read) => read,
            Err(e) => {
                let warning = format!("the sign-in state of the database ignored: {e:#}");
                return (State::default(), vec![warning]);
            }
        };
        let mut warnings = Vec::new();
        let settings = settings.and_then(|v| match checked(&v) {
            Ok(chosen) => Some(chosen),
            Err(e) => {
                warnings.push(format!("sign-in settings of the database ignored: {e}"));
                None
            }
        });
        (State { settings, accounts }, warnings)
    }

    /// Notes that `sub` has signed in: it becomes the newest, and only the newest
    /// [`ACCOUNTS_KEPT`] are kept.
    pub fn seen(&mut self, sub: &str, account: Account) {
        self.accounts.retain(|(s, _)| s != sub);
        self.accounts.push((sub.to_string(), account));
        let extra = self.accounts.len().saturating_sub(ACCOUNTS_KEPT);
        self.accounts.drain(..extra);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> Result<Option<Settings>, String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Settings::from_env(|name| map.get(name).cloned())
    }

    const FULL: [(&str, &str); 3] = [
        ("OIDC_ISSUER", "HTTP://Keycloak:8080/realms/shape/"),
        ("OIDC_CLIENT_ID", "shape-review"),
        ("OIDC_CLIENT_SECRET", "s3cret"),
    ];

    #[test]
    fn the_settings_of_the_environment() {
        assert!(env(&[]).unwrap().is_none());
        assert!(env(&[("OIDC_ISSUER", "")]).unwrap().is_none());
        let s = env(&FULL).unwrap().unwrap();
        assert_eq!(s.issuer, "http://keycloak:8080/realms/shape");
        assert_eq!(s.internal, s.issuer);
        assert_eq!(
            (s.client_id.as_str(), s.admin_role.as_str(), s.session_hours),
            ("shape-review", "shape-admin", 8)
        );
        assert_eq!(s.client_secret.expose(), "s3cret");
        let printed = format!("{s:?}");
        assert!(!printed.contains("s3cret") && printed.contains("<hidden>"));
        let mut more = FULL.to_vec();
        more.push(("OIDC_INTERNAL_ISSUER", "http://kc:80/realms/shape"));
        more.push(("OIDC_ADMIN_ROLE", "boss"));
        let s = env(&more).unwrap().unwrap();
        assert_eq!(
            (s.internal.as_str(), s.admin_role.as_str()),
            ("http://kc/realms/shape", "boss")
        );
    }

    #[test]
    fn a_half_set_environment_is_an_error_of_one_line() {
        assert_eq!(
            env(&[("OIDC_ISSUER", "http://x/realms/a")]).unwrap_err(),
            "OIDC_CLIENT_ID is not set"
        );
        assert_eq!(
            env(&[
                ("OIDC_ISSUER", "http://x/realms/a"),
                ("OIDC_CLIENT_ID", "c")
            ])
            .unwrap_err(),
            "OIDC_CLIENT_SECRET is not set"
        );
        let mut empty = FULL.to_vec();
        empty[2] = ("OIDC_CLIENT_SECRET", "");
        assert_eq!(env(&empty).unwrap_err(), "OIDC_CLIENT_SECRET is not set");
        let mut bad = FULL.to_vec();
        bad[0] = ("OIDC_ISSUER", "keycloak/realms/a");
        assert_eq!(
            env(&bad).unwrap_err(),
            "OIDC_ISSUER is not a plain http or https address"
        );
        for message in [
            env(&[("OIDC_ISSUER", "http://x")]).unwrap_err(),
            env(&bad).unwrap_err(),
        ] {
            assert!(!message.contains('\n'));
        }
    }

    #[test]
    fn addresses_are_cleaned_like_a_browser_does() {
        let href = |t: &str| Address::parse(t).map(|a| a.href());
        assert_eq!(
            href("https://A.b:443/realms/x//").unwrap(),
            "https://a.b/realms/x"
        );
        assert_eq!(href("http://a.b:8080").unwrap(), "http://a.b:8080");
        assert_eq!(href("http://[::1]:80/r").unwrap(), "http://[::1]/r");
        assert_eq!(href("http://[::1]:81/r").unwrap(), "http://[::1]:81/r");
        assert_eq!(
            Address::parse("http://a.b/x").unwrap().origin(),
            "http://a.b"
        );
        for not_an_address in [
            "",
            "keycloak/realms",
            "http:/x",
            "http://",
            "http://:80/x",
            "1http://x",
            "http://x:99999/",
        ] {
            assert_eq!(
                href(not_an_address),
                Err(Bad::NotAnAddress),
                "{not_an_address}"
            );
        }
        for not_plain in [
            "ftp://x/realms/shape",
            "mailto:a@b",
            "http://u:p@x/r",
            "http://x/r?a=1",
            "http://x/r#f",
            "http://x/a b",
            "http://x/a\"b",
            "http://x/../r",
            "http://x/r/./s",
        ] {
            assert_eq!(href(not_plain), Err(Bad::NotPlain), "{not_plain}");
        }
    }

    fn page(issuer: &str, client: &str, role: &str, hours: Value) -> Value {
        json!({ "issuer": issuer, "clientId": client, "adminRole": role, "sessionHours": hours })
    }

    #[test]
    fn what_the_page_sends_is_checked() {
        let good = checked(&page(
            "http://kc:8080/realms/s/",
            "shape-review",
            "a.b:c_d-e",
            json!(24),
        ))
        .unwrap();
        assert_eq!(
            good,
            Chosen {
                issuer: "http://kc:8080/realms/s".into(),
                client_id: "shape-review".into(),
                admin_role: "a.b:c_d-e".into(),
                session_hours: 24
            }
        );
        assert_eq!(
            checked(&page("http://x/r", "c", "r", json!(168.0)))
                .unwrap()
                .session_hours,
            168
        );
        let refused = |v: Value| checked(&v).unwrap_err();
        let not_url = "the issuer is the address of the realm, such as https://keycloak.example.com/realms/shape";
        assert_eq!(refused(page("realms/shape", "c", "r", json!(8))), not_url);
        assert_eq!(
            refused(json!({ "clientId": "c", "adminRole": "r", "sessionHours": 8 })),
            not_url
        );
        assert_eq!(
            refused(json!({ "issuer": 5, "clientId": "c", "adminRole": "r", "sessionHours": 8 })),
            not_url
        );
        let not_plain = "the issuer is a plain http or https address";
        assert_eq!(
            refused(page("ftp://x/realms/shape", "c", "r", json!(8))),
            not_plain
        );
        let long = format!("http://x/{}", "a".repeat(300));
        assert_eq!(refused(page(&long, "c", "r", json!(8))), not_plain);
        let client = "the client id is letters, digits, . _ : and -";
        for bad in [
            json!("two words"),
            json!(""),
            json!("a".repeat(101)),
            json!(3),
            json!(null),
        ] {
            let mut v = page("http://x/r", "c", "r", json!(8));
            v["clientId"] = bad;
            assert_eq!(refused(v), client);
        }
        assert_eq!(
            refused(page("http://x/r", "c", "two words", json!(8))),
            "the role is letters, digits, . _ : and -"
        );
        for hours in [json!(5), json!("8"), json!(null), json!(8.5)] {
            assert_eq!(
                refused(page("http://x/r", "c", "r", hours)),
                "the session lasts 8, 24 or 168 hours"
            );
        }
    }

    #[test]
    fn the_settings_chosen_on_the_page_override_the_environment() {
        let mut pairs = FULL.to_vec();
        pairs[0] = ("OIDC_ISSUER", "http://localhost:8080/realms/shape");
        pairs.push(("OIDC_INTERNAL_ISSUER", "http://keycloak:8080/realms/shape"));
        let env = env(&pairs).unwrap().unwrap();
        assert_eq!(env.with_chosen(None).issuer, env.issuer);
        let chosen = |issuer: &str| Chosen {
            issuer: issuer.into(),
            client_id: "other".into(),
            admin_role: "boss".into(),
            session_hours: 168,
        };
        // Another realm of the same provider: reached at the inner address the environment gave.
        let same = env.with_chosen(Some(&chosen("http://localhost:8080/realms/two")));
        assert_eq!(same.internal, "http://keycloak:8080/realms/two");
        assert_eq!(
            (
                same.client_id.as_str(),
                same.admin_role.as_str(),
                same.session_hours
            ),
            ("other", "boss", 168)
        );
        assert_eq!(same.client_secret.expose(), "s3cret");
        // Another provider: reached at its issuer.
        let other = env.with_chosen(Some(&chosen("https://sso.example.com/realms/shape")));
        assert_eq!(other.internal, "https://sso.example.com/realms/shape");
        // The same issuer keeps the inner address as it is.
        let kept = env.with_chosen(Some(&chosen("http://localhost:8080/realms/shape")));
        assert_eq!(kept.internal, "http://keycloak:8080/realms/shape");
    }

    #[test]
    fn only_the_newest_accounts_are_kept() {
        let mut state = State::default();
        for i in 0..ACCOUNTS_KEPT + 20 {
            state.seen(
                &format!("u-{i}"),
                Account {
                    name: "x".into(),
                    admin: false,
                    last: String::new(),
                },
            );
        }
        assert_eq!(state.accounts.len(), ACCOUNTS_KEPT);
        assert_eq!(state.accounts[0].0, "u-20");
        assert_eq!(
            state.accounts.last().unwrap().0,
            format!("u-{}", ACCOUNTS_KEPT + 19)
        );
    }

    #[test]
    fn the_state_is_read_from_the_database_and_invalid_settings_are_dropped() {
        let (_schema, db) = crate::review::state::test_db("auth-state");
        let (empty, warnings) = State::load(&db);
        assert!(empty == State::default() && warnings.is_empty());
        let ann = Account {
            name: "ann".into(),
            admin: true,
            last: "t".into(),
        };
        accounts::seen(&db, "u-1", &ann, ACCOUNTS_KEPT).unwrap();
        let chosen = checked(&page("http://x/realms/a", "c", "boss", json!(24))).unwrap();
        let value = serde_json::to_value(&chosen).unwrap();
        assert_eq!(
            value,
            json!({ "issuer": "http://x/realms/a", "clientId": "c", "adminRole": "boss", "sessionHours": 24 })
        );
        accounts::set_settings(&mut *db.conn().unwrap(), &value).unwrap();
        let (state, warnings) = State::load(&db);
        assert!(warnings.is_empty());
        assert_eq!(
            state,
            State {
                settings: Some(chosen),
                accounts: vec![("u-1".to_string(), ann.clone())],
            }
        );
        let bad =
            json!({ "issuer": "ftp://x", "clientId": "c", "adminRole": "r", "sessionHours": 8 });
        accounts::set_settings(&mut *db.conn().unwrap(), &bad).unwrap();
        let (state, warnings) = State::load(&db);
        assert!(state.settings.is_none());
        assert_eq!(state.accounts, [("u-1".to_string(), ann)]);
        assert_eq!(
            warnings,
            ["sign-in settings of the database ignored: the issuer is a plain http or https address"]
        );
    }
}
