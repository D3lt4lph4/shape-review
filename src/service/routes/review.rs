//! `GET` and `PUT /api/repos/{name}/review`: the reader's marks and notes of a repository, kept
//! in its folder. Each account has its own file, `review.<account>.json`; without an account (no
//! sign-in) there is the shared `review.json`.

use crate::review::mrs::index::INDEX_FILE;
use crate::service::http::{Answer, Incoming};
use crate::service::routes::repos;
use crate::service::Context;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

/// The most a review state may weigh, in bytes.
pub const LIMIT: usize = 1 << 20;

/// The file kept without an account, and the one an account without a file of its own starts from.
pub const SHARED_FILE: &str = "review.json";

/// How the file of an account is told apart from another's when its id is not a plain name.
fn account_key(account: &str) -> String {
    let plain = !account.is_empty()
        && account.len() <= 64
        && account
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if plain {
        return account.to_string();
    }
    Sha256::digest(account.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The name of the review file of `account`: `review.<key>.json`, where the key is the account's
/// id when it is 1 to 64 letters, digits, `_` or `-`, else the SHA-256 of the id in hex; the
/// shared file without an account.
pub fn file_name(account: Option<&str>) -> String {
    match account {
        Some(account) => format!("review.{}.json", account_key(account)),
        None => SHARED_FILE.to_string(),
    }
}

/// Answers a request for the review state of the repository `name`, for `account`.
pub fn review(ctx: &Context, request: &mut Incoming, name: &str, account: Option<&str>) -> Answer {
    let dir = match repos::dir_of(ctx, name) {
        Ok(dir) => dir,
        Err(refused) => return refused,
    };
    let data = crate::review::sync::data_dir(&ctx.home);
    let (Some(own), Some(shared)) = (
        crate::service::store::file_in(&data, &dir, &file_name(account)),
        crate::service::store::file_in(&data, &dir, SHARED_FILE),
    ) else {
        return Answer::error(500, "the review file is not inside the data folder");
    };
    match request.method.as_str() {
        "GET" => read(&own, &shared),
        "PUT" => {
            if !dir.join(INDEX_FILE).is_file() {
                return Answer::error(404, "this repository has not been synced yet");
            }
            match request.json_body(&ctx.allowed, LIMIT) {
                Ok(state) => write(&own, &Value::Object(state)),
                Err(refused) => refused,
            }
        }
        _ => Answer::error(405, "method not allowed"),
    }
}

/// The state in `own`, else the shared one, else `{}`.
fn read(own: &Path, shared: &Path) -> Answer {
    let from = if own.is_file() { own } else { shared };
    match std::fs::read(from) {
        Ok(bytes) => Answer::new(200, "application/json", bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Answer::json(200, &json!({})),
        Err(_) => Answer::error(500, "the review state cannot be read"),
    }
}

/// Writes the state to a temporary file next to `file`, then renames it over `file`.
fn write(file: &Path, state: &Value) -> Answer {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let temporary = file.with_extension(format!(
        "json.{}.{}.tmp",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    let done = serde_json::to_string_pretty(state)
        .map_err(std::io::Error::other)
        .and_then(|text| std::fs::write(&temporary, text))
        .and_then(|_| std::fs::rename(&temporary, file));
    match done {
        Ok(()) => Answer::new(204, "application/json", Vec::new()),
        Err(_) => {
            let _ = std::fs::remove_file(&temporary);
            Answer::error(500, "the review state could not be saved")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::store::TestDir;

    #[test]
    fn the_file_of_an_account() {
        assert_eq!(file_name(None), "review.json");
        assert_eq!(file_name(Some("abc-DEF_09")), "review.abc-DEF_09.json");
        let longest = "a".repeat(64);
        assert_eq!(file_name(Some(&longest)), format!("review.{longest}.json"));
        // Anything else is hashed: empty, too long, or not plain (an e-mail, a path).
        assert_eq!(
            file_name(Some("")),
            "review.e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855.json"
        );
        assert_eq!(
            file_name(Some(&"a".repeat(65))),
            "review.635361c48bb9eab14198e76ea8ab7f1a41685d6ad62aa9146d301d4f17eb0ae0.json"
        );
        assert_eq!(
            file_name(Some("a@b")),
            "review.7508d8b5018ea640b85269861a101203f0c26900555268e930025dac844b0f35.json"
        );
        for hostile in ["../x", "a/b", "a.b", "é"] {
            let name = file_name(Some(hostile));
            let key = name.strip_prefix("review.").unwrap();
            let key = key.strip_suffix(".json").unwrap();
            assert!(key.len() == 64 && key.chars().all(|c| c.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn an_account_starts_from_the_shared_file_then_has_its_own() {
        let dir = TestDir::new("review-state");
        let own = dir.0.join("review.me.json");
        let shared = dir.0.join(SHARED_FILE);
        let state = |a: &Answer| serde_json::from_slice::<Value>(&a.body).unwrap();
        assert_eq!(state(&read(&own, &shared)), json!({}));
        dir.write(SHARED_FILE, r#"{"marks":1}"#);
        assert_eq!(state(&read(&own, &shared)), json!({ "marks": 1 }));
        assert_eq!(write(&own, &json!({ "marks": 2 })).status, 204);
        assert_eq!(state(&read(&own, &shared)), json!({ "marks": 2 }));
        assert_eq!(state(&read(&shared, &shared)), json!({ "marks": 1 }));
        let left: Vec<_> = std::fs::read_dir(&dir.0).unwrap().collect();
        assert_eq!(left.len(), 2, "no temporary file is left");
    }
}
