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

// ---------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Hash, Arbitrary)]
enum Color {
    Red,
    Green,
    Blue,
}

#[derive(Debug, Clone, PartialEq, Arbitrary)]
enum Shape {
    Dot,
    Circle(u8),
    Rect { w: u8, h: u8 },
    Line(i32, i32),
}

#[derive(Debug, Clone, Arbitrary)]
enum Holder<T> {
    Empty,
    One(T),
    Two(T, T),
}

#[test]
fn fieldless_enum_covers_all_variants() {
    let mut rng = Random::new(1);
    let g = Color::arbitrary();
    let mut seen = std::collections::HashSet::new();
    for _ in 0..200 {
        seen.insert(g.generate(&mut rng).value().clone());
    }
    assert_eq!(seen.len(), 3, "all three variants should appear: {seen:?}");
}

#[test]
fn data_enum_generates_every_variant_shape() {
    let mut rng = Random::new(2);
    let g = Shape::arbitrary();
    let (mut dot, mut circle, mut rect, mut line) = (false, false, false, false);
    for _ in 0..400 {
        match g.generate(&mut rng).value().clone() {
            Shape::Dot => dot = true,
            Shape::Circle(_) => circle = true,
            Shape::Rect { .. } => rect = true,
            Shape::Line(..) => line = true,
        }
    }
    assert!(dot && circle && rect && line, "every variant should be produced");
}

#[test]
fn enum_shrinks_within_the_chosen_variant() {
    // Fails whenever a Circle's radius is >= 50. The failing variant is kept
    // (one_of does not shrink across variants) but its field minimises to 50.
    let failure = Property::new()
        .seed(3)
        .runs(2000)
        .check(Shape::arbitrary(), |s| !matches!(s, Shape::Circle(r) if *r >= 50))
        .unwrap_err();
    assert_eq!(*failure.shrunk, Shape::Circle(50));
}

// --- Shrink-tree contract: variant stability + progress -------------------
//
// Spec:     ∀ seed, ∀ edge (parent → child) in the derived enum's shrink tree:
//           discriminant(child) == discriminant(parent)  (variant never changes)
//           AND size(child) < size(parent)                (every edge is progress)
// @quality: correctness
// @type:    contract
//
// Variant stability is the documented contract of `one_of` (it minimises the
// fields of the chosen variant, it does not rewrite one variant into another).
// Progress proves the field shrinks terminate and never revisit a value along a
// path. Uses a small enum so the two-axis field tree is cheap to walk in full.

#[derive(Debug, Clone, PartialEq, Eq, Hash, Arbitrary)]
enum Small {
    A,
    B(u8),
    C(bool, u8),
}

fn small_size(s: &Small) -> u64 {
    match s {
        Small::A => 0,
        Small::B(x) => *x as u64,
        Small::C(b, x) => *b as u64 + *x as u64,
    }
}

/// Asserts `edge(parent, child)` on every edge of the shrink tree. Each
/// distinct value's subtree is explored only once — the two-axis field tree
/// reaches each value along many paths, so a full preorder walk is exponential;
/// every edge is still visited and checked. Fails if the distinct-value count
/// exceeds `budget`, so coverage is never silently partial.
fn walk_edges<T: Clone + Eq + std::hash::Hash + 'static>(
    root: &Shrinkable<T>,
    budget: usize,
    edge: &dyn Fn(&T, &T),
) {
    fn go<T: Clone + Eq + std::hash::Hash + 'static>(
        node: &Shrinkable<T>,
        seen: &mut std::collections::HashSet<T>,
        budget: usize,
        edge: &dyn Fn(&T, &T),
    ) {
        for child in node.shrinks() {
            edge(node.value(), child.value());
            if seen.insert(child.value().clone()) {
                assert!(seen.len() < budget, "shrink tree exceeds node budget");
                go(&child, seen, budget, edge);
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    seen.insert(root.value().clone());
    go(root, &mut seen, budget, edge);
}

#[test]
fn enum_shrink_tree_keeps_variant_and_makes_progress() {
    use std::mem::discriminant;
    let g = Small::arbitrary();
    for seed in 0..200u64 {
        let mut rng = Random::new(seed);
        let root = g.generate(&mut rng);
        walk_edges(&root, 500_000, &|parent, child| {
            assert_eq!(
                discriminant(parent),
                discriminant(child),
                "variant changed while shrinking: {parent:?} -> {child:?}",
            );
            assert!(
                small_size(child) < small_size(parent),
                "not strictly simpler: {parent:?} -> {child:?}",
            );
        });
    }
}

// --- Behavioural: every variant is reachable and minimises to its own zero ---
//
// Spec:     for an always-failing predicate, the shrunk counterexample is the
//           all-minimum form of whichever variant was generated first; and
//           ∀ variant, ∃ seed whose minimum is that variant's zero-form.
// @quality: correctness
// @type:    property
//
// This catches a cross-variant-shrinking regression without walking the tree:
// if `one_of` ever collapsed toward the first/simplest variant, every seed
// would minimise to `Dot` and the other three minima would never appear.

#[test]
fn always_failing_minimises_to_each_variant_zero() {
    let minima = [
        Shape::Dot,
        Shape::Circle(0),
        Shape::Rect { w: 0, h: 0 },
        Shape::Line(0, 0),
    ];
    let mut seen: std::collections::HashSet<usize> = std::collections::HashSet::new();
    for seed in 0..300u64 {
        let failure = Property::new()
            .seed(seed)
            .check(Shape::arbitrary(), |_s| false)
            .unwrap_err();
        let idx = minima
            .iter()
            .position(|m| m == &*failure.shrunk)
            .unwrap_or_else(|| panic!("shrunk to a non-minimal value: {:?}", failure.shrunk));
        seen.insert(idx);
    }
    assert_eq!(seen.len(), minima.len(), "not every variant minimum was reached: {seen:?}");
}

// --- Composition: an enum nested in a struct still obeys the contract --------
//
// Spec:     ∀ seed, minimising `HasShape` drives `tag` to 0 and `shape` to a
//           zero-form variant — the enum minimises inside a composed struct.
// @quality: correctness
// @type:    property

#[derive(Debug, Clone, PartialEq, Arbitrary)]
struct HasShape {
    tag: u32,
    shape: Shape,
}

#[test]
fn enum_minimises_when_nested_in_a_struct() {
    let zero_forms = [
        Shape::Dot,
        Shape::Circle(0),
        Shape::Rect { w: 0, h: 0 },
        Shape::Line(0, 0),
    ];
    for seed in 0..100u64 {
        let failure = Property::new()
            .seed(seed)
            .check(HasShape::arbitrary(), |_s| false)
            .unwrap_err();
        assert_eq!(failure.shrunk.tag, 0, "sibling field did not minimise: {:?}", failure.shrunk);
        assert!(
            zero_forms.contains(&failure.shrunk.shape),
            "nested enum did not minimise: {:?}",
            failure.shrunk,
        );
    }
}

#[test]
fn generic_enum_is_arbitrary() {
    let mut rng = Random::new(4);
    let g = <Holder<u8>>::arbitrary();
    for _ in 0..100 {
        match g.generate(&mut rng).value().clone() {
            Holder::Empty => {}
            Holder::One(_) => {}
            Holder::Two(_, _) => {}
        }
    }
    // nests through other Arbitrary containers
    let _ = <Holder<Vec<bool>>>::arbitrary().generate(&mut rng);
}

#[test]
fn recursive_enum_constructs_and_terminates() {
    // A self-referential enum: `lazy` keeps `arbitrary()` from recursing while
    // the generator is built, and the sub-critical uniform choice terminates.
    #[derive(Debug, Clone, Arbitrary)]
    #[allow(dead_code)] // fields are generated but not read by this test
    enum List {
        Nil,
        Cons(u8, Box<List>),
    }
    let mut rng = Random::new(5);
    let g = List::arbitrary();
    for _ in 0..100 {
        let _ = g.generate(&mut rng).value().clone();
    }
}
