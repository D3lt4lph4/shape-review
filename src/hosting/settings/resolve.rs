//! What a repository entry means once everything left out is worked out: its platform (named,
//! or found from the host of its URL) and its project path (given, or the path of its URL).
//!
//! For a local clone the URL is that of its `origin` remote, which the caller reads.

use super::source::{check_project, Source, Url};
use super::{Platform, PlatformKind, Repo, Settings};
use anyhow::Result;

/// A repository entry with its platform and project worked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub source: Source,
    /// The platform: the one named, else the listed one whose host is the URL's, else the
    /// public GitHub or GitLab for github.com and gitlab.com. `None` for plain git.
    pub platform: Option<Platform>,
    /// True when the platform was found from the URL rather than named.
    pub platform_inferred: bool,
    /// The project path on the platform.
    pub project: Option<String>,
}

/// Works out the platform and project of `repo`. `origin` is the URL of the `origin` remote of
/// a local clone, when it has one.
pub fn resolve(settings: &Settings, repo: &Repo, origin: Option<&str>) -> Result<Resolved> {
    let source = Source::parse(&repo.source)?;
    let url: Option<Url> = match &source {
        Source::Url(url) => Some(url.clone()),
        Source::Path(_) => origin.and_then(|text| match Source::parse(text) {
            Ok(Source::Url(url)) => Some(url),
            _ => None,
        }),
    };
    let named = repo
        .platform
        .as_deref()
        .and_then(|n| settings.platform(n))
        .cloned();
    let platform_inferred = named.is_none();
    let platform = named.or_else(|| url.as_ref().and_then(|u| by_host(settings, &u.host)));
    let project = repo.project.clone().or_else(|| {
        url.as_ref()
            .map(|u| u.path.clone())
            .filter(|p| check_project(p).is_ok())
    });
    Ok(Resolved {
        source,
        platform_inferred: platform_inferred && platform.is_some(),
        platform,
        project,
    })
}

/// The listed platform for `host`, else the public GitHub or GitLab.
fn by_host(settings: &Settings, host: &str) -> Option<Platform> {
    if let Some(p) = settings
        .platforms
        .iter()
        .find(|p| p.host_name().as_deref() == Some(host))
    {
        return Some(p.clone());
    }
    let kind = match host {
        "github.com" => PlatformKind::Github,
        "gitlab.com" => PlatformKind::Gitlab,
        _ => return None,
    };
    Some(Platform {
        name: host.to_string(),
        kind,
        host: Some(host.to_string()),
        cli: true,
        token_env: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(source: &str) -> Repo {
        Repo {
            name: "r".into(),
            source: source.into(),
            platform: None,
            project: None,
            target: None,
            lang: None,
            branches: true,
            enabled: true,
        }
    }

    fn settings() -> Settings {
        toml::from_str(
            "[[platform]]\nname = \"corp\"\nkind = \"gitlab\"\nhost = \"git.corp.example:8443\"\ntoken_env = \"CORP\"\n",
        )
        .expect("valid")
    }

    #[test]
    fn the_platform_and_project_come_from_the_url() {
        let s = settings();
        let r = resolve(
            &s,
            &repo("ssh://git@git.corp.example:2222/team/sub/app.git"),
            None,
        )
        .expect("ok");
        assert_eq!(r.platform.as_ref().map(|p| p.name.as_str()), Some("corp"));
        assert!(r.platform_inferred);
        assert_eq!(r.project.as_deref(), Some("team/sub/app"));
        let r = resolve(&s, &repo("https://github.com/o/r.git"), None).expect("ok");
        let p = r.platform.expect("built-in");
        assert_eq!(
            (p.kind, p.cli, p.token_env),
            (PlatformKind::Github, true, None)
        );
        assert_eq!(r.project.as_deref(), Some("o/r"));
        let r = resolve(&s, &repo("git@git.elsewhere.example:o/r.git"), None).expect("ok");
        assert!(r.platform.is_none(), "an unknown host is plain git");
    }

    #[test]
    fn a_local_clone_uses_its_origin_and_given_values_win() {
        let s = settings();
        let r = resolve(
            &s,
            &repo(r"C:\git\btlr"),
            Some("git@github.com:D3lt4lph4/btlr.git"),
        )
        .expect("ok");
        assert_eq!(r.platform.map(|p| p.kind), Some(PlatformKind::Github));
        assert_eq!(r.project.as_deref(), Some("D3lt4lph4/btlr"));
        let r = resolve(&s, &repo(r"C:\git\btlr"), None).expect("ok");
        assert!(r.platform.is_none() && r.project.is_none());
        let mut given = repo("https://github.com/o/r");
        given.platform = Some("corp".into());
        given.project = Some("team/r".into());
        let r = resolve(&s, &given, None).expect("ok");
        assert_eq!(r.platform.map(|p| p.name), Some("corp".to_string()));
        assert!(!r.platform_inferred);
        assert_eq!(r.project.as_deref(), Some("team/r"));
    }
}
