//! Two fixed RSA keys for the sign-in tests, written as their two primes in hexadecimal.
//!
//! THESE ARE TEST KEYS. They protect nothing: they are public in this repository, and only sign
//! the tokens of the stand-in provider of the tests. They were made once with `openssl genrsa
//! 2048`; the `rsa` crate in this build cannot make keys, but it can sign with a given one
//! (PKCS#1 v1.5 signing needs no random numbers).
//!
//! Used by the unit tests of `src/service/auth` and by `tests/sign_in.rs`.

#![allow(dead_code)] // each user takes what it needs

use base64::Engine;
use rsa::{BoxedUint, Pkcs1v15Sign, PrivateKey};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// A test key: its two primes, in hexadecimal. The public exponent is 65537.
pub struct TestKey {
    p: &'static str,
    q: &'static str,
}

/// The key the stand-in provider publishes and signs with.
pub const KEY: TestKey = TestKey {
    p: concat!(
        "e8c82c5bbbfd8c04b059b983584f878a00b5c91573eead50c44a9a78e0660ce8",
        "a37e02e3412c4ea93cccb6bb70e1de46c8082b8d6c0f89965ce3d036f93c9ab9",
        "575c99cbd47cb0ceaa4dcc19ab5a6179cf635f6cab619e298a12c15574413002",
        "92fd4b285fd8608704736ea626827aa9dcda2dc81e1e4b978369d3385166b699",
    ),
    q: concat!(
        "dfcbfc8d374064f6fdbdf6863b6074c7beaa835e0c1ebb6eb25a37f25508a48e",
        "28b9ca9e00fe37027e16cc73d97466c3d3b02a707e2a3361fcef66a43d788145",
        "9518075d11d057458bed05da5aa732a5af9060a4267de2a2f7bb9e14b4da381f",
        "5f89f2c269cc4ec044a7d0e78820b7d70262fa130a939ab441befa9ece87c7cf",
    ),
};

/// Another key, which the provider does not publish: a token signed with it is forged.
pub const OTHER: TestKey = TestKey {
    p: concat!(
        "e73f4dd9cee93683faeded0988fea16efe4e65cab06bc777e9effdcd5ee22b00",
        "8dd931c19d8542fc092cc2d8e332bf461367e032f2001f5d7d7fb8498717e224",
        "9f4e042c80dce01dcd69d62b97f804a3afc6429eab7c6eb8243edce67c7690ae",
        "ec670a83b8dbb212ea457203ed45cdf930bb99b9f5f94d65520fd3123cea3151",
    ),
    q: concat!(
        "c2a0bbc0e95eaf00525229fb75f07ab0212e6c45fcf8139e2621f2c919b7e4b1",
        "82003e617c78cc38a307090a2d15c0bbc494b4ecb1ffe282c687240064ace53f",
        "81a72a71a6b39c3d80183b986bc3405980c7fc348243586ecedcf590fb1c6223",
        "2c5defc4b866da3979c2d7beecc69df6478a1d9d9e674fa41425afd8a467a2f9",
    ),
};

/// Base64url without padding, as tokens and keys are written.
pub fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn number(hex: &str) -> BoxedUint {
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hexadecimal"))
        .collect();
    BoxedUint::from_be_slice_vartime(&bytes)
}

impl TestKey {
    /// The private key, rebuilt from the primes.
    pub fn private(&self) -> PrivateKey {
        PrivateKey::from_p_q(number(self.p), number(self.q), BoxedUint::from(65537u32))
            .expect("a valid test key")
    }

    /// The public key as a JSON Web Key named `kid`, as a provider lists it.
    pub fn jwk(&self, kid: &str) -> Value {
        use rsa::traits::PublicKeyParts;
        let key = self.private();
        json!({
            "kty": "RSA",
            "kid": kid,
            "use": "sig",
            "alg": "RS256",
            "n": b64(&key.n().to_be_bytes_trimmed_vartime()),
            "e": b64(&key.e().to_be_bytes_trimmed_vartime()),
        })
    }

    /// A token with this header and these claims, signed with RS256.
    pub fn sign(&self, header: &Value, claims: &Value) -> String {
        let signed = format!(
            "{}.{}",
            b64(header.to_string().as_bytes()),
            b64(claims.to_string().as_bytes())
        );
        let digest = Sha256::digest(signed.as_bytes());
        let signature = self
            .private()
            .sign(Pkcs1v15Sign::new::<Sha256>(), &digest)
            .expect("signs");
        format!("{signed}.{}", b64(&signature))
    }

    /// A token with these claims, signed with RS256 under the key id `k1`.
    pub fn token(&self, claims: &Value) -> String {
        self.sign(
            &json!({ "alg": "RS256", "kid": "k1", "typ": "JWT" }),
            claims,
        )
    }
}
