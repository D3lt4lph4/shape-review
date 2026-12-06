//! The settings in the database: the platforms and the repositories to follow (tables `platform`
//! and `repo`), each listed in the order it was added, and the last sync result of each
//! repository (column `repo.result`).
//!
//! A change of the settings is one transaction ([`change`]): take the settings lock, read the
//! settings, apply one of the changes of `crate::hosting::settings::Settings`, check, write them
//! back. The lock is a transaction-level advisory lock: every program using the database (the
//! service, the command line) waits for it, it ends with the transaction whatever happens, and it
//! holds back neither the readers nor the sync writing its results.

use crate::hosting::db::Db;
use crate::hosting::settings::source::Source;
use crate::hosting::settings::{platform_in_use, Platform, PlatformKind, Repo, Settings};
use crate::review::state::tokens;
use crate::review::sync::repos_file::{self, RepoEntry};
use anyhow::{anyhow, Context, Result};
use postgres::error::SqlState;
use postgres::{GenericClient, Row, Transaction};
use serde_json::Value;

/// The first key of the settings lock; the second is derived from the schema's name, so that two
/// schemas of one database (the tests) do not wait on each other.
pub const LOCK_CLASS: i32 = 0x5345_5454;

/// Takes the settings lock until the end of the transaction `client` is in, waiting for the
/// program that holds it.
pub fn lock(client: &mut impl GenericClient) -> Result<()> {
    client.execute(
        "SELECT pg_advisory_xact_lock($1, hashtext(coalesce(current_schema(), '')))",
        &[&LOCK_CLASS],
    )?;
    Ok(())
}

/// The whole settings, platforms and repositories in the order they were added.
pub fn read(client: &mut impl GenericClient) -> Result<Settings> {
    let platforms = client
        .query(
            "SELECT name, kind, host, cli FROM platform ORDER BY position",
            &[],
        )?
        .iter()
        .map(|row| {
            let kind: String = row.get(1);
            Ok(Platform {
                name: row.get(0),
                kind: PlatformKind::from_name(&kind)
                    .with_context(|| format!("the platform kind `{kind}` is not known"))?,
                host: row.get(2),
                cli: row.get(3),
            })
        })
        .collect::<Result<_>>()?;
    let repos = client
        .query(
            "SELECT name, source, platform, project, target, lang, branches, enabled \
             FROM repo ORDER BY position",
            &[],
        )?
        .iter()
        .map(|row| Repo {
            name: row.get(0),
            source: row.get(1),
            platform: row.get(2),
            project: row.get(3),
            target: row.get(4),
            lang: row.get(5),
            branches: row.get(6),
            enabled: row.get(7),
        })
        .collect();
    Ok(Settings { platforms, repos })
}

/// Writes `settings` back: each platform and repository is added or updated, and those no longer
/// listed are removed (a platform with its token), with the last sync result of each repository
/// and the token of each platform kept (`crate::review::state::tokens` changes it). One new to the table
/// goes after those already there, as the changes of `Settings` add them at the end. Removing a
/// platform a repository still names is refused by the table, with the same message as
/// `Settings::remove_platform`. The caller holds the settings lock and has checked `settings`.
pub fn write(transaction: &mut Transaction<'_>, settings: &Settings) -> Result<()> {
    for p in &settings.platforms {
        transaction.execute(
            "INSERT INTO platform (name, kind, host, cli) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (name) DO UPDATE SET kind = EXCLUDED.kind, host = EXCLUDED.host, \
             cli = EXCLUDED.cli",
            &[&p.name, &p.kind.name(), &p.host, &p.cli],
        )?;
    }
    let updated = repos_file::now();
    for r in &settings.repos {
        transaction.execute(
            "INSERT INTO repo (name, source, platform, project, target, lang, branches, enabled, \
             updated) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
             ON CONFLICT (name) DO UPDATE SET source = EXCLUDED.source, \
             platform = EXCLUDED.platform, project = EXCLUDED.project, target = EXCLUDED.target, \
             lang = EXCLUDED.lang, branches = EXCLUDED.branches, enabled = EXCLUDED.enabled, \
             updated = EXCLUDED.updated",
            &[
                &r.name,
                &r.source,
                &r.platform,
                &r.project,
                &r.target,
                &r.lang,
                &r.branches,
                &r.enabled,
                &updated,
            ],
        )?;
    }
    let repos: Vec<&str> = settings.repos.iter().map(|r| r.name.as_str()).collect();
    transaction.execute("DELETE FROM repo WHERE NOT (name = ANY($1))", &[&repos])?;
    let platforms: Vec<&str> = settings.platforms.iter().map(|p| p.name.as_str()).collect();
    // In a savepoint, so that the transaction can still say which repositories hold one back.
    let mut savepoint = transaction.transaction()?;
    match savepoint.execute(
        "DELETE FROM platform WHERE NOT (name = ANY($1))",
        &[&platforms],
    ) {
        Ok(_) => savepoint.commit()?,
        Err(e) if e.code() == Some(&SqlState::FOREIGN_KEY_VIOLATION) => {
            drop(savepoint);
            return Err(still_used(transaction, &platforms)?);
        }
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

/// The refusal to remove a platform that a repository still names: the first such platform not
/// in `kept`, and the repositories that name it.
fn still_used(client: &mut impl GenericClient, kept: &[&str]) -> Result<anyhow::Error> {
    let row = client.query_opt(
        "SELECT p.name, array_agg(r.name ORDER BY r.position) FROM platform p \
         JOIN repo r ON r.platform = p.name WHERE NOT (p.name = ANY($1)) \
         GROUP BY p.name, p.position ORDER BY p.position LIMIT 1",
        &[&kept],
    )?;
    Ok(match row {
        Some(row) => {
            let name: String = row.get(0);
            let users: Vec<String> = row.get(1);
            let users: Vec<&str> = users.iter().map(String::as_str).collect();
            platform_in_use(&name, &users)
        }
        None => anyhow!("a platform still named by a repository cannot be removed"),
    })
}

/// Changes the settings in one transaction: takes the settings lock, reads them, applies
/// `change`, checks them and writes them back. Returns the settings as written and what `change`
/// returned. Nothing is written when `change` or the check refuses.
pub fn change<T>(
    db: &Db,
    change: impl FnOnce(&mut Settings) -> Result<T>,
) -> Result<(Settings, T)> {
    db.transaction(|transaction| {
        lock(transaction)?;
        let mut settings = read(transaction)?;
        let value = change(&mut settings)?;
        settings.check()?;
        write(transaction, &settings)?;
        Ok((settings, value))
    })
}

/// What [`put_platform`] did to the platform's token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PutPlatform {
    /// Its token was cleared: the platform it replaced was of another kind or on another host.
    pub cleared: bool,
    /// It has a token now.
    pub token_set: bool,
}

/// Adds a platform, or replaces the one with the same name when `replace` is set, in one
/// transaction as [`change`] does. A token belongs to the host it was issued for: when the
/// platform replaced was of another kind or had another effective host (compared without regard
/// to case), its token is cleared in the same transaction. Returns the settings as written and
/// what became of the token.
pub fn put_platform(db: &Db, platform: Platform, replace: bool) -> Result<(Settings, PutPlatform)> {
    db.transaction(|transaction| {
        lock(transaction)?;
        let mut settings = read(transaction)?;
        let before = settings.platform(&platform.name).cloned();
        settings.put_platform(platform.clone(), replace)?;
        settings.check()?;
        write(transaction, &settings)?;
        let host = |p: &Platform| p.effective_host().map(|h| h.to_ascii_lowercase());
        let moved =
            before.is_some_and(|old| old.kind != platform.kind || host(&old) != host(&platform));
        let cleared = moved && tokens::clear(transaction, &platform.name)?;
        let token_set = tokens::is_set(transaction, &platform.name)?;
        Ok((settings, PutPlatform { cleared, token_set }))
    })
}

/// Whether there is no platform and no repository.
pub fn is_empty(client: &mut impl GenericClient) -> Result<bool> {
    Ok(client
        .query_one(
            "SELECT NOT EXISTS (SELECT 1 FROM platform) AND NOT EXISTS (SELECT 1 FROM repo)",
            &[],
        )?
        .get(0))
}

/// The last sync result of every repository, in the order of the settings, as the pages list
/// them: a repository never synced has an empty one, and each says whether the repository is
/// enabled and where it comes from as the settings say now.
pub fn results(client: &mut impl GenericClient) -> Result<Vec<RepoEntry>> {
    Ok(client
        .query(
            "SELECT name, source, enabled, result FROM repo ORDER BY position",
            &[],
        )?
        .iter()
        .map(shown)
        .collect())
}

/// The last sync result of the repository called `name`, as [`results`] gives it; `None` when
/// there is no such repository.
pub fn result(client: &mut impl GenericClient, name: &str) -> Result<Option<RepoEntry>> {
    Ok(client
        .query_opt(
            "SELECT name, source, enabled, result FROM repo WHERE name = $1",
            &[&name],
        )?
        .as_ref()
        .map(shown))
}

/// Keeps `entry` as the last sync result of its repository. Nothing happens when the repository
/// was removed meanwhile.
pub fn write_result(client: &mut impl GenericClient, entry: &RepoEntry) -> Result<()> {
    let value = serde_json::to_value(entry).context("could not serialise the sync result")?;
    client.execute(
        "UPDATE repo SET result = $2, updated = $3 WHERE name = $1",
        &[&entry.name, &value, &repos_file::now()],
    )?;
    Ok(())
}

/// When a repository or its result was last written (UTC, ISO 8601); `None` without any
/// repository.
pub fn updated(client: &mut impl GenericClient) -> Result<Option<String>> {
    Ok(client
        .query_one("SELECT max(updated) FROM repo", &[])?
        .get(0))
}

/// A row `name, source, enabled, result` as the pages see it: the result kept, else an empty
/// one, with the enabled state and the source of the settings. A result that cannot be read
/// counts as none.
fn shown(row: &Row) -> RepoEntry {
    let name: String = row.get(0);
    let source: String = row.get(1);
    let result: Option<Value> = row.get(3);
    let mut entry = result
        .and_then(|value| serde_json::from_value::<RepoEntry>(value).ok())
        .unwrap_or_else(|| RepoEntry {
            name: name.clone(),
            folder: name,
            ..RepoEntry::default()
        });
    entry.enabled = row.get(2);
    if let Ok(source) = Source::parse(&source) {
        entry.source = source.display();
        entry.source_kind = source.kind().to_string();
    }
    entry
}
