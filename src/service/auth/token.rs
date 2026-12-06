//! The check of a token signed by the provider (a JSON Web Token): its three parts, its header
//! (RS256 and a key id, nothing else), its signature against one of the provider's RSA keys, its
//! issuer and times; then, for the ID token of a sign-in, its audience, nonce and subject; and
//! the roles it carries.

use anyhow::{bail, Result};
use base64::Engine;
use rsa::{BoxedUint, Pkcs1v15Sign, PublicKey};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// How far the clocks of the service and the provider may disagree, in seconds.
pub const SKEW_S: f64 = 60.0;

/// The smallest RSA key accepted, in bits.
pub const MIN_KEY_BITS: usize = 2048;

/// The longest display name kept, in characters.
pub const NAME_LIMIT: usize = 80;

/// A token split into its parts, read but not checked yet.
#[derive(Debug)]
pub struct Token {
    pub header: Value,
    pub claims: Value,
    /// The first two parts as they came, `header.claims`: what the signature covers.
    signed: String,
    signature: Vec<u8>,
}

fn decode(part: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(part)
        .ok()
}

/// Splits a token into its three parts and reads the header and the claims.
pub fn read(text: &str) -> Result<Token> {
    let parts: Vec<&str> = text.split('.').collect();
    let [header, claims, signature] = parts[..] else {
        bail!("not a signed token");
    };
    let json = |part: &str| decode(part).and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let (Some(head), Some(body)) = (json(header), json(claims)) else {
        bail!("the token is not readable");
    };
    Ok(Token {
        header: head,
        claims: body,
        signed: format!("{header}.{claims}"),
        // A signature that is not base64url is a wrong signature, found when it is checked.
        signature: decode(signature).unwrap_or_default(),
    })
}

impl Token {
    /// The id of the key the token says it is signed with, when its algorithm is exactly RS256
    /// (never `none`, never HS256 or any other).
    pub fn rs256_kid(&self) -> Result<&str> {
        let alg = self.header.get("alg").and_then(Value::as_str);
        match (alg, self.header.get("kid").and_then(Value::as_str)) {
            (Some("RS256"), Some(kid)) => Ok(kid),
            _ => bail!("the token is not signed with RS256"),
        }
    }

    /// Whether the signature is that of `key` over the first two parts: RSASSA-PKCS1-v1_5 with
    /// SHA-256.
    pub fn signed_by(&self, key: &PublicKey) -> bool {
        let digest = Sha256::digest(self.signed.as_bytes());
        key.verify(Pkcs1v15Sign::new::<Sha256>(), &digest, &self.signature)
            .is_ok()
    }
}

/// The checks of every token once its signature is good: from `issuer`, `exp` present and not
/// passed, `nbf` (when there is one) reached, both with [`SKEW_S`] of tolerance; `now_s` is the
/// time in seconds.
pub fn check_claims(claims: &Value, issuer: &str, now_s: f64) -> Result<()> {
    if claims.get("iss").and_then(Value::as_str) != Some(issuer) {
        bail!("the token is from another issuer");
    }
    match claims.get("exp").and_then(Value::as_f64) {
        Some(exp) if exp + SKEW_S >= now_s => {}
        _ => bail!("the token has expired"),
    }
    if let Some(nbf) = claims.get("nbf").and_then(Value::as_f64) {
        if nbf - SKEW_S > now_s {
            bail!("the token is not valid yet");
        }
    }
    Ok(())
}

/// The checks of the ID token of a sign-in: for `client_id` (and, among several audiences,
/// handed to it), answering the sign-in that sent `nonce`, and naming someone.
pub fn check_id(claims: &Value, client_id: &str, nonce: &str) -> Result<()> {
    let audiences: Vec<&Value> = match claims.get("aud") {
        Some(Value::Array(list)) => list.iter().collect(),
        Some(one) => vec![one],
        None => vec![&Value::Null],
    };
    let for_us = audiences.iter().any(|a| a.as_str() == Some(client_id));
    let handed =
        audiences.len() == 1 || claims.get("azp").and_then(Value::as_str) == Some(client_id);
    if !for_us || !handed {
        bail!("the token is for another client");
    }
    if claims.get("nonce").and_then(Value::as_str) != Some(nonce) {
        bail!("the token answers another sign-in");
    }
    if !claims
        .get("sub")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty())
    {
        bail!("the token names nobody");
    }
    Ok(())
}

/// The roles a token gives: those of the realm, those of `client_id`, and a plain `roles` list.
pub fn roles(claims: &Value, client_id: &str) -> Vec<String> {
    let lists = [
        claims.pointer("/realm_access/roles"),
        claims
            .get("resource_access")
            .and_then(|r| r.get(client_id))
            .and_then(|c| c.get("roles")),
        claims.get("roles"),
    ];
    lists
        .into_iter()
        .flatten()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

/// The name shown for the account: the first of `preferred_username`, `name`, `email` and `sub`
/// that is a non-empty text, at most [`NAME_LIMIT`] characters.
pub fn display_name(claims: &Value) -> String {
    ["preferred_username", "name", "email", "sub"]
        .iter()
        .filter_map(|k| claims.get(*k).and_then(Value::as_str))
        .find(|s| !s.is_empty())
        .unwrap_or("")
        .chars()
        .take(NAME_LIMIT)
        .collect()
}

/// The RSA public key of a JSON Web Key, from its `n` and `e` (base64url without padding); `None`
/// when they are missing, not readable, or the key is under [`MIN_KEY_BITS`].
pub fn public_key(jwk: &Value) -> Option<PublicKey> {
    let number = |name: &str| {
        let bytes = decode(jwk.get(name)?.as_str()?)?;
        Some(BoxedUint::from_be_slice_vartime(&bytes))
    };
    let (n, e) = (number("n")?, number("e")?);
    PublicKey::new_with_size_limits(n, e, MIN_KEY_BITS..=PublicKey::MAX_SIZE).ok()
}

/// The signing keys of a key set, by id: the RSA keys with a key id, whose use is signing or not
/// said. A key that cannot be read is left out.
pub fn signing_keys(set: &Value) -> Vec<(String, PublicKey)> {
    let Some(keys) = set.get("keys").and_then(Value::as_array) else {
        return Vec::new();
    };
    keys.iter()
        .filter(|k| k.get("kty").and_then(Value::as_str) == Some("RSA"))
        .filter(|k| match k.get("use") {
            None | Some(Value::Null) => true,
            Some(Value::String(u)) => u.is_empty() || u == "sig",
            Some(_) => false,
        })
        .filter_map(|k| {
            let kid = k.get("kid")?.as_str().filter(|s| !s.is_empty())?;
            Some((kid.to_string(), public_key(k)?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::auth::test_key::{b64, KEY, OTHER};
    use serde_json::json;

    const ISSUER: &str = "http://kc/realms/shape";
    const NOW: f64 = 1_800_000_000.0;

    fn key() -> PublicKey {
        public_key(&KEY.jwk("k1")).unwrap()
    }

    fn claims() -> Value {
        json!({ "iss": ISSUER, "aud": "shape-review", "sub": "u-1", "exp": NOW + 300.0, "nonce": "n-1" })
    }

    #[test]
    fn a_token_signed_with_the_key_passes() {
        let token = read(&KEY.token(&claims())).unwrap();
        assert_eq!(token.rs256_kid().unwrap(), "k1");
        assert!(token.signed_by(&key()));
        check_claims(&token.claims, ISSUER, NOW).unwrap();
        check_id(&token.claims, "shape-review", "n-1").unwrap();
    }

    #[test]
    fn a_forged_or_tampered_signature_fails() {
        let forged = read(&OTHER.token(&claims())).unwrap();
        assert!(!forged.signed_by(&key()));
        let good = KEY.token(&claims());
        let parts: Vec<&str> = good.split('.').collect();
        // Other claims under the signature of the first ones.
        let mut changed = claims();
        changed["sub"] = json!("admin");
        let swapped = format!(
            "{}.{}.{}",
            parts[0],
            b64(changed.to_string().as_bytes()),
            parts[2]
        );
        assert!(!read(&swapped).unwrap().signed_by(&key()));
        // One bit of the signature flipped.
        let mut signature = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(parts[2])
            .unwrap();
        signature[10] ^= 1;
        let flipped = format!("{}.{}.{}", parts[0], parts[1], b64(&signature));
        assert!(!read(&flipped).unwrap().signed_by(&key()));
        // A signature that is not base64url, or none.
        for bad in ["***", ""] {
            let text = format!("{}.{}.{bad}", parts[0], parts[1]);
            assert!(!read(&text).unwrap().signed_by(&key()));
        }
    }

    /// HMAC-SHA256, for the forged HS256 token below.
    fn hmac(secret: &[u8], message: &[u8]) -> Vec<u8> {
        let mut block = [0u8; 64];
        if secret.len() > 64 {
            block[..32].copy_from_slice(&Sha256::digest(secret));
        } else {
            block[..secret.len()].copy_from_slice(secret);
        }
        let pad = |byte: u8| block.iter().map(|b| b ^ byte).collect::<Vec<u8>>();
        let inner = Sha256::digest([pad(0x36), message.to_vec()].concat());
        Sha256::digest([pad(0x5c), inner.to_vec()].concat()).to_vec()
    }

    #[test]
    fn only_rs256_with_a_key_id_is_accepted() {
        let body = b64(claims().to_string().as_bytes());
        let with = |header: Value, signature: &str| {
            format!("{}.{body}.{signature}", b64(header.to_string().as_bytes()))
        };
        for header in [
            json!({ "alg": "none", "kid": "k1" }),
            json!({ "alg": "none" }),
            json!({ "alg": "HS256", "kid": "k1" }),
            json!({ "alg": "RS512", "kid": "k1" }),
            json!({ "alg": "rs256", "kid": "k1" }),
            json!({ "alg": "PS256", "kid": "k1" }),
            json!({ "alg": "RS256" }),
            json!({ "alg": "RS256", "kid": 1 }),
            json!({ "kid": "k1" }),
        ] {
            let token = read(&with(header.clone(), "")).unwrap();
            assert_eq!(
                token.rs256_kid().unwrap_err().to_string(),
                "the token is not signed with RS256",
                "{header}"
            );
        }
        // HS256 signed with the provider's public key as the secret: refused by its header,
        // and its signature is not an RSA signature either.
        let header = json!({ "alg": "HS256", "kid": "k1", "typ": "JWT" });
        let head = b64(header.to_string().as_bytes());
        let public = KEY.jwk("k1").to_string();
        let mac = hmac(public.as_bytes(), format!("{head}.{body}").as_bytes());
        let forged = read(&format!("{head}.{body}.{}", b64(&mac))).unwrap();
        assert!(forged.rs256_kid().is_err());
        assert!(!forged.signed_by(&key()));
    }

    #[test]
    fn a_token_must_have_three_readable_parts() {
        for text in ["", "a", "a.b", "a.b.c.d", "undefined"] {
            assert_eq!(
                read(text).unwrap_err().to_string(),
                "not a signed token",
                "{text}"
            );
        }
        for text in [
            "!.e30.x",
            "e30.!.x",
            "e30..x",
            ".e30.x",
            "bm90IGpzb24.e30.x",
        ] {
            assert_eq!(
                read(text).unwrap_err().to_string(),
                "the token is not readable",
                "{text}"
            );
        }
    }

    #[test]
    fn issuer_and_times() {
        let check = |c: Value| check_claims(&c, ISSUER, NOW).map_err(|e| e.to_string());
        assert!(check(claims()).is_ok());
        let with = |key: &str, value: Value| {
            let mut c = claims();
            c[key] = value;
            c
        };
        assert_eq!(
            check(with("iss", json!("http://evil.example/realms/shape"))).unwrap_err(),
            "the token is from another issuer"
        );
        assert_eq!(
            check(with("iss", json!(null))).unwrap_err(),
            "the token is from another issuer"
        );
        let expired = "the token has expired";
        assert_eq!(check(with("exp", json!(NOW - 61.0))).unwrap_err(), expired);
        assert!(check(with("exp", json!(NOW - 59.0))).is_ok());
        assert_eq!(
            check(with("exp", json!("9999999999"))).unwrap_err(),
            expired
        );
        let mut no_exp = claims();
        no_exp.as_object_mut().unwrap().remove("exp");
        assert_eq!(check(no_exp).unwrap_err(), expired);
        assert_eq!(
            check(with("nbf", json!(NOW + 61.0))).unwrap_err(),
            "the token is not valid yet"
        );
        assert!(check(with("nbf", json!(NOW + 59.0))).is_ok());
        assert!(check(with("nbf", json!("later"))).is_ok());
    }

    #[test]
    fn audience_nonce_and_subject() {
        let check = |c: Value| check_id(&c, "shape-review", "n-1").map_err(|e| e.to_string());
        let with = |key: &str, value: Value| {
            let mut c = claims();
            c[key] = value;
            c
        };
        let other = "the token is for another client";
        assert_eq!(
            check(with("aud", json!("another-client"))).unwrap_err(),
            other
        );
        assert_eq!(check(with("aud", json!(null))).unwrap_err(), other);
        assert_eq!(
            check(with("aud", json!(["another-client"]))).unwrap_err(),
            other
        );
        assert!(check(with("aud", json!(["shape-review"]))).is_ok());
        // Several audiences: the token must be handed to this client.
        let both = with("aud", json!(["account", "shape-review"]));
        assert_eq!(check(both.clone()).unwrap_err(), other);
        let mut handed = both;
        handed["azp"] = json!("shape-review");
        assert!(check(handed.clone()).is_ok());
        handed["azp"] = json!("account");
        assert_eq!(check(handed).unwrap_err(), other);
        let mut no_aud = claims();
        no_aud.as_object_mut().unwrap().remove("aud");
        assert_eq!(check(no_aud).unwrap_err(), other);
        let replayed = "the token answers another sign-in";
        assert_eq!(
            check(with("nonce", json!("replayed"))).unwrap_err(),
            replayed
        );
        assert_eq!(check(with("nonce", json!(null))).unwrap_err(), replayed);
        let nobody = "the token names nobody";
        for sub in [json!(""), json!(null), json!(7)] {
            assert_eq!(check(with("sub", sub)).unwrap_err(), nobody);
        }
    }

    #[test]
    fn roles_come_from_three_places() {
        let claims = json!({
            "realm_access": { "roles": ["a", 3, "b"] },
            "resource_access": { "shape-review": { "roles": ["c"] }, "other": { "roles": ["x"] } },
            "roles": ["d"],
        });
        assert_eq!(roles(&claims, "shape-review"), ["a", "b", "c", "d"]);
        assert!(roles(
            &json!({ "roles": "admin", "realm_access": { "roles": {} } }),
            "c"
        )
        .is_empty());
    }

    #[test]
    fn the_name_shown() {
        assert_eq!(
            display_name(&json!({ "preferred_username": "ann", "name": "Ann" })),
            "ann"
        );
        assert_eq!(
            display_name(&json!({ "preferred_username": "", "email": "a@b", "sub": "u" })),
            "a@b"
        );
        assert_eq!(display_name(&json!({ "sub": "u-1" })), "u-1");
        assert_eq!(
            display_name(&json!({ "name": "é".repeat(100) }))
                .chars()
                .count(),
            80
        );
    }

    #[test]
    fn only_rsa_signing_keys_of_2048_bits_or_more() {
        let mut small = KEY.jwk("small");
        // The same key with its modulus cut to 1024 bits: refused for its size.
        let n = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(small["n"].as_str().unwrap())
            .unwrap();
        small["n"] = json!(b64(&n[..128]));
        let mut enc = KEY.jwk("enc");
        enc["use"] = json!("enc");
        let mut no_use = KEY.jwk("plain");
        no_use.as_object_mut().unwrap().remove("use");
        let mut ec = KEY.jwk("ec");
        ec["kty"] = json!("EC");
        let mut no_kid = KEY.jwk("");
        no_kid.as_object_mut().unwrap().remove("kid");
        let mut broken = KEY.jwk("broken");
        broken["n"] = json!("!!");
        let set = json!({ "keys": [KEY.jwk("k1"), small, enc, no_use, ec, no_kid, broken, OTHER.jwk("k2")] });
        let ids: Vec<String> = signing_keys(&set).into_iter().map(|(k, _)| k).collect();
        assert_eq!(ids, ["k1", "plain", "k2"]);
        assert!(signing_keys(&json!({})).is_empty());
        assert!(signing_keys(&json!({ "keys": "x" })).is_empty());
    }
}
