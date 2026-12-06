//! The comparisons the service computes on request, one at a time. A thread cannot be stopped,
//! so a request does not run its comparison itself: the comparison runs in a thread of its own,
//! after the one before it, and the request waits for it up to a time limit. Past the limit the
//! request is answered while the comparison carries on and is kept when it ends, so that asking
//! again gets it. Requests for the same comparison while it runs wait for that one, rather than
//! starting another.

use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How long a request waits for its comparison by default.
pub const LIMIT: Duration = Duration::from_secs(120);

/// The work of a comparison: the graph's bytes, or why it failed.
pub type Task = Box<dyn FnOnce() -> Result<Vec<u8>, String> + Send>;

/// What a request gets.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Done(Arc<Vec<u8>>),
    Failed(String),
    /// The comparison panicked.
    Panicked,
    /// The time limit passed first: the comparison is still running.
    StillRunning,
}

/// The comparisons running or waiting for their turn, by key.
#[derive(Debug, Default)]
pub struct Comparisons {
    pending: Mutex<HashMap<String, Arc<Pending>>>,
    /// Held by the comparison that runs.
    turn: Mutex<()>,
}

/// One comparison, and the requests waiting for it.
#[derive(Debug, Default)]
struct Pending {
    outcome: Mutex<Option<Finished>>,
    done: Condvar,
}

/// How a comparison ended.
#[derive(Debug, Clone)]
enum Finished {
    Done(Arc<Vec<u8>>),
    Failed(String),
    Panicked,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Comparisons {
    /// None running.
    pub fn new() -> Comparisons {
        Comparisons::default()
    }

    /// The outcome of the comparison `key`, waiting for it at most `limit`. When it is not
    /// running yet, `task` is started in a thread of its own, after the comparisons before it;
    /// otherwise `task` is dropped and the running one is waited for.
    pub fn ask(self: &Arc<Self>, key: &str, task: Task, limit: Duration) -> Outcome {
        let pending = {
            let mut all = lock(&self.pending);
            match all.get(key) {
                Some(pending) => Arc::clone(pending),
                None => {
                    let pending = Arc::new(Pending::default());
                    all.insert(key.to_string(), Arc::clone(&pending));
                    let (me, mine, name) =
                        (Arc::clone(self), Arc::clone(&pending), key.to_string());
                    let started = std::thread::Builder::new()
                        .name("compare".to_string())
                        .spawn(move || me.run(&name, &mine, task));
                    if started.is_err() {
                        all.remove(key);
                        return Outcome::Failed("the comparison could not be started".to_string());
                    }
                    pending
                }
            }
        };
        wait(&pending, limit)
    }

    /// Runs `task` in its turn, keeps how it ended and wakes those who wait for it.
    fn run(&self, key: &str, pending: &Pending, task: Task) {
        let finished = {
            let _turn = lock(&self.turn);
            match std::panic::catch_unwind(AssertUnwindSafe(task)) {
                Ok(Ok(bytes)) => Finished::Done(Arc::new(bytes)),
                Ok(Err(why)) => Finished::Failed(why),
                Err(_) => Finished::Panicked,
            }
        };
        lock(&self.pending).remove(key);
        *lock(&pending.outcome) = Some(finished);
        pending.done.notify_all();
    }
}

/// Waits at most `limit` for `pending` to end.
fn wait(pending: &Pending, limit: Duration) -> Outcome {
    let deadline = Instant::now() + limit;
    let mut outcome = lock(&pending.outcome);
    loop {
        match &*outcome {
            Some(Finished::Done(bytes)) => return Outcome::Done(Arc::clone(bytes)),
            Some(Finished::Failed(why)) => return Outcome::Failed(why.clone()),
            Some(Finished::Panicked) => return Outcome::Panicked,
            None => {}
        }
        let now = Instant::now();
        if now >= deadline {
            return Outcome::StillRunning;
        }
        outcome = pending
            .done
            .wait_timeout(outcome, deadline - now)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    const LONG: Duration = Duration::from_secs(10);

    /// A comparison that counts its runs, waits for `go` and keeps its result in `kept`, as the
    /// real one keeps its file.
    fn gated(
        runs: &Arc<AtomicUsize>,
        go: mpsc::Receiver<()>,
        kept: &Arc<Mutex<Option<Vec<u8>>>>,
    ) -> Task {
        let (runs, kept) = (Arc::clone(runs), Arc::clone(kept));
        Box::new(move || {
            runs.fetch_add(1, Ordering::SeqCst);
            let _ = go.recv_timeout(LONG);
            let bytes = b"{\"graph\":1}".to_vec();
            *lock(&kept) = Some(bytes.clone());
            Ok(bytes)
        })
    }

    /// A comparison that only counts its runs.
    fn counted(runs: &Arc<AtomicUsize>) -> Task {
        let runs = Arc::clone(runs);
        Box::new(move || {
            runs.fetch_add(1, Ordering::SeqCst);
            Ok(b"other".to_vec())
        })
    }

    /// Waits until `check` holds, failing after [`LONG`].
    fn until(check: impl Fn() -> bool) {
        let started = Instant::now();
        while !check() {
            assert!(started.elapsed() < LONG, "never happened");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn holders(comparisons: &Comparisons, key: &str) -> usize {
        lock(&comparisons.pending)
            .get(key)
            .map_or(0, Arc::strong_count)
    }

    #[test]
    fn two_requests_for_the_same_comparison_share_it() {
        let comparisons = Arc::new(Comparisons::new());
        let runs = Arc::new(AtomicUsize::new(0));
        let kept = Arc::new(Mutex::new(None));
        let (go, wait) = mpsc::channel();
        let first = {
            let (c, task) = (Arc::clone(&comparisons), gated(&runs, wait, &kept));
            std::thread::spawn(move || c.ask("k", task, LONG))
        };
        until(|| runs.load(Ordering::SeqCst) == 1);
        let second = {
            let (c, task) = (Arc::clone(&comparisons), counted(&runs));
            std::thread::spawn(move || c.ask("k", task, LONG))
        };
        // The map, the running thread and the two requests hold it.
        until(|| holders(&comparisons, "k") == 4);
        go.send(()).unwrap();
        let expected = Outcome::Done(Arc::new(b"{\"graph\":1}".to_vec()));
        assert_eq!(first.join().unwrap(), expected);
        assert_eq!(second.join().unwrap(), expected);
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        assert_eq!(holders(&comparisons, "k"), 0);
    }

    #[test]
    fn past_the_limit_the_comparison_carries_on_and_asking_again_gets_it() {
        let comparisons = Arc::new(Comparisons::new());
        let runs = Arc::new(AtomicUsize::new(0));
        let kept = Arc::new(Mutex::new(None));
        let (go, wait) = mpsc::channel();
        let short = Duration::from_millis(30);
        assert_eq!(
            comparisons.ask("k", gated(&runs, wait, &kept), short),
            Outcome::StillRunning
        );
        // Asked again while it runs: still waiting, and no second run.
        assert_eq!(
            comparisons.ask("k", counted(&runs), short),
            Outcome::StillRunning
        );
        go.send(()).unwrap();
        // As the route does: what is kept first, else ask.
        until(|| lock(&kept).is_some());
        let again = match lock(&kept).clone() {
            Some(bytes) => Outcome::Done(Arc::new(bytes)),
            None => comparisons.ask("k", counted(&runs), LONG),
        };
        assert_eq!(again, Outcome::Done(Arc::new(b"{\"graph\":1}".to_vec())));
        assert_eq!(runs.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_panic_is_answered_and_the_next_comparison_runs() {
        let comparisons = Arc::new(Comparisons::new());
        let broken: Task = Box::new(|| panic!("a broken comparison"));
        assert_eq!(comparisons.ask("a", broken, LONG), Outcome::Panicked);
        let failed: Task = Box::new(|| Err("no such object".to_string()));
        assert_eq!(
            comparisons.ask("a", failed, LONG),
            Outcome::Failed("no such object".to_string())
        );
        let runs = Arc::new(AtomicUsize::new(0));
        assert_eq!(
            comparisons.ask("a", counted(&runs), LONG),
            Outcome::Done(Arc::new(b"other".to_vec()))
        );
        assert_eq!(runs.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn comparisons_run_one_at_a_time() {
        let comparisons = Arc::new(Comparisons::new());
        let at_once = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let threads: Vec<_> = (0..4)
            .map(|i| {
                let (c, at_once, most) = (
                    Arc::clone(&comparisons),
                    Arc::clone(&at_once),
                    Arc::clone(&most),
                );
                std::thread::spawn(move || {
                    let task: Task = Box::new(move || {
                        let now = at_once.fetch_add(1, Ordering::SeqCst) + 1;
                        most.fetch_max(now, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(20));
                        at_once.fetch_sub(1, Ordering::SeqCst);
                        Ok(Vec::new())
                    });
                    c.ask(&format!("k{i}"), task, LONG)
                })
            })
            .collect();
        for thread in threads {
            assert_eq!(thread.join().unwrap(), Outcome::Done(Arc::new(Vec::new())));
        }
        assert_eq!(most.load(Ordering::SeqCst), 1);
    }
}
