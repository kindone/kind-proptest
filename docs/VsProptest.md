# kind-proptest vs. proptest

[`proptest`](https://crates.io/crates/proptest) is the best-known property-based
testing crate for Rust, and it is excellent. kind-proptest is not trying to be a
faster `proptest` — it makes a different bet about **what a property is** and
**how you write one**. This page explains that bet: the *affordance* (the shape
of the API you actually type) and the *philosophy* behind it. Where the two
genuinely differ, we say so plainly; neither is "correct."

If you have never used either, start with [Getting Started](GettingStarted.md)
instead — this page assumes you know roughly what a property test is.

## The one difference everything follows from

In kind-proptest, **a property is an ordinary closure — a first-class value.**
In proptest, the primary affordance is a **macro DSL** that rewrites a
test-shaped function for you.

```rust
// kind-proptest: the property is a value you pass to a runner
use kind_proptest::{gen, for_all};

for_all(gen::int_range(0i32, 1000), |n| n + 1 > *n);
```

```rust
// proptest: the property is the body of a macro-generated #[test] fn
proptest! {
    #[test]
    fn increment_grows(n in 0..1000i32) {
        prop_assert!(n + 1 > n);
    }
}
```

Both run the property against many generated inputs with shrinking. But almost
every other difference below is a *consequence* of "value" vs "macro body."

| | kind-proptest | proptest |
|---|---|---|
| A property is | a closure (a value) | a macro-generated `#[test]` body |
| Compose / reuse it | pass it to many runners | welded into one test fn |
| Multiple inputs | one generator, tupled (`gen::tuple`) | each binding `name in strategy` |
| Assertions | plain `assert!` / `bool` / `Result` | `prop_assert!` (returns `Err`) |
| A failing case | panic, caught by the runner | `Err(TestCaseError)`, returned |
| Reject an input | `.filter` on the generator | `prop_assume!` in the body |
| Reproduce a failure | printed seed + promote to `example`/`matrix!` | `proptest-regressions/` file, auto-replayed |
| Tooling | plain Rust: full inference, normal errors | weaker inside the macro expansion |

## Affordance 1 — the property is composable

Because the property is a value, one predicate can be handed to *several*
runners. kind-proptest leans on this hard: the house idiom is to pin fixed,
must-pass cases **and** explore randomly, with a single predicate shared by both
(see the [Property API](PropertyAPI.md)).

```rust
use kind_proptest::{gen, property, product};

property(|&(a, b): &(i32, i32)| a.wrapping_add(b) == b.wrapping_add(a))
    .examples(product!([0, i32::MIN, i32::MAX], [0, 1, -1]))   // fixed corners, exhaustively
    .for_all(gen::tuple((gen::integral::<i32>(), gen::integral::<i32>()))); // then explore
```

proptest's macro body cannot be reused this way — it is structurally one test
function. To get a fixed-case sweep *and* random exploration you duplicate the
assertion logic. This composability is the main thing kind-proptest buys with
the "value" choice, and it is why the fixed-plus-exploration idiom is central
here rather than an afterthought.

## Affordance 2 — argument order and the ∀ reading

kind-proptest puts the generator first and the closure last
(`for_all(gen, |x| …)`), following Rust's closure-last convention and the
universal quantifier it is named for: *∀ x ∈ S. P(x)* introduces the domain
before the predicate. proptest's macro reads the same way — `name in strategy`
then the body — just expressed as a DSL rather than a function call. (The C++
ancestor, cppproptest, puts the callable first, but only because a C++ variadic
pack must come last; it is an affordance artifact, not a reasoned choice.)

## Affordance 3 — assertions and failure

kind-proptest treats a failure as a **panic to catch**. You assert with ordinary
`assert!` / `assert_eq!`, or end the body in a `bool`, or return a
`Result<(), E>` — all three are accepted, and a panic from anywhere (including
the code under test) is caught and shrunk. There is no bespoke assertion
vocabulary to learn.

proptest treats a failure as a **value to return**: `prop_assert!` expands to
`return Err(TestCaseError::fail(..))` rather than panicking (though panics are
also caught). That buys richer per-assert messages without unwinding, at the
cost of a macro-specific assertion API (`prop_assert!`, `prop_assert_eq!`).

A related split is **rejection**. proptest has a first-class `prop_assume!(cond)`
that *discards* an input and retries (too many rejects → an error). kind-proptest
has no body-level assume: preconditions belong on the **generator** via
`.filter`, so an input that cannot satisfy the precondition is never generated
and never wastes a run.

```rust
use kind_proptest::{gen, gen::Gen, for_all};

// precondition as a generator filter: a zero divisor is never generated,
// so the division in the property is always well-defined.
for_all(gen::integral::<i32>().filter(|d| *d != 0), |d| {
    let q = 100i32.wrapping_div(*d);
    q.wrapping_mul(*d).abs() <= 100
});
```

## Affordance 4 — reproducing a failure

proptest persists a minimal failing case to a `proptest-regressions/*.txt` file
and replays it automatically on the next run — a cache that lives beside your
code. kind-proptest deliberately keeps **no** side file: it prints a seed
(`KIND_PROPTEST_SEED=…`) to reproduce, and expects you to *promote* an
interesting counterexample into a permanent, reviewed
[`example` / `matrix!`](PropertyAPI.md) case. Regressions become ordinary code
you can read in the diff, not an opaque artifact.

## The bridge — attribute sugar on a value core

Preferring values does not mean giving up proptest's inline ergonomics.
kind-proptest offers `#[for_all]` and `#[matrix_of]` attribute macros that read
much like `proptest! { … }` — bindings in the attribute, the body is the
property — but they expand to the *same* closure-based runners, so you keep plain
`assert!` and the first-class core underneath:

```rust
use kind_proptest::prelude::*;

#[for_all(x in int_range(0i32, 1000), y in integral::<i32>())]
fn add_commutes() {
    assert_eq!(x.wrapping_add(y), y.wrapping_add(x));   // random exploration
}

#[matrix_of(a in [0i64, i64::MIN, i64::MAX], b in [0i64, 1, -1, i64::MAX])]
fn add_commutes_on_corners() {
    assert_eq!(a.wrapping_add(b), b.wrapping_add(a));   // exhaustive over the grid
}
```

So the sugar is additive: proptest makes the DSL the foundation; kind-proptest
makes closures the foundation and the DSL an optional layer on top.

## Philosophy, in one line each

* **proptest** optimizes for *immediate familiarity*: a property looks like a
  normal `#[test]` function, strategies read inline, and a regressions file
  remembers failures for you. The trade is that the property is not a value you
  can pass around, and you work inside a macro.

* **kind-proptest** optimizes for *composability and transparency*: a property
  is plain Rust you can reuse across random, fixed, and table-driven runners,
  with full tooling and no DSL — and regressions are code you promote and
  review. The trade is a little more ceremony for a single one-off test (which
  the `#[for_all]` / `#[matrix_of]` attributes recover when you want it).

Neither is strictly better. Reach for proptest when you want the most
conventional, batteries-included single-test experience in the Rust ecosystem;
reach for kind-proptest when you want properties as composable values and the
fixed-plus-exploration idiom as a first-class habit.
