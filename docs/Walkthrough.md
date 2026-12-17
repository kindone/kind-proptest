# Creating Your First Property Test: A Step-by-Step Walkthrough

This guide builds up a property test feature by feature. Each step is a complete
`#[test]` you can paste into a test module.

## Imports

These docs use the namespaced style — generators via the `gen` namespace, the
driver API at the crate root:

```rust
use kind_proptest::{gen, gen::Gen, for_all, property, matrix, product, Property};
```

`gen::Gen` makes the `.map`/`.filter`/`.flat_map` methods callable. Add
`Arbitrary`, `stateful`/`Action`, or `concurrent`/`CcAction` as a step needs
them. (A flat `use kind_proptest::prelude::*;` is available too; see
[Getting Started](GettingStarted.md#imports).)

## Step 1: Your first property test

A property is a predicate that should hold for *every* input. `for_all` feeds it
generated inputs.

```rust
#[test]
fn doubling_is_even() {
    for_all(gen::integral::<i32>(), |n| n.wrapping_mul(2) % 2 == 0);
}
```

`for_all(gen, prop)` draws 200 values from `gen`, calls `prop` on each, and
passes if none fail. The closure takes `&T` (here `&i32`).

## Step 2: Assertions instead of `bool`

A predicate may return `()` and use the standard assertion macros. A panic is
caught and its message appears in the report.

```rust
#[test]
fn doubling_is_even_asserted() {
    for_all(gen::integral::<i32>(), |n| {
        assert_eq!(n.wrapping_mul(2) % 2, 0, "double of {n} should be even");
    });
}
```

Predicates may also return `Result<(), E>`; an `Err` is a failure.

## Step 3: Choosing a generator

Swap in any [generator](Generators.md) to shape the input domain.

```rust
#[test]
fn dice_stay_in_range() {
    for_all(gen::int_range(1u32, 6), |d| (1..=6).contains(d));
}
```

Or transform one with a [combinator](Combinators.md):

```rust
#[test]
fn even_numbers_are_even() {
    let even = gen::int_range(0i32, 1_000).filter(|n| n % 2 == 0);
    for_all(even, |n| n % 2 == 0);
}
```

## Step 4: Testing a real function (round-trip)

The classic property: encoding then decoding returns the original.

```rust
fn encode(s: &str) -> String { s.chars().rev().collect() }
fn decode(s: &str) -> String { s.chars().rev().collect() }

#[test]
fn encode_decode_round_trips() {
    for_all(gen::ascii_string(0, 64), |s| decode(&encode(s)) == *s);
}
```

## Step 5: Multiple parameters

Use a `gen::tuple` (or `gen::zip`) generator; the closure destructures the tuple.

```rust
#[test]
fn addition_is_commutative() {
    for_all(gen::tuple((gen::integral::<i32>(), gen::integral::<i32>())), |&(a, b)| {
        a.wrapping_add(b) == b.wrapping_add(a)
    });
}
```

## Step 6: More control with `Property`

`for_all` uses defaults. For a fixed seed, more runs, or a shrink budget, build a
`Property`:

```rust
#[test]
fn reverse_round_trips_configured() {
    Property::new()
        .runs(1000)
        .seed(12345)
        .run(gen::ascii_string(0, 64), |s| decode(&encode(s)) == *s);
}
```

Use `.check(...)` instead of `.run(...)` to get a `Result` back rather than a
panic — handy for asserting that a bug *is* found. See
[Property API](PropertyAPI.md).

## Step 7: Pinning specific cases

When specific values must always hold — spec examples, boundaries, past bugs —
pin them with `matrix!` (a Cartesian product) or `example` (one case), reusing
the same predicate you give `for_all`:

```rust
#[test]
fn addition_commutes_everywhere() {
    let commutes = |&(a, b): &(i32, i32)| a.wrapping_add(b) == b.wrapping_add(a);

    // fixed guarantees: the overflow corners random sampling rarely hits
    matrix!(Property::new(), &commutes, [0, i32::MIN, i32::MAX], [0, 1, -1]);

    // open exploration, same predicate
    Property::new().run(gen::tuple((gen::integral::<i32>(), gen::integral::<i32>())), &commutes);
}
```

This replaces the anti-pattern of pinning a seed to "capture" an interesting
case: the case is named directly, and exploration stays free.

Often the guarantees and the exploration read better as **one chain** on a
predicate bound with `property(..)`. Build the grid with `product!` and hand it
to `.examples`, then follow with `.for_all`:

```rust
#[test]
fn addition_commutes_everywhere() {
    property(|&(a, b): &(i32, i32)| a.wrapping_add(b) == b.wrapping_add(a))
        .examples(product!([0, i32::MIN, i32::MAX], [0, 1, -1]))   // fixed corners
        .for_all(gen::tuple((gen::integral(), gen::integral())));  // then explore
}
```

Use `.example(v)` for a single named witness and `.examples(..)` / `product!`
for a table or grid — don't wrap one case as `.examples([v])`. The two styles
are equivalent; the [Property API](PropertyAPI.md#propertypred) covers both.

## Step 8: Handling failures and shrinking

When a property fails, the runner shrinks the input to a minimal counterexample
and prints a reproducing seed:

```text
property failed (seed 42, run 7, 19 shrink steps)
  original: [94, 3, 220, 17, 41]
  shrunk:   [10]
  reason:   property returned false
  reproduce with KIND_PROPTEST_SEED=42
```

Re-run with that seed to replay:

```shell
KIND_PROPTEST_SEED=42 cargo test my_test
```

To inspect the counterexample programmatically, use `.check`:

```rust
#[test]
fn finds_the_boundary() {
    let failure = Property::new()
        .seed(1)
        .check(gen::integral::<i32>(), |x| *x < 100)
        .unwrap_err();
    assert_eq!(*failure.shrunk, 100);
}
```

## Step 9: Complex data structures

Derive `Arbitrary` for your own types and they generate and shrink field by
field (`use kind_proptest::Arbitrary;`):

```rust
#[derive(Debug, Clone, Arbitrary)]
struct Rect { w: u8, h: u8, label: String }

#[test]
fn rect_label_is_bounded() {
    for_all(Rect::arbitrary(), |r| r.label.chars().count() <= 16);
}
```

Enums (including recursive ones) work too — see [`Arbitrary`](Arbitrary.md).

## Step 10: Custom generators for a field

Override any field's generator with `#[proptest(gen = ...)]`, or pin a
not-under-test field with `#[proptest(default)]`:

```rust
#[derive(Debug, Clone, Arbitrary)]
struct Percent {
    #[proptest(gen = gen::int_range(0u8, 100))]
    value: u8,
    #[proptest(default)]
    scratch: Vec<u8>,          // always empty, never generated or shrunk
}
```

&nbsp;

## Common patterns

| Pattern | Shape |
|---------|-------|
| **Round-trip** | `decode(encode(x)) == x` |
| **Invariant** | an operation preserves some property (`len`, sortedness, a sum) |
| **Idempotency** | `f(f(x)) == f(x)` (e.g. normalizing, sorting) |
| **Commutativity / associativity** | `f(a, b) == f(b, a)`, `f(f(a, b), c) == f(a, f(b, c))` |
| **Model comparison** | the SUT matches a simpler reference implementation |

```rust
// idempotency: sorting twice is sorting once
for_all(gen::vec_of(gen::integral::<i32>(), 0, 32), |v| {
    let mut once = v.clone();  once.sort();
    let mut twice = once.clone(); twice.sort();
    once == twice
});
```

## Troubleshooting

| Problem | Fix |
|---------|-----|
| "the trait `Arbitrary` is not implemented" | derive `Arbitrary` for the type, or pass an explicit generator. |
| "no method named `map`/`filter`/`flat_map`" | bring the generator trait into scope with `use kind_proptest::gen::Gen;`. |
| Test runs too slowly | lower `.runs(...)`, shrink the generator's size bounds, or move expensive cases to a separate test. |
| Too many inputs rejected by `.filter` | generate valid values directly instead of filtering. |
| Need specific values covered | add them with [`example` / `examples` / `product!`](PropertyAPI.md#example-based-runners), or chain them on [`property(..)`](PropertyAPI.md#propertypred). |
| Counterexample looks non-minimal | ensure the type has a faithful [`Debug`](Printing.md); raise `max_shrink_steps` if the report says it stopped at budget. |

## Next steps

- [Property API Reference](PropertyAPI.md)
- [Generators](Generators.md) and [Combinators](Combinators.md)
- [`Arbitrary` and derive](Arbitrary.md)
- [Stateful](StatefulTesting.md) and [Concurrency](ConcurrencyTesting.md) testing
