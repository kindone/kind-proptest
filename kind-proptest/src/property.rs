//! Property runner: generates inputs, detects failures (panics, `false`, or
//! `Err`), and shrinks the failing input.

use crate::gen::Gen;
use crate::random::Random;
use crate::shrinkable::Shrinkable;
use std::cell::Cell;
use std::collections::HashSet;
use std::fmt::Debug;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::Once;

/// Values a property body may return: `()`, `bool`, or `Result<(), E>`.
pub trait PropertyResult {
    /// `Some(message)` when the property failed.
    fn failure(self) -> Option<String>;
}

impl PropertyResult for () {
    fn failure(self) -> Option<String> {
        None
    }
}

impl PropertyResult for bool {
    fn failure(self) -> Option<String> {
        if self {
            None
        } else {
            Some("property returned false".to_string())
        }
    }
}

impl<E: Debug> PropertyResult for Result<(), E> {
    fn failure(self) -> Option<String> {
        self.err().map(|e| format!("property returned Err({e:?})"))
    }
}

thread_local! {
    static SILENT: Cell<bool> = const { Cell::new(false) };
}

fn install_quiet_hook() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !SILENT.with(|s| s.get()) {
                prev(info);
            }
        }));
    });
}

/// Runs `f` with the panic hook silenced, catching any unwind and returning
/// its message. Shared with the stateful runner, whose action-sequence
/// generation must advance simulated state without the default hook printing
/// an (expected, caught) panic.
pub(crate) fn run_silently<R>(f: impl FnOnce() -> R) -> Result<R, String> {
    install_quiet_hook();
    SILENT.with(|s| s.set(true));
    let out = catch_unwind(AssertUnwindSafe(f));
    SILENT.with(|s| s.set(false));
    out.map_err(panic_message)
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic with non-string payload".to_string()
    }
}

/// Details of a failed property.
#[derive(Debug)]
pub struct PropertyFailure<T> {
    pub seed: u64,
    /// Zero-based index of the generated case that first failed.
    pub run: usize,
    pub original: Rc<T>,
    pub shrunk: Rc<T>,
    pub shrink_steps: usize,
    /// True if shrinking stopped at the step budget while untried (near-original,
    /// least valuable) candidates remained, so the result may not be fully minimal.
    pub shrink_stopped_at_budget: bool,
    pub message: String,
}

impl<T: Debug> std::fmt::Display for PropertyFailure<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let budget_note = if self.shrink_stopped_at_budget {
            " (stopped at step budget; result may not be fully minimal)"
        } else {
            ""
        };
        write!(
            f,
            "property failed (seed {}, run {}, {} shrink steps{})\n  original: {:?}\n  shrunk:   {:?}\n  reason:   {}\n  reproduce with KIND_PROPTEST_SEED={}",
            self.seed, self.run, self.shrink_steps, budget_note, self.original, self.shrunk, self.message, self.seed
        )
    }
}

/// Default number of generated values a property is checked against.
pub const DEFAULT_RUNS: usize = 200;

/// Default ceiling on shrink steps before the runner reports the simplest
/// counterexample found so far. Exposed so tests can assert "shrinking finished
/// within the budget" against the real default rather than a copied literal.
pub const DEFAULT_MAX_SHRINK_STEPS: usize = 100_000;

/// Property configuration.
#[derive(Clone, Debug)]
pub struct Property {
    runs: usize,
    seed: Option<u64>,
    max_shrink_steps: usize,
}

impl Default for Property {
    fn default() -> Self {
        Property {
            runs: DEFAULT_RUNS,
            seed: None,
            max_shrink_steps: DEFAULT_MAX_SHRINK_STEPS,
        }
    }
}

impl Property {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn runs(mut self, runs: usize) -> Self {
        self.runs = runs;
        self
    }

    /// Fixes the seed (otherwise `KIND_PROPTEST_SEED`, otherwise the clock).
    pub fn seed(mut self, seed: u64) -> Self {
        self.seed = Some(seed);
        self
    }

    pub fn max_shrink_steps(mut self, n: usize) -> Self {
        self.max_shrink_steps = n;
        self
    }

    fn resolve_seed(&self) -> u64 {
        if let Some(s) = self.seed {
            return s;
        }
        if let Ok(v) = std::env::var("KIND_PROPTEST_SEED") {
            if let Ok(s) = v.trim().parse() {
                return s;
            }
        }
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0)
    }

    /// Runs the property; returns the shrunk failure instead of panicking.
    pub fn check<G, R>(
        &self,
        gen: G,
        prop: impl Fn(&G::Value) -> R,
    ) -> Result<(), PropertyFailure<G::Value>>
    where
        G: Gen,
        G::Value: Debug,
        R: PropertyResult,
    {
        install_quiet_hook();
        let seed = self.resolve_seed();
        let mut rng = Random::new(seed);
        let run_one = |v: &G::Value| -> Option<String> {
            match run_silently(|| prop(v).failure()) {
                Ok(f) => f,
                Err(msg) => Some(format!("panicked: {msg}")),
            }
        };

        for run in 0..self.runs {
            let shr = gen.generate(&mut rng);
            if let Some(msg) = run_one(shr.value()) {
                let (shrunk, message, steps, stopped) = self.shrink(shr.clone(), msg, &run_one);
                return Err(PropertyFailure {
                    seed,
                    run,
                    original: shr.value_rc(),
                    shrunk: shrunk.value_rc(),
                    shrink_steps: steps,
                    shrink_stopped_at_budget: stopped,
                    message,
                });
            }
        }
        Ok(())
    }

    /// Like [`check`](Self::check) but panics with a readable report.
    pub fn run<G, R>(&self, gen: G, prop: impl Fn(&G::Value) -> R)
    where
        G: Gen,
        G::Value: Debug,
        R: PropertyResult,
    {
        if let Err(failure) = self.check(gen, prop) {
            panic!("{failure}");
        }
    }

    /// Greedy depth-first shrinking: repeatedly move to the first failing
    /// child until no child fails.
    ///
    /// No value is tried twice: a shrink tree may offer the same value along
    /// several paths. Values are identified by their `Debug` text, so a type
    /// whose `Debug` hides fields could have a distinct candidate skipped
    /// (a less minimal result, never a wrong one).
    /// Returns the shrunk value, its failure message, the number of candidates
    /// tried, and whether shrinking stopped because the step budget ran out
    /// while untried candidates remained (as opposed to reaching a value with no
    /// failing simplification). Because candidates are ordered simplest-first,
    /// an early stop only skips the least valuable, near-original refinements.
    fn shrink<T: Debug + 'static>(
        &self,
        mut current: Shrinkable<T>,
        mut message: String,
        fails: &dyn Fn(&T) -> Option<String>,
    ) -> (Shrinkable<T>, String, usize, bool) {
        let mut steps = 0;
        let mut tried = HashSet::new();
        tried.insert(format!("{:?}", current.value()));
        loop {
            let mut advanced = false;
            for child in current.shrinks() {
                if !tried.insert(format!("{:?}", child.value())) {
                    continue;
                }
                // A new, untried candidate exists but the budget is spent: stop
                // early rather than try it.
                if steps >= self.max_shrink_steps {
                    return (current, message, steps, true);
                }
                steps += 1;
                if let Some(msg) = fails(child.value()) {
                    current = child;
                    message = msg;
                    advanced = true;
                    break;
                }
            }
            if !advanced {
                // Exhausted this node's candidates with none failing: minimal.
                return (current, message, steps, false);
            }
        }
    }
}

/// Runs `prop` over 200 generated values from `gen`, panicking with the
/// shrunk counterexample on failure.
pub fn for_all<G, R>(gen: G, prop: impl Fn(&G::Value) -> R)
where
    G: Gen,
    G::Value: Debug,
    R: PropertyResult,
{
    Property::new().run(gen, prop)
}
