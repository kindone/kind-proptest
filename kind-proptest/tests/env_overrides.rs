//! `KIND_PROPTEST_RUNS` run-count override and its precedence.
//!
//! Env vars are process-global, so this lives in its own test binary with a
//! single test that checks every case in sequence — no sibling test can race on
//! the variable, and a separate test binary can't leak it into another.

use kind_proptest::prelude::*;
use std::cell::Cell;

#[test]
fn runs_env_var_controls_run_count_and_pinned_runs_win() {
    // Count how many times the property body is invoked. The body always
    // succeeds, so there is no shrinking and the count equals the run count.
    let count = Cell::new(0usize);
    let counting = |_: &i32| {
        count.set(count.get() + 1);
        true
    };

    // 1. KIND_PROPTEST_RUNS sets the default run count.
    std::env::set_var("KIND_PROPTEST_RUNS", "7");
    count.set(0);
    Property::new().run(integral::<i32>(), counting);
    assert_eq!(count.get(), 7, "env var should set the run count");

    // 2. An explicit .runs(n) wins over the env var.
    count.set(0);
    Property::new().runs(3).run(integral::<i32>(), counting);
    assert_eq!(count.get(), 3, "pinned runs() should override the env var");

    // 3. A non-numeric value is ignored, falling back to the default.
    std::env::set_var("KIND_PROPTEST_RUNS", "not-a-number");
    count.set(0);
    Property::new().run(integral::<i32>(), counting);
    assert_eq!(
        count.get(),
        DEFAULT_RUNS,
        "an unparseable env var should fall back to DEFAULT_RUNS"
    );

    // 4. With the var cleared, the default applies.
    std::env::remove_var("KIND_PROPTEST_RUNS");
    count.set(0);
    Property::new().run(integral::<i32>(), counting);
    assert_eq!(count.get(), DEFAULT_RUNS, "cleared env var -> DEFAULT_RUNS");
}
