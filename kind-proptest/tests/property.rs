use kind_proptest::prelude::*;

#[test]
fn passing_property_passes() {
    for_all(zip(integral::<i32>(), integral::<i32>()), |(a, b)| {
        a.wrapping_add(*b) == b.wrapping_add(*a)
    });
}

#[test]
fn integer_failure_shrinks_to_boundary() {
    let failure = Property::new()
        .seed(1)
        .check(integral::<i32>(), |x| *x < 100)
        .unwrap_err();
    assert_eq!(*failure.shrunk, 100);
}

#[test]
fn full_shrink_is_not_flagged_as_budget_stopped() {
    let failure = Property::new()
        .seed(1)
        .check(integral::<i32>(), |x| *x < 100)
        .unwrap_err();
    assert_eq!(*failure.shrunk, 100);
    assert!(!failure.shrink_stopped_at_budget, "reached the minimum, not a budget stop");
}

#[test]
fn tiny_budget_is_reported_as_stopped_early() {
    // One shrink step cannot reach the boundary (100) from a large value, so
    // shrinking stops with untried candidates remaining.
    let failure = Property::new()
        .seed(1)
        .max_shrink_steps(1)
        .check(integral::<i32>(), |x| *x < 100)
        .unwrap_err();
    assert!(failure.shrink_steps <= 1);
    assert!(failure.shrink_stopped_at_budget, "should report the budget stop");
    assert!(
        format!("{failure}").contains("stopped at step budget"),
        "the report should mention the budget stop"
    );
}

#[test]
fn negative_failure_shrinks_to_boundary() {
    let failure = Property::new()
        .seed(2)
        .check(integral::<i32>(), |x| *x > -50)
        .unwrap_err();
    assert_eq!(*failure.shrunk, -50);
}

#[test]
fn vec_failure_shrinks_to_single_element() {
    let failure = Property::new()
        .seed(3)
        .check(vec_of(int_range(0i32, 1000), 0, 30), |v| {
            v.iter().all(|x| *x < 10)
        })
        .unwrap_err();
    assert_eq!(*failure.shrunk, vec![10]);
}

#[test]
fn vec_sum_failure_shrinks_small() {
    let failure = Property::new()
        .seed(4)
        .check(vec_of(int_range(0i32, 100), 0, 40), |v| {
            v.iter().sum::<i32>() < 150
        })
        .unwrap_err();
    assert_eq!(failure.shrunk.iter().sum::<i32>(), 150);
    assert!(failure.shrunk.len() <= 3, "got {:?}", failure.shrunk);
}

#[test]
fn panics_count_as_failures() {
    let failure = Property::new()
        .seed(5)
        .check(int_range(0u32, 50), |x| {
            assert!(*x < 7, "too big");
        })
        .unwrap_err();
    assert_eq!(*failure.shrunk, 7);
    assert!(failure.message.contains("too big"));
}

#[test]
fn result_returning_property() {
    let failure = Property::new()
        .seed(6)
        .check(int_range(0u8, 255), |x| -> Result<(), String> {
            if *x >= 200 {
                Err(format!("{x} too large"))
            } else {
                Ok(())
            }
        })
        .unwrap_err();
    assert_eq!(*failure.shrunk, 200);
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
    let run = || {
        Property::new()
            .seed(99)
            .check(vec_of(integral::<i16>(), 0, 20), |v| v.len() < 8)
            .unwrap_err()
    };
    let (a, b) = (run(), run());
    assert_eq!(*a.original, *b.original);
    assert_eq!(*a.shrunk, *b.shrunk);
    assert_eq!(a.shrunk.len(), 8);
}

#[test]
fn flat_map_shrinks_reproducibly() {
    let g = int_range(1usize, 10).flat_map(|n| vec_of(int_range(0u8, 9), *n, *n));
    let failure = Property::new()
        .seed(8)
        .check(g, |v| v.len() < 4)
        .unwrap_err();
    assert_eq!(failure.shrunk.len(), 4);
}

#[test]
fn floats_are_finite_by_default() {
    Property::new()
        .seed(10)
        .runs(5000)
        .run(floating::<f64>(), |x| x.is_finite());
    Property::new()
        .seed(11)
        .runs(5000)
        .run(floating::<f32>(), |x| x.is_finite());
}

#[test]
fn float_special_probabilities() {
    // Pool several seeds so the check does not hinge on one lucky stream; the
    // sample count (budget) is separate from the asserted probabilities
    // (the semantic contract of floating_with).
    let g = floating_with::<f64>(0.2, 0.3, 0.1);
    let per_seed = 20_000u32;
    let seeds = [12u64, 13, 14];
    let (mut nan, mut pos, mut neg) = (0u32, 0u32, 0u32);
    for &seed in &seeds {
        let mut rng = Random::new(seed);
        for _ in 0..per_seed {
            let v = *g.generate(&mut rng).value();
            nan += v.is_nan() as u32;
            pos += (v == f64::INFINITY) as u32;
            neg += (v == f64::NEG_INFINITY) as u32;
        }
    }
    let n = per_seed * seeds.len() as u32;
    let ratio = |c: u32| c as f64 / n as f64;
    // Pooled over 60k samples the sampling error is tiny; 0.02 is a generous
    // (>7σ) band that still catches a mis-wired probability.
    assert!((ratio(nan) - 0.2).abs() < 0.02, "nan ratio {}", ratio(nan));
    assert!((ratio(pos) - 0.3).abs() < 0.02, "+inf ratio {}", ratio(pos));
    assert!((ratio(neg) - 0.1).abs() < 0.02, "-inf ratio {}", ratio(neg));

    let all_nan = floating_with::<f32>(1.0, 0.0, 0.0);
    assert!(all_nan.generate(&mut Random::new(99)).value().is_nan());
}

#[test]
#[should_panic(expected = "sum to at most 1")]
fn float_probabilities_are_validated() {
    floating_with::<f64>(0.6, 0.6, 0.0);
}

#[test]
fn float_failure_shrinks_near_boundary() {
    for seed in 0..20 {
        let failure = Property::new()
            .seed(seed)
            .check(floating::<f64>(), |x| *x < 1000.0)
            .unwrap_err();
        assert!(
            (1000.0..=2048.0).contains(&*failure.shrunk),
            "seed {seed}: {}",
            *failure.shrunk
        );
    }
}

#[test]
fn string_failure_shrinks_to_minimal_length() {
    let failure = Property::new()
        .seed(13)
        .check(ascii_string(0, 50), |s| s.len() < 5)
        .unwrap_err();
    assert_eq!(failure.shrunk.len(), 5);
}

#[test]
fn unicode_strings_respect_length_bounds() {
    Property::new().seed(14).run(unicode_string(2, 8), |s| {
        (2..=8).contains(&s.chars().count()) && !s.contains('\0')
    });
}

#[test]
fn char_range_across_surrogate_gap() {
    Property::new()
        .seed(15)
        .runs(2000)
        .run(char_range('\u{D7FE}', '\u{E001}'), |c| {
            ['\u{D7FE}', '\u{D7FF}', '\u{E000}', '\u{E001}'].contains(c)
        });
}

#[test]
fn tuple_failure_shrinks_each_component() {
    let failure = Property::new()
        .seed(41)
        .check(
            tuple((int_range(0i32, 100), int_range(0i32, 100), boolean())),
            |(a, b, _)| a + b < 50,
        )
        .unwrap_err();
    let (a, b, flag) = *failure.shrunk;
    assert_eq!(a + b, 50);
    assert!(!flag);
}

#[test]
fn set_failure_shrinks_to_one_member() {
    let failure = Property::new()
        .seed(42)
        .check(btree_set_of(int_range(0i32, 1000), 0, 20), |s| {
            s.iter().all(|x| *x < 10)
        })
        .unwrap_err();
    assert_eq!(failure.shrunk.len(), 1);
}

#[test]
fn map_failure_shrinks_key_and_value() {
    let failure = Property::new()
        .seed(43)
        .check(
            btree_map_of(int_range(0i32, 100), int_range(0i32, 100), 0, 10),
            |m| m.values().all(|v| *v < 10),
        )
        .unwrap_err();
    assert_eq!(failure.shrunk.len(), 1);
    assert_eq!(*failure.shrunk.values().next().unwrap(), 10);
}

#[test]
fn string_min_len_is_respected_while_shrinking() {
    // regression for the cppproptest minSize bug: the property must never be
    // called with a value outside the generator's declared domain, including
    // while shrinking a genuine failure
    use std::cell::Cell;
    let min_seen = Cell::new(usize::MAX);
    let mut failures = 0;
    for seed in 0..100 {
        let result = Property::new().seed(seed).check(ascii_string(3, 8), |s| {
            min_seen.set(min_seen.get().min(s.chars().count()));
            !s.ends_with('e') // a genuine "bug" that shrinking has to chase
        });
        if let Err(f) = result {
            failures += 1;
            assert!(f.shrunk.len() >= 3, "shrunk outside domain: {:?}", f.shrunk);
        }
    }
    assert!(failures > 0, "the property should fail for some seeds");
    assert!(min_seen.get() >= 3, "property saw a string of length {}", min_seen.get());
}

#[test]
fn list_values_shrink_even_when_members_could_be_removed() {
    // every shorter list passes, so only shrinking values can make progress
    for seed in 0..20 {
        let failure = Property::new()
            .seed(seed)
            .check(vec_of(int_range(0i32, 1000), 0, 8), |v| v.len() < 3)
            .unwrap_err();
        assert_eq!(*failure.shrunk, vec![0, 0, 0], "seed {seed}");
    }
}

#[test]
fn removal_is_retried_after_a_value_shrinks() {
    // fails with 3+ members or a leading zero: from a long list the minimum
    // [0] needs a value shrink first and only then removals
    for seed in 0..20 {
        let failure = Property::new()
            .seed(seed)
            .check(vec_of(int_range(0i32, 1000), 0, 8), |v| {
                v.len() < 3 && v.first() != Some(&0)
            })
            .unwrap_err();
        assert_eq!(*failure.shrunk, vec![0], "seed {seed}");
    }
}

#[test]
fn shrinking_never_tries_a_value_twice() {
    use std::cell::RefCell;
    use std::collections::HashMap;
    // equal elements make many paths lead to the same list
    for seed in 0..50 {
        let calls = RefCell::new(Vec::<Vec<u8>>::new());
        let result = Property::new()
            .seed(seed)
            .check(vec_of(int_range(0u8, 3), 0, 8), |v| {
                calls.borrow_mut().push(v.clone());
                v.iter().map(|x| *x as u32).sum::<u32>() < 5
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
    for seed in 0..10 {
        let failure = Property::new()
            .seed(seed)
            .check(
                btree_map_of(int_range(0i32, 100), int_range(0i32, 100), 0, 8),
                |m| m.len() < 3,
            )
            .unwrap_err();
        assert!(failure.shrunk.values().all(|v| *v == 0), "{:?}", failure.shrunk);
    }
}
