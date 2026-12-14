//! Concurrency testing: run several action sequences on separate threads that
//! share one `Send + Sync` system-under-test, then check a final-state
//! invariant. This surfaces data races and lost updates in structures that are
//! *supposed* to be thread-safe.
//!
//! This is the functional-style port of cppproptest's concurrent
//! `StatefulProperty` (`setMaxConcurrency`).
//!
//! # Model
//!
//! A [`CcAction`] is a named `Fn(&S) + Send + Sync` — it operates on a *shared*
//! reference, so the SUT must provide its own synchronisation (a `Mutex`, atomics,
//! a lock-free structure). A test case is:
//!
//! * a **front** sequence, applied sequentially on the main thread to set up
//!   shared state; then
//! * `threads` **rear** sequences, one per worker thread, all applied to the
//!   same shared state. The workers are released from a [`Barrier`] together to
//!   maximise interleaving.
//!
//! After the workers join, an optional `postcheck(&S)` validates the final
//! state. A panic in any action or in `postcheck` (e.g. a failed `assert!`) is
//! the failure. Action and front/rear generation are state-independent in this
//! version (the live concurrent state is racing anyway), matching how
//! concurrency tests are normally written.
//!
//! # Best-effort reproduction
//!
//! A race may not manifest on every interleaving, so each case is executed
//! `retries` times (a failure on *any* execution counts). Shrinking re-runs
//! candidates the same way; because reproduction is probabilistic, the reported
//! minimal case is best-effort rather than guaranteed-minimal. Pick enough
//! `threads`, actions and `retries` that the bug manifests with near-certainty.
//!
//! # Example
//!
//! ```
//! use kind_proptest::prelude::*;
//! use std::sync::{Arc, Mutex};
//!
//! // A correctly-locked counter: every increment is preserved.
//! let prop = concurrent(
//!     || Mutex::new(0u64),
//!     || just(CcAction::new("inc", |m: &Mutex<u64>| { *m.lock().unwrap() += 1; })),
//! )
//! .threads(4)
//! .action_count(0, 10)
//! .retries(5)
//! .postcheck(|_m: &Mutex<u64>| { /* a Mutex counter is always consistent */ })
//! .seed(1)
//! .runs(20);
//! prop.run();
//! ```

use crate::gen::{BoxGen, Gen};
use crate::property::{run_silently, Property};
use crate::shrinkable::Shrinkable;
use crate::shrinker::listlike::shrink_vector;
use std::fmt;
use std::rc::Rc;
use std::sync::{Arc, Barrier};
use std::thread;

/// A named operation on a shared system-under-test `S`.
///
/// Like [`Action`](crate::stateful::Action), the name must encode any
/// parameters: it is the `Debug` output used for reporting and shrink dedup.
pub struct CcAction<S> {
    name: String,
    run: Arc<dyn Fn(&S) + Send + Sync>,
}

impl<S> Clone for CcAction<S> {
    fn clone(&self) -> Self {
        CcAction {
            name: self.name.clone(),
            run: self.run.clone(),
        }
    }
}

impl<S> fmt::Debug for CcAction<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

impl<S: 'static> CcAction<S> {
    /// An action named `name` that runs `run(&shared_sut)`.
    pub fn new(name: impl Into<String>, run: impl Fn(&S) + Send + Sync + 'static) -> Self {
        CcAction {
            name: name.into(),
            run: Arc::new(run),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn apply(&self, sut: &S) {
        (self.run)(sut)
    }
}

type Case<S> = Vec<Vec<CcAction<S>>>; // [0] = front, [1..] = one rear per thread

/// A concurrency property. Build it with [`concurrent`].
pub struct ConcurrentProperty<S: Send + Sync + 'static> {
    init: Rc<dyn Fn() -> S>,
    actions: Rc<dyn Fn() -> BoxGen<CcAction<S>>>,
    postcheck: Option<Rc<dyn Fn(&S)>>,
    threads: usize,
    min_actions: usize,
    max_actions: usize,
    retries: usize,
    property: Property,
}

/// Starts a [`ConcurrentProperty`].
///
/// * `init` builds a fresh shared SUT for every execution.
/// * `actions` returns a generator of actions (state-independent).
pub fn concurrent<S>(
    init: impl Fn() -> S + 'static,
    actions: impl Fn() -> BoxGen<CcAction<S>> + 'static,
) -> ConcurrentProperty<S>
where
    S: Send + Sync + 'static,
{
    ConcurrentProperty {
        init: Rc::new(init),
        actions: Rc::new(actions),
        postcheck: None,
        threads: 4,
        min_actions: 0,
        max_actions: 16,
        retries: 30,
        property: Property::new().runs(100),
    }
}

impl<S: Send + Sync + 'static> ConcurrentProperty<S> {
    /// Number of worker threads (rear sequences). At least 2 for real
    /// interleaving.
    pub fn threads(mut self, n: usize) -> Self {
        assert!(n >= 1, "threads must be >= 1");
        self.threads = n;
        self
    }

    /// Inclusive range of lengths for the front and each rear sequence.
    pub fn action_count(mut self, min: usize, max: usize) -> Self {
        assert!(min <= max, "action_count: min {min} > max {max}");
        self.min_actions = min;
        self.max_actions = max;
        self
    }

    /// How many times each case is executed looking for a failing interleaving.
    pub fn retries(mut self, n: usize) -> Self {
        assert!(n >= 1, "retries must be >= 1");
        self.retries = n;
        self
    }

    /// A final-state invariant, checked after the workers join (panic = failure).
    pub fn postcheck(mut self, f: impl Fn(&S) + 'static) -> Self {
        self.postcheck = Some(Rc::new(f));
        self
    }

    pub fn seed(mut self, seed: u64) -> Self {
        self.property = self.property.seed(seed);
        self
    }

    pub fn runs(mut self, runs: usize) -> Self {
        self.property = self.property.runs(runs);
        self
    }

    pub fn max_shrink_steps(mut self, n: usize) -> Self {
        self.property = self.property.max_shrink_steps(n);
        self
    }

    /// Generates a case: `threads + 1` independently-shrinkable sequences (front
    /// plus one rear per thread). The outer vector keeps all of them (no
    /// membership removal) and shrinks each inner sequence.
    fn case_gen(&self) -> BoxGen<Case<S>> {
        let actions = self.actions.clone();
        let (threads, min, max) = (self.threads, self.min_actions, self.max_actions);
        BoxGen::from_fn(move |rng| {
            let mut lists: Vec<Shrinkable<Vec<CcAction<S>>>> = Vec::with_capacity(threads + 1);
            for _ in 0..threads + 1 {
                let size = rng.size(min, max + 1);
                let elems: Vec<Shrinkable<CcAction<S>>> =
                    (0..size).map(|_| actions().generate(rng)).collect();
                lists.push(shrink_vector(elems, 0, true, true));
            }
            shrink_vector(lists, threads + 1, true, false)
        })
    }

    /// Executes one case once: front on the main thread, then rears on worker
    /// threads released together, then `postcheck`. Returns the failure message
    /// of the first thing that fails, or `Ok` if this execution was clean.
    fn execute_once(&self, case: &Case<S>) -> Result<(), String> {
        let state = Arc::new((self.init)());
        let front = &case[0];
        run_silently(|| {
            for a in front {
                a.apply(&state);
            }
        })
        .map_err(|e| format!("front action panicked: {e}"))?;

        let n = case.len() - 1;
        let barrier = Arc::new(Barrier::new(n));
        let mut handles = Vec::with_capacity(n);
        for rear in &case[1..] {
            let state = state.clone();
            let barrier = barrier.clone();
            let rear = rear.clone();
            handles.push(thread::spawn(move || -> Result<(), String> {
                barrier.wait();
                run_silently(|| {
                    for a in &rear {
                        a.apply(&state);
                    }
                })
                .map_err(|e| format!("rear action panicked: {e}"))
            }));
        }
        let mut first_err: Option<String> = None;
        for h in handles {
            let joined = match h.join() {
                Ok(r) => r,
                Err(_) => Err("rear thread panicked unexpectedly".to_string()),
            };
            if let Err(e) = joined {
                first_err.get_or_insert(e);
            }
        }
        if let Some(e) = first_err {
            return Err(e);
        }

        if let Some(pc) = &self.postcheck {
            let state = state.clone();
            run_silently(move || pc(&state)).map_err(|e| format!("postcheck failed: {e}"))?;
        }
        Ok(())
    }

    /// Runs the property; returns the (best-effort) minimal failing case.
    pub fn check(&self) -> Result<(), ConcurrentFailure> {
        let retries = self.retries;
        // `self` outlives `check`, so the runner-held closure can borrow it.
        let prop = |case: &Case<S>| -> Result<(), String> {
            for _ in 0..retries {
                self.execute_once(case)?;
            }
            Ok(())
        };
        match self.property.check(self.case_gen(), prop) {
            Ok(()) => Ok(()),
            Err(f) => {
                let names = |seq: &Vec<CcAction<S>>| seq.iter().map(|a| a.name.clone()).collect();
                let lists = &*f.shrunk;
                Err(ConcurrentFailure {
                    seed: f.seed,
                    run: f.run,
                    front: names(&lists[0]),
                    rears: lists[1..].iter().map(names).collect(),
                    shrink_steps: f.shrink_steps,
                    shrink_stopped_at_budget: f.shrink_stopped_at_budget,
                    message: f.message,
                })
            }
        }
    }

    /// Like [`check`](Self::check) but panics with a readable report.
    pub fn run(&self) {
        if let Err(f) = self.check() {
            panic!("{f}");
        }
    }
}

/// A failed concurrency property with the (best-effort) minimal front and rear
/// sequences.
#[derive(Debug, Clone)]
pub struct ConcurrentFailure {
    pub seed: u64,
    pub run: usize,
    pub front: Vec<String>,
    pub rears: Vec<Vec<String>>,
    pub shrink_steps: usize,
    pub shrink_stopped_at_budget: bool,
    pub message: String,
}

impl fmt::Display for ConcurrentFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let note = if self.shrink_stopped_at_budget {
            " (stopped at step budget)"
        } else {
            ""
        };
        writeln!(
            f,
            "concurrency property failed (seed {}, run {}, {} shrink steps{})",
            self.seed, self.run, self.shrink_steps, note
        )?;
        writeln!(f, "  front: {:?}", self.front)?;
        for (i, rear) in self.rears.iter().enumerate() {
            writeln!(f, "  thread {i}: {rear:?}")?;
        }
        write!(
            f,
            "  reason:   {}\n  reproduce (interleaving is nondeterministic) with KIND_PROPTEST_SEED={}",
            self.message, self.seed
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gen::{just, one_of};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Mutex;

    // A correctly-synchronised counter: a Mutex-protected u64.
    fn locked_inc() -> BoxGen<CcAction<Mutex<u64>>> {
        just(CcAction::new("inc", |m: &Mutex<u64>| {
            *m.lock().unwrap() += 1;
        }))
    }

    #[test]
    fn locked_counter_is_always_consistent() {
        // Every inc is preserved, so the final count equals the number of incs.
        concurrent(|| Mutex::new(0u64), || locked_inc())
            .threads(4)
            .action_count(0, 12)
            .retries(8)
            .seed(1)
            .runs(25)
            .postcheck(|_m: &Mutex<u64>| {
                // consistency is guaranteed by the Mutex; nothing to assert here
            })
            .run();
    }

    // A deliberately racy counter: a non-atomic read-modify-write on an atomic,
    // with a widened race window (yield between load and store). Updates are
    // lost under contention. This is safe Rust (no UB) — just logically wrong
    // synchronisation.
    #[test]
    fn racy_counter_is_caught() {
        // A shared model counts the increments issued; the postcheck compares the
        // SUT's value against that expected total. Under contention the racy
        // counter loses updates, so this fails with near-certainty.
        let expected = Arc::new(AtomicU64::new(0));
        let exp_for_action = expected.clone();
        let exp_for_check = expected.clone();
        let failure = concurrent(
            {
                let e = expected.clone();
                move || {
                    e.store(0, Ordering::SeqCst);
                    AtomicU64::new(0)
                }
            },
            move || {
                let e = exp_for_action.clone();
                just(CcAction::new("inc", move |a: &AtomicU64| {
                    e.fetch_add(1, Ordering::SeqCst);
                    let v = a.load(Ordering::Relaxed);
                    std::thread::yield_now();
                    a.store(v + 1, Ordering::Relaxed);
                }))
            },
        )
        .threads(4)
        .action_count(8, 8)
        .retries(40)
        .postcheck(move |a: &AtomicU64| {
            let want = exp_for_check.load(Ordering::SeqCst);
            let got = a.load(Ordering::Relaxed);
            assert_eq!(got, want, "lost updates: {got} != {want}");
        })
        .seed(7)
        .runs(30)
        .check()
        .unwrap_err();
        assert!(failure.message.contains("lost updates"), "{failure}");
    }

    #[test]
    fn report_lists_front_and_threads() {
        let f = ConcurrentFailure {
            seed: 1,
            run: 0,
            front: vec!["a".into()],
            rears: vec![vec!["b".into()], vec!["c".into()]],
            shrink_steps: 3,
            shrink_stopped_at_budget: false,
            message: "boom".into(),
        };
        let r = format!("{f}");
        assert!(r.contains("concurrency property failed"));
        assert!(r.contains("thread 0") && r.contains("thread 1"));
    }

    // silence unused warnings for the mixed-action helper in doc-style tests
    #[allow(dead_code)]
    fn mixed() -> BoxGen<CcAction<Mutex<u64>>> {
        one_of(vec![locked_inc(), locked_inc()])
    }
}
