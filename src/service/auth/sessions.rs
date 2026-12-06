//! What sign-in keeps in memory, and the small tools around it: the tables of pending sign-ins
//! and of sessions (each entry expires, and a table never holds more than [`MAX_ENTRIES`]), the
//! random values, the comparison of secrets, and the cookies.
//!
//! A table keeps the SHA-256 of each secret (state or session id), never the secret itself, so
//! that finding an entry compares digests: how long it takes tells nothing about the secret.

use base64::Engine;
use sha2::{Digest, Sha256};
use std::collections::VecDeque;

/// The most entries a table holds; past that the oldest go first.
pub const MAX_ENTRIES: usize = 2000;

/// How many random bytes a state, nonce, verifier or session id has.
pub const RANDOM_BYTES: usize = 32;

/// A table of entries found by a secret, each expiring at a time in milliseconds.
#[derive(Debug)]
pub struct Table<V> {
    /// Oldest first.
    entries: VecDeque<Entry<V>>,
}

#[derive(Debug)]
struct Entry<V> {
    digest: [u8; 32],
    expires: u64,
    value: V,
}

fn digest(secret: &str) -> [u8; 32] {
    Sha256::digest(secret.as_bytes()).into()
}

impl<V> Default for Table<V> {
    fn default() -> Self {
        Table {
            entries: VecDeque::new(),
        }
    }
}

impl<V> Table<V> {
    /// An empty table.
    pub fn new() -> Table<V> {
        Table::default()
    }

    /// How many entries it holds, expired or not.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether it holds nothing.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Adds `value` under `secret`, expiring at `expires`. First the expired entries go, then
    /// the oldest until there is room.
    pub fn insert(&mut self, secret: &str, value: V, expires: u64, now: u64) {
        self.entries.retain(|e| e.expires >= now);
        while self.entries.len() >= MAX_ENTRIES {
            self.entries.pop_front();
        }
        self.entries.push_back(Entry {
            digest: digest(secret),
            expires,
            value,
        });
    }

    fn position(&self, secret: &str) -> Option<usize> {
        let wanted = digest(secret);
        self.entries.iter().position(|e| e.digest == wanted)
    }

    /// Removes the entry of `secret` and returns its value and expiry time, expired or not.
    pub fn take(&mut self, secret: &str) -> Option<(V, u64)> {
        let at = self.position(secret)?;
        self.entries.remove(at).map(|e| (e.value, e.expires))
    }

    /// The value of `secret` while it has not expired; an expired one is removed.
    pub fn get(&mut self, secret: &str, now: u64) -> Option<&V> {
        let at = self.position(secret)?;
        if self.entries[at].expires < now {
            self.entries.remove(at);
            return None;
        }
        Some(&self.entries[at].value)
    }
}

/// Base64url without padding.
pub fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// [`RANDOM_BYTES`] bytes from the system's random source, in base64url.
pub fn random() -> std::io::Result<String> {
    let mut bytes = [0u8; RANDOM_BYTES];
    getrandom::getrandom(&mut bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(b64(&bytes))
}

/// The PKCE challenge of a verifier: base64url of its SHA-256 (method `S256`).
pub fn challenge(verifier: &str) -> String {
    b64(&Sha256::digest(verifier.as_bytes()))
}

/// Whether two secrets are equal, comparing every byte whatever the first difference.
pub fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// The value of the cookie `name` in the `Cookie` headers of a request: each header is split
/// on `;`, each part at its first `=`, both sides trimmed; the last one of that name wins.
pub fn cookie(headers: &[&str], name: &str) -> Option<String> {
    let mut found = None;
    for part in headers.iter().flat_map(|h| h.split(';')) {
        if let Some((key, value)) = part.split_once('=') {
            if !key.trim().is_empty() && key.trim() == name {
                found = Some(value.trim().to_string());
            }
        }
    }
    found
}

/// A `Set-Cookie` value: for the whole site, out of reach of scripts, not sent with requests
/// from other sites except plain links, kept `max_age` seconds, and over HTTPS only when
/// `secure`.
pub fn set_cookie(name: &str, value: &str, max_age: u64, secure: bool) -> String {
    let secure = if secure { "; Secure" } else { "" };
    format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_expire_and_are_found_by_their_secret() {
        let mut table = Table::new();
        table.insert("a", 1, 100, 0);
        table.insert("b", 2, 200, 0);
        assert_eq!(table.get("a", 100), Some(&1));
        assert_eq!(table.get("x", 0), None);
        assert_eq!(table.get("a", 101), None, "expired");
        assert_eq!(table.len(), 1, "and removed");
        assert_eq!(table.take("b"), Some((2, 200)));
        assert_eq!(table.take("b"), None, "taken once");
        // An expired entry can still be taken: the caller tells it apart by its time.
        table.insert("c", 3, 50, 0);
        assert_eq!(table.take("c"), Some((3, 50)));
    }

    #[test]
    fn a_table_is_capped_and_swept() {
        let mut table = Table::new();
        for i in 0..MAX_ENTRIES + 5 {
            table.insert(&format!("s{i}"), i, 1_000, 0);
        }
        assert_eq!(table.len(), MAX_ENTRIES);
        assert!(table.get("s4", 0).is_none(), "the oldest went first");
        assert_eq!(table.get("s5", 0), Some(&5));
        // The expired ones go before any other.
        table.insert("late", 0, 5_000, 2_000);
        assert_eq!(table.len(), 1);
        assert!(!table.is_empty());
    }

    #[test]
    fn secrets_are_not_kept_as_they_are() {
        let mut table = Table::new();
        table.insert("the-secret", (), 1, 0);
        assert!(!format!("{table:?}").contains("the-secret"));
    }

    #[test]
    fn random_values_and_the_challenge() {
        let (a, b) = (random().unwrap(), random().unwrap());
        assert_eq!(a.len(), 43);
        assert_ne!(a, b);
        assert!(a
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        // RFC 7636, appendix B.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn secrets_are_compared_whole() {
        assert!(same("abc", "abc"));
        assert!(same("", ""));
        assert!(!same("abc", "abd"));
        assert!(!same("abc", "ab"));
        assert!(!same("", "a"));
    }

    #[test]
    fn cookies_are_read_and_written() {
        let headers = ["a=1; shape_sid = x=y ; b", "shape_login=s; shape_sid=z"];
        assert_eq!(cookie(&headers, "shape_sid").as_deref(), Some("z"));
        assert_eq!(cookie(&headers[..1], "shape_sid").as_deref(), Some("x=y"));
        assert_eq!(cookie(&headers, "shape_login").as_deref(), Some("s"));
        assert_eq!(cookie(&headers, "b"), None);
        assert_eq!(cookie(&[], "a"), None);
        assert_eq!(cookie(&["=v"], ""), None);
        assert_eq!(
            set_cookie("shape_sid", "v", 28800, false),
            "shape_sid=v; Path=/; HttpOnly; SameSite=Lax; Max-Age=28800"
        );
        assert_eq!(
            set_cookie("shape_login", "", 0, true),
            "shape_login=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0; Secure"
        );
    }
}
