//! The `shape` command line.

mod repos;

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};
use shape::extract::Tables;
use shape::graph::build;
use shape::graph::diff::SourceMode;
use shape::graph::library_roles::Roles;
use shape::graph::tables::TablePaths;
use shape::hosting::platform::gh_pulls as github;
use shape::model::Graph;
use shape::model::Language;
use shape::review::mrs;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    version,
    about = "Describe the shape of a Java, Rust or Vue/TypeScript repository and what changed between two commits"
)]
struct Cli {
    /// The home folder holding the mirrors (repos/) and the data (viewer/data/)
    /// [default: $SHAPE_HOME, else the current folder].
    #[arg(long, global = true)]
    home: Option<PathBuf>,
    /// The PostgreSQL database shape keeps its state in,
    /// postgres://USER:PASSWORD@HOST:PORT/DATABASE; needed by serve, platform, repo and sync.
    /// Prefer the variable: an option is seen by every user of the computer [default:
    /// $SHAPE_DATABASE_URL].
    #[arg(long, global = true, value_name = "URL")]
    database_url: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Compare two commits and write the graph file.
    Diff {
        /// Path of the git repository (only read, never changed).
        #[arg(long)]
        repo: PathBuf,
        /// The commit or branch to compare from.
        #[arg(long)]
        base: String,
        /// The commit or branch to compare to.
        #[arg(long)]
        head: String,
        /// The graph file to write.
        #[arg(long)]
        out: PathBuf,
        #[command(flatten)]
        options: Options,
    },
    /// Describe a single commit: no base, every status `unchanged`.
    Snapshot {
        /// Path of the git repository (only read, never changed).
        #[arg(long)]
        repo: PathBuf,
        /// The commit or branch to describe.
        #[arg(long)]
        rev: String,
        /// The graph file to write.
        #[arg(long)]
        out: PathBuf,
        #[command(flatten)]
        options: Options,
    },
    /// Compare every branch not yet merged into the target with it: one graph file per branch,
    /// and an `index.json` that lists them.
    Mrs {
        /// Path of the git repository (only read, never changed).
        #[arg(long)]
        repo: PathBuf,
        /// The branch the others would be merged into [default: the branch `origin/HEAD` points
        /// to, else `main`].
        #[arg(long)]
        target: Option<String>,
        /// The folder to write the graph files and `index.json` into.
        #[arg(long)]
        out_dir: PathBuf,
        /// Do not read the repository's open pull requests with the GitHub CLI `gh`.
        #[arg(long)]
        no_github: bool,
        /// Read the pull requests from this file (the JSON `gh pr list --json ...` prints)
        /// instead of running `gh`; for tests.
        #[arg(long, hide = true, conflicts_with = "no_github")]
        github_json: Option<PathBuf>,
        #[command(flatten)]
        options: Options,
    },
    /// Manage the platforms repositories live on (GitHub, GitLab, plain git).
    #[command(subcommand)]
    Platform(repos::PlatformCommand),
    /// Manage the repositories to follow.
    #[command(subcommand)]
    Repo(repos::RepoCommand),
    /// Fetch the followed repositories and build their merge requests into viewer/data/.
    Sync(repos::SyncArgs),
    /// Serve the review page and its endpoints on this computer.
    Serve(ServeArgs),
}

/// The options of `shape serve`; each falls back on the environment variable the Docker stack
/// sets.
#[derive(Args)]
struct ServeArgs {
    /// The port to listen on; 0 lets the system pick a free one [default: $SHAPE_PORT, else
    /// 8777].
    #[arg(long)]
    port: Option<u16>,
    /// The address to listen on: 127.0.0.1, ::1 or localhost unless sign-in is on (the
    /// OIDC_... variables) [default: $SHAPE_BIND, else 127.0.0.1].
    #[arg(long)]
    bind: Option<String>,
    /// The address browsers use [default: $SHAPE_PUBLIC_URL, else http://localhost:<port>].
    #[arg(long)]
    public_url: Option<String>,
    /// Read the page from <FOLDER>/review-app.html on every request instead of the copy built
    /// into the program, and its layout worker from <FOLDER>/layout-worker.js when there is one.
    #[arg(long, value_name = "FOLDER")]
    page: Option<PathBuf>,
    /// How long to wait for the database at start, in seconds; for tests.
    #[arg(long, hide = true, value_name = "SECONDS")]
    database_wait: Option<u64>,
}

/// The value of an environment variable, unless it is unset or empty.
fn env_value(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// Starts the service with the options given, else the environment, else the defaults. Sign-in
/// is on when the environment names a provider (`OIDC_...`, see `shape::service::auth`). The
/// database (`--database-url`, else `SHAPE_DATABASE_URL`) is required.
fn serve(home: PathBuf, database_url: Option<String>, args: ServeArgs) -> Result<()> {
    let sign_in = shape::service::auth::settings::Settings::from_env(env_value)
        .map_err(|e| anyhow::anyhow!("sign-in settings: {e}"))?;
    let port = match (args.port, env_value("SHAPE_PORT")) {
        (Some(port), _) => port,
        (None, Some(text)) => text
            .parse()
            .with_context(|| format!("SHAPE_PORT is not a port: {text}"))?,
        (None, None) => 8777,
    };
    shape::service::serve(shape::service::Options {
        home,
        bind: args
            .bind
            .or_else(|| env_value("SHAPE_BIND"))
            .unwrap_or_else(|| "127.0.0.1".to_string()),
        port,
        public_url: args.public_url.or_else(|| env_value("SHAPE_PUBLIC_URL")),
        page: match args.page {
            Some(folder) => shape::service::page::Page::Folder(folder),
            None => shape::service::page::Page::Built,
        },
        sign_in,
        database_url,
        database_wait: args.database_wait.map_or(
            shape::service::DATABASE_WAIT,
            std::time::Duration::from_secs,
        ),
    })
}

/// The options every subcommand shares: the language and the tables.
#[derive(Args)]
struct Options {
    /// The only language to read; left out, every language with source files at the commit is
    /// read.
    #[arg(long, value_parser = ["java", "rust", "typescript"])]
    lang: Option<String>,
    /// The library roles table [default: data/library-roles.toml, built into the program].
    #[arg(long)]
    roles: Option<PathBuf>,
    /// The class roles table, for every language read [default: data/class-roles.toml for
    /// Java, data/class-roles-rust.toml for Rust, data/class-roles-ts.toml for TypeScript, built
    /// into the program].
    #[arg(long)]
    class_roles: Option<PathBuf>,
    /// The member kinds table (endpoint and injection annotations) [default:
    /// data/member-kinds.toml, built into the program].
    #[arg(long)]
    member_kinds: Option<PathBuf>,
    /// The table of which Maven library each Java import package comes from [default:
    /// data/java-libraries.toml, built into the program].
    #[arg(long)]
    java_libraries: Option<PathBuf>,
    /// Which methods carry their lines as written: the ones the branch adds, changes or removes,
    /// every method, or none.
    #[arg(long, default_value = "changed", value_parser = ["all", "changed", "none"])]
    source: String,
}

/// The options once the languages are known and the tables are loaded.
struct Loaded {
    langs: Vec<Language>,
    roles: Roles,
    tables: Tables,
    source: SourceMode,
}

impl Options {
    /// Picks the languages (from `--lang`, or from the files at `rev`) and loads the tables.
    fn load(self, repo: &Path, rev: &str) -> Result<Loaded> {
        let langs = match self.lang.as_deref().and_then(Language::from_name) {
            Some(lang) => vec![lang],
            None => build::detect_languages(repo, rev)?,
        };
        let paths = TablePaths {
            roles: self.roles,
            class_roles: self.class_roles,
            member_kinds: self.member_kinds,
            java_libraries: self.java_libraries,
        };
        let (roles, tables) = paths.load(&langs)?;
        Ok(Loaded {
            langs,
            roles,
            tables,
            source: SourceMode::from_name(&self.source).unwrap_or_default(),
        })
    }
}

/// Runs the command the program was started with.
pub fn run() -> Result<()> {
    let cli = Cli::parse();
    let home = shape::hosting::settings::home(cli.home.as_deref());
    let database_url = cli
        .database_url
        .filter(|v| !v.is_empty())
        .or_else(|| env_value("SHAPE_DATABASE_URL"));
    let database = database_url.as_deref();
    let (graph, out) = match cli.command {
        Command::Diff {
            repo,
            base,
            head,
            out,
            options,
        } => {
            let t = options.load(&repo, &head)?;
            let graph =
                build::diff_graph(&repo, &base, &head, &t.langs, &t.roles, &t.tables, t.source)?;
            (graph, out)
        }
        Command::Snapshot {
            repo,
            rev,
            out,
            options,
        } => {
            let t = options.load(&repo, &rev)?;
            let graph =
                build::snapshot_graph(&repo, &rev, &t.langs, &t.roles, &t.tables, t.source)?;
            (graph, out)
        }
        Command::Mrs {
            repo,
            target,
            out_dir,
            no_github,
            github_json,
            options,
        } => {
            let github = match (no_github, github_json) {
                (true, _) => github::Source::Off,
                (false, Some(file)) => github::Source::File(file),
                (false, None) => github::Source::Gh,
            };
            return build_mrs(&repo, target.as_deref(), &out_dir, &github, options);
        }
        Command::Platform(command) => std::process::exit(repos::platform(&home, database, command)),
        Command::Repo(command) => std::process::exit(repos::repo(&home, database, command)),
        Command::Sync(args) => std::process::exit(repos::sync(&home, database, args)),
        Command::Serve(args) => return serve(home, database_url, args),
    };
    write_graph(&graph, &out)?;
    println!("{}", graph.summary());
    println!("wrote {}", out.display());
    Ok(())
}

/// Builds every merge request into `out_dir`, printing one line per merge request.
fn build_mrs(
    repo: &Path,
    target: Option<&str>,
    out_dir: &Path,
    github: &github::Source,
    options: Options,
) -> Result<()> {
    let target = mrs::resolve_target(repo, target)?;
    let t = options.load(repo, &target.commit)?;
    // Pull requests are a bonus: without them, say why in one line and carry on.
    let prs = match github {
        github::Source::Off => None,
        _ => match github::pull_requests(repo, github) {
            Ok(prs) => {
                println!("github: {} open pull requests", prs.len());
                Some(prs)
            }
            Err(why) => {
                println!("github: no pull requests read: {why}");
                None
            }
        },
    };
    let graph_of = |base: &str, head: &str| {
        build::diff_graph(repo, base, head, &t.langs, &t.roles, &t.tables, t.source)
    };
    let report = |outcome: mrs::Outcome, branch: &str, detail: &str| {
        println!("{:<8}{branch}  {detail}", outcome.word());
    };
    let built_with = mrs::BuiltWith {
        lang: shape::extract::languages_name(&t.langs),
        source: t.source.name().to_string(),
    };
    let index = mrs::build(
        repo,
        &target,
        &built_with,
        prs.as_deref(),
        out_dir,
        graph_of,
        report,
    )?;
    println!(
        "{} merge requests against {}; wrote {}",
        index.mrs.len(),
        target.name,
        out_dir.join(mrs::index::INDEX_FILE).display()
    );
    Ok(())
}

/// Writes the graph as JSON, creating the output folder if needed.
fn write_graph(graph: &Graph, out: &Path) -> Result<()> {
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("could not create {}", dir.display()))?;
    }
    let json = serde_json::to_string_pretty(graph).context("could not serialise the graph")?;
    std::fs::write(out, json).with_context(|| format!("could not write {}", out.display()))
}
