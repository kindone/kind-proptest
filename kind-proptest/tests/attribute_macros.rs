//! The attribute-macro runners `#[for_all]` and `#[matrix_of]`.
//!
//! These are the proptest-style sugar over the functional API: bindings go in
//! the attribute as `name in <generator-or-list>`, the function takes no
//! parameters, and the binding names are injected into the body as owned,
//! by-value locals. `#[for_all]` draws random inputs; `#[matrix_of]` runs the
//! Cartesian product of explicit value lists (the attribute form of `matrix!`).
//!
//! Each annotated function *is* the `#[test]`: the macro rewrites it into one.

use kind_proptest::prelude::*;

// ----- #[for_all]: random exploration -----

#[for_all(x in integral::<i32>())]
fn for_all_single_binding_bool_body() {
    // `x` is an owned i32 injected into scope.
    x.wrapping_add(1).wrapping_sub(1) == x
}

#[for_all(x in int_range(0i64, 1000), y in integral::<i64>())]
fn for_all_two_bindings_assert_body() {
    assert_eq!(x.wrapping_add(y), y.wrapping_add(x));
}

#[for_all(a in integral::<i16>(), b in integral::<i16>(), c in integral::<i16>())]
fn for_all_three_bindings() {
    let widen = |v: i16| v as i64;
    assert_eq!(
        widen(a) + widen(b) + widen(c),
        widen(c) + widen(b) + widen(a)
    );
}

// The injected name is an *owned* value, not a reference: a non-Copy type can be
// moved out of it. This would not compile if the macro bound `s` by reference.
#[for_all(s in ascii_string(0, 8))]
fn for_all_binds_owned_values() {
    fn consume(_: String) {}
    consume(s);
}

// A Result-returning body flows through PropertyResult.
#[for_all(x in integral::<u32>())]
fn for_all_result_body() -> Result<(), String> {
    if x.checked_mul(0) == Some(0) {
        Ok(())
    } else {
        Err(format!("unexpected: {x}"))
    }
}

// ----- #[matrix_of]: exhaustive Cartesian product of fixed cases -----

#[matrix_of(x in [0u8, 1, 255])]
fn matrix_of_single_dimension() {
    assert_eq!(x, x.wrapping_add(0));
}

#[matrix_of(a in [0i64, i64::MIN, i64::MAX], b in [0i64, 1, -1, i64::MAX])]
fn matrix_of_two_dimensions_covers_corners() {
    assert_eq!(a.wrapping_add(b), b.wrapping_add(a));
}

// ----- failure paths: the generated #[test] panics as usual -----

#[for_all(x in int_range(1i32, 10))]
#[should_panic]
fn for_all_failure_panics() {
    assert!(x > 100, "no value in 1..10 exceeds 100");
}

#[matrix_of(x in [1i32, 2, 3])]
#[should_panic]
fn matrix_of_failure_panics() {
    assert_ne!(x, 2, "the product includes 2");
}
