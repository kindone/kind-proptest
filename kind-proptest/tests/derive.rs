//! `#[derive(Arbitrary)]` for structs: generation and structural shrinking.

use kind_proptest::prelude::*;

#[derive(Debug, Clone, PartialEq, Arbitrary)]
struct Point {
    x: i32,
    y: i32,
}

#[derive(Debug, Clone, Arbitrary)]
struct Pair(u8, u8);

#[derive(Debug, Clone, Arbitrary)]
struct Unit;

#[derive(Debug, Clone, Arbitrary)]
struct Id {
    v: u64,
}

#[derive(Debug, Clone, Arbitrary)]
struct Empty {}

#[derive(Debug, Clone, Arbitrary)]
struct Wrap<T>(T);

#[derive(Debug, Clone, Arbitrary)]
struct Outer {
    p: Point,
    tags: Vec<u8>,
    name: String,
    maybe: Option<bool>,
}

#[test]
fn named_struct_generates() {
    let mut rng = Random::new(1);
    let g = Point::arbitrary();
    for _ in 0..100 {
        let _p = g.generate(&mut rng).value().clone();
    }
}

#[test]
fn named_struct_shrinks_each_field_toward_zero() {
    // fails only when both fields are >= 10; each shrinks independently to the
    // boundary, so the minimum is Point { x: 10, y: 10 }.
    let failure = Property::new()
        .seed(1)
        .check(Point::arbitrary(), |p| !(p.x >= 10 && p.y >= 10))
        .unwrap_err();
    assert_eq!(*failure.shrunk, Point { x: 10, y: 10 });
}

#[test]
fn tuple_struct_generates_and_constructs() {
    let mut rng = Random::new(2);
    let g = Pair::arbitrary();
    for _ in 0..50 {
        let p = g.generate(&mut rng).value().clone();
        let _ = (p.0, p.1);
    }
}

#[test]
fn unit_and_empty_structs() {
    let mut rng = Random::new(3);
    let _u = Unit::arbitrary().generate(&mut rng);
    let _e = Empty::arbitrary().generate(&mut rng);
}

#[test]
fn single_field_struct() {
    let mut rng = Random::new(4);
    let g = Id::arbitrary();
    let _ = g.generate(&mut rng).value().v;
}

#[test]
fn generic_struct_is_arbitrary() {
    let mut rng = Random::new(5);
    let g = <Wrap<u8>>::arbitrary();
    let _ = g.generate(&mut rng).value().0;
    // and composes further
    let _gg = <Wrap<Vec<bool>>>::arbitrary().generate(&mut rng);
}

#[test]
fn nested_struct_generates_within_bounds() {
    let mut rng = Random::new(6);
    let g = Outer::arbitrary();
    for _ in 0..100 {
        let o = g.generate(&mut rng).value().clone();
        assert!(o.tags.len() <= DEFAULT_MAX_LEN);
        assert!(o.name.chars().count() <= DEFAULT_MAX_LEN);
    }
}

#[test]
fn nested_struct_shrinks_inner_field() {
    // fails when the inner point's x is large; shrinking must reach into the
    // nested struct and also empty the collections/strings around it.
    let failure = Property::new()
        .seed(7)
        .check(Outer::arbitrary(), |o| o.p.x < 42)
        .unwrap_err();
    assert_eq!(failure.shrunk.p.x, 42);
    assert!(failure.shrunk.tags.is_empty(), "{:?}", failure.shrunk);
    assert!(failure.shrunk.name.is_empty(), "{:?}", failure.shrunk);
    assert_eq!(failure.shrunk.maybe, None);
}

#[test]
fn derived_generator_usable_with_for_all() {
    for_all(Point::arbitrary(), |p| p.x.checked_mul(1).is_some() || true);
}
