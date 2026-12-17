//! Example-based runners: `example`, `examples`, and the `matrix!` macro.
//!
//! The idiom (property-test playbook, guideline 06 "Illustrative" / "Random
//! Seeds"): a single property definition should carry *both* fixed guarantees
//! and open exploration. Instead of pinning an arbitrary seed to "lock in" a
//! regression — which turns a property into a disguised unit test — name the
//! exact cases with `example`/`matrix!` and keep `for_all` for random search.
//! The predicate is written once and shared by both runners.

use kind_proptest::prelude::*;
use std::cell::{Cell, RefCell};

// The property under test, defined once and reused by every runner below.
fn commutes(&(a, b): &(i64, i64)) -> bool {
    a.wrapping_add(b) == b.wrapping_add(a)
}

// ----- the headline idiom: fixed guarantees + exploration, one predicate -----

#[test]
fn addition_commutes_on_fixed_corners_and_under_exploration() {
    // Deterministic witnesses: the corners that a random run might take a long
    // time to hit are guaranteed here, exhaustively.
    matrix!(
        Property::new(),
        commutes,
        [0, i64::MIN, i64::MAX],
        [0, 1, -1, i64::MAX]
    );
    // Open exploration with the very same predicate.
    Property::new().run(tuple((integral::<i64>(), integral::<i64>())), commutes);
}

// ----- example: a single explicit witness ----------------------------------

#[test]
fn example_accepts_a_known_good_case() {
    assert!(Property::new()
        .check_example((2i64, 3i64), commutes)
        .is_ok());
}

#[test]
fn check_example_reports_the_explicit_value_without_a_seed() {
    // A deliberately wrong property, so the explicit case fails.
    let failure = Property::new()
        .check_example(7i32, |&x| x != 7)
        .expect_err("7 != 7 is false");

    // An example is never shrunk and carries no reproducing seed.
    assert!(
        !failure.generated,
        "should be flagged as an explicit example"
    );
    assert_eq!(failure.shrink_steps, 0, "an example is not shrunk");
    assert_eq!(
        *failure.shrunk, 7,
        "the reported value is exactly the one given"
    );

    let report = format!("{failure}");
    assert!(report.contains("on example"), "report: {report}");
    assert!(report.contains("value:  7"), "report: {report}");
    assert!(
        !report.contains("seed"),
        "an example has no seed to report: {report}"
    );
}

// ----- examples: a table of cases, in order --------------------------------

#[test]
fn examples_runs_every_case_in_the_table() {
    let runs = Cell::new(0u32);
    let table = [(0i64, 0i64), (1, -1), (i64::MAX, i64::MIN), (123, 456)];
    Property::new().examples(table, |pair| {
        runs.set(runs.get() + 1);
        commutes(pair)
    });
    assert_eq!(
        runs.get(),
        table.len() as u32,
        "every table case should run"
    );
}

#[test]
fn check_examples_stops_at_the_first_failing_case() {
    let runs = Cell::new(0u32);
    // Fails at the third case; later cases must not be reached.
    let result = Property::new().check_examples([1, 2, 3, 4, 5], |&x| {
        runs.set(runs.get() + 1);
        x < 3
    });
    assert!(result.is_err());
    assert_eq!(runs.get(), 3, "should stop as soon as a case fails");
    assert_eq!(
        *result.unwrap_err().shrunk,
        3,
        "the failing case is reported verbatim"
    );
}

// ----- matrix!: the Cartesian product of per-component lists ----------------

#[test]
fn matrix_visits_the_full_cartesian_product() {
    let seen = RefCell::new(Vec::new());
    let record = |&(a, b): &(i32, i32)| {
        seen.borrow_mut().push((a, b));
        true
    };
    matrix!(Property::new(), &record, [1, 2, 3], [10, 20]);

    let mut got = seen.into_inner();
    got.sort();
    let want = vec![(1, 10), (1, 20), (2, 10), (2, 20), (3, 10), (3, 20)];
    assert_eq!(
        got, want,
        "every (a, b) combination should be visited exactly once"
    );
}

#[test]
fn matrix_supports_three_dimensions() {
    let count = Cell::new(0u32);
    let record = |&(_, _, _): &(i32, i32, i32)| {
        count.set(count.get() + 1);
        true
    };
    matrix!(Property::new(), &record, [1, 2], [3, 4, 5], [6, 7]);
    assert_eq!(count.get(), 2 * 3 * 2, "product of the three list lengths");
}

#[test]
fn single_dimension_matrix_passes_a_scalar() {
    let seen = RefCell::new(Vec::new());
    let record = |&x: &i32| {
        seen.borrow_mut().push(x);
        true
    };
    matrix!(Property::new(), &record, [10, 20, 30]);
    assert_eq!(seen.into_inner(), vec![10, 20, 30]);
}

#[test]
#[should_panic(expected = "property failed on example")]
fn matrix_panics_on_the_first_failing_corner() {
    // 2 + 200 is not < 100, so this corner of the grid fails.
    matrix!(
        Property::new(),
        |&(a, b): &(i32, i32)| a + b < 100,
        [1, 2],
        [1, 200]
    );
}

// ----- product!: the Cartesian product as a plain value ---------------------

#[test]
fn product_builds_the_cartesian_product() {
    // First list varies slowest, matching `matrix!`'s visiting order.
    let got = product!([1, 2, 3], [10, 20]);
    let want = vec![(1, 10), (1, 20), (2, 10), (2, 20), (3, 10), (3, 20)];
    assert_eq!(got, want);
}

#[test]
fn product_single_dimension_is_a_scalar_list() {
    // One dimension yields the elements themselves, not 1-tuples.
    let got = product!([10, 20, 30]);
    assert_eq!(got, vec![10, 20, 30]);
}

#[test]
fn product_supports_more_than_two_dimensions() {
    let got = product!([1, 2], [3, 4], [5, 6]);
    let want = vec![
        (1, 3, 5),
        (1, 3, 6),
        (1, 4, 5),
        (1, 4, 6),
        (2, 3, 5),
        (2, 3, 6),
        (2, 4, 5),
        (2, 4, 6),
    ];
    assert_eq!(got, want);
}

#[test]
fn product_borrows_its_lists_without_consuming_them() {
    // Owned, non-Copy values: `product!` must iterate by reference and clone,
    // leaving the source lists usable afterwards.
    let left = vec![String::from("a"), String::from("b")];
    let right = vec![String::from("x"), String::from("y")];
    let got = product!(left, right);
    assert_eq!(
        got,
        vec![
            (String::from("a"), String::from("x")),
            (String::from("a"), String::from("y")),
            (String::from("b"), String::from("x")),
            (String::from("b"), String::from("y")),
        ]
    );
    // The inputs survive — they were not moved into the product.
    assert_eq!(left.len(), 2);
    assert_eq!(right.len(), 2);
}

// ----- property(): a predicate-bound builder with chained runners -----------

#[test]
fn property_chains_fixed_cases_then_exploration() {
    // One predicate, both guarantees: exhaustive corners via `product!`, then
    // open random search — all in a single chain, no turbofish.
    property(commutes)
        .examples(product!([0i64, i64::MIN, i64::MAX], [0i64, 1, -1]))
        .for_all(tuple((integral::<i64>(), integral::<i64>())));
}

#[test]
fn property_config_setters_chain_before_runners() {
    let runs = Cell::new(0u32);
    property(|_: &(i64, i64)| {
        runs.set(runs.get() + 1);
        true
    })
    .seed(1234)
    .runs(7)
    .for_all(tuple((integral::<i64>(), integral::<i64>())));
    assert_eq!(runs.get(), 7, "the chained run count should take effect");
}

#[test]
fn property_single_example_in_a_chain() {
    property(commutes)
        .example((2i64, 3i64))
        .example((5i64, 8i64));
}

#[test]
#[should_panic(expected = "property failed on example")]
fn property_short_circuits_on_a_failing_example_before_exploration() {
    // The failing example panics first; the trailing `for_all` is never reached.
    property(|&x: &i32| x != 7)
        .examples(product!([1, 7, 9]))
        .for_all(integral::<i32>());
}
