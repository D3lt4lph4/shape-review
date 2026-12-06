//! The endpoints that change the settings: the repositories (`POST /api/repos`,
//! `PATCH` and `DELETE /api/repos/{name}`), the platforms (`GET` and `POST /api/platforms`,
//! `DELETE /api/platforms/{name}`) and their tokens (`PUT` and `DELETE
//! /api/platforms/{name}/token`). The fields are checked first ([`fields`]), then the change is
//! made by `review::manage` in one transaction of the database, and refused while a sync runs, in
//! the service or in another program.
//!
//! A token comes in, sealed at once with the service's key (`crate::hosting::secrets`), and never
//! goes out: the answers say only whether a platform has one (`tokenSet`), and no refusal repeats
//! it.

use crate::hosting::db::{is_failure, Db};
use crate::hosting::secrets::Secret;
use crate::hosting::settings::{NoPlatform, Platform, PlatformKind};
use crate::review::manage::{self, Clearable, Reply, RepoFields};
use crate::review::state;
use crate::review::state::tokens;
use crate::service::http::{Answer, Incoming};
use crate::service::routes::fields::{self, Body};
use crate::service::store;
use crate::service::Context;
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::path::Path;

/// The most a body of the settings or of a sync may weigh, in bytes.
pub const LIMIT: usize = 16 << 10;

/// The refusal of a change while a sync runs.
pub const SYNC_RUNNING: &str = "a sync is running: change the settings once it ends";

/// `POST /api/repos`: adds a repository.
pub fn add_repo(ctx: &Context, request: &mut Incoming) -> Answer {
    let body = match request.json_body(&ctx.allowed, LIMIT) {
        Ok(body) => body,
        Err(refused) => return refused,
    };
    let (name, fields, enabled) = match repo_to_add(&body) {
        Ok(read) => read,
        Err(refused) => return Answer::error(400, &refused),
    };
    change(ctx, |db, home| {
        platform_known(db, &fields)?;
        manage::add_repo(db, home, name, fields, enabled)
    })
}

/// The name, fields and state of a repository to add.
fn repo_to_add(body: &Body) -> Result<(String, RepoFields, bool), String> {
    fields::only(
        body,
        &[
            "name", "source", "platform", "project", "target", "lang", "branches", "enabled",
        ],
    )?;
    let name = fields::text(body, "name", true, fields::name)?.unwrap_or_default();
    let source = fields::text(body, "source", true, fields::source)?;
    let mut repo = repo_fields(body)?;
    repo.source = source;
    let enabled = fields::flag(body, "enabled")?.unwrap_or(true);
    Ok((name, repo, enabled))
}

/// The fields of a repository besides its source and state.
fn repo_fields(body: &Body) -> Result<RepoFields, String> {
    Ok(RepoFields {
        source: None,
        platform: fields::text(body, "platform", false, fields::name)?,
        project: fields::text(body, "project", false, fields::project)?,
        target: fields::text(body, "target", false, fields::target)?,
        lang: fields::text(body, "lang", false, fields::lang)?,
        branches: fields::flag(body, "branches")?,
        enabled: None,
    })
}

/// `PATCH /api/repos/{name}`: changes a repository; `clear` puts fields back to their default.
pub fn set_repo(ctx: &Context, request: &mut Incoming, name: &str) -> Answer {
    if let Err(refused) = fields::name(name) {
        return Answer::error(400, &refused);
    }
    let body = match request.json_body(&ctx.allowed, LIMIT) {
        Ok(body) => body,
        Err(refused) => return refused,
    };
    let (repo, clear) = match repo_to_set(&body) {
        Ok(read) => read,
        Err(refused) => return Answer::error(400, &refused),
    };
    change(ctx, |db, home| {
        platform_known(db, &repo)?;
        manage::set_repo(db, home, name, repo, &clear)
    })
}

/// The fields to set and to clear on a repository.
fn repo_to_set(body: &Body) -> Result<(RepoFields, Vec<Clearable>), String> {
    fields::only(
        body,
        &[
            "source", "platform", "project", "target", "lang", "branches", "enabled", "clear",
        ],
    )?;
    let mut repo = repo_fields(body)?;
    repo.source = fields::text(body, "source", false, fields::source)?;
    repo.enabled = fields::flag(body, "enabled")?;
    let clear = fields::clear(body)?;
    for (field, name, given) in [
        (Clearable::Platform, "platform", repo.platform.is_some()),
        (Clearable::Project, "project", repo.project.is_some()),
        (Clearable::Target, "target", repo.target.is_some()),
        (Clearable::Lang, "lang", repo.lang.is_some()),
    ] {
        if given && clear.contains(&field) {
            return Err(format!("{name} is both set and cleared"));
        }
    }
    Ok((repo, clear))
}

/// `DELETE /api/repos/{name}`, with `?purge=true` to delete its mirror and data folder too.
pub fn remove_repo(ctx: &Context, request: &Incoming, name: &str) -> Answer {
    if let Err(refused) = fields::name(name) {
        return Answer::error(400, &refused);
    }
    let purge = match request.query.as_str() {
        "" | "purge=false" => false,
        "purge=true" => true,
        _ => return Answer::error(400, "the only query is purge=true or purge=false"),
    };
    change(ctx, |db, home| {
        let mut reply = manage::remove_repo(db, home, name, purge)?;
        if let Some(Value::Array(removed)) = reply.json.get_mut("removed") {
            for path in removed {
                *path = json!(in_home(home, path.as_str().unwrap_or("")));
            }
        }
        Ok(reply)
    })
}

/// A path inside the home folder, written from the home folder with `/`, so that answers do not
/// tell where the home folder is.
fn in_home(home: &Path, path: &str) -> String {
    let path = Path::new(path);
    path.strip_prefix(home)
        .map(|rest| {
            rest.components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        })
        .unwrap_or_else(|_| path.display().to_string())
}

/// `GET /api/platforms`: the platforms, with whether each one's tool is installed and whether it
/// has a token.
pub fn list_platforms(ctx: &Context) -> Answer {
    match manage::list_platforms(&ctx.db, Some(&ctx.key)) {
        Ok(reply) => answer(reply),
        Err(e) if is_failure(&e) => store::database_failed(&e),
        Err(e) => Answer::error(500, &one_line(&e)),
    }
}

/// `POST /api/platforms`: adds a platform, or replaces the one of the same name with `replace`;
/// a replacement of another kind or host removes its token (`tokenCleared` says so).
pub fn add_platform(ctx: &Context, request: &mut Incoming) -> Answer {
    let body = match request.json_body(&ctx.allowed, LIMIT) {
        Ok(body) => body,
        Err(refused) => return refused,
    };
    let (platform, replace) = match platform_to_add(&body) {
        Ok(read) => read,
        Err(refused) => return Answer::error(400, &refused),
    };
    change(ctx, |db, _| {
        manage::add_platform(db, Some(&ctx.key), platform, replace)
    })
}

/// The platform to add, and whether it may replace one.
fn platform_to_add(body: &Body) -> Result<(Platform, bool), String> {
    fields::only(body, &["name", "kind", "host", "cli", "replace"])?;
    let name = fields::text(body, "name", true, fields::name)?.unwrap_or_default();
    let kind = fields::text(body, "kind", true, fields::kind)?
        .and_then(|k| PlatformKind::from_name(&k))
        .unwrap_or(PlatformKind::Git);
    let host = fields::text(body, "host", false, fields::host)?;
    if kind == PlatformKind::Git && host.is_some() {
        return Err("a git platform has no host and no token".to_string());
    }
    let platform = Platform {
        name,
        kind,
        host,
        cli: fields::flag(body, "cli")?.unwrap_or(true),
    };
    Ok((platform, fields::flag(body, "replace")?.unwrap_or(false)))
}

/// `DELETE /api/platforms/{name}`: removes a platform that no repository names; 404 for an
/// unknown platform.
pub fn remove_platform(ctx: &Context, name: &str) -> Answer {
    if let Err(refused) = fields::name(name) {
        return Answer::error(400, &refused);
    }
    change(ctx, |db, _| manage::remove_platform(db, name))
}

/// `PUT /api/platforms/{name}/token` with `{"token": "..."}`: seals the token of a platform with
/// the service's key. 404 for an unknown platform, 400 for a value that is not a token
/// (`crate::review::state::tokens::check`) or a platform of kind `git`; the answer is the
/// platform as the listing shows it.
pub fn set_token(ctx: &Context, request: &mut Incoming, name: &str) -> Answer {
    if let Err(refused) = fields::name(name) {
        return Answer::error(400, &refused);
    }
    let body = match request.json_body(&ctx.allowed, LIMIT) {
        Ok(body) => body,
        Err(refused) => return refused,
    };
    let token = match token_of(&body) {
        Ok(token) => token,
        Err(refused) => return Answer::error(400, &refused),
    };
    change(ctx, |db, _| {
        manage::set_token(db, &ctx.key, name, token.expose())
    })
}

/// The token of a body `{"token": "..."}`, checked; the refusal never repeats it.
fn token_of(body: &Body) -> Result<Secret, String> {
    fields::only(body, &["token"])?;
    match body.get("token") {
        None | Some(Value::Null) => Err("token is needed".to_string()),
        Some(Value::String(text)) => tokens::check(text)
            .map(|token| Secret::new(token.to_string()))
            .map_err(str::to_string),
        Some(_) => Err("token must be text".to_string()),
    }
}

/// `DELETE /api/platforms/{name}/token`: removes the token of a platform; 404 for an unknown
/// platform. The answer is the platform as the listing shows it.
pub fn remove_token(ctx: &Context, name: &str) -> Answer {
    if let Err(refused) = fields::name(name) {
        return Answer::error(400, &refused);
    }
    change(ctx, |db, _| manage::remove_token(db, name))
}

/// Refuses a platform the settings do not have. Checked here, so that the message of the
/// settings, which tells how to add one on the command line, does not reach the page.
fn platform_known(db: &Db, repo: &RepoFields) -> Result<()> {
    if let Some(platform) = &repo.platform {
        let settings = state::settings::read(&mut *db.conn()?)?;
        if settings.platform(platform).is_none() {
            bail!("there is no platform called `{platform}`");
        }
    }
    Ok(())
}

/// Makes a change of the settings holding the service's settings lock: 409 while a sync runs,
/// in the service or in another program (its lock is tried, `crate::review::sync::lock`); 500
/// when the database fails; 404 for an unknown platform or its token; 400 with the reason when the
/// change is refused; else the change's JSON with `"ok": true`.
fn change(ctx: &Context, work: impl FnOnce(&Db, &Path) -> Result<Reply>) -> Answer {
    let done = ctx
        .jobs
        .change(|| match crate::review::sync::lock::running(&ctx.db) {
            Ok(true) => None,
            Ok(false) => Some(work(&ctx.db, &ctx.home)),
            Err(e) => Some(Err(e)),
        });
    match done.flatten() {
        None => Answer::error(409, SYNC_RUNNING),
        Some(Ok(reply)) => answer(reply),
        Some(Err(e)) if is_failure(&e) => store::database_failed(&e),
        Some(Err(e)) if e.is::<NoPlatform>() => Answer::error(404, &one_line(&e)),
        Some(Err(e)) => Answer::error(400, &one_line(&e)),
    }
}

/// The JSON of a reply with `"ok": true` first, as the command line prints it with `--json`.
fn answer(reply: Reply) -> Answer {
    let mut value = json!({ "ok": true });
    if let (Value::Object(all), Value::Object(more)) = (&mut value, reply.json) {
        all.extend(more);
    }
    Answer::json(200, &value)
}

/// An error and its causes on one line.
fn one_line(error: &anyhow::Error) -> String {
    format!("{error:#}").replace(['\r', '\n'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn body(value: Value) -> Body {
        match value {
            Value::Object(object) => object,
            _ => panic!("an object"),
        }
    }

    #[test]
    fn what_a_body_to_add_a_repository_may_hold() {
        let read = repo_to_add(&body(json!({
            "name": "a", "source": "https://example.com/o/a.git", "platform": "lab",
            "project": "o/a", "target": "main", "lang": "rust", "branches": false,
            "enabled": false,
        })))
        .unwrap();
        assert_eq!(read.0, "a");
        assert_eq!(
            read.1.source.as_deref(),
            Some("https://example.com/o/a.git")
        );
        assert_eq!(read.1.platform.as_deref(), Some("lab"));
        assert_eq!(read.1.branches, Some(false));
        assert!(!read.2);
        let refused = |value: Value| repo_to_add(&body(value)).unwrap_err();
        let source = "https://example.com/o/a.git";
        let cases = [
            (json!({ "name": "a" }), "source is needed"),
            (json!({ "name": "a", "source": "" }), "source is needed"),
            (json!({ "source": source }), "name is needed"),
            (json!({ "name": "a", "source": source, "x": 1 }), "unknown field: x"),
            (json!({ "name": "a", "source": source, "clear": [] }), "unknown field: clear"),
            (json!({ "name": 1, "source": source }), "name must be text"),
            (json!({ "name": "a", "source": 5 }), "source must be text"),
            (json!({ "name": "a", "source": source, "branches": "true" }), "branches is true or false"),
            (json!({ "name": "a", "source": source, "enabled": 1 }), "enabled is true or false"),
            (json!({ "name": "a", "source": "-uhelp" }), "a source is ssh://..., https://..., user@host:path or the absolute path of a folder"),
            (json!({ "name": "a", "source": "repo" }), "a source is ssh://..., https://..., user@host:path or the absolute path of a folder"),
            (json!({ "name": "a", "source": source, "target": "a//b" }), "a target is a branch name"),
            (json!({ "name": "a", "source": source, "target": "a..b" }), "`a..b` is not a valid branch name"),
            (json!({ "name": "a", "source": source, "target": "x.lock" }), "`x.lock` is not a valid branch name"),
            (json!({ "name": "a", "source": source, "target": "x/" }), "`x/` is not a valid branch name"),
            (json!({ "name": "a", "source": source, "lang": "go" }), "a language is java, rust or typescript"),
            (json!({ "name": "a", "source": source, "project": "x" }), "`x` is not a project path such as owner/name or group/subgroup/name"),
            (json!({ "name": "a", "source": source, "platform": "Lab" }), "`Lab` is not a valid name: use lower-case letters, digits, `-` and `_`"),
            (json!({ "name": "nul", "source": source }), "`nul` is not a valid name: use lower-case letters, digits, `-` and `_`"),
            (json!({ "name": "a\u{0}", "source": source }), "name holds control characters"),
        ];
        for (value, expected) in cases {
            assert_eq!(refused(value.clone()), expected, "{value}");
        }
    }

    #[test]
    fn what_a_body_to_change_a_repository_may_hold() {
        let (repo, clear) = repo_to_set(&body(json!({
            "target": "dev", "enabled": false, "clear": ["lang", "project"],
        })))
        .unwrap();
        assert_eq!(repo.target.as_deref(), Some("dev"));
        assert_eq!(repo.enabled, Some(false));
        assert_eq!(clear, [Clearable::Lang, Clearable::Project]);
        // Empty means left out, as for the old server: not set, so it may be cleared.
        assert!(repo_to_set(&body(json!({ "target": "", "clear": ["target"] }))).is_ok());
        let refused = |value: Value| repo_to_set(&body(value)).unwrap_err();
        let cases = [
            (json!({ "name": "a" }), "unknown field: name"),
            (json!({ "target": "x", "clear": ["target"] }), "target is both set and cleared"),
            (json!({ "platform": "p", "clear": ["platform"] }), "platform is both set and cleared"),
            (json!({ "clear": "lang" }), "clear lists platform, project, target or lang"),
            (json!({ "clear": ["source"] }), "clear lists platform, project, target or lang"),
            (json!({ "enabled": "false" }), "enabled is true or false"),
            (json!({ "source": "--upload-pack=x" }), "a source is ssh://..., https://..., user@host:path or the absolute path of a folder"),
        ];
        for (value, expected) in cases {
            assert_eq!(refused(value.clone()), expected, "{value}");
        }
    }

    #[test]
    fn what_a_body_to_add_a_platform_may_hold() {
        let (platform, replace) = platform_to_add(&body(json!({
            "name": "lab", "kind": "gitlab", "host": "gitlab.example.com:8443",
            "cli": false, "replace": true,
        })))
        .unwrap();
        assert_eq!(platform.kind, PlatformKind::Gitlab);
        assert!(!platform.cli && replace);
        let (git, replace) = platform_to_add(&body(json!({ "name": "g", "kind": "git" }))).unwrap();
        assert!(git.cli && !replace && git.host.is_none());
        let refused = |value: Value| platform_to_add(&body(value)).unwrap_err();
        let cases = [
            (json!({ "name": "p" }), "kind is needed"),
            (json!({ "kind": "git" }), "name is needed"),
            (
                json!({ "name": "p", "kind": "svn" }),
                "a kind is github, gitlab or git",
            ),
            (
                json!({ "name": "p", "kind": "git", "host": "h.example" }),
                "a git platform has no host and no token",
            ),
            (
                json!({ "name": "p", "kind": "git", "tokenEnv": "T" }),
                "unknown field: tokenEnv",
            ),
            (
                json!({ "name": "p", "kind": "github", "host": "h:" }),
                "a host is a name, with a :port if needed",
            ),
            (
                json!({ "name": "p", "kind": "github", "tokenEnv": "T" }),
                "unknown field: tokenEnv",
            ),
            (
                json!({ "name": "p", "kind": "github", "token": "x" }),
                "unknown field: token",
            ),
            (
                json!({ "name": "p", "kind": "github", "cli": "no" }),
                "cli is true or false",
            ),
            (
                json!({ "name": "p", "kind": "github", "replace": 1 }),
                "replace is true or false",
            ),
        ];
        for (value, expected) in cases {
            assert_eq!(refused(value.clone()), expected, "{value}");
        }
    }

    #[test]
    fn what_a_body_with_a_token_may_hold() {
        let token = token_of(&body(json!({ "token": "  made-up-marker\n" }))).unwrap();
        assert_eq!(token.expose(), "made-up-marker");
        let long = "x".repeat(tokens::MAX_LEN + 1);
        let cases = [
            (json!({}), "token is needed"),
            (json!({ "token": null }), "token is needed"),
            (json!({ "token": 5 }), "token must be text"),
            (json!({ "token": "" }), "the token is empty"),
            (json!({ "token": "   " }), "the token is empty"),
            (
                json!({ "token": long }),
                "the token is longer than 4096 bytes",
            ),
            (
                json!({ "token": "made up" }),
                "the token holds a space, a control character or a character that is not ASCII",
            ),
            (
                json!({ "token": "made\u{1}up" }),
                "the token holds a space, a control character or a character that is not ASCII",
            ),
            (json!({ "token": "x", "name": "y" }), "unknown field: name"),
        ];
        for (value, expected) in cases {
            assert_eq!(
                token_of(&body(value.clone())).unwrap_err(),
                expected,
                "{value}"
            );
        }
    }

    #[test]
    fn removed_paths_are_given_from_the_home_folder() {
        let home = Path::new("/srv/home");
        assert_eq!(in_home(home, "/srv/home/repos/a.git"), "repos/a.git");
        assert_eq!(in_home(home, "/srv/home/viewer/data/a"), "viewer/data/a");
    }
}
