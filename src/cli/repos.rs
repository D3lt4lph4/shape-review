//! The commands that manage the settings and sync the repositories: `shape platform ...`,
//! `shape repo ...` and `shape sync`. Each prints plain lines, or JSON with `--json` (described
//! in `docs/repositories.md`). They keep the settings in the database, and refuse to run without
//! one.

use anyhow::{anyhow, Context, Result};
use clap::{Args, Subcommand};
use serde_json::{json, Value};
use shape::hosting::db::{Db, NO_DATABASE};
use shape::hosting::secrets::{Key, Secret};
use shape::hosting::settings::{Platform, PlatformKind};
use shape::review::manage::{self, Clearable, Reply};
use shape::review::state::{import, tokens};
use shape::review::sync;
use std::collections::HashMap;
use std::io::{BufRead, IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long a command waits for the database to answer.
const DATABASE_WAIT: Duration = Duration::from_secs(10);

/// `shape platform ...`
#[derive(Subcommand)]
pub enum PlatformCommand {
    /// Add a platform, or replace the one with the same name with --replace.
    Add {
        /// A short lower-case name (letters, digits, `-`, `_`).
        name: String,
        /// What it is: github (github.com or Enterprise), gitlab (gitlab.com or self-hosted) or
        /// git (no API).
        #[arg(long, value_parser = ["github", "gitlab", "git"])]
        kind: String,
        /// Its host, with `:port` when not 443 [default: github.com or gitlab.com].
        #[arg(long)]
        host: Option<String>,
        /// Do not use the platform's command-line tool (`gh`, `glab`) even when installed.
        #[arg(long)]
        no_cli: bool,
        /// Replace a platform of the same name; its token is removed if the kind or the host
        /// changes.
        #[arg(long)]
        replace: bool,
        #[arg(long)]
        json: bool,
    },
    /// List the platforms.
    List {
        #[arg(long)]
        json: bool,
    },
    /// Remove a platform that no repository names.
    Remove {
        name: String,
        #[arg(long)]
        json: bool,
    },
    /// Set the API token of a platform, read from standard input (one line), never from an
    /// argument; it is kept encrypted in the database, with the key in <home>/secret.key.
    Token {
        name: String,
        /// Remove the platform's token instead.
        #[arg(long)]
        clear: bool,
        #[arg(long)]
        json: bool,
    },
}

/// The fields of a repository given on the command line.
#[derive(Args)]
pub struct RepoFields {
    /// A clone URL (ssh://..., git@host:path, https://...) or the path of a clone on this computer.
    #[arg(long)]
    source: Option<String>,
    /// The name of its platform [default: found from the URL's host].
    #[arg(long)]
    platform: Option<String>,
    /// Its path on the platform, `owner/name` or `group/subgroup/name` [default: from the URL].
    #[arg(long)]
    project: Option<String>,
    /// The branch merge requests go into [default: the source's default branch].
    #[arg(long)]
    target: Option<String>,
    /// The only language to read [default: every language found].
    #[arg(long, value_parser = ["java", "rust", "typescript"])]
    lang: Option<String>,
    /// Also list unmerged branches without a merge request (true or false) [default: true].
    #[arg(long)]
    branches: Option<bool>,
}

/// `shape repo ...`
#[derive(Subcommand)]
pub enum RepoCommand {
    /// Add a repository to follow.
    Add {
        /// A short lower-case name: the mirror is repos/<name>.git, the data viewer/data/<name>/.
        name: String,
        #[command(flatten)]
        fields: RepoFields,
        /// Add it disabled (not synced by `shape sync` without names).
        #[arg(long)]
        disabled: bool,
        #[arg(long)]
        json: bool,
    },
    /// Change a repository; `--clear <field>` goes back to the default of platform, project,
    /// target or lang.
    Set {
        name: String,
        #[command(flatten)]
        fields: RepoFields,
        /// Fields to go back to their default.
        #[arg(long, value_parser = ["platform", "project", "target", "lang"])]
        clear: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// List the repositories, with their platform and project worked out.
    List {
        #[arg(long)]
        json: bool,
    },
    /// Stop following a repository; --purge also deletes its mirror and its data folder.
    Remove {
        name: String,
        #[arg(long)]
        purge: bool,
        #[arg(long)]
        json: bool,
    },
    /// Sync this repository with `shape sync`.
    Enable {
        name: String,
        #[arg(long)]
        json: bool,
    },
    /// Leave this repository out of `shape sync` without names.
    Disable {
        name: String,
        #[arg(long)]
        json: bool,
    },
}

/// `shape sync`
#[derive(Args)]
pub struct SyncArgs {
    /// The repositories to sync [default: every enabled one].
    names: Vec<String>,
    /// Print one JSON object per line as it goes.
    #[arg(long)]
    json: bool,
    /// Do not lay out the maps (`node mockups/build-layouts.mjs`).
    #[arg(long)]
    no_layout: bool,
    /// How long one fetch may take, in seconds.
    #[arg(long, default_value_t = 600)]
    timeout: u64,
    /// Read a repository's merge requests from a file of API JSON instead of its platform; for
    /// tests.
    #[arg(long, hide = true, value_name = "REPO=FILE")]
    api_json: Vec<String>,
}

/// Prints the reply (or the error) as asked and returns the exit code.
fn finish(result: Result<Reply>, as_json: bool) -> i32 {
    match (result, as_json) {
        (Ok(reply), true) => {
            let mut value = json!({ "ok": true });
            if let (Value::Object(all), Value::Object(more)) = (&mut value, reply.json) {
                all.extend(more);
            }
            println!("{value}");
            0
        }
        (Ok(reply), false) => {
            println!("{}", reply.text);
            0
        }
        (Err(e), true) => {
            println!("{}", sync::refusal_line(&e));
            1
        }
        (Err(e), false) => {
            eprintln!("error: {e:#}");
            1
        }
    }
}

/// Connects to the database at `url` and imports the old settings files of `home` into it, once
/// (`shape::review::state::import`), saying so on the error output.
fn open(home: &Path, url: Option<&str>) -> Result<Db> {
    let url = url.ok_or_else(|| anyhow!(NO_DATABASE))?;
    let db = Db::connect(url, DATABASE_WAIT)?;
    if let Some(line) = import::import_once(&db, home)? {
        eprintln!("{line}");
    }
    Ok(db)
}

/// Runs `shape platform ...` against the database at `url` and returns the exit code.
pub fn platform(home: &Path, url: Option<&str>, command: PlatformCommand) -> i32 {
    let json = match &command {
        PlatformCommand::Add { json, .. }
        | PlatformCommand::List { json }
        | PlatformCommand::Remove { json, .. }
        | PlatformCommand::Token { json, .. } => *json,
    };
    let db = match open(home, url) {
        Ok(db) => db,
        Err(e) => return finish(Err(e), json),
    };
    let db = &db;
    match command {
        PlatformCommand::Add {
            name,
            kind,
            host,
            no_cli,
            replace,
            json,
        } => {
            let platform = Platform {
                name,
                kind: PlatformKind::from_name(&kind).unwrap_or(PlatformKind::Git),
                host,
                cli: !no_cli,
            };
            let key = listing_key(home);
            finish(
                manage::add_platform(db, key.as_ref(), platform, replace),
                json,
            )
        }
        PlatformCommand::List { json } => {
            finish(manage::list_platforms(db, listing_key(home).as_ref()), json)
        }
        PlatformCommand::Remove { name, json } => finish(manage::remove_platform(db, &name), json),
        PlatformCommand::Token { name, clear, json } if clear => {
            finish(manage::remove_token(db, &name), json)
        }
        PlatformCommand::Token { name, json, .. } => {
            let set = read_token(&name).and_then(|token| {
                let key = Key::load_or_create(home)?;
                manage::set_token(db, &key, &name, token.expose())
            });
            finish(set, json)
        }
    }
}

/// The key of the home folder, to tell whether the stored tokens open; never created here (a
/// new key would open nothing). Without a key file, or with one that cannot be read, `None`: the
/// listing then shows every stored token as unreadable.
fn listing_key(home: &Path) -> Option<Key> {
    Key::load(home).ok().flatten()
}

/// The token of the platform `name`, one line of standard input without its line break, checked
/// (`shape::review::state::tokens::check`). With a terminal on standard input, says first what is
/// expected on the error output (what is typed there is shown as it is typed).
fn read_token(name: &str) -> Result<Secret> {
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        eprintln!(
            "the token of platform {name}: paste it and press Enter (or pipe it in: ... | shape platform token {name})"
        );
    }
    let mut line = String::new();
    stdin
        .lock()
        .take(tokens::MAX_LEN as u64 + 3)
        .read_line(&mut line)
        .context("could not read the token from standard input")?;
    let value = line.strip_suffix('\n').unwrap_or(&line);
    let value = value.strip_suffix('\r').unwrap_or(value);
    match tokens::check(value) {
        Ok(token) => Ok(Secret::new(token.to_string())),
        Err(why) => Err(anyhow!(why)),
    }
}

/// Runs `shape repo ...` against the database at `url` and returns the exit code.
pub fn repo(home: &Path, url: Option<&str>, command: RepoCommand) -> i32 {
    let json = match &command {
        RepoCommand::Add { json, .. }
        | RepoCommand::Set { json, .. }
        | RepoCommand::List { json }
        | RepoCommand::Remove { json, .. }
        | RepoCommand::Enable { json, .. }
        | RepoCommand::Disable { json, .. } => *json,
    };
    let db = match open(home, url) {
        Ok(db) => db,
        Err(e) => return finish(Err(e), json),
    };
    let db = &db;
    match command {
        RepoCommand::Add {
            name,
            fields,
            disabled,
            json,
        } => finish(
            manage::add_repo(db, home, name, fields.into(), !disabled),
            json,
        ),
        RepoCommand::Set {
            name,
            fields,
            clear,
            json,
        } => {
            // clap only lets the four names through.
            let clear: Vec<Clearable> = clear
                .iter()
                .filter_map(|c| Clearable::from_name(c))
                .collect();
            finish(
                manage::set_repo(db, home, &name, fields.into(), &clear),
                json,
            )
        }
        RepoCommand::List { json } => finish(manage::list_repos(db, home), json),
        RepoCommand::Remove { name, purge, json } => {
            finish(manage::remove_repo(db, home, &name, purge), json)
        }
        RepoCommand::Enable { name, json } => {
            finish(manage::set_enabled(db, home, &name, true), json)
        }
        RepoCommand::Disable { name, json } => {
            finish(manage::set_enabled(db, home, &name, false), json)
        }
    }
}

impl From<RepoFields> for manage::RepoFields {
    fn from(f: RepoFields) -> Self {
        manage::RepoFields {
            source: f.source,
            platform: f.platform,
            project: f.project,
            target: f.target,
            lang: f.lang,
            branches: f.branches,
            enabled: None,
        }
    }
}

/// Runs `shape sync` against the database at `url` and returns the exit code: 1 when it was
/// refused (another sync runs) or every repository failed.
pub fn sync(home: &Path, url: Option<&str>, args: SyncArgs) -> i32 {
    let as_json = args.json;
    let result = (|| -> Result<(usize, usize)> {
        let db = open(home, url)?;
        let mut api_json = HashMap::new();
        for pair in &args.api_json {
            let (name, file) = pair.split_once('=').context("--api-json takes REPO=FILE")?;
            api_json.insert(name.to_string(), PathBuf::from(file));
        }
        let options = sync::Options {
            layout: !args.no_layout,
            fetch_limit: Duration::from_secs(args.timeout.max(1)),
            api_json,
            ..sync::Options::default()
        };
        let mut emit = |event: &sync::Event| {
            if as_json {
                println!("{}", event.json_line());
            } else {
                println!("{}", event.text());
            }
        };
        sync::sync(&db, home, &args.names, &options, &mut emit)
    })();
    match result {
        Ok(counts) => sync::exit_code(&Ok(counts)),
        Err(e) => finish(Err(e), as_json),
    }
}
