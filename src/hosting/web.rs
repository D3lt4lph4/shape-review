//! Plain HTTP calls to a server named in the settings (the sign-in provider), through the `curl`
//! program: a GET, or a POST of a form. The whole request (address, headers and body) is written
//! to curl's standard input as a config file (`--config -`), so nothing of it, a secret least of
//! all, is on the command line, where other programs on the computer could see it.
//!
//! Every call: only `http` and `https`, redirects are not followed, at most [`MAX_TIME`], an
//! answer of at most [`MAX_BODY`] bytes, and curl's own settings file is not read.

use crate::hosting::proc::{self, Failure};
use anyhow::{bail, Result};
use std::process::Command;
use std::time::Duration;

/// How long one call may take.
pub const MAX_TIME: Duration = Duration::from_secs(10);

/// The largest answer accepted, in bytes.
pub const MAX_BODY: usize = 1 << 20;

/// The answer of a server: its HTTP status and body, whatever the status.
#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
}

/// GETs `url`, asking for JSON.
pub fn get(url: &str) -> Result<Reply> {
    call(url, None)
}

/// POSTs `form`, already encoded as `application/x-www-form-urlencoded`, to `url`.
pub fn post_form(url: &str, form: &str) -> Result<Reply> {
    call(url, Some(form))
}

/// The arguments curl is run with. They hold nothing of the request: that is on standard input.
/// `--disable` comes first, as curl requires, so that no `.curlrc` adds options.
pub fn arguments() -> Vec<String> {
    let max_time = MAX_TIME.as_secs().to_string();
    let max_body = MAX_BODY.to_string();
    [
        "--disable",
        "--config",
        "-",
        "--silent",
        "--show-error",
        "--globoff",
        "--proto",
        "=http,https",
        "--max-time",
        &max_time,
        "--max-filesize",
        &max_body,
        "--write-out",
        "\\n%{http_code}",
    ]
    .iter()
    .map(|a| a.to_string())
    .collect()
}

/// The config curl reads on its standard input: the address, the headers and, for a POST, the
/// body. Each value is quoted; a value holding a line break or another control character is
/// refused, as it could add options to the config. The address must be `http://` or
/// `https://`, and the body is sent as it is (`data-raw` never reads a file).
pub fn config(url: &str, form: Option<&str>) -> Result<String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        bail!("not an http or https address");
    }
    let mut text = format!("url = {}\n", quote(url)?);
    text.push_str("header = \"Accept: application/json\"\n");
    if let Some(form) = form {
        text.push_str("header = \"Content-Type: application/x-www-form-urlencoded\"\n");
        text.push_str(&format!("data-raw = {}\n", quote(form)?));
    }
    Ok(text)
}

fn quote(value: &str) -> Result<String> {
    if value.chars().any(char::is_control) {
        bail!("a request value holds control characters");
    }
    Ok(format!(
        "\"{}\"",
        value.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

/// Runs curl for one request and splits its output into the body and the status.
fn call(url: &str, form: Option<&str>) -> Result<Reply> {
    let config = config(url, form)?;
    let mut command = Command::new("curl");
    command.args(arguments());
    let done = match proc::run(
        command,
        Some(config.as_bytes()),
        MAX_TIME + Duration::from_secs(5),
    ) {
        Ok(done) => done,
        Err(Failure::NotFound) => bail!("curl is not installed"),
        Err(failure) => bail!("curl {failure}"),
    };
    if !done.status.success() {
        bail!("{}", done.error_line(false));
    }
    reply_of(done.stdout)
}

/// The body and the status from curl's output: the body, a line break, then the status.
fn reply_of(mut out: Vec<u8>) -> Result<Reply> {
    let Some(at) = out.iter().rposition(|&b| b == b'\n') else {
        bail!("curl gave no status");
    };
    let status = std::str::from_utf8(&out[at + 1..])
        .ok()
        .and_then(|s| s.trim().parse::<u16>().ok())
        .filter(|&s| s > 0);
    let Some(status) = status else {
        bail!("no answer");
    };
    out.truncate(at);
    if out.len() > MAX_BODY {
        bail!("the answer is larger than {MAX_BODY} bytes");
    }
    Ok(Reply { status, body: out })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_is_in_the_config_and_never_in_the_arguments() {
        let form = "grant_type=authorization_code&code=CODE-123&client_secret=S%22cret";
        let config = config("http://kc:8080/realms/a/token", Some(form)).unwrap();
        assert_eq!(
            config,
            "url = \"http://kc:8080/realms/a/token\"\n\
             header = \"Accept: application/json\"\n\
             header = \"Content-Type: application/x-www-form-urlencoded\"\n\
             data-raw = \"grant_type=authorization_code&code=CODE-123&client_secret=S%22cret\"\n"
        );
        let arguments = arguments();
        assert_eq!(arguments[0], "--disable");
        for argument in &arguments {
            assert!(!argument.contains("CODE-123") && !argument.contains("cret"));
            assert!(!argument.contains("http://"), "{argument}");
        }
        assert!(arguments
            .windows(2)
            .any(|w| w == ["--proto", "=http,https"]));
        assert!(!arguments.iter().any(|a| a == "-L" || a == "--location"));
    }

    #[test]
    fn only_http_addresses_and_no_control_characters() {
        for bad in [
            "ftp://x/y",
            "-K/etc/x",
            "--config=x",
            "file:///x",
            " http://x",
        ] {
            assert!(config(bad, None).is_err(), "{bad}");
        }
        assert!(config("http://x/\nurl = \"http://evil\"", None).is_err());
        assert!(config("http://x/", Some("a=1\r\nb")).is_err());
        let get = config("https://x/a\"b\\c", None).unwrap();
        assert_eq!(
            get,
            "url = \"https://x/a\\\"b\\\\c\"\nheader = \"Accept: application/json\"\n"
        );
    }

    #[test]
    fn the_status_is_split_from_the_body() {
        let reply = reply_of(b"{\"a\":\"x\ny\"}\n404".to_vec()).unwrap();
        assert_eq!(
            (reply.status, &reply.body[..]),
            (404, &b"{\"a\":\"x\ny\"}"[..])
        );
        assert_eq!(reply_of(b"\n200".to_vec()).unwrap().body, b"");
        assert!(reply_of(b"no status".to_vec()).is_err());
        assert!(reply_of(b"body\n000".to_vec()).is_err());
        let mut large = vec![b'a'; MAX_BODY + 1];
        large.extend_from_slice(b"\n200");
        assert!(reply_of(large).is_err());
    }
}
