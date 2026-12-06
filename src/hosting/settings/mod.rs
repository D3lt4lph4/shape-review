//! The settings: the platforms the repositories live on and the repositories to follow, their
//! checks, and the changes made to them, in memory. They are kept in the database by
//! `crate::review::state::settings`; `shape.toml` in the home folder, the file they were kept in
//! before (its format is described in `docs/repositories.md`), is only read, once, to import it.
//!
//! No secret is ever kept here: a platform's token is kept sealed in the database, apart from
//! these types (`crate::review::state::tokens`). An old `shape.toml` may still name a
//! `token_env` for a platform; reading the file ignores it.

pub mod resolve;
pub mod source;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use source::{check_host, check_plain, check_project, Source};
use std::path::{Path, PathBuf};

/// The name of the old settings file inside the home folder.
pub const SETTINGS_FILE: &str = "shape.toml";

/// The environment variable that names the home folder when `--home` is not given.
pub const HOME_VARIABLE: &str = "SHAPE_HOME";

/// All the settings: the platforms and the repositories, each in the order they were added.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default, rename = "platform", skip_serializing_if = "Vec::is_empty")]
    pub platforms: Vec<Platform>,
    #[serde(default, rename = "repo", skip_serializing_if = "Vec::is_empty")]
    pub repos: Vec<Repo>,
}

/// What kind of platform hosts a repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlatformKind {
    /// github.com or GitHub Enterprise: pull requests.
    Github,
    /// gitlab.com or a self-hosted GitLab: merge requests.
    Gitlab,
    /// Plain git: no API, the merge requests are the unmerged branches.
    Git,
}

impl PlatformKind {
    /// The name used in the file and on the command line.
    pub fn name(self) -> &'static str {
        match self {
            PlatformKind::Github => "github",
            PlatformKind::Gitlab => "gitlab",
            PlatformKind::Git => "git",
        }
    }

    /// Reads a kind as typed.
    pub fn from_name(name: &str) -> Option<PlatformKind> {
        [
            PlatformKind::Github,
            PlatformKind::Gitlab,
            PlatformKind::Git,
        ]
        .into_iter()
        .find(|k| k.name() == name)
    }

    /// The public host of the kind, used when no host is given.
    pub fn default_host(self) -> Option<&'static str> {
        match self {
            PlatformKind::Github => Some("github.com"),
            PlatformKind::Gitlab => Some("gitlab.com"),
            PlatformKind::Git => None,
        }
    }

    /// The platform's own command-line tool.
    pub fn cli(self) -> Option<&'static str> {
        match self {
            PlatformKind::Github => Some("gh"),
            PlatformKind::Gitlab => Some("glab"),
            PlatformKind::Git => None,
        }
    }
}

/// A platform: where repositories live and how to read their merge requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Platform {
    pub name: String,
    pub kind: PlatformKind,
    /// `github.com`, `gitlab.com`, or a self-hosted host (with `:port` when not 443).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// Use the platform's command-line tool (`gh`, `glab`) when it is installed.
    #[serde(default = "yes")]
    pub cli: bool,
}

impl Platform {
    /// The host, or the kind's public one.
    pub fn effective_host(&self) -> Option<String> {
        self.host
            .clone()
            .or_else(|| self.kind.default_host().map(str::to_string))
    }

    /// The host without a port, to compare with the host of a URL.
    pub fn host_name(&self) -> Option<String> {
        self.effective_host()
            .map(|h| h.split(':').next().unwrap_or("").to_ascii_lowercase())
    }
}

/// A repository to follow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repo {
    /// A short lower-case name: the mirror is `repos/<name>.git`, the data `viewer/data/<name>/`.
    pub name: String,
    /// A clone URL, or the absolute path of a clone on this computer.
    pub source: String,
    /// The name of its platform; found from the URL's host when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// Its path on the platform (`owner/name`); found from the URL when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// The branch merge requests go into; the source's default branch when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// The only language to read (`java`, `rust`, `typescript`); every language found otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    /// Also list unmerged branches that have no merge request.
    #[serde(default = "yes")]
    pub branches: bool,
    /// Synced by `shape sync` with no names.
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

/// The home folder: `--home`, else `$SHAPE_HOME`, else the current folder.
pub fn home(given: Option<&Path>) -> PathBuf {
    given
        .map(Path::to_path_buf)
        .or_else(|| {
            std::env::var_os(HOME_VARIABLE)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

impl Settings {
    /// Reads the old settings file `<home>/shape.toml`, for the one-time import; no file is no
    /// platforms and no repositories.
    pub fn load(home: &Path) -> Result<Settings> {
        let path = home.join(SETTINGS_FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
            Err(e) => return Err(e).with_context(|| format!("could not read {}", path.display())),
        };
        let settings: Settings =
            toml::from_str(&text).with_context(|| format!("{} is not valid", path.display()))?;
        settings
            .check()
            .with_context(|| format!("{} is not valid", path.display()))?;
        Ok(settings)
    }

    /// Checks every entry and that names are unique and platforms known.
    pub fn check(&self) -> Result<()> {
        for (i, p) in self.platforms.iter().enumerate() {
            check_platform(p).with_context(|| format!("platform `{}`", p.name))?;
            if self.platforms[..i].iter().any(|q| q.name == p.name) {
                bail!("two platforms are called `{}`", p.name);
            }
        }
        for (i, r) in self.repos.iter().enumerate() {
            check_repo(r).with_context(|| format!("repository `{}`", r.name))?;
            if self.repos[..i].iter().any(|q| q.name == r.name) {
                bail!("two repositories are called `{}`", r.name);
            }
            if let Some(p) = &r.platform {
                if self.platform(p).is_none() {
                    bail!(
                        "repository `{}` names the platform `{p}`, which is not listed",
                        r.name
                    );
                }
            }
        }
        Ok(())
    }

    /// The platform called `name`.
    pub fn platform(&self, name: &str) -> Option<&Platform> {
        self.platforms.iter().find(|p| p.name == name)
    }

    /// The repository called `name`.
    pub fn repo(&self, name: &str) -> Option<&Repo> {
        self.repos.iter().find(|r| r.name == name)
    }

    /// The repository called `name`, to change.
    pub fn repo_mut(&mut self, name: &str) -> Result<&mut Repo> {
        self.repos
            .iter_mut()
            .find(|r| r.name == name)
            .with_context(|| format!("there is no repository called `{name}`"))
    }

    /// Adds a platform, or replaces the one with the same name when `replace` is true.
    pub fn put_platform(&mut self, platform: Platform, replace: bool) -> Result<()> {
        check_platform(&platform)?;
        match self.platforms.iter_mut().find(|p| p.name == platform.name) {
            Some(_) if !replace => bail!("there is already a platform called `{}`", platform.name),
            Some(old) => *old = platform,
            None => self.platforms.push(platform),
        }
        Ok(())
    }

    /// Removes a platform no repository names.
    pub fn remove_platform(&mut self, name: &str) -> Result<Platform> {
        let users: Vec<&str> = self
            .repos
            .iter()
            .filter(|r| r.platform.as_deref() == Some(name))
            .map(|r| r.name.as_str())
            .collect();
        if !users.is_empty() {
            return Err(platform_in_use(name, &users));
        }
        let at = self
            .platforms
            .iter()
            .position(|p| p.name == name)
            .ok_or_else(|| NoPlatform(name.to_string()))?;
        Ok(self.platforms.remove(at))
    }

    /// Adds a repository whose name is not taken.
    pub fn add_repo(&mut self, repo: Repo) -> Result<()> {
        check_repo(&repo)?;
        if self.repo(&repo.name).is_some() {
            bail!("there is already a repository called `{}`", repo.name);
        }
        if let Some(p) = &repo.platform {
            if self.platform(p).is_none() {
                bail!("there is no platform called `{p}`; add it with `shape platform add`");
            }
        }
        self.repos.push(repo);
        Ok(())
    }

    /// Removes a repository.
    pub fn remove_repo(&mut self, name: &str) -> Result<Repo> {
        let at = self
            .repos
            .iter()
            .position(|r| r.name == name)
            .with_context(|| format!("there is no repository called `{name}`"))?;
        Ok(self.repos.remove(at))
    }
}

/// The refusal of a change to a platform the settings do not have (removing it, setting or
/// removing its token): the service answers it 404.
#[derive(Debug)]
pub struct NoPlatform(pub String);

impl std::fmt::Display for NoPlatform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "there is no platform called `{}`", self.0)
    }
}

impl std::error::Error for NoPlatform {}

/// The refusal to remove the platform `name` while the repositories `users` name it.
pub fn platform_in_use(name: &str, users: &[&str]) -> anyhow::Error {
    anyhow::anyhow!(
        "the platform `{name}` is used by {}; change or remove them first",
        users.join(", ")
    )
}

/// A name: lower-case letters, digits, `-` and `_`, starting with a letter or digit, at most
/// 64 characters, and not a name Windows reserves for a device.
pub fn check_name(name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'));
    let device = ["con", "prn", "aux", "nul"].contains(&name)
        || ((name.starts_with("com") || name.starts_with("lpt"))
            && name.len() == 4
            && name.as_bytes()[3].is_ascii_digit());
    if !ok || device {
        bail!("`{name}` is not a valid name: use lower-case letters, digits, `-` and `_`");
    }
    Ok(())
}

/// A branch name git accepts and that cannot be read as an option.
pub fn check_branch(name: &str) -> Result<()> {
    check_plain(name, "branch")?;
    let bad = name.contains("..")
        || name.contains("@{")
        || name.starts_with('/')
        || name.ends_with(['/', '.'])
        || name.ends_with(".lock")
        || name
            .chars()
            .any(|c| c.is_whitespace() || "~^:?*[\\".contains(c));
    if bad {
        bail!("`{name}` is not a valid branch name");
    }
    Ok(())
}

/// Whether a branch name has the narrow form the service accepts from a page: at most 255
/// characters, starting with a letter, a digit or `_`, made of letters, digits, `.`, `_`, `/`
/// and `-`, without `//`. [`check_branch`] still applies on top of it.
pub fn simple_branch(name: &str) -> bool {
    name.len() <= 255
        && name.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-'))
        && !name.contains("//")
}

fn check_platform(p: &Platform) -> Result<()> {
    check_name(&p.name)?;
    if let Some(host) = &p.host {
        let (name, port) = host.split_once(':').unwrap_or((host, ""));
        check_host(name)?;
        if !port.is_empty() && port.parse::<u16>().is_err() {
            bail!("`{host}` has a port that is not a number");
        }
    }
    Ok(())
}

fn check_repo(r: &Repo) -> Result<()> {
    check_name(&r.name)?;
    Source::parse(&r.source)?;
    if let Some(p) = &r.platform {
        check_name(p)?;
    }
    if let Some(project) = &r.project {
        check_project(project)?;
    }
    if let Some(target) = &r.target {
        check_branch(target)?;
    }
    if let Some(lang) = &r.lang {
        if crate::model::Language::from_name(lang).is_none() {
            bail!("`{lang}` is not a language this tool reads (java, rust, typescript)");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"
[[platform]]
name = "work-gitlab"
kind = "gitlab"
host = "gitlab.example.com:8443"
token_env = "WORK_GITLAB_TOKEN"

[[platform]]
name = "github"
kind = "github"
cli = false

[[repo]]
name = "btlr"
source = 'C:\Users\Ann\git\btlr'
platform = "github"
project = "ann/btlr"

[[repo]]
name = "billing"
source = "git@gitlab.example.com:team/back/billing.git"
target = "develop"
lang = "java"
branches = false
enabled = false
"#;

    /// `FILE` names a `token_env`, as files written before the database did: it is ignored.
    #[test]
    fn the_file_is_read_with_defaults() {
        let settings: Settings = toml::from_str(FILE).expect("parses");
        settings.check().expect("valid");
        assert_eq!(settings.platforms.len(), 2);
        assert!(settings.platforms[0].cli, "cli defaults to true");
        assert_eq!(
            settings.platforms[1].effective_host().as_deref(),
            Some("github.com")
        );
        assert_eq!(
            settings.platforms[0].host_name().as_deref(),
            Some("gitlab.example.com")
        );
        let btlr = settings.repo("btlr").expect("listed");
        assert!(btlr.enabled && btlr.branches);
        let billing = settings.repo("billing").expect("listed");
        assert!(!billing.enabled && !billing.branches);
    }

    #[test]
    fn a_file_loads() {
        let dir = std::env::temp_dir().join(format!("shape-settings-{}", std::process::id()));
        let settings: Settings = toml::from_str(FILE).expect("parses");
        std::fs::create_dir_all(&dir).expect("creates the folder");
        std::fs::write(dir.join(SETTINGS_FILE), FILE).expect("written");
        assert_eq!(Settings::load(&dir).expect("loads"), settings);
        std::fs::write(dir.join(SETTINGS_FILE), "[[repo]]\nname = \"X\"\n").expect("written");
        assert!(Settings::load(&dir).is_err(), "an invalid file is refused");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(Settings::load(&dir).expect("no file"), Settings::default());
    }

    #[test]
    fn bad_entries_are_refused() {
        let with = |extra: &str| {
            toml::from_str::<Settings>(&format!("{FILE}\n{extra}")).map(|s| s.check())
        };
        let bad = [
            "[[repo]]\nname = \"-x\"\nsource = \"git@h:o/r\"",
            "[[repo]]\nname = \"Btlr2\"\nsource = \"git@h:o/r\"",
            "[[repo]]\nname = \"x\"\nsource = \"ext::sh -c x\"",
            "[[repo]]\nname = \"x\"\nsource = \"git@h:o/r\"\nplatform = \"nowhere\"",
            "[[repo]]\nname = \"x\"\nsource = \"git@h:o/r\"\ntarget = \"--orphan\"",
            "[[repo]]\nname = \"x\"\nsource = \"git@h:o/r\"\nlang = \"cobol\"",
            "[[repo]]\nname = \"btlr\"\nsource = \"git@h:o/r\"",
            "[[platform]]\nname = \"p\"\nkind = \"bitbucket\"",
            "[[repo]]\nname = \"con\"\nsource = \"git@h:o/r\"",
        ];
        for extra in bad {
            let result = with(extra);
            assert!(!matches!(result, Ok(Ok(()))), "should be refused: {extra}");
        }
    }

    #[test]
    fn a_used_platform_is_not_removed() {
        let mut settings: Settings = toml::from_str(FILE).expect("parses");
        let err = settings
            .remove_platform("github")
            .expect_err("used by btlr");
        assert!(format!("{err}").contains("btlr"));
        assert!(settings.remove_platform("work-gitlab").is_ok());
        let unknown = settings.remove_platform("work-gitlab").unwrap_err();
        assert!(unknown.is::<NoPlatform>());
        assert_eq!(
            unknown.to_string(),
            "there is no platform called `work-gitlab`"
        );
    }

    #[test]
    fn branch_names_are_checked() {
        assert!(check_branch("feature/x-1").is_ok());
        for bad in ["-x", "a..b", "a b", "x.lock", "a:b", "/x"] {
            assert!(check_branch(bad).is_err(), "{bad}");
        }
    }
}
