//! The sync the service runs, one at a time, in a thread of its own. Its lines are kept in memory
//! so that anyone can follow it from the start, while it runs or after it ended, and the last
//! line says how it ended. The same place holds the lock every change of the settings takes in
//! the service, so that none starts while its sync runs; the database keeps two changes from
//! rewriting the settings together (`crate::review::state::settings::change`).

use serde::Serialize;
use std::io::Read;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

/// The work of a sync: it hands each line to the function it is given and returns its exit code.
pub type Work = Box<dyn FnOnce(&mut dyn FnMut(String)) -> i32 + Send>;

/// The sync of the service and the lock of the settings.
#[derive(Debug, Default)]
pub struct Jobs {
    state: Mutex<State>,
    /// Woken each time a line is added or the sync ends.
    more: Condvar,
    /// Held while the settings are changed and while a sync is started.
    settings: Mutex<()>,
}

/// The running or last sync.
#[derive(Debug, Default)]
struct State {
    /// How many syncs have started since the service did; 0 before the first.
    run: u64,
    running: bool,
    /// Its lines so far, without line ends; the last one is the exit line once it ended.
    lines: Vec<String>,
}

/// The last line of a sync, `{"event":"exit","code":n}`, with an error when it failed without
/// reporting why.
#[derive(Serialize)]
struct Exit {
    event: &'static str,
    code: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// The only line sent to a follower when no sync has run since the service started.
pub const IDLE_LINE: &str = r#"{"event":"idle"}"#;

impl Jobs {
    /// No sync yet.
    pub fn new() -> Jobs {
        Jobs::default()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a sync is running.
    pub fn running(&self) -> bool {
        self.state().running
    }

    /// Runs `change` holding the settings lock, unless a sync runs: then `None`, and nothing ran.
    pub fn change<T>(&self, change: impl FnOnce() -> T) -> Option<T> {
        let _settings = self.settings.lock().unwrap_or_else(PoisonError::into_inner);
        if self.running() {
            return None;
        }
        Some(change())
    }

    /// Starts `work` in a thread of its own, unless a sync runs already: then `Ok(false)`. The
    /// lines of the last sync are dropped. Whatever happens to `work`, even a panic, its lines
    /// end with the exit line and the sync is no longer running.
    pub fn start(self: &Arc<Self>, work: Work) -> std::io::Result<bool> {
        let _settings = self.settings.lock().unwrap_or_else(PoisonError::into_inner);
        let run = {
            let mut state = self.state();
            if state.running {
                return Ok(false);
            }
            state.run += 1;
            state.running = true;
            state.lines.clear();
            state.run
        };
        let jobs = Arc::clone(self);
        let started = std::thread::Builder::new()
            .name("sync".to_string())
            .spawn(move || jobs.run(run, work));
        match started {
            Ok(_) => Ok(true),
            Err(e) => {
                self.state().running = false;
                Err(e)
            }
        }
    }

    /// Runs `work`, then adds the exit line and marks the sync ended.
    fn run(&self, run: u64, work: Work) {
        let mut push = |line: String| self.push(run, line);
        let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| work(&mut push)));
        let exit = match outcome {
            Ok(code) => Exit {
                event: "exit",
                code,
                error: None,
            },
            Err(panic) => Exit {
                event: "exit",
                code: 1,
                error: Some(format!("the sync failed: {}", panic_message(&*panic))),
            },
        };
        let line = serde_json::to_string(&exit).unwrap_or_default();
        let mut state = self.state();
        if state.run == run {
            state.lines.push(line);
            state.running = false;
        }
        drop(state);
        self.more.notify_all();
    }

    /// Adds a line to the sync `run`, and wakes those who follow it.
    fn push(&self, run: u64, line: String) {
        let mut state = self.state();
        if state.run == run {
            state.lines.push(line);
        }
        drop(state);
        self.more.notify_all();
    }

    /// The lines of the running or last sync as a body that ends with it: those so far at once,
    /// then each new one as it comes. With no sync since the service started, [`IDLE_LINE`].
    pub fn follow(self: &Arc<Self>) -> Follower {
        let run = self.state().run;
        let pending = if run == 0 {
            format!("{IDLE_LINE}\n").into_bytes()
        } else {
            Vec::new()
        };
        Follower {
            jobs: Arc::clone(self),
            run,
            next: 0,
            pending,
            at: 0,
        }
    }
}

/// The message a panic was raised with.
fn panic_message(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic".to_string())
        .replace(['\r', '\n'], " ")
}

/// The lines of one sync, read as they come, each ended by `\n`. Reading waits for the next line
/// while the sync runs, and ends once its last line was read. The sync never waits for a
/// follower: one that stops reading only holds its own copy.
pub struct Follower {
    jobs: Arc<Jobs>,
    /// The sync followed.
    run: u64,
    /// The index of the next line to take.
    next: usize,
    /// What was taken and not read yet.
    pending: Vec<u8>,
    at: usize,
}

impl Follower {
    /// Takes the lines added since the last time, waiting for one while the sync runs; false
    /// when there will be none.
    fn take(&mut self) -> bool {
        let mut state = self.jobs.state();
        loop {
            if state.run != self.run {
                // Another sync started: the one followed is over.
                return false;
            }
            if self.next < state.lines.len() {
                self.pending.clear();
                self.at = 0;
                for line in &state.lines[self.next..] {
                    self.pending.extend_from_slice(line.as_bytes());
                    self.pending.push(b'\n');
                }
                self.next = state.lines.len();
                return true;
            }
            if !state.running {
                return false;
            }
            state = self
                .jobs
                .more
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Read for Follower {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.at == self.pending.len() && !self.take() {
            return Ok(0);
        }
        let count = buffer.len().min(self.pending.len() - self.at);
        buffer[..count].copy_from_slice(&self.pending[self.at..self.at + count]);
        self.at += count;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    const LIMIT: Duration = Duration::from_secs(10);

    fn read_all(follower: Follower) -> String {
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let mut text = String::new();
            let mut follower = follower;
            let _ = follower.read_to_string(&mut text);
            let _ = send.send(text);
        });
        receive.recv_timeout(LIMIT).expect("the follower ends")
    }

    fn wait_until_ended(jobs: &Jobs) {
        let started = Instant::now();
        while jobs.running() {
            assert!(started.elapsed() < LIMIT, "the sync did not end");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A sync that writes `first`, waits for `go`, writes `second` and ends with code 0.
    fn gated(go: mpsc::Receiver<()>) -> Work {
        Box::new(move |line| {
            line(r#"{"event":"start","repos":[]}"#.to_string());
            let _ = go.recv_timeout(LIMIT);
            line(r#"{"event":"end","ok":0,"failed":0}"#.to_string());
            0
        })
    }

    #[test]
    fn before_any_sync_a_follower_gets_idle() {
        let jobs = Arc::new(Jobs::new());
        assert!(!jobs.running());
        assert_eq!(read_all(jobs.follow()), "{\"event\":\"idle\"}\n");
    }

    #[test]
    fn a_follower_gets_the_history_then_the_live_lines_then_the_exit() {
        let jobs = Arc::new(Jobs::new());
        let (go, wait) = mpsc::channel();
        assert!(jobs.start(gated(wait)).unwrap());
        assert!(jobs.running());
        // One sync at a time, and no settings change meanwhile.
        assert!(!jobs.start(Box::new(|_| 0)).unwrap());
        assert_eq!(jobs.change(|| 1), None);

        // Wait for the first line, then follow: it comes from the history, the rest live.
        let started = Instant::now();
        while jobs.state().lines.is_empty() {
            assert!(started.elapsed() < LIMIT);
            std::thread::sleep(Duration::from_millis(5));
        }
        let early = jobs.follow();
        let reader = std::thread::spawn(move || read_all(early));
        go.send(()).unwrap();
        let expected = "{\"event\":\"start\",\"repos\":[]}\n\
                        {\"event\":\"end\",\"ok\":0,\"failed\":0}\n\
                        {\"event\":\"exit\",\"code\":0}\n";
        assert_eq!(reader.join().unwrap(), expected);
        wait_until_ended(&jobs);
        // A late follower, or one that comes back, gets the same lines.
        assert_eq!(read_all(jobs.follow()), expected);
        assert_eq!(read_all(jobs.follow()), expected);
        assert_eq!(jobs.change(|| 1), Some(1));
    }

    #[test]
    fn a_panic_ends_the_sync_with_an_error() {
        let jobs = Arc::new(Jobs::new());
        assert!(jobs
            .start(Box::new(|line| {
                line("{\"event\":\"start\",\"repos\":[\"a\"]}".to_string());
                panic!("broken\nhere");
            }))
            .unwrap());
        wait_until_ended(&jobs);
        assert_eq!(
            read_all(jobs.follow()),
            "{\"event\":\"start\",\"repos\":[\"a\"]}\n\
             {\"event\":\"exit\",\"code\":1,\"error\":\"the sync failed: broken here\"}\n"
        );
        // And another can start.
        assert!(jobs.start(Box::new(|_| 1)).unwrap());
        wait_until_ended(&jobs);
        assert_eq!(read_all(jobs.follow()), "{\"event\":\"exit\",\"code\":1}\n");
    }

    #[test]
    fn a_follower_that_stops_reading_holds_nothing_back() {
        let jobs = Arc::new(Jobs::new());
        let (go, wait) = mpsc::channel();
        assert!(jobs.start(gated(wait)).unwrap());
        let mut gone = jobs.follow();
        let mut first = [0u8; 4];
        assert_eq!(gone.read(&mut first).unwrap(), 4);
        drop(gone);
        go.send(()).unwrap();
        wait_until_ended(&jobs);
        assert!(read_all(jobs.follow()).ends_with("{\"event\":\"exit\",\"code\":0}\n"));
    }

    #[test]
    fn small_reads_get_every_byte() {
        let jobs = Arc::new(Jobs::new());
        assert!(jobs
            .start(Box::new(|line| {
                line("abcdef".to_string());
                0
            }))
            .unwrap());
        wait_until_ended(&jobs);
        let mut follower = jobs.follow();
        let mut text = Vec::new();
        let mut byte = [0u8; 3];
        loop {
            let read = follower.read(&mut byte).unwrap();
            if read == 0 {
                break;
            }
            text.extend_from_slice(&byte[..read]);
        }
        assert_eq!(text, b"abcdef\n{\"event\":\"exit\",\"code\":0}\n");
    }
}
