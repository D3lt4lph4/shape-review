//! The API token of each platform, kept sealed in the database (columns `platform.token` and
//! `platform.token_set`): set, cleared, read back for the sync, and whether one is set for the
//! listings. The token is sealed with the key of the home folder (`crate::hosting::secrets`) and
//! bound to the platform's name, so that a sealed value copied to another platform's row does not
//! open. Nothing here ever puts a token in an error.
//!
//! A token belongs to the host it was issued for: when a platform is replaced by one of another
//! kind or another host, its token is cleared ([`clear`], called by
//! `crate::review::state::settings::put_platform` in the same transaction). Removing a platform
//! removes its token with its row.

use crate::hosting::db::Db;
use crate::hosting::secrets::{self, Key, Secret};
use crate::hosting::settings::PlatformKind;
use crate::review::state::settings;
use crate::review::sync::repos_file;
use anyhow::{bail, Result};
use postgres::GenericClient;
use std::collections::HashSet;

/// The longest token accepted, in bytes.
pub const MAX_LEN: usize = 4096;

/// The refusal of a token on a platform of kind `git`.
pub const NO_API: &str = "a git platform has no API: it takes no token";

/// The refusal of a change of the token of a platform the settings do not have: the service
/// answers it 404.
#[derive(Debug)]
pub struct NoPlatform(pub String);

impl std::fmt::Display for NoPlatform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "there is no platform called `{}`", self.0)
    }
}

impl std::error::Error for NoPlatform {}

/// The token of a platform, as read for the sync.
#[derive(Debug)]
pub enum Token {
    /// The platform has none (or there is no such platform).
    None,
    /// The token, opened.
    Set(Secret),
    /// One is stored, but it cannot be opened: sealed with another key, or damaged.
    Unreadable,
}

/// A token as typed, with the whitespace around it taken off; refused (without repeating it)
/// when it is empty, longer than [`MAX_LEN`] bytes, or holds anything but printable ASCII
/// without spaces.
pub fn check(value: &str) -> Result<&str, &'static str> {
    let value = value.trim();
    if value.is_empty() {
        return Err("the token is empty");
    }
    if value.len() > MAX_LEN {
        return Err("the token is longer than 4096 bytes");
    }
    if !value.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(
            "the token holds a space, a control character or a character that is not ASCII",
        );
    }
    Ok(value)
}

/// Seals `value` (checked by [`check`]) with `key` as the token of the platform called `name`,
/// in one transaction under the settings lock. Refused for a platform of kind `git` ([`NO_API`])
/// and for an unknown platform ([`NoPlatform`]).
pub fn set(db: &Db, key: &Key, name: &str, value: &str) -> Result<()> {
    let value = match check(value) {
        Ok(value) => value,
        Err(why) => bail!(why),
    };
    let sealed = secrets::seal(key, value.as_bytes(), name.as_bytes())?;
    db.transaction(|transaction| {
        settings::lock(transaction)?;
        let row = transaction.query_opt("SELECT kind FROM platform WHERE name = $1", &[&name])?;
        let Some(row) = row else {
            return Err(NoPlatform(name.to_string()).into());
        };
        let kind: String = row.get(0);
        if PlatformKind::from_name(&kind) == Some(PlatformKind::Git) {
            bail!(NO_API);
        }
        transaction.execute(
            "UPDATE platform SET token = $2, token_set = $3 WHERE name = $1",
            &[&name, &sealed, &repos_file::now()],
        )?;
        Ok(())
    })
}

/// Removes the token of the platform called `name`, in one transaction under the settings lock;
/// returns whether there was one. Refused for an unknown platform ([`NoPlatform`]).
pub fn remove(db: &Db, name: &str) -> Result<bool> {
    db.transaction(|transaction| {
        settings::lock(transaction)?;
        let known = transaction
            .query_opt("SELECT 1 FROM platform WHERE name = $1", &[&name])?
            .is_some();
        if !known {
            return Err(NoPlatform(name.to_string()).into());
        }
        clear(transaction, name)
    })
}

/// Removes the token of the platform called `name` within the caller's transaction; returns
/// whether there was one.
pub fn clear(client: &mut impl GenericClient, name: &str) -> Result<bool> {
    let cleared = client.execute(
        "UPDATE platform SET token = NULL, token_set = NULL WHERE name = $1 AND token IS NOT NULL",
        &[&name],
    )?;
    Ok(cleared > 0)
}

/// The token of the platform called `name`, opened with `key`.
pub fn read(client: &mut impl GenericClient, key: &Key, name: &str) -> Result<Token> {
    let row = client.query_opt("SELECT token FROM platform WHERE name = $1", &[&name])?;
    let Some(sealed) = row.and_then(|row| row.get::<_, Option<Vec<u8>>>(0)) else {
        return Ok(Token::None);
    };
    let opened = secrets::open(key, &sealed, name.as_bytes())
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok());
    Ok(match opened {
        Some(value) => Token::Set(Secret::new(value)),
        None => Token::Unreadable,
    })
}

/// Whether the platform called `name` has a token stored (readable or not).
pub fn is_set(client: &mut impl GenericClient, name: &str) -> Result<bool> {
    Ok(client
        .query_opt(
            "SELECT 1 FROM platform WHERE name = $1 AND token IS NOT NULL",
            &[&name],
        )?
        .is_some())
}

/// The names of the platforms whose stored token cannot be opened with `key`: sealed with
/// another key, of another format, or damaged. Without a key, every platform that has one.
/// Opening a token costs microseconds, so the listings call this each time.
pub fn unreadable(client: &mut impl GenericClient, key: Option<&Key>) -> Result<HashSet<String>> {
    let rows = client.query(
        "SELECT name, token FROM platform WHERE token IS NOT NULL",
        &[],
    )?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let name: String = row.get(0);
            let sealed: Vec<u8> = row.get(1);
            let opens = key.is_some_and(|key| {
                secrets::open(key, &sealed, name.as_bytes())
                    .is_ok_and(|bytes| String::from_utf8(bytes).is_ok())
            });
            (!opens).then_some(name)
        })
        .collect())
}

/// The names of the platforms that have a token stored, for the listings and the sync.
pub fn names_set(client: &mut impl GenericClient) -> Result<HashSet<String>> {
    Ok(client
        .query("SELECT name FROM platform WHERE token IS NOT NULL", &[])?
        .iter()
        .map(|row| row.get(0))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hosting::settings::Platform;
    use crate::review::state::test_db;

    const MARKER: &str = "made-up-token-marker-41d9";

    fn platform(name: &str, kind: PlatformKind, host: Option<&str>) -> Platform {
        Platform {
            name: name.into(),
            kind,
            host: host.map(str::to_string),
            cli: false,
        }
    }

    fn add(db: &Db, p: Platform) {
        settings::put_platform(db, p, false).unwrap();
    }

    fn token_of(db: &Db, key: &Key, name: &str) -> Option<String> {
        match read(&mut *db.conn().unwrap(), key, name).unwrap() {
            Token::Set(secret) => Some(secret.expose().to_string()),
            Token::None => None,
            Token::Unreadable => panic!("unreadable"),
        }
    }

    #[test]
    fn what_a_token_may_be() {
        assert_eq!(check("  abc-DEF_1.2~x\n"), Ok("abc-DEF_1.2~x"));
        let longest = "a".repeat(MAX_LEN);
        assert_eq!(check(&longest), Ok(longest.as_str()));
        assert_eq!(check(""), Err("the token is empty"));
        assert_eq!(check(" \t\r\n"), Err("the token is empty"));
        assert_eq!(
            check(&"a".repeat(MAX_LEN + 1)),
            Err("the token is longer than 4096 bytes")
        );
        for bad in ["a b", "a\u{1}b", "a\tb", "a\u{7f}b", "caf\u{e9}"] {
            assert_eq!(
                check(bad),
                Err(
                    "the token holds a space, a control character or a character that is not ASCII"
                ),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_token_is_set_read_and_cleared_and_stored_sealed() {
        let (schema, db) = test_db("tokens");
        let key = Key::generate().unwrap();
        add(&db, platform("hub", PlatformKind::Github, None));
        add(
            &db,
            platform("lab", PlatformKind::Gitlab, Some("gitlab.example.com")),
        );
        assert_eq!(token_of(&db, &key, "hub"), None);
        assert!(!is_set(&mut *db.conn().unwrap(), "hub").unwrap());
        set(&db, &key, "hub", &format!(" {MARKER}\n")).unwrap();
        assert_eq!(token_of(&db, &key, "hub").as_deref(), Some(MARKER));
        assert!(is_set(&mut *db.conn().unwrap(), "hub").unwrap());
        assert_eq!(
            names_set(&mut *db.conn().unwrap()).unwrap(),
            HashSet::from(["hub".to_string()])
        );
        // The row holds sealed bytes, not the token, and when it was set.
        let row = schema
            .client()
            .query_one(
                "SELECT token, token_set FROM platform WHERE name = 'hub'",
                &[],
            )
            .unwrap();
        let sealed: Vec<u8> = row.get(0);
        let when: String = row.get(1);
        assert_eq!(
            sealed.len(),
            1 + secrets::NONCE_LEN + MARKER.len() + secrets::TAG_LEN
        );
        assert!(!sealed.windows(MARKER.len()).any(|w| w == MARKER.as_bytes()));
        assert!(when.ends_with('Z'), "{when}");
        // With another key, it cannot be read, which is not the same as none.
        let other = Key::generate().unwrap();
        assert!(matches!(
            read(&mut *db.conn().unwrap(), &other, "hub").unwrap(),
            Token::Unreadable
        ));
        let unreadable_with = |key| unreadable(&mut *db.conn().unwrap(), key).unwrap();
        assert!(unreadable_with(Some(&key)).is_empty());
        assert_eq!(
            unreadable_with(Some(&other)),
            HashSet::from(["hub".to_string()])
        );
        assert_eq!(unreadable_with(None), HashSet::from(["hub".to_string()]));
        assert!(remove(&db, "hub").unwrap());
        assert!(!remove(&db, "hub").unwrap());
        assert_eq!(token_of(&db, &key, "hub"), None);
        let gone: Option<String> = schema
            .client()
            .query_one("SELECT token_set FROM platform WHERE name = 'hub'", &[])
            .unwrap()
            .get(0);
        assert_eq!(gone, None);
    }

    #[test]
    fn a_sealed_token_copied_to_another_platform_does_not_open() {
        let (schema, db) = test_db("tokens-copy");
        let key = Key::generate().unwrap();
        add(&db, platform("hub", PlatformKind::Github, None));
        add(
            &db,
            platform("other", PlatformKind::Github, Some("ghe.example.com")),
        );
        set(&db, &key, "hub", MARKER).unwrap();
        schema
            .client()
            .batch_execute(
                "UPDATE platform SET (token, token_set) = \
                 (SELECT token, token_set FROM platform WHERE name = 'hub') WHERE name = 'other'",
            )
            .unwrap();
        assert!(matches!(
            read(&mut *db.conn().unwrap(), &key, "other").unwrap(),
            Token::Unreadable
        ));
        assert_eq!(token_of(&db, &key, "hub").as_deref(), Some(MARKER));
    }

    #[test]
    fn a_token_is_refused_on_plain_git_and_on_an_unknown_platform() {
        let (_schema, db) = test_db("tokens-refused");
        let key = Key::generate().unwrap();
        add(&db, platform("plain", PlatformKind::Git, None));
        let git = set(&db, &key, "plain", MARKER).unwrap_err().to_string();
        assert_eq!(git, NO_API);
        let unknown = set(&db, &key, "nope", MARKER).unwrap_err();
        assert!(unknown.is::<NoPlatform>());
        assert_eq!(unknown.to_string(), "there is no platform called `nope`");
        assert!(remove(&db, "nope").unwrap_err().is::<NoPlatform>());
        let bad = set(&db, &key, "plain", "two words")
            .unwrap_err()
            .to_string();
        assert!(!bad.contains("two") && !bad.contains("words"), "{bad}");
    }

    #[test]
    fn replacing_a_platform_keeps_its_token_only_for_the_same_host() {
        let (_schema, db) = test_db("tokens-replace");
        let key = Key::generate().unwrap();
        add(&db, platform("hub", PlatformKind::Github, None));
        set(&db, &key, "hub", MARKER).unwrap();
        // The same kind and host (written out this time), the tool now allowed: kept.
        let mut same = platform("hub", PlatformKind::Github, Some("GitHub.com"));
        same.cli = true;
        let (_, put) = settings::put_platform(&db, same, true).unwrap();
        assert_eq!((put.cleared, put.token_set), (false, true));
        assert_eq!(token_of(&db, &key, "hub").as_deref(), Some(MARKER));
        // Another host: cleared in the same change.
        let moved = platform("hub", PlatformKind::Github, Some("ghe.example.com"));
        let (_, put) = settings::put_platform(&db, moved, true).unwrap();
        assert_eq!((put.cleared, put.token_set), (true, false));
        assert_eq!(token_of(&db, &key, "hub"), None);
        // Another kind on the same host: cleared too.
        set(&db, &key, "hub", MARKER).unwrap();
        let kind = platform("hub", PlatformKind::Gitlab, Some("ghe.example.com"));
        let (_, put) = settings::put_platform(&db, kind, true).unwrap();
        assert!(put.cleared);
        assert_eq!(token_of(&db, &key, "hub"), None);
        // A refused replacement changes nothing.
        set(&db, &key, "hub", MARKER).unwrap();
        let refused = settings::put_platform(
            &db,
            platform("hub", PlatformKind::Github, Some("elsewhere.example.com")),
            false,
        );
        assert!(refused.is_err());
        assert_eq!(token_of(&db, &key, "hub").as_deref(), Some(MARKER));
    }

    #[test]
    fn removing_a_platform_removes_its_token() {
        let (schema, db) = test_db("tokens-remove");
        let key = Key::generate().unwrap();
        add(&db, platform("hub", PlatformKind::Github, None));
        set(&db, &key, "hub", MARKER).unwrap();
        settings::change(&db, |s| s.remove_platform("hub")).unwrap();
        let left: i64 = schema
            .client()
            .query_one("SELECT count(*) FROM platform WHERE token IS NOT NULL", &[])
            .unwrap()
            .get(0);
        assert_eq!(left, 0);
        // Added again under the same name, it starts without one.
        add(&db, platform("hub", PlatformKind::Github, None));
        assert_eq!(token_of(&db, &key, "hub"), None);
    }
}
