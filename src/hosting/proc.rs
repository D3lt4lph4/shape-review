//! Runs other programs (`git`, `gh`, `glab`, `curl`, `node`) with a time limit, without a shell,
//! and so that none of them can stop to ask a question nobody is there to answer.

use anyhow::{bail, Context, Result};
use std::io::{Read, Write};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// What a finished program printed, and how it ended.
#[derive(Debug)]
pub struct Finished {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Finished {
    /// The first non-empty line of what the program wrote to its error output, trimmed; the
    /// last one when `last` is true (git puts the reason last, after its progress lines).
    pub fn error_line(&self, last: bool) -> String {
        let text = String::from_utf8_lossy(&self.stderr);
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        let line = if last {
            lines.next_back()
        } else {
            lines.next()
        };
        line.unwrap_or("").to_string()
    }
}

/// Why a program could not be run to its end.
#[derive(Debug)]
pub enum Failure {
    /// The program is not installed (not found on PATH).
    NotFound,
    /// It ran past its time limit and was stopped.
    TimedOut(Duration),
    /// Anything else (could not start it, could not read its output).
    Other(anyhow::Error),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::NotFound => write!(f, "not installed"),
            Failure::TimedOut(limit) => write!(f, "gave no answer within {} s", limit.as_secs()),
            Failure::Other(e) => write!(f, "{e:#}"),
        }
    }
}

/// Runs `command`, writing `input` to its standard input (then closing it), and waits at most
/// `limit` for it to end; past that it is killed. Standard output and error are read in full.
pub fn run(
    mut command: Command,
    input: Option<&[u8]>,
    limit: Duration,
) -> std::result::Result<Finished, Failure> {
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Failure::NotFound),
        Err(e) => return Err(Failure::Other(e.into())),
    };
    if let (Some(bytes), Some(mut stdin)) = (input, child.stdin.take()) {
        // A program that exits without reading its input is not an error here.
        let _ = stdin.write_all(bytes);
    }
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= limit => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Failure::TimedOut(limit));
            }
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(Failure::Other(e.into())),
        }
    };
    // A grandchild (ssh under git) may still hold the pipes open; do not wait for it forever.
    let collect =
        |rx: mpsc::Receiver<Vec<u8>>| rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
    Ok(Finished {
        status,
        stdout: collect(stdout),
        stderr: collect(stderr),
    })
}

/// Reads a pipe to its end on its own thread, so that a full pipe never blocks the program.
fn drain(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        let _ = tx.send(bytes);
    });
    rx
}

/// A `git` command that never prompts: no terminal questions, no credential dialog, ssh in
/// batch mode (unless the machine already sets `GIT_SSH_COMMAND`), and the `ext` and `fd`
/// transports refused. Git's own access (ssh keys, credential helper) is used as it is.
pub fn quiet_git() -> Command {
    let mut command = Command::new("git");
    command
        .args([
            "-c",
            "protocol.ext.allow=never",
            "-c",
            "protocol.fd.allow=never",
        ])
        .args(["-c", "credential.interactive=never"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_ASKPASS", "")
        .env("SSH_ASKPASS", "");
    if std::env::var_os("GIT_SSH_COMMAND").is_none() {
        command.env("GIT_SSH_COMMAND", "ssh -oBatchMode=yes -oConnectTimeout=20");
    }
    command
}

/// Runs a quiet `git` (see [`quiet_git`]) with `args` and returns its standard output, or the
/// one line saying why it failed. `redact` lists texts (such as a URL with a password in it)
/// replaced by their safe form in that line.
pub fn git(args: &[&str], limit: Duration, redact: &[(&str, &str)]) -> Result<String> {
    let mut command = quiet_git();
    command.args(args);
    let done = match run(command, None, limit) {
        Ok(done) => done,
        Err(Failure::NotFound) => bail!("git is not installed"),
        Err(failure) => bail!("git {}", failure),
    };
    if !done.status.success() {
        let mut line = reason(&String::from_utf8_lossy(&done.stderr));
        for (secret, safe) in redact {
            if !secret.is_empty() {
                line = line.replace(secret, safe);
            }
        }
        bail!("{line}");
    }
    String::from_utf8(done.stdout).context("git printed text that is not UTF-8")
}

/// The one line of git's error output that says why it failed: a line naming the cause (access
/// denied, unknown host, missing repository) before git's generic advice, else the first
/// `fatal:` or `error:` line, else the last line.
pub fn reason(stderr: &str) -> String {
    const ADVICE: [&str; 3] = [
        "could not read from remote repository",
        "please make sure you have the correct access rights",
        "and the repository exists",
    ];
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .filter(|l| !ADVICE.iter().any(|a| l.to_lowercase().contains(a)))
        .collect();
    let line = lines
        .iter()
        .find(|l| l.starts_with("fatal:") || l.starts_with("error:"))
        .or_else(|| {
            lines
                .iter()
                .find(|l| l.contains("denied") || l.contains("failed"))
        })
        .or(lines.last())
        .copied()
        .unwrap_or("git failed");
    let line = line
        .trim_start_matches("fatal: ")
        .trim_start_matches("error: ");
    line.chars().take(300).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_program_is_told_apart() {
        let result = run(
            Command::new("program-that-is-not-installed-anywhere"),
            None,
            Duration::from_secs(5),
        );
        assert!(matches!(result, Err(Failure::NotFound)));
    }

    #[test]
    fn output_and_input_go_through() {
        let mut command = quiet_git();
        command.args(["hash-object", "--stdin"]);
        let done = run(command, Some(b"hello\n"), Duration::from_secs(30)).expect("git runs");
        assert!(done.status.success());
        assert_eq!(
            String::from_utf8_lossy(&done.stdout).trim(),
            "ce013625030ba8dba906f756967f9e9ca394464a"
        );
    }

    #[test]
    fn the_cause_is_picked_before_the_advice() {
        let ssh = "git@github.com: Permission denied (publickey).\r\nfatal: Could not read from remote repository.\n\nPlease make sure you have the correct access rights\nand the repository exists.\n";
        assert_eq!(
            reason(ssh),
            "git@github.com: Permission denied (publickey)."
        );
        let host = "ssh: Could not resolve hostname nowhere: No such host is known.\nfatal: Could not read from remote repository.\n";
        assert!(
            reason(host).contains("Could not resolve hostname"),
            "{}",
            reason(host)
        );
        let local = "fatal: 'C:/x' does not appear to be a git repository\nfatal: Could not read from remote repository.\n";
        assert_eq!(
            reason(local),
            "'C:/x' does not appear to be a git repository"
        );
    }

    #[test]
    fn the_reason_of_a_git_failure_is_one_line() {
        let err = git(
            &["rev-parse", "--verify", "no-such-ref-anywhere"],
            Duration::from_secs(30),
            &[("no-such-ref-anywhere", "<ref>")],
        )
        .expect_err("fails");
        let text = format!("{err:#}");
        assert!(!text.contains('\n'), "{text}");
        assert!(!text.contains("no-such-ref-anywhere"), "{text}");
    }
}
