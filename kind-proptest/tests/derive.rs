//! `#[derive(Arbitrary)]` for structs: generation and structural shrinking.

use kind_proptest::prelude::*;

mod common;
use common::{FREQ_DRAWS, REACH_DRAWS, SWEEP_SEEDS, WIDE_SWEEP_SEEDS};

/// A field "varies widely" if it takes at least this many distinct values over
/// `REACH_DRAWS` draws — far below the range it should actually span, so it
/// only fails if a field is fixed or barely moving.
const MANY_DISTINCT: usize = 1_000;

#[derive(Debug, Clone, PartialEq, Arbitrary)]
struct Point {
    x: i32,
    y: i32,
}

#[derive(Debug, Clone, Arbitrary)]
struct Pair(u8, u8);

#[derive(Debug, Clone, PartialEq, Arbitrary)]
struct Unit;

#[derive(Debug, Clone, Arbitrary)]
struct Id {
    v: u64,
}

#[derive(Debug, Clone, PartialEq, Arbitrary)]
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
fn named_struct_fields_are_generated_independently() {
    // Stronger than "it generates": both fields vary over their full signed
    // range and every sign combination appears, so the derive wires each field
    // to its own generator rather than, say, correlating or fixing one.
    const SIGN_COMBINATIONS: usize = 4; // (±x, ±y)
    let mut rng = Random::new(1);
    let g = Point::arbitrary();
    let (mut xs, mut ys) = (
        std::collections::HashSet::new(),
        std::collections::HashSet::new(),
    );
    let mut signs = std::collections::HashSet::new();
    for _ in 0..REACH_DRAWS {
        let p = g.generate(&mut rng).value().clone();
        xs.insert(p.x);
        ys.insert(p.y);
        signs.insert((p.x >= 0, p.y >= 0));
    }
    assert!(
        xs.len() > MANY_DISTINCT && ys.len() > MANY_DISTINCT,
        "fields not varying: {} / {}",
        xs.len(),
        ys.len()
    );
    assert_eq!(
        signs.len(),
        SIGN_COMBINATIONS,
        "not all sign combinations appeared: {signs:?}"
    );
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
fn tuple_struct_fields_reach_type_extremes() {
    // Both tuple-struct fields reach near both ends of u8 — the per-field
    // generators cover the type range, not just a narrow band.
    // "near an end" = within this margin of u8::MIN / u8::MAX.
    const END_MARGIN: u8 = 8;
    let mut rng = Random::new(2);
    let g = Pair::arbitrary();
    let (mut lo0, mut hi0, mut lo1, mut hi1) = (false, false, false, false);
    for _ in 0..REACH_DRAWS {
        let p = g.generate(&mut rng).value().clone();
        lo0 |= p.0 < END_MARGIN;
        hi0 |= p.0 > u8::MAX - END_MARGIN;
        lo1 |= p.1 < END_MARGIN;
        hi1 |= p.1 > u8::MAX - END_MARGIN;
    }
    assert!(lo0 && hi0 && lo1 && hi1, "a field never reached an extreme");
}

#[test]
fn unit_and_empty_structs_derive_and_construct() {
    // Irreducible: unit and field-less structs have exactly one value, so there
    // is nothing to vary or shrink. This is a compile-and-smoke check that the
    // macro emits a valid `just`-style generator for those shapes.
    let mut rng = Random::new(3);
    assert_eq!(*Unit::arbitrary().generate(&mut rng).value(), Unit);
    assert_eq!(*Empty::arbitrary().generate(&mut rng).value(), Empty {});
}

#[test]
fn single_field_struct_covers_its_range() {
    let mut rng = Random::new(4);
    let g = Id::arbitrary();
    let mut seen = std::collections::HashSet::new();
    let mut saw_large = false;
    for _ in 0..REACH_DRAWS {
        let v = g.generate(&mut rng).value().v;
        seen.insert(v);
        saw_large |= v > u64::MAX / 2;
    }
    assert!(
        seen.len() > MANY_DISTINCT,
        "single field barely varies: {}",
        seen.len()
    );
    assert!(
        saw_large,
        "single u64 field never reached the upper half of its range"
    );
}

#[test]
fn generic_struct_composes_and_inner_value_varies() {
    // The inner u8 should cover a good fraction of its 256 values.
    const U8_SPREAD: usize = 128;
    let mut rng = Random::new(5);
    let g = <Wrap<u8>>::arbitrary();
    let mut seen = std::collections::HashSet::new();
    for _ in 0..REACH_DRAWS {
        seen.insert(g.generate(&mut rng).value().0);
    }
    assert!(
        seen.len() > U8_SPREAD,
        "generic inner value barely varies: {}",
        seen.len()
    );
    // and composes through another Arbitrary container
    let mut saw_nonempty = false;
    let gg = <Wrap<Vec<bool>>>::arbitrary();
    for _ in 0..REACH_DRAWS {
        saw_nonempty |= !gg.generate(&mut rng).value().0.is_empty();
    }
    assert!(
        saw_nonempty,
        "Wrap<Vec<bool>> never produced a non-empty inner vec"
    );
}

#[test]
fn nested_struct_generates_within_bounds() {
    let mut rng = Random::new(6);
    let g = Outer::arbitrary();
    for _ in 0..REACH_DRAWS {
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
// Field attribute: #[proptest(gen = ...)] override
// ---------------------------------------------------------------------------

// The override domains, named once so the generator and the assertion that
// checks it can never drift apart.
const RANGED_LO: i32 = 1;
const RANGED_HI: i32 = 10;
const BOUNDED_LO: u32 = 100;
const BOUNDED_HI: u32 = 200;

#[derive(Debug, Clone, PartialEq, Arbitrary)]
struct Ranged {
    #[proptest(gen = int_range(RANGED_LO, RANGED_HI))]
    a: i32,
    b: i32,
}

#[derive(Debug, Clone, PartialEq, Arbitrary)]
enum Tagged {
    Plain(u32),
    Bounded(#[proptest(gen = int_range(BOUNDED_LO, BOUNDED_HI))] u32),
}

#[test]
fn field_gen_override_constrains_generation() {
    // Spec: the overridden field only ever takes values from its custom
    // generator's domain; the sibling field keeps the full type range.
    let mut rng = Random::new(1);
    let g = Ranged::arbitrary();
    let mut saw_wide_b = false;
    for _ in 0..REACH_DRAWS {
        let r = g.generate(&mut rng).value().clone();
        assert!(
            (RANGED_LO..=RANGED_HI).contains(&r.a),
            "override domain violated: {r:?}"
        );
        saw_wide_b |= !(RANGED_LO..=RANGED_HI).contains(&r.b);
    }
    assert!(saw_wide_b, "sibling field should use the full i32 range");
}

#[test]
fn field_gen_override_shrinks_within_its_domain() {
    // Spec: shrinking a field respects the override — it minimises toward the
    // override's low end (1), not the type's zero. Fails when a >= 5.
    let failure = Property::new()
        .seed(2)
        .check(Ranged::arbitrary(), |r| r.a < 5)
        .unwrap_err();
    assert_eq!(
        failure.shrunk.a, 5,
        "did not minimise within the override domain"
    );
    assert_eq!(
        failure.shrunk.b, 0,
        "sibling field should still minimise to 0"
    );
}

// ---------------------------------------------------------------------------
// Field attribute: #[proptest(default)] / #[proptest(default = EXPR)]
// ---------------------------------------------------------------------------

// A type that does NOT implement Arbitrary — pinning it is what lets the
// derive compile at all. This is the feature's main affordance.
#[derive(Debug, Clone, Default, PartialEq)]
struct Handle(u32);

// The pinned value, named once so the attribute and the assertion agree.
const PINNED_VALUE: u64 = 42;

#[derive(Debug, Clone, PartialEq, Arbitrary)]
struct Partial {
    tested: i32,
    #[proptest(default)]
    tags: Vec<u8>, // always empty
    #[proptest(default = PINNED_VALUE)]
    pinned: u64,
    #[proptest(default)]
    handle: Handle, // not Arbitrary — allowed because it is pinned
}

#[test]
fn pinned_fields_are_constant_and_need_no_arbitrary() {
    let mut rng = Random::new(1);
    let g = Partial::arbitrary();
    let mut saw_varied_tested = false;
    let first = g.generate(&mut rng).value().tested;
    for _ in 0..REACH_DRAWS {
        let p = g.generate(&mut rng).value().clone();
        assert!(p.tags.is_empty(), "default field was generated: {p:?}");
        assert_eq!(p.pinned, PINNED_VALUE, "default = EXPR not honoured: {p:?}");
        assert_eq!(p.handle, Handle(0), "default handle not honoured: {p:?}");
        saw_varied_tested |= p.tested != first;
    }
    assert!(saw_varied_tested, "the non-pinned field should still vary");
}

#[test]
fn pinned_fields_do_not_shrink() {
    // Spec: shrinking minimises the generated field but leaves pinned fields at
    // their fixed values — they are not part of the search space.
    let failure = Property::new()
        .seed(2)
        .check(Partial::arbitrary(), |_p| false)
        .unwrap_err();
    assert_eq!(failure.shrunk.tested, 0, "generated field should minimise");
    assert!(failure.shrunk.tags.is_empty());
    assert_eq!(
        failure.shrunk.pinned, PINNED_VALUE,
        "pinned field must not shrink toward 0"
    );
    assert_eq!(failure.shrunk.handle, Handle(0));
}

const ALL_PINNED_A: u8 = 7;

#[derive(Debug, Clone, PartialEq, Arbitrary)]
struct AllPinned {
    #[proptest(default = ALL_PINNED_A)]
    a: u8,
    #[proptest(default)]
    b: String,
}

#[test]
fn all_fields_pinned_is_a_constant_generator() {
    let mut rng = Random::new(3);
    let v = AllPinned::arbitrary().generate(&mut rng).value().clone();
    assert_eq!(
        v,
        AllPinned {
            a: ALL_PINNED_A,
            b: String::new()
        }
    );
}

// A marker type that is deliberately NOT Arbitrary.
#[derive(Debug, Clone, Default, PartialEq)]
struct NotArb;

#[derive(Debug, Clone, Arbitrary)]
struct Phantom<T> {
    value: u32,
    #[proptest(default)]
    _marker: std::marker::PhantomData<T>,
}

#[test]
fn generic_param_used_only_in_a_pinned_field_needs_no_arbitrary() {
    // Compiles only because the derive does not bound `T: Arbitrary` when `T`
    // appears solely in a pinned field — `NotArb` has no Arbitrary impl.
    let mut rng = Random::new(4);
    let p = <Phantom<NotArb>>::arbitrary()
        .generate(&mut rng)
        .value()
        .clone();
    let _ = p.value;
}

// ---------------------------------------------------------------------------
// Variant attribute: #[proptest(weight = N)]
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Arbitrary)]
enum Biased {
    #[proptest(weight = 9)]
    Common,
    #[proptest(weight = 1)]
    Rare,
}

#[derive(Debug, Clone, PartialEq, Arbitrary)]
enum Gated {
    #[proptest(weight = 0)]
    Off,
    On(u8),
}

#[test]
fn variant_weights_bias_selection() {
    // `Biased` weights Common:Rare = 9:1, so Common should appear 9/10 of the
    // time. The tolerance is the acceptance band for FREQ_DRAWS samples (well
    // outside sampling error, tight enough to catch a mis-wired weight).
    const EXPECTED_COMMON: f64 = 9.0 / 10.0;
    const TOLERANCE: f64 = 0.03;
    let mut rng = Random::new(1);
    let g = Biased::arbitrary();
    let mut common = 0;
    for _ in 0..FREQ_DRAWS {
        if *g.generate(&mut rng).value() == Biased::Common {
            common += 1;
        }
    }
    let frac = common as f64 / FREQ_DRAWS as f64;
    assert!(
        (frac - EXPECTED_COMMON).abs() < TOLERANCE,
        "expected ~0.9 Common, got {frac}"
    );
}

#[derive(Debug, Clone, Arbitrary)]
#[allow(dead_code)]
enum Deep {
    Stop,
    #[proptest(weight = 4)]
    More(Box<Deep>),
}

#[test]
fn variant_weights_apply_to_recursive_enums() {
    // Spec: weighting the recursive variant heavier makes deeper structures
    // (vs. the ~1-long uniform mean), while the size budget still bounds it.
    fn depth(d: &Deep) -> usize {
        match d {
            Deep::Stop => 0,
            Deep::More(inner) => 1 + depth(inner),
        }
    }
    // Well above the ~1.0 uniform mean, and below the ~4 this 1:4 (Stop:More)
    // weighting targets — a loose lower bound that only the weighting satisfies.
    const MIN_MEAN_DEPTH: f64 = 2.0;
    let g = Deep::arbitrary();
    let mut total = 0usize;
    for seed in 0..FREQ_DRAWS as u64 {
        let mut rng = Random::new(seed);
        let d = depth(g.generate(&mut rng).value());
        assert!(
            d <= RECURSION_SIZE_BUDGET,
            "recursive value exceeded budget: {d}"
        );
        total += d;
    }
    let mean = total as f64 / FREQ_DRAWS as f64;
    assert!(
        mean > MIN_MEAN_DEPTH,
        "4:1 recursive weight should give a mean depth > 2, got {mean}"
    );
}

#[test]
fn zero_weight_variant_is_never_generated() {
    let mut rng = Random::new(2);
    let g = Gated::arbitrary();
    for _ in 0..FREQ_DRAWS {
        assert_ne!(
            *g.generate(&mut rng).value(),
            Gated::Off,
            "zero-weight variant was generated"
        );
    }
}

#[test]
fn field_gen_override_on_enum_variant() {
    let mut rng = Random::new(3);
    let g = Tagged::arbitrary();
    let mut saw_bounded = false;
    for _ in 0..REACH_DRAWS {
        if let Tagged::Bounded(x) = g.generate(&mut rng).value() {
            assert!(
                (BOUNDED_LO..=BOUNDED_HI).contains(x),
                "variant override domain violated: {x}"
            );
            saw_bounded = true;
        }
    }
    assert!(saw_bounded, "the bounded variant should be generated");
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
    const COLOR_VARIANTS: usize = 3; // Red, Green, Blue
    let mut rng = Random::new(1);
    let g = Color::arbitrary();
    let mut seen = std::collections::HashSet::new();
    for _ in 0..REACH_DRAWS {
        seen.insert(g.generate(&mut rng).value().clone());
    }
    assert_eq!(
        seen.len(),
        COLOR_VARIANTS,
        "all three variants should appear: {seen:?}"
    );
}

#[test]
fn data_enum_generates_every_variant_shape() {
    let mut rng = Random::new(2);
    let g = Shape::arbitrary();
    let (mut dot, mut circle, mut rect, mut line) = (false, false, false, false);
    for _ in 0..REACH_DRAWS {
        match g.generate(&mut rng).value().clone() {
            Shape::Dot => dot = true,
            Shape::Circle(_) => circle = true,
            Shape::Rect { .. } => rect = true,
            Shape::Line(..) => line = true,
        }
    }
    assert!(
        dot && circle && rect && line,
        "every variant should be produced"
    );
}

#[test]
fn enum_shrinks_within_the_chosen_variant() {
    // Fails whenever a Circle's radius is >= the bug threshold. The failing
    // variant is kept (one_of does not shrink across variants) but its field
    // minimises to the threshold.
    const CIRCLE_BUG_RADIUS: u8 = 50;
    let failure = Property::new()
        .seed(3)
        .check(
            Shape::arbitrary(),
            |s| !matches!(s, Shape::Circle(r) if *r >= CIRCLE_BUG_RADIUS),
        )
        .unwrap_err();
    assert_eq!(*failure.shrunk, Shape::Circle(CIRCLE_BUG_RADIUS));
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
    // Safety cap on the distinct-value walk; the trees here are tiny, so this
    // only guards against an accidental explosion, it is not an expected size.
    const WALK_NODE_CAP: usize = 500_000;
    let g = Small::arbitrary();
    for seed in 0..SWEEP_SEEDS {
        let mut rng = Random::new(seed);
        let root = g.generate(&mut rng);
        walk_edges(&root, WALK_NODE_CAP, &|parent, child| {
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
    for seed in 0..WIDE_SWEEP_SEEDS {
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
    assert_eq!(
        seen.len(),
        minima.len(),
        "not every variant minimum was reached: {seen:?}"
    );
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
    for seed in 0..SWEEP_SEEDS {
        let failure = Property::new()
            .seed(seed)
            .check(HasShape::arbitrary(), |_s| false)
            .unwrap_err();
        assert_eq!(
            failure.shrunk.tag, 0,
            "sibling field did not minimise: {:?}",
            failure.shrunk
        );
        assert!(
            zero_forms.contains(&failure.shrunk.shape),
            "nested enum did not minimise: {:?}",
            failure.shrunk,
        );
    }
}

#[test]
fn generic_enum_reaches_every_variant_and_composes() {
    // Reachability witness: a generic enum generates each of its variants, so
    // the derive builds and selects among all of them (not just the first).
    let mut rng = Random::new(4);
    let g = <Holder<u8>>::arbitrary();
    let (mut empty, mut one, mut two) = (false, false, false);
    for _ in 0..REACH_DRAWS {
        match g.generate(&mut rng).value().clone() {
            Holder::Empty => empty = true,
            Holder::One(_) => one = true,
            Holder::Two(_, _) => two = true,
        }
    }
    assert!(
        empty && one && two,
        "a variant was never generated: {empty}/{one}/{two}"
    );
    // nests through other Arbitrary containers
    let _ = <Holder<Vec<bool>>>::arbitrary().generate(&mut rng);
}

#[test]
fn recursive_enum_constructs_and_terminates() {
    // A self-referential enum: `lazy` keeps `arbitrary()` from recursing while
    // the generator is built, and depth-bounded selection terminates.
    #[derive(Debug, Clone, Arbitrary)]
    #[allow(dead_code)] // fields are generated but not read by this test
    enum List {
        Nil,
        Cons(u8, Box<List>),
    }
    let mut rng = Random::new(5);
    let g = List::arbitrary();
    for _ in 0..REACH_DRAWS {
        let _ = g.generate(&mut rng).value().clone();
    }
}

// --- Recursion: depth-bounded generation + collapse-to-base shrinking -------
//
// `Chain` is recognised as recursive (a field mentions the type), so the macro
// routes it through `recursive`: a non-recursive `End` base case plus a `Link`
// recursive case.

#[derive(Debug, Clone, PartialEq, Arbitrary)]
enum Chain {
    End,
    Link(u8, Box<Chain>),
}

fn chain_len(c: &Chain) -> usize {
    match c {
        Chain::End => 0,
        Chain::Link(_, tail) => 1 + chain_len(tail),
    }
}

fn chain_all_zero(c: &Chain) -> bool {
    match c {
        Chain::End => true,
        Chain::Link(x, tail) => *x == 0 && chain_all_zero(tail),
    }
}

#[test]
fn branch_heavy_recursive_enum_terminates() {
    // Two recursive fields per node: the shared size budget bounds the total
    // number of nodes regardless of branching, so it never diverges.
    #[derive(Debug, Clone, Arbitrary)]
    #[allow(dead_code)]
    enum Tree {
        Leaf(u8),
        Node(Box<Tree>, Box<Tree>),
    }
    fn leaves(t: &Tree) -> usize {
        match t {
            Tree::Leaf(_) => 1,
            Tree::Node(l, r) => leaves(l) + leaves(r),
        }
    }
    let g = Tree::arbitrary();
    for seed in 0..WIDE_SWEEP_SEEDS {
        let mut rng = Random::new(seed);
        let n = leaves(g.generate(&mut rng).value());
        // at most BUDGET internal Node choices => at most BUDGET + 1 leaves
        assert!(n <= RECURSION_SIZE_BUDGET + 1, "tree too large: {n} leaves");
    }
}

#[test]
fn recursive_generation_is_size_bounded() {
    // Spec: ∀ seed, generation terminates and produces at most
    // RECURSION_SIZE_BUDGET recursive nodes — so a self-referential type never
    // diverges or overflows the stack.
    let g = Chain::arbitrary();
    let mut saw_recursion = false;
    for seed in 0..WIDE_SWEEP_SEEDS {
        let mut rng = Random::new(seed);
        let len = chain_len(g.generate(&mut rng).value());
        assert!(
            len <= RECURSION_SIZE_BUDGET,
            "generated chain too long: {len}"
        );
        saw_recursion |= len > 0;
    }
    assert!(saw_recursion, "recursive variant was never generated");
}

#[test]
fn recursive_enum_collapses_to_the_shortest_counterexample() {
    // Spec: a property failing on any non-base value minimises to the smallest
    // recursive value — the base case is offered as the first shrink, so the
    // structure collapses toward it instead of only shrinking its fields.
    for seed in 0..SWEEP_SEEDS {
        let failure = Property::new()
            .seed(seed)
            .check(Chain::arbitrary(), |c| matches!(c, Chain::End))
            .unwrap_err();
        assert_eq!(
            *failure.shrunk,
            Chain::Link(0, Box::new(Chain::End)),
            "did not collapse to the minimal link (seed {seed})",
        );
    }
}

#[test]
fn recursive_enum_minimises_length_and_values() {
    // Spec: when the minimal counterexample has length 2, shrinking drives both
    // the structure (down to exactly two links) and every field (to zero).
    for seed in 0..SWEEP_SEEDS {
        let failure = Property::new()
            .seed(seed)
            .check(Chain::arbitrary(), |c| chain_len(c) < 2)
            .unwrap_err();
        assert_eq!(
            chain_len(&failure.shrunk),
            2,
            "length not minimal (seed {seed}): {:?}",
            failure.shrunk
        );
        assert!(
            chain_all_zero(&failure.shrunk),
            "fields not minimal (seed {seed}): {:?}",
            failure.shrunk
        );
    }
}
