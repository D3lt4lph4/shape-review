//! One HTTPS GET through the `curl` program, with the request (URL and headers, so the token
//! too) written to curl's standard input as a config file (`--config -`): nothing secret is on
//! the command line, where other programs on the computer could see it.

use crate::hosting::proc::{self, Failure};
use anyhow::{bail, Result};
use std::process::Command;
use std::time::Duration;

/// How long one request may take, in seconds.
const MAX_TIME: u64 = 30;

/// GETs `url` with `headers` (`Name: value`) and returns the body of a 2xx answer. Any other
/// answer is an error with its status and the API's message, never the headers.
pub fn get(url: &str, headers: &[&str]) -> Result<String> {
    if !url.starts_with("https://") {
        bail!("only https is used for an API");
    }
    let config = config(url, headers)?;
    let mut command = Command::new("curl");
    command
        .args([
            "--config",
            "-",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
        ])
        .args(["--max-time", &MAX_TIME.to_string()])
        .args(["--write-out", "\\n%{http_code}"]);
    let done = match proc::run(
        command,
        Some(config.as_bytes()),
        Duration::from_secs(MAX_TIME + 10),
    ) {
        Ok(done) => done,
        Err(Failure::NotFound) => bail!("curl is not installed"),
        Err(failure) => bail!("curl {failure}"),
    };
    if !done.status.success() {
        bail!("curl failed: {}", done.error_line(false));
    }
    let text = String::from_utf8_lossy(&done.stdout);
    let (body, code) = text.rsplit_once('\n').unwrap_or(("", text.as_ref()));
    let code: u16 = code.trim().parse().unwrap_or(0);
    if !(200..300).contains(&code) {
        bail!("HTTP {code}{}", api_message(body));
    }
    Ok(body.to_string())
}

/// The curl config holding the URL and headers, each value quoted and escaped. A value with a
/// line break or another control character is refused: it could add options to the config.
fn config(url: &str, headers: &[&str]) -> Result<String> {
    let mut text = format!("url = {}\n", quote(url)?);
    for header in headers {
        text.push_str(&format!("header = {}\n", quote(header)?));
    }
    Ok(text)
}

fn quote(value: &str) -> Result<String> {
    if value.chars().any(char::is_control) {
        bail!("a request value holds control characters (check the token)");
    }
    Ok(format!(
        "\"{}\"",
        value.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

/// `: <message>` from an API error body (`{"message": "Bad credentials"}`), short.
fn api_message(body: &str) -> String {
    let value: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let message = value
        .get("message")
        .or_else(|| value.get("error"))
        .map(|m| m.as_str().map_or_else(|| m.to_string(), str::to_string));
    match message {
        Some(m) => format!(": {}", m.chars().take(120).collect::<String>()),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_config_quotes_values_and_refuses_line_breaks() {
        let text = config("https://h/x?a=1&b=2", &["PRIVATE-TOKEN: ab\"c\\d"]).expect("valid");
        assert_eq!(
            text,
            "url = \"https://h/x?a=1&b=2\"\nheader = \"PRIVATE-TOKEN: ab\\\"c\\\\d\"\n"
        );
        assert!(config(
            "https://h/x",
            &["Authorization: Bearer x\nurl = \"https://evil\""]
        )
        .is_err());
    }

    #[test]
    fn api_errors_are_short() {
        assert_eq!(
            api_message(r#"{"message": "Bad credentials"}"#),
            ": Bad credentials"
        );
        assert_eq!(
            api_message(r#"{"message": {"base": ["x"]}}"#),
            r#": {"base":["x"]}"#
        );
        assert_eq!(api_message("<html>"), "");
    }

    #[test]
    fn plain_http_is_refused() {
        assert!(get("http://h/x", &[]).is_err());
    }
}
