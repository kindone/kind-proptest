//! End-to-end property/shrinking behaviour through the public runner.
//!
//! Many tests here assert "a failure shrinks to exactly the boundary the
//! predicate names". The specific boundary value is arbitrary — what matters is
//! that the predicate and the expected minimum agree — so each such test names
//! its boundary once and uses it in both places, making that link explicit
//! rather than leaving two matching literals to be eyeballed.
//!
//! Seed sweeps and draw counts are *execution budgets*: they say how hard to
//! look, never what to assert, so they come from the shared `common` module.

mod common;
use common::{FREQ_DRAWS, REACH_DRAWS, SWEEP_SEEDS};
use kind_proptest::prelude::*;

// A passing property, expressed with the playbook's paired idiom (guideline 06):
// one predicate — integer addition commutes — driven by both runners. `matrix!`
// pins the overflow corners that a random i32 pair reaches only vanishingly
// rarely; `run` explores the rest of the domain. Together they give fixed
// guarantees and open exploration from a single definition, which is stronger
// than pinning a seed to "capture" the interesting cases.
#[test]
fn addition_commutes_on_corners_and_under_exploration() {
    let commutes = |&(a, b): &(i32, i32)| a.wrapping_add(b) == b.wrapping_add(a);
    matrix!(
        Property::new(),
        &commutes,
        [0, 1, -1, i32::MIN, i32::MAX],
        [0, 1, -1, i32::MIN, i32::MAX]
    );
    Property::new().run(tuple((integral::<i32>(), integral::<i32>())), commutes);
}

#[test]
fn integer_failure_shrinks_to_boundary() {
    const BOUNDARY: i32 = 100;
    let failure = Property::new()
        .seed(1)
        .check(integral::<i32>(), |x| *x < BOUNDARY)
        .unwrap_err();
    assert_eq!(*failure.shrunk, BOUNDARY);
}

#[test]
fn full_shrink_is_not_flagged_as_budget_stopped() {
    const BOUNDARY: i32 = 100;
    let failure = Property::new()
        .seed(1)
        .check(integral::<i32>(), |x| *x < BOUNDARY)
        .unwrap_err();
    assert_eq!(*failure.shrunk, BOUNDARY);
    assert!(
        !failure.shrink_stopped_at_budget,
        "reached the minimum, not a budget stop"
    );
}

#[test]
fn tiny_budget_is_reported_as_stopped_early() {
    const BOUNDARY: i32 = 100;
    // One shrink step cannot reach the boundary from a large value, so shrinking
    // stops with untried candidates remaining.
    let failure = Property::new()
        .seed(1)
        .max_shrink_steps(1)
        .check(integral::<i32>(), |x| *x < BOUNDARY)
        .unwrap_err();
    assert!(failure.shrink_steps <= 1);
    assert!(
        failure.shrink_stopped_at_budget,
        "should report the budget stop"
    );
    assert!(
        format!("{failure}").contains("stopped at step budget"),
        "the report should mention the budget stop"
    );
}

#[test]
fn negative_failure_shrinks_to_boundary() {
    const BOUNDARY: i32 = -50;
    let failure = Property::new()
        .seed(2)
        .check(integral::<i32>(), |x| *x > BOUNDARY)
        .unwrap_err();
    assert_eq!(*failure.shrunk, BOUNDARY);
}

#[test]
fn vec_failure_shrinks_to_single_element() {
    // "every element < ELEM_BOUNDARY" fails, so the minimum is a one-element
    // list holding exactly the boundary.
    const ELEM_BOUNDARY: i32 = 10;
    let failure = Property::new()
        .seed(3)
        .check(vec_of(int_range(0i32, 1000), 0, 30), |v| {
            v.iter().all(|x| *x < ELEM_BOUNDARY)
        })
        .unwrap_err();
    assert_eq!(*failure.shrunk, vec![ELEM_BOUNDARY]);
}

#[test]
fn vec_sum_failure_shrinks_small() {
    // The minimum reaches the sum boundary with as few members as possible.
    const SUM_BOUNDARY: i32 = 150;
    const MAX_MINIMAL_MEMBERS: usize = 3;
    let failure = Property::new()
        .seed(4)
        .check(vec_of(int_range(0i32, 100), 0, 40), |v| {
            v.iter().sum::<i32>() < SUM_BOUNDARY
        })
        .unwrap_err();
    assert_eq!(failure.shrunk.iter().sum::<i32>(), SUM_BOUNDARY);
    assert!(
        failure.shrunk.len() <= MAX_MINIMAL_MEMBERS,
        "got {:?}",
        failure.shrunk
    );
}

#[test]
fn panics_count_as_failures() {
    const BOUNDARY: u32 = 7;
    let failure = Property::new()
        .seed(5)
        .check(int_range(0u32, 50), |x| {
            assert!(*x < BOUNDARY, "too big");
        })
        .unwrap_err();
    assert_eq!(*failure.shrunk, BOUNDARY);
    assert!(failure.message.contains("too big"));
}

#[test]
fn result_returning_property() {
    const BOUNDARY: u8 = 200;
    let failure = Property::new()
        .seed(6)
        .check(int_range(0u8, 255), |x| -> Result<(), String> {
            if *x >= BOUNDARY {
                Err(format!("{x} too large"))
            } else {
                Ok(())
            }
        })
        .unwrap_err();
    assert_eq!(*failure.shrunk, BOUNDARY);
}

#[test]
fn option_shrinks_to_none_first() {
    let failure = Property::new()
        .seed(7)
        .check(option_of(int_range(0i32, 10)), |_| false)
        .unwrap_err();
    assert_eq!(*failure.shrunk, None);
}

#[test]
fn same_seed_reproduces_failure() {
    // "fewer than LEN_BOUNDARY members" fails, so the minimum has exactly that
    // many; both runs must reproduce the identical original and shrunk value.
    const LEN_BOUNDARY: usize = 8;
    let run = || {
        Property::new()
            .seed(99)
            .check(vec_of(integral::<i16>(), 0, 20), |v| v.len() < LEN_BOUNDARY)
            .unwrap_err()
    };
    let (a, b) = (run(), run());
    assert_eq!(*a.original, *b.original);
    assert_eq!(*a.shrunk, *b.shrunk);
    assert_eq!(a.shrunk.len(), LEN_BOUNDARY);
}

#[test]
fn flat_map_shrinks_reproducibly() {
    const LEN_BOUNDARY: usize = 4;
    let g = int_range(1usize, 10).flat_map(|n| vec_of(int_range(0u8, 9), *n, *n));
    let failure = Property::new()
        .seed(8)
        .check(g, |v| v.len() < LEN_BOUNDARY)
        .unwrap_err();
    assert_eq!(failure.shrunk.len(), LEN_BOUNDARY);
}

#[test]
fn floats_are_finite_by_default() {
    // An absence witness: the default float generator must never emit a special
    // value, so draw many and confirm every one is finite.
    Property::new()
        .seed(10)
        .runs(REACH_DRAWS)
        .run(floating::<f64>(), |x| x.is_finite());
    Property::new()
        .seed(11)
        .runs(REACH_DRAWS)
        .run(floating::<f32>(), |x| x.is_finite());
}

#[test]
fn float_special_probabilities() {
    // The semantic contract: floating_with produces NaN / +inf / -inf at exactly
    // these rates. These values flow into both the generator and the assertions.
    const P_NAN: f64 = 0.2;
    const P_POS_INF: f64 = 0.3;
    const P_NEG_INF: f64 = 0.1;
    // Pooled over many samples the sampling error is tiny; TOLERANCE is a
    // generous (>7σ) band that still catches a mis-wired probability. Pooling
    // several seeds keeps the check from hinging on one lucky stream.
    const TOLERANCE: f64 = 0.02;
    const SEEDS: [u64; 3] = [12, 13, 14];

    let g = floating_with::<f64>(P_NAN, P_POS_INF, P_NEG_INF);
    let (mut nan, mut pos, mut neg) = (0u32, 0u32, 0u32);
    for &seed in &SEEDS {
        let mut rng = Random::new(seed);
        for _ in 0..FREQ_DRAWS {
            let v = *g.generate(&mut rng).value();
            nan += v.is_nan() as u32;
            pos += (v == f64::INFINITY) as u32;
            neg += (v == f64::NEG_INFINITY) as u32;
        }
    }
    let n = (FREQ_DRAWS * SEEDS.len()) as f64;
    let ratio = |c: u32| c as f64 / n;
    assert!(
        (ratio(nan) - P_NAN).abs() < TOLERANCE,
        "nan ratio {}",
        ratio(nan)
    );
    assert!(
        (ratio(pos) - P_POS_INF).abs() < TOLERANCE,
        "+inf ratio {}",
        ratio(pos)
    );
    assert!(
        (ratio(neg) - P_NEG_INF).abs() < TOLERANCE,
        "-inf ratio {}",
        ratio(neg)
    );

    // Degenerate case: all weight on NaN yields NaN for certain.
    let all_nan = floating_with::<f32>(1.0, 0.0, 0.0);
    assert!(all_nan.generate(&mut Random::new(0)).value().is_nan());
}

#[test]
#[should_panic(expected = "sum to at most 1")]
fn float_probabilities_are_validated() {
    // Two probabilities that together exceed 1 are rejected.
    floating_with::<f64>(0.6, 0.6, 0.0);
}

#[test]
fn float_failure_shrinks_near_boundary() {
    const BOUNDARY: f64 = 1000.0;
    // The float shrinker halves the magnitude, so it lands in the lowest
    // power-of-two band that still fails: [BOUNDARY, 2048).
    const SHRINK_CEILING: f64 = 2048.0;
    for seed in 0..SWEEP_SEEDS {
        let failure = Property::new()
            .seed(seed)
            .check(floating::<f64>(), |x| *x < BOUNDARY)
            .unwrap_err();
        assert!(
            (BOUNDARY..=SHRINK_CEILING).contains(&*failure.shrunk),
            "seed {seed}: {}",
            *failure.shrunk
        );
    }
}

#[test]
fn string_failure_shrinks_to_minimal_length() {
    const LEN_BOUNDARY: usize = 5;
    let failure = Property::new()
        .seed(13)
        .check(ascii_string(0, 50), |s| s.len() < LEN_BOUNDARY)
        .unwrap_err();
    assert_eq!(failure.shrunk.len(), LEN_BOUNDARY);
}

#[test]
fn unicode_strings_respect_length_bounds() {
    const MIN_LEN: usize = 2;
    const MAX_LEN: usize = 8;
    Property::new()
        .seed(14)
        .run(unicode_string(MIN_LEN, MAX_LEN), |s| {
            (MIN_LEN..=MAX_LEN).contains(&s.chars().count()) && !s.contains('\0')
        });
}

#[test]
fn char_range_across_surrogate_gap() {
    // The range brackets the UTF-16 surrogate gap; every draw must be one of the
    // four code points that bound it, never a surrogate.
    Property::new()
        .seed(15)
        .runs(REACH_DRAWS)
        .run(char_range('\u{D7FE}', '\u{E001}'), |c| {
            ['\u{D7FE}', '\u{D7FF}', '\u{E000}', '\u{E001}'].contains(c)
        });
}

#[test]
fn tuple_failure_shrinks_each_component() {
    const SUM_BOUNDARY: i32 = 50;
    let failure = Property::new()
        .seed(41)
        .check(
            tuple((int_range(0i32, 100), int_range(0i32, 100), boolean())),
            |(a, b, _)| a + b < SUM_BOUNDARY,
        )
        .unwrap_err();
    let (a, b, flag) = *failure.shrunk;
    assert_eq!(a + b, SUM_BOUNDARY);
    assert!(!flag);
}

#[test]
fn set_failure_shrinks_to_one_member() {
    // "every member < MEMBER_BOUNDARY" fails, so the minimum is a single member.
    const MEMBER_BOUNDARY: i32 = 10;
    let failure = Property::new()
        .seed(42)
        .check(btree_set_of(int_range(0i32, 1000), 0, 20), |s| {
            s.iter().all(|x| *x < MEMBER_BOUNDARY)
        })
        .unwrap_err();
    assert_eq!(failure.shrunk.len(), 1);
}

#[test]
fn map_failure_shrinks_key_and_value() {
    const VALUE_BOUNDARY: i32 = 10;
    let failure = Property::new()
        .seed(43)
        .check(
            btree_map_of(int_range(0i32, 100), int_range(0i32, 100), 0, 10),
            |m| m.values().all(|v| *v < VALUE_BOUNDARY),
        )
        .unwrap_err();
    assert_eq!(failure.shrunk.len(), 1);
    assert_eq!(*failure.shrunk.values().next().unwrap(), VALUE_BOUNDARY);
}

#[test]
fn string_min_len_is_respected_while_shrinking() {
    // regression for the cppproptest minSize bug: the property must never be
    // called with a value outside the generator's declared domain, including
    // while shrinking a genuine failure.
    const MIN_LEN: usize = 3;
    const MAX_LEN: usize = 8;
    use std::cell::Cell;
    let min_seen = Cell::new(usize::MAX);
    let mut failures = 0;
    for seed in 0..SWEEP_SEEDS {
        let result = Property::new()
            .seed(seed)
            .check(ascii_string(MIN_LEN, MAX_LEN), |s| {
                min_seen.set(min_seen.get().min(s.chars().count()));
                !s.ends_with('e') // a genuine "bug" that shrinking has to chase
            });
        if let Err(f) = result {
            failures += 1;
            assert!(
                f.shrunk.len() >= MIN_LEN,
                "shrunk outside domain: {:?}",
                f.shrunk
            );
        }
    }
    assert!(failures > 0, "the property should fail for some seeds");
    assert!(
        min_seen.get() >= MIN_LEN,
        "property saw a string of length {}",
        min_seen.get()
    );
}

#[test]
fn list_values_shrink_even_when_members_could_be_removed() {
    // "fewer than MIN_LEN members" fails, but every shorter list passes, so only
    // shrinking values can make progress: the minimum is MIN_LEN zeros.
    const MIN_LEN: usize = 3;
    for seed in 0..SWEEP_SEEDS {
        let failure = Property::new()
            .seed(seed)
            .check(vec_of(int_range(0i32, 1000), 0, 8), |v| v.len() < MIN_LEN)
            .unwrap_err();
        assert_eq!(*failure.shrunk, vec![0; MIN_LEN], "seed {seed}");
    }
}

#[test]
fn removal_is_retried_after_a_value_shrinks() {
    // fails with MIN_LEN+ members or a leading zero: from a long list the minimum
    // [0] needs a value shrink first and only then removals.
    const MIN_LEN: usize = 3;
    for seed in 0..SWEEP_SEEDS {
        let failure = Property::new()
            .seed(seed)
            .check(vec_of(int_range(0i32, 1000), 0, 8), |v| {
                v.len() < MIN_LEN && v.first() != Some(&0)
            })
            .unwrap_err();
        assert_eq!(*failure.shrunk, vec![0], "seed {seed}");
    }
}

#[test]
fn shrinking_never_tries_a_value_twice() {
    use std::cell::RefCell;
    use std::collections::HashMap;
    // "sum < SUM_BOUNDARY"; equal elements make many shrink paths lead to the
    // same list, so dedup is what this exercises.
    const SUM_BOUNDARY: u32 = 5;
    for seed in 0..SWEEP_SEEDS {
        let calls = RefCell::new(Vec::<Vec<u8>>::new());
        let result = Property::new()
            .seed(seed)
            .check(vec_of(int_range(0u8, 3), 0, 8), |v| {
                calls.borrow_mut().push(v.clone());
                v.iter().map(|x| *x as u32).sum::<u32>() < SUM_BOUNDARY
            });
        let Err(failure) = result else { continue };
        // calls up to the first failure are generation; the rest is shrinking
        let shrinking = &calls.borrow()[failure.run..];
        let mut count = HashMap::new();
        for c in shrinking {
            *count.entry(c.clone()).or_insert(0) += 1;
        }
        let repeated: Vec<_> = count.iter().filter(|(_, n)| **n > 1).collect();
        assert!(repeated.is_empty(), "seed {seed}: tried twice {repeated:?}");
    }
}

#[test]
fn map_values_shrink_even_when_entries_could_be_removed() {
    const MIN_LEN: usize = 3;
    for seed in 0..SWEEP_SEEDS {
        let failure = Property::new()
            .seed(seed)
            .check(
                btree_map_of(int_range(0i32, 100), int_range(0i32, 100), 0, 8),
                |m| m.len() < MIN_LEN,
            )
            .unwrap_err();
        assert!(
            failure.shrunk.values().all(|v| *v == 0),
            "{:?}",
            failure.shrunk
        );
    }
}
