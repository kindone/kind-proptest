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
    /// `None` means "unset": fall back to `KIND_PROPTEST_RUNS`, then
    /// [`DEFAULT_RUNS`]. A `runs()` call pins it and wins over the env var.
    runs: Option<usize>,
    seed: Option<u64>,
    max_shrink_steps: usize,
}

impl Default for Property {
    fn default() -> Self {
        Property {
            runs: None,
            seed: None,
            max_shrink_steps: DEFAULT_MAX_SHRINK_STEPS,
        }
    }
}

impl Property {
    pub fn new() -> Self {
        Self::default()
    }

    /// Fixes the run count (otherwise `KIND_PROPTEST_RUNS`, otherwise
    /// [`DEFAULT_RUNS`]). A pinned value wins over the env var.
    pub fn runs(mut self, runs: usize) -> Self {
        self.runs = Some(runs);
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

    /// Resolves the run count: a pinned [`runs`](Self::runs), else
    /// `KIND_PROPTEST_RUNS`, else [`DEFAULT_RUNS`]. Mirrors
    /// [`resolve_seed`](Self::resolve_seed)'s precedence (pinned wins over env).
    fn resolve_runs(&self) -> usize {
        if let Some(r) = self.runs {
            return r;
        }
        if let Ok(v) = std::env::var("KIND_PROPTEST_RUNS") {
            if let Ok(r) = v.trim().parse() {
                return r;
            }
        }
        DEFAULT_RUNS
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
        let runs = self.resolve_runs();
        let mut rng = Random::new(seed);
        let run_one = |v: &G::Value| -> Option<String> {
            match run_silently(|| prop(v).failure()) {
                Ok(f) => f,
                Err(msg) => Some(format!("panicked: {msg}")),
            }
        };

        for run in 0..runs {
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

/// A property whose predicate is bound once, so the runners
/// ([`for_all`](BoundProperty::for_all), [`example`](BoundProperty::example),
/// [`examples`](BoundProperty::examples)) can be *chained* on it — mirroring
/// cppproptest's `property(callable).forAll(...).matrix(...).example(...)`.
/// Build one with [`property`].
///
/// Each runner executes immediately and panics on the first failure, so a chain
/// reads as "these fixed cases must hold, then explore":
///
/// ```
/// use kind_proptest::prelude::*;
/// property(|&(a, b): &(i32, i32)| a.wrapping_add(b) == b.wrapping_add(a))
///     .examples(product!([0, i32::MIN, i32::MAX], [0, 1, -1]))   // guaranteed corners
///     .for_all(tuple((integral::<i32>(), integral::<i32>())));   // then explore
/// ```
///
/// The predicate's argument type is inferred from each runner's own argument
/// (the generator's value, or the example value), not from the closure — so no
/// turbofish is needed.
pub struct BoundProperty<F> {
    config: Property,
    pred: F,
}

/// Binds `pred` into a [`BoundProperty`] so runners can be chained on it. The
/// configuration setters ([`runs`](BoundProperty::runs),
/// [`seed`](BoundProperty::seed), [`max_shrink_steps`](BoundProperty::max_shrink_steps))
/// also chain and apply to every subsequent runner.
pub fn property<F>(pred: F) -> BoundProperty<F> {
    BoundProperty {
        config: Property::new(),
        pred,
    }
}

impl<F> BoundProperty<F> {
    /// Sets the seed for every subsequent runner. See [`Property::seed`].
    pub fn seed(mut self, seed: u64) -> Self {
        self.config = self.config.seed(seed);
        self
    }

    /// Sets the run count for every subsequent [`for_all`](Self::for_all). See
    /// [`Property::runs`].
    pub fn runs(mut self, runs: usize) -> Self {
        self.config = self.config.runs(runs);
        self
    }

    /// Sets the shrink-step budget for every subsequent runner. See
    /// [`Property::max_shrink_steps`].
    pub fn max_shrink_steps(mut self, n: usize) -> Self {
        self.config = self.config.max_shrink_steps(n);
        self
    }

    /// Runs the bound predicate over random inputs from `gen`; panics on the
    /// shrunk counterexample. Returns `self` for chaining.
    pub fn for_all<G, R>(self, gen: G) -> Self
    where
        G: Gen,
        G::Value: Debug,
        F: Fn(&G::Value) -> R,
        R: PropertyResult,
    {
        self.config.run(gen, &self.pred);
        self
    }

    /// Runs the bound predicate against one explicit `value`; panics on failure.
    /// Returns `self` for chaining.
    pub fn example<T, R>(self, value: T) -> Self
    where
        T: Debug + 'static,
        F: Fn(&T) -> R,
        R: PropertyResult,
    {
        self.config.example(value, &self.pred);
        self
    }

    /// Runs the bound predicate against each value in `values`, stopping at the
    /// first failing case; panics on that failure. Pair with [`product!`] for a
    /// Cartesian product. Returns `self` for chaining.
    pub fn examples<T, R, I>(self, values: I) -> Self
    where
        T: Debug + 'static,
        I: IntoIterator<Item = T>,
        F: Fn(&T) -> R,
        R: PropertyResult,
    {
        self.config.examples(values, &self.pred);
        self
    }
}

/// Builds the Cartesian product of per-component value lists **as data** — a
/// `Vec` of tuples — without running anything. Because it is an *expression*,
/// it slots anywhere a list of cases is expected, most usefully into
/// [`examples`](Property::examples) / [`BoundProperty::examples`], where it
/// chains cleanly:
///
/// ```
/// use kind_proptest::prelude::*;
/// property(|&(a, b): &(i32, i32)| a.wrapping_add(b) == b.wrapping_add(a))
///     .examples(product!([0, i32::MIN, i32::MAX], [0, 1, -1]))
///     .for_all(tuple((integral::<i32>(), integral::<i32>())));
/// ```
///
/// One list yields a `Vec<T>`; N ≥ 2 lists yield a `Vec<(T1, …, Tn)>`, exactly
/// the shape a [`tuple`](crate::gen::tuple) generator produces. Each list is an
/// expression that is iterable *by reference* (`&list`) and whose items are
/// `Clone` — arrays, `Vec`s, and slices qualify. A lazy iterator such as a
/// `Range` does not; materialize it first (e.g. `(0..3).collect::<Vec<_>>()`).
/// The product is enumerated with the first list varying slowest. Supports up
/// to 8 dimensions.
#[macro_export]
macro_rules! product {
    ($($list:expr),+ $(,)?) => {{
        let mut __cases = ::std::vec::Vec::new();
        $crate::__product_dims!(
            __cases
            ()
            (__p0 __p1 __p2 __p3 __p4 __p5 __p6 __p7)
            $($list),+
        );
        __cases
    }};
}

/// Implementation detail of [`product!`]: peels one value list per recursion,
/// binding each to a distinct pool ident, then pushes the tuple of accumulated
/// bindings onto the case vector. Not part of the public API.
#[macro_export]
#[doc(hidden)]
macro_rules! __product_dims {
    // base: exactly one accumulated binding -> push it directly (scalar case)
    ($cases:ident ($b:ident) ($($pool:ident)*)) => {
        $cases.push(::core::clone::Clone::clone($b));
    };
    // base: two or more bindings -> push them as a tuple
    ($cases:ident ($($b:ident)+) ($($pool:ident)*)) => {
        $cases.push(($(::core::clone::Clone::clone($b),)+));
    };
    // peel one list, bind each item (by reference) to the next pool ident, recurse
    ($cases:ident ($($b:ident)*) ($v:ident $($pool:ident)*) $list:expr $(, $rest:expr)*) => {
        for $v in &$list {
            $crate::__product_dims!($cases ($($b)* $v) ($($pool)*) $($rest),*);
        }
    };
}

/// Runs a predicate against every case in the Cartesian product of explicit
/// value lists, panicking on the first case that fails. Sugar for
/// `prop.examples(product!(lists…), pred)`.
///
/// The first argument is a [`Property`], the second the predicate, and the rest
/// are per-component value lists. A property of one component receives each
/// value directly; a property of N ≥ 2 components receives an N-tuple.
///
/// This is the deterministic, exhaustive complement to [`for_all`]: pair them so
/// one predicate gets both a fixed grid of must-pass cases and open random
/// exploration. For chaining on a bound predicate, prefer
/// [`product!`] + [`BoundProperty::examples`].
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
    ($prop:expr, $pred:expr, $($list:expr),+ $(,)?) => {
        $prop.examples($crate::product!($($list),+), $pred)
    };
}
