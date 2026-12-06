//! Where a repository comes from: a clone URL (`ssh://`, `git@host:path`, `https://`) or the path
//! of a clone already on this computer, and what can be told from a URL (its host and project).
//!
//! These values end up as arguments to `git`, so anything git could read as an option or as
//! another transport (`ext::`, `file://`, `<helper>::<address>`) is refused here.

use anyhow::{bail, Result};
use std::path::{Path, PathBuf};

/// A repository's source, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A clone URL.
    Url(Url),
    /// A clone on this computer, which is only ever read (fetched from).
    Path(PathBuf),
}

/// A clone URL, split into what is needed to reach the platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Url {
    /// The URL as written.
    pub text: String,
    /// `ssh` (for `ssh://` and `git@host:path`) or `https`.
    pub scheme: &'static str,
    /// The host name, without user or port: `github.com`.
    pub host: String,
    /// The port, when the URL names one.
    pub port: Option<u16>,
    /// The path on the host without leading or trailing `/` and without `.git`:
    /// `owner/name`, `group/subgroup/name`.
    pub path: String,
}

impl Source {
    /// Checks a source as written in the settings or on the command line.
    pub fn parse(text: &str) -> Result<Source> {
        check_plain(text, "source")?;
        let lower = text.to_ascii_lowercase();
        if lower.starts_with("ssh://") || lower.starts_with("https://") {
            return parse_url(text).map(Source::Url);
        }
        if text.contains("::") || lower.contains("://") {
            bail!("`{text}` is not a supported source: use ssh://, git@host:path, https:// or a local folder");
        }
        if is_absolute_path(text) {
            return Ok(Source::Path(PathBuf::from(text)));
        }
        if let Some(url) = parse_scp(text) {
            return Ok(Source::Url(url));
        }
        bail!("`{text}` is not a supported source: use ssh://, git@host:path, https:// or the absolute path of a local clone")
    }

    /// The source as it may be shown or written to a file: a password or token in an https URL
    /// is taken out.
    pub fn display(&self) -> String {
        match self {
            Source::Path(path) => path.display().to_string(),
            Source::Url(url) => strip_credentials(&url.text),
        }
    }

    /// The text given to git.
    pub fn git_arg(&self) -> String {
        match self {
            Source::Path(path) => path.display().to_string(),
            Source::Url(url) => url.text.clone(),
        }
    }

    /// `url` or `path`.
    pub fn kind(&self) -> &'static str {
        match self {
            Source::Url(_) => "url",
            Source::Path(_) => "path",
        }
    }
}

/// Refuses text git could take for an option, or that holds control characters.
pub fn check_plain(text: &str, what: &str) -> Result<()> {
    if text.trim().is_empty() {
        bail!("the {what} is empty");
    }
    if text.starts_with('-') {
        bail!("the {what} `{text}` starts with `-`");
    }
    if text.chars().any(char::is_control) {
        bail!("the {what} holds control characters");
    }
    Ok(())
}

/// `C:\x`, `C:/x`, `\\server\share` or `/x`.
fn is_absolute_path(text: &str) -> bool {
    let b = text.as_bytes();
    let drive =
        b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/');
    drive || text.starts_with('/') || text.starts_with("\\\\") || Path::new(text).is_absolute()
}

/// `ssh://[user@]host[:port]/path` or `https://[user[:password]@]host[:port]/path`.
fn parse_url(text: &str) -> Result<Url> {
    let (scheme, rest) = text.split_once("://").expect("checked by the caller");
    let scheme = if scheme.eq_ignore_ascii_case("ssh") {
        "ssh"
    } else {
        "https"
    };
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let (host, port) = match host_port.rsplit_once(':') {
        Some((host, port)) => match port.parse::<u16>() {
            Ok(port) => (host, Some(port)),
            Err(_) => bail!(
                "`{}` has a port that is not a number",
                strip_credentials(text)
            ),
        },
        None => (host_port, None),
    };
    check_host(host)?;
    let path = clean_path(path);
    if path.is_empty() {
        bail!(
            "`{}` names no repository on its host",
            strip_credentials(text)
        );
    }
    Ok(Url {
        text: text.to_string(),
        scheme,
        host: host.to_ascii_lowercase(),
        port,
        path,
    })
}

/// `user@host:path` (the form `git@github.com:owner/name.git`).
fn parse_scp(text: &str) -> Option<Url> {
    let (user_host, path) = text.split_once(':')?;
    let (user, host) = user_host.split_once('@')?;
    if user.is_empty() || user_host.contains('/') || check_host(host).is_err() {
        return None;
    }
    let path = clean_path(path);
    (!path.is_empty()).then(|| Url {
        text: text.to_string(),
        scheme: "ssh",
        host: host.to_ascii_lowercase(),
        port: None,
        path,
    })
}

/// A host name: letters, digits, `.` and `-`, not starting with either of the last two.
pub fn check_host(host: &str) -> Result<()> {
    let ok = !host.is_empty()
        && !host.starts_with(['-', '.'])
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'));
    if !ok {
        bail!("`{host}` is not a host name");
    }
    Ok(())
}

/// The path part without leading or trailing `/` and without a `.git` ending.
fn clean_path(path: &str) -> String {
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    path.trim_matches('/').to_string()
}

/// The URL without a password (or token) in it: `https://user:secret@host/x` becomes
/// `https://host/x`; the user of an ssh URL (`git@`) stays, its password does not.
pub fn strip_credentials(text: &str) -> String {
    let Some((scheme, rest)) = text.split_once("://") else {
        return text.to_string();
    };
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let Some((user_info, host)) = authority.rsplit_once('@') else {
        return text.to_string();
    };
    if scheme.eq_ignore_ascii_case("ssh") {
        let user = user_info.split(':').next().unwrap_or("");
        return format!("{scheme}://{user}@{host}{path}");
    }
    format!("{scheme}://{host}{path}")
}

/// Checks a project path on a platform: `owner/name` or `group/subgroup/name`, each part made
/// of letters, digits, `.`, `_` and `-`, not starting with `.` or `-`.
pub fn check_project(path: &str) -> Result<()> {
    let parts: Vec<&str> = path.split('/').collect();
    let part_ok = |p: &&str| {
        !p.is_empty()
            && !p.starts_with(['.', '-'])
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    if parts.len() < 2 || !parts.iter().all(part_ok) {
        bail!("`{path}` is not a project path such as owner/name or group/subgroup/name");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        match Source::parse(text).expect("valid") {
            Source::Url(url) => url,
            Source::Path(p) => panic!("read as a path: {}", p.display()),
        }
    }

    #[test]
    fn ssh_and_https_forms_give_host_and_project() {
        let u = url("git@github.com:D3lt4lph4/btlr.git");
        assert_eq!(
            (u.scheme, u.host.as_str(), u.path.as_str()),
            ("ssh", "github.com", "D3lt4lph4/btlr")
        );
        let u = url("ssh://git@gitlab.example.com:2222/group/sub/name.git");
        assert_eq!(
            (u.host.as_str(), u.port, u.path.as_str()),
            ("gitlab.example.com", Some(2222), "group/sub/name")
        );
        let u = url("https://gitlab.com/group/subgroup/name/");
        assert_eq!(
            (u.scheme, u.path.as_str()),
            ("https", "group/subgroup/name")
        );
        let u = url("https://ann:s3cret@git.example.com:8443/o/r.git");
        assert_eq!(
            (u.host.as_str(), u.port, u.path.as_str()),
            ("git.example.com", Some(8443), "o/r")
        );
        assert_eq!(
            Source::Url(u).display(),
            "https://git.example.com:8443/o/r.git"
        );
    }

    #[test]
    fn local_paths_are_paths() {
        for text in [
            r"C:\Users\Ann\git\my repo",
            "C:/x",
            "/home/ann/x",
            r"\\server\share\x",
        ] {
            assert!(matches!(Source::parse(text), Ok(Source::Path(_))), "{text}");
        }
    }

    #[test]
    fn unsafe_or_unknown_sources_are_refused() {
        for text in [
            "-uhelp",
            "--upload-pack=touch /tmp/x",
            "ext::sh -c touch% /tmp/x",
            "file:///etc",
            "git://host/x",
            "http://host/x",
            "fd::17",
            "relative/path",
            "https://host/x\nmore",
            "https://-host/x",
            "https://host",
            "",
        ] {
            assert!(Source::parse(text).is_err(), "{text:?} should be refused");
        }
    }

    #[test]
    fn credentials_are_stripped() {
        assert_eq!(strip_credentials("https://x:tok@h/p"), "https://h/p");
        assert_eq!(strip_credentials("https://tok@h"), "https://h");
        assert_eq!(strip_credentials("ssh://git:pw@h/p"), "ssh://git@h/p");
        assert_eq!(strip_credentials("git@h:p"), "git@h:p");
    }

    #[test]
    fn project_paths_are_checked() {
        assert!(check_project("o/r").is_ok());
        assert!(check_project("g/s/r.js").is_ok());
        for bad in ["r", "o/", "o/-r", "o/../r", "o/r?x", "/o/r"] {
            assert!(check_project(bad).is_err(), "{bad}");
        }
    }
}
