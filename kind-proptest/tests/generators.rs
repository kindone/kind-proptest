//! Property tests for generator features added after the v0 core:
//! dependent-chain combinators (`aggregate`/`accumulate`), integer edge-value
//! bias, recursive generators (`lazy`), and weighted element choice.
//!
//! Each test states its property as a quantifier over an explicit domain `D`
//! and traces it to the combinator's contract. The upstream shrinker *fixes*
//! (string lengthening, map key collision, list element chaining) are covered
//! as shrink-tree contracts in `shrink_contracts.rs`; these cover the
//! generators' own guarantees.
//!
//! Run counts are left at the library default wherever a plain ∀ correctness
//! property is being checked; the named execution budgets in `common` are used
//! only where a claim needs reachability or statistical confidence that the
//! default cannot supply.

mod common;
use common::{FREQ_DRAWS, REACH_DRAWS, SWEEP_SEEDS};
use kind_proptest::prelude::*;

// ----- aggregate: dependent-chain generation -------------------------------

// A bounded random walk: each step moves by at most `WALK_STEP`, the chain has
// between `WALK_MIN_LEN` and `WALK_MAX_LEN` elements, and starts at `WALK_START`.
// These bounds are the walk's contract and are shared by generator and oracle.
const WALK_STEP: i32 = 2;
const WALK_START: i32 = 0;
const WALK_MIN_LEN: usize = 1;
const WALK_MAX_LEN: usize = 12;

// Feature:  aggregate builds a chain where each element is generated from the
//           previous one; it must only ever yield such chains.
// Spec:     ∀ seed: a bounded random walk is non-empty, len ≤ WALK_MAX_LEN,
//           starts at WALK_START, and every step moves by ≤ WALK_STEP.
// @type:    property  @quality: correctness
#[test]
fn aggregate_every_generated_chain_is_a_valid_random_walk() {
    Property::new().run(
        aggregate(
            just(WALK_START),
            |&p| int_range(p - WALK_STEP, p + WALK_STEP),
            WALK_MIN_LEN,
            WALK_MAX_LEN,
        ),
        |v| {
            !v.is_empty()
                && v.len() <= WALK_MAX_LEN
                && v[0] == WALK_START
                && v.windows(2).all(|w| (w[0] - w[1]).abs() <= WALK_STEP)
        },
    );
}

// Feature:  shrinking a dependent chain must never leave the generator's
//           domain — only a prefix is dropped and only the last element is
//           shrunk, and the last element's own range keeps the step valid.
// Spec:     ¬∃ value the property is ever called with (generation OR shrinking)
//           that is not a valid walk (v[0]==WALK_START, |steps| ≤ WALK_STEP).
//           The runner must not present an invalid chain while chasing a
//           genuine failure.
// @type:    property  @quality: reliability
#[test]
fn aggregate_shrinks_stay_valid_dependent_chains() {
    use std::cell::Cell;
    // A genuine "bug": fail once any position reaches this value. It lies inside
    // the reachable range (steps of ±WALK_STEP from WALK_START), so some seeds
    // must trip it — which is what drives the shrinker we are observing.
    const BUG_AT: i32 = 3;

    let saw_invalid = Cell::new(false);
    let mut failures = 0;
    for seed in 0..SWEEP_SEEDS {
        let r = Property::new().seed(seed).check(
            aggregate(
                just(WALK_START),
                |&p| int_range(p - WALK_STEP, p + WALK_STEP),
                WALK_MIN_LEN,
                WALK_MAX_LEN,
            ),
            |v| {
                let valid = !v.is_empty()
                    && v[0] == WALK_START
                    && v.windows(2).all(|w| (w[0] - w[1]).abs() <= WALK_STEP);
                if !valid {
                    saw_invalid.set(true);
                }
                v.iter().all(|&x| x < BUG_AT)
            },
        );
        failures += r.is_err() as u32;
    }
    assert!(
        !saw_invalid.get(),
        "property was called with an invalid chain"
    );
    assert!(failures > 0, "the property should fail for some seeds");
}

// Feature:  minimal counterexample for a dependent chain.
// Spec:     for the strictly increasing chain 0,1,2,…, the property "every
//           element < k" fails, and because only a prefix is a valid chain the
//           minimum is exactly [0,1,…,k].
// @type:    property  @quality: correctness
#[test]
fn aggregate_minimal_prefix_for_increasing_chain() {
    // A cap large enough that the minimal failing prefix [0..=k] always fits.
    const CHAIN_CAP: usize = 40;
    for k in 1..=MAX_FAIL_THRESHOLD {
        let failure = Property::new()
            .check(
                aggregate(just(WALK_START), |&p| just(p + 1), 0, CHAIN_CAP),
                move |v| v.iter().all(|&x| x < k),
            )
            .unwrap_err();
        let want: Vec<i32> = (0..=k).collect();
        assert_eq!(*failure.shrunk, want, "k={k}");
    }
}

/// Smallest failing thresholds swept by the minimal-counterexample tests; a
/// handful is enough to show the minimum tracks `k` rather than one lucky value.
const MAX_FAIL_THRESHOLD: i32 = 5;

// ----- accumulate: dependent-chain, last value only ------------------------

// Each step adds between 0 and `ACC_STEP_MAX`, for up to `ACC_MAX_STEPS` steps,
// so the result is confined to [0, ACC_STEP_MAX * ACC_MAX_STEPS].
const ACC_STEP_MAX: i32 = 3;
const ACC_MAX_STEPS: usize = 8;

// Feature:  accumulate threads the same chain but yields only the last value.
// Spec:     ∀ seed: the result lies in [0, ACC_STEP_MAX * ACC_MAX_STEPS].
// @type:    property  @quality: correctness
#[test]
fn accumulate_result_within_reachable_envelope() {
    let envelope = 0..=(ACC_STEP_MAX * ACC_MAX_STEPS as i32);
    Property::new().run(
        accumulate(
            just(WALK_START),
            |&p| int_range(p, p + ACC_STEP_MAX),
            0,
            ACC_MAX_STEPS,
        ),
        move |last| envelope.contains(last),
    );
}

// Feature:  accumulate shrinks the number of steps toward the minimum.
// Spec:     with a +1-per-step chain the result equals the step count; the
//           property "result < k" shrinks to exactly k (the fewest steps that
//           still fail).
// @type:    property  @quality: correctness
#[test]
fn accumulate_shrinks_to_fewest_steps() {
    // A cap large enough that the minimal failing step count k always fits.
    const STEP_CAP: usize = 30;
    for k in 1..=MAX_FAIL_THRESHOLD {
        let failure = Property::new()
            .check(
                accumulate(just(WALK_START), |&p| just(p + 1), 0, STEP_CAP),
                move |last| *last < k,
            )
            .unwrap_err();
        assert_eq!(*failure.shrunk, k, "k={k}");
    }
}

// ----- integer edge-value bias ---------------------------------------------

// Feature:  edge-value bias changes only the distribution, never the domain.
// Spec:     ∀ range [lo,hi] (nested: generated by the outer property): every
//           value int_range(lo,hi) produces — and every one-step shrink of it —
//           lies in [lo, hi].
// @type:    property  @quality: correctness (nested ∀range ∀sample)
#[test]
fn int_range_values_and_shrinks_stay_in_bounds_over_random_ranges() {
    // An arbitrary wide symmetric span to draw the test ranges from; large
    // enough that lo/hi land far apart yet stay well inside i64.
    const SPAN: i64 = 100_000;
    // Inner samples per generated range — a reachability budget, scaled so the
    // combined outer×inner draw count stays in the low tens of thousands.
    const SAMPLES_PER_RANGE: usize = REACH_DRAWS / 10;

    // Nested property: the outer run generates the range bounds *and* the seed
    // the inner sampling uses, so no hand-rolled RNG mixing is needed.
    Property::new().run(
        tuple((
            int_range(-SPAN, SPAN),
            int_range(-SPAN, SPAN),
            int_range(0u64, u64::MAX),
        )),
        |&(a, b, seed)| {
            let (lo, hi) = (a.min(b), a.max(b));
            let g = int_range(lo, hi);
            let mut rng = Random::new(seed);
            (0..SAMPLES_PER_RANGE).all(|_| {
                let s = g.generate(&mut rng);
                (lo..=hi).contains(s.value()) && s.shrinks().all(|c| (lo..=hi).contains(c.value()))
            })
        },
    );
}

// Feature:  bias makes boundary values common without starving the interior.
// Spec:     ∃ (witnessed by a bounded run): over a wide range, min, max and 0
//           are each hit far more often than uniform sampling (≈1e-6 each over
//           this range) would allow.
// @type:    property  @quality: correctness (reachability witness)
#[test]
fn int_range_edge_values_are_reachable_and_frequent() {
    // A range wide enough that uniform sampling would essentially never hit an
    // exact edge, so any clustering we see is the bias, not luck.
    const EDGE_RANGE: i64 = 1_000_000;
    // Each targeted value must appear far above the uniform expectation
    // (FREQ_DRAWS / (2·EDGE_RANGE) ≈ 0.01 hits); this floor is orders larger.
    const MIN_EDGE_HITS: u64 = 100;

    let mut rng = Random::new(0);
    let g = int_range(-EDGE_RANGE, EDGE_RANGE);
    let (mut lo, mut hi, mut zero) = (0u64, 0u64, 0u64);
    for _ in 0..FREQ_DRAWS {
        match *g.generate(&mut rng).value() {
            v if v == -EDGE_RANGE => lo += 1,
            v if v == EDGE_RANGE => hi += 1,
            0 => zero += 1,
            _ => {}
        }
    }
    assert!(
        lo > MIN_EDGE_HITS && hi > MIN_EDGE_HITS && zero > MIN_EDGE_HITS,
        "edges under-represented: {lo}/{hi}/{zero}"
    );
}

// ----- lazy: recursive generators ------------------------------------------

// Feature:  lazy lets a generator refer to itself; with a weighted base case it
//           must terminate (with probability 1) and stay in its value domain.
// Spec:     ¬∃ run that fails to terminate; ∀ generated n: n is a finite count.
//           (The test completing at all is the termination witness.)
// @type:    property  @quality: reliability
#[test]
fn lazy_recursive_generator_terminates_and_stays_in_domain() {
    // Base-case weight: the chance each level stops rather than recurses. Any
    // value in (0,1) terminates w.p. 1; a majority weight keeps chains short.
    const BASE_WEIGHT: f64 = 0.7;
    // A count no terminating chain can plausibly reach — a loose finiteness cap.
    const DEPTH_CAP: u32 = 100_000;

    fn nat(base_weight: f64) -> BoxGen<u32> {
        one_of_weighted(vec![
            weighted(just(0u32), base_weight),
            rest(lazy(move || nat(base_weight)).map(|n| n + 1)),
        ])
    }
    Property::new()
        .runs(REACH_DRAWS)
        .run(nat(BASE_WEIGHT), |&n| n < DEPTH_CAP);
}

// ----- element_of_weighted -------------------------------------------------

// Feature:  weighted choice biases generation but shrinks toward the earliest
//           (lowest-index) element, like element_of.
// Spec:     ∀ generated value: it is one of the items, and if it is not the
//           first item its first shrink is the first item.
// @type:    property  @quality: correctness
#[test]
fn element_of_weighted_in_domain_and_shrinks_to_first() {
    let items = ['a', 'b', 'c', 'd'];
    let g = element_of_weighted(vec![('a', 1.0), ('b', 2.0), ('c', 3.0), ('d', 4.0)]);
    let mut rng = Random::new(0);
    for _ in 0..REACH_DRAWS {
        let s = g.generate(&mut rng);
        assert!(items.contains(s.value()));
        if *s.value() != 'a' {
            assert_eq!(*s.shrinks().next().unwrap().value(), 'a');
        }
    }
}
