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
    /// False when the failing value came from an explicit [`example`](Property::example)
    /// or [`matrix!`] case rather than random generation. Such a failure is not
    /// shrunk (the author already chose the value) and has no reproducing seed.
    pub generated: bool,
}

impl<T: Debug> std::fmt::Display for PropertyFailure<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if !self.generated {
            // An explicit example: no seed, no run index, no shrinking to report.
            return write!(
                f,
                "property failed on example\n  value:  {:?}\n  reason: {}",
                self.shrunk, self.message
            );
        }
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
                    generated: true,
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

    /// Checks `prop` against one explicit `value` — no generation, no shrinking
    /// (the author already chose the case). Returns the failure if `prop`
    /// rejects it. This is the deterministic-witness counterpart to [`check`]:
    /// use it for spec examples, regression cases, and hand-picked edge values,
    /// paired with [`run`](Self::run)/[`check`](Self::check) over a generator so
    /// one property definition keeps both fixed guarantees and open exploration.
    ///
    /// [`check`]: Self::check
    pub fn check_example<T, R>(
        &self,
        value: T,
        prop: impl Fn(&T) -> R,
    ) -> Result<(), PropertyFailure<T>>
    where
        T: Debug + 'static,
        R: PropertyResult,
    {
        install_quiet_hook();
        let message = match run_silently(|| prop(&value).failure()) {
            Ok(f) => f,
            Err(msg) => Some(format!("panicked: {msg}")),
        };
        match message {
            None => Ok(()),
            Some(message) => {
                let value = Rc::new(value);
                Err(PropertyFailure {
                    seed: 0,
                    run: 0,
                    original: value.clone(),
                    shrunk: value,
                    shrink_steps: 0,
                    shrink_stopped_at_budget: false,
                    message,
                    generated: false,
                })
            }
        }
    }

    /// Like [`check_example`](Self::check_example) but panics with a readable
    /// report on failure.
    pub fn example<T, R>(&self, value: T, prop: impl Fn(&T) -> R)
    where
        T: Debug + 'static,
        R: PropertyResult,
    {
        if let Err(failure) = self.check_example(value, prop) {
            panic!("{failure}");
        }
    }

    /// Checks `prop` against each explicit value in `values`, in order, stopping
    /// at the first that fails. The table-driven counterpart to a single
    /// [`example`](Self::example) — ideal for a curated list of regression or
    /// spec cases. See also [`matrix!`](crate::matrix) for Cartesian products.
    pub fn check_examples<T, R>(
        &self,
        values: impl IntoIterator<Item = T>,
        prop: impl Fn(&T) -> R,
    ) -> Result<(), PropertyFailure<T>>
    where
        T: Debug + 'static,
        R: PropertyResult,
    {
        for value in values {
            self.check_example(value, &prop)?;
        }
        Ok(())
    }

    /// Like [`check_examples`](Self::check_examples) but panics with a readable
    /// report on the first failing case.
    pub fn examples<T, R>(&self, values: impl IntoIterator<Item = T>, prop: impl Fn(&T) -> R)
    where
        T: Debug + 'static,
        R: PropertyResult,
    {
        if let Err(failure) = self.check_examples(values, prop) {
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

/// Runs a property against every case in the Cartesian product of explicit
/// value lists, panicking on the first case that fails.
///
/// The first argument is a [`Property`], the second the predicate, and the rest
/// are per-component value lists (arrays or anything iterable by value, whose
/// items are `Clone`). A property of one component receives each value directly;
/// a property of N ≥ 2 components receives an N-tuple, exactly as a
/// [`tuple`](crate::gen::tuple) generator would produce.
///
/// This is the deterministic, exhaustive complement to [`for_all`]: pair them so
/// one predicate gets both a fixed grid of must-pass cases and open random
/// exploration.
///
/// ```
/// use kind_proptest::prelude::*;
/// let commutes = |&(a, b): &(i32, i32)| a.wrapping_add(b) == b.wrapping_add(a);
/// // fixed guarantees on the corners...
/// matrix!(Property::new(), &commutes, [0, i32::MIN, i32::MAX], [0, 1, -1]);
/// // ...and open exploration with the very same predicate
/// Property::new().run(tuple((integral::<i32>(), integral::<i32>())), &commutes);
/// ```
#[macro_export]
macro_rules! matrix {
    ($prop:expr, $pred:expr, $($list:expr),+ $(,)?) => {{
        let __matrix_prop = $prop;
        let __matrix_pred = $pred;
        $crate::__matrix_dims!(
            (__matrix_prop, __matrix_pred)
            ()
            (__m0 __m1 __m2 __m3 __m4 __m5 __m6 __m7)
            $($list),+
        );
    }};
}

/// Implementation detail of [`matrix!`]: peels one value list per recursion,
/// binding each to a distinct pool ident, then calls `example` on the tuple of
/// accumulated bindings. Not part of the public API.
#[macro_export]
#[doc(hidden)]
macro_rules! __matrix_dims {
    // base: exactly one accumulated binding -> pass it directly (scalar property)
    (($prop:expr, $pred:expr) ($b:ident) ($($pool:ident)*)) => {
        $prop.example($b.clone(), &$pred);
    };
    // base: two or more bindings -> pass them as a tuple
    (($prop:expr, $pred:expr) ($($b:ident)+) ($($pool:ident)*)) => {
        $prop.example(($($b.clone(),)+), &$pred);
    };
    // peel one list, bind its item with the next pool ident, recurse on the rest
    (($prop:expr, $pred:expr) ($($b:ident)*) ($v:ident $($pool:ident)*) $list:expr $(, $rest:expr)*) => {
        for $v in $list {
            $crate::__matrix_dims!(($prop, $pred) ($($b)* $v) ($($pool)*) $($rest),*);
        }
    };
}
