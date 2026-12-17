# Property API Reference

> **New to property-based testing?** Start with the [Walkthrough](Walkthrough.md).
> This page is the complete runner reference.

All snippets assume the namespaced import:

```rust
use kind_proptest::{gen, gen::Gen, for_all, property, matrix, product, Property};
```

Generators come from the [`gen`](Generators.md) namespace; the runner API
(`for_all`, `property`, `Property`, `matrix!`, `product!`) lives at the crate
root.

## Overview

A property is an invariant that should hold for every input in a domain. You
describe the domain with a [generator](Generators.md) and the invariant with a
predicate; the runner feeds the predicate many inputs and, on failure, shrinks
the input to a small counterexample.

The runner has three ways to supply inputs to one predicate:

```text
             random inputs          -> run / check / for_all
  predicate  specific input         -> example / check_example
             Cartesian product      -> matrix! (+ examples / check_examples)
```

There are two styles for driving a predicate, and they share the same three
input sources:

- **Property-first** — build a [`Property`](#property), then call a runner with
  the predicate as an argument: `Property::new().run(gen, pred)`. Good when the
  predicate is a one-off closure.
- **Predicate-first** — bind the predicate once with [`property(pred)`](#propertypred)
  and chain runners on it: `property(pred).example(..).for_all(gen)`. Good when
  **one** predicate should carry both fixed guarantees and open exploration;
  pair it with [`product!`](#product) for an exhaustive grid of corners.

## Quick reference

### Free functions and macros

| Item | Description |
|------|-------------|
| [`for_all(gen, prop)`](#for_allgen-prop) | Build a default `Property` and run it immediately; panics on failure. |
| [`property(pred)`](#propertypred) | Bind a predicate into a chainable [`BoundProperty`](#boundproperty) builder. |
| [`product!(lists…)`](#product) | Expand per-component lists into a `Vec` of their Cartesian product. |

### Attribute macros

Sugar that turns a function into a `#[test]` running the body as a property;
see [Attribute macros](#attribute-macros-1).

| Attribute | Expands to | Inputs |
|-----------|------------|--------|
| [`#[for_all(name in gen, …)]`](#attribute-macros-1) | `for_all(tuple((…)), closure)` | random |
| [`#[matrix_of(name in [list], …)]`](#attribute-macros-1) | `Property::new().examples(product!(…), closure)` | Cartesian product of fixed lists |

### `Property` constructor and config

| Method | Description | Default |
|--------|-------------|---------|
| [`Property::new()`](#propertynew) | A property with default configuration. | — |
| [`.seed(u64)`](#propertyseedseed) | Fix the seed for reproducibility. | clock / `KIND_PROPTEST_SEED` |
| [`.runs(usize)`](#propertyrunsn) | Number of generated inputs. | `KIND_PROPTEST_RUNS` / `DEFAULT_RUNS` = 200 |
| [`.max_shrink_steps(usize)`](#propertymax_shrink_stepsn) | Ceiling on shrink candidates tried. | `DEFAULT_MAX_SHRINK_STEPS` = 100_000 |

### Runners

| Method | Inputs | On failure | Returns |
|--------|--------|------------|---------|
| [`.run(gen, prop)`](#propertyrungen-prop) | random | panics with a report | `()` |
| [`.check(gen, prop)`](#propertycheckgen-prop) | random | returns the shrunk failure | `Result<(), PropertyFailure<T>>` |
| [`.example(value, prop)`](#propertyexamplevalue-prop) | one explicit value | panics | `()` |
| [`.check_example(value, prop)`](#propertycheck_examplevalue-prop) | one explicit value | returns the failure | `Result<(), PropertyFailure<T>>` |
| [`.examples(iter, prop)`](#propertyexamplesvalues-prop) | a table of values | panics at first failing case | `()` |
| [`.check_examples(iter, prop)`](#propertycheck_examplesvalues-prop) | a table of values | returns the first failure | `Result<(), PropertyFailure<T>>` |
| [`matrix!(prop, pred, lists…)`](#matrix) | Cartesian product | panics at first failing corner | `()` |

### `BoundProperty` (predicate-first) builder

`property(pred)` returns this; every method returns `Self`, so runners stack.

| Method | Inputs | On failure |
|--------|--------|------------|
| [`.for_all(gen)`](#boundproperty) | random | panics with a report |
| [`.example(value)`](#boundproperty) | one explicit value | panics |
| [`.examples(iter)`](#boundproperty) | a table of values (pair with [`product!`](#product)) | panics at first failing case |
| `.seed(u64)` / `.runs(usize)` / `.max_shrink_steps(usize)` | config, applied to every later runner | — |

### Predicate return types

A predicate may return any type implementing `PropertyResult`:

| Return | Fails when |
|--------|-----------|
| `()` | the body panics (e.g. a failed `assert!`) |
| `bool` | it returns `false` |
| `Result<(), E>` where `E: Debug` | it returns `Err(e)` |

&nbsp;

---

## Functions

### `for_all(gen, prop)`

Shorthand for `Property::new().run(gen, prop)`: build a property with default
configuration and run it immediately. Panics (fails the test) on the shrunk
counterexample.

```rust
for_all(gen::integral::<i32>(), |x| x.wrapping_mul(2) % 2 == 0);
```

To configure runs, seed, or shrink budget, construct a `Property` explicitly and
call [`.run`](#propertyrungen-prop).

&nbsp;

---

## `Property`

`Property` holds the run configuration. It is cheap to construct and the config
methods consume and return `self`, so they chain.

### `Property::new()`

A property with default configuration (`runs` = 200, no fixed seed,
`max_shrink_steps` = 100_000).

### `Property::seed(seed)`

Fixes the seed for reproducibility.

```rust
Property::new().seed(12345).run(gen::integral::<i32>(), |x| *x == *x);
```

If no seed is set, the runner reads `KIND_PROPTEST_SEED` from the environment,
and otherwise uses the wall clock. Every failure report prints the resolved
seed and a `reproduce with KIND_PROPTEST_SEED=<n>` line.

> Prefer fixing a seed only to replay a known regression or to test
> seed-dependent behaviour. For capturing a specific input as a guarantee, use
> [`example`](#propertyexamplevalue-prop) / [`matrix!`](#matrix) instead — the
> value is named directly and the property stays free to explore.

### `Property::runs(n)`

Number of generated inputs to check. If left unset, the runner reads
`KIND_PROPTEST_RUNS` from the environment; otherwise the exported constant
`DEFAULT_RUNS` (= 200) applies. A pinned `.runs(n)` wins over the env var — the
same precedence as [`seed`](#propertyseedseed).

```sh
KIND_PROPTEST_RUNS=5000 cargo test   # deeper nightly run
KIND_PROPTEST_RUNS=20   cargo test   # fast PR smoke run
```

### `Property::max_shrink_steps(n)`

Ceiling on how many shrink candidates are tried before the runner reports the
simplest counterexample found so far. The exported constant
`DEFAULT_MAX_SHRINK_STEPS` (= 100_000) is the default. When shrinking stops at
this budget with untried candidates remaining, the failure's
`shrink_stopped_at_budget` flag is set and the report says so.

&nbsp;

---

## Random runners

### `Property::run(gen, prop)`

Generates `runs` inputs from `gen`, checks `prop` on each, and on the first
failure shrinks the input and **panics** with a readable report.

```rust
Property::new()
    .runs(1000)
    .seed(7)
    .run(gen::vec_of(gen::integral::<i32>(), 0, 16), |v| v.len() <= 16);
```

### `Property::check(gen, prop)`

Like `run`, but returns the failure instead of panicking — useful for asserting
*that* a bug is found and inspecting the counterexample.

```rust
let failure = Property::new()
    .seed(1)
    .check(gen::integral::<i32>(), |x| *x < 100)
    .unwrap_err();
assert_eq!(*failure.shrunk, 100);   // shrinks to exactly the boundary
```

The returned [`PropertyFailure<T>`](#propertyfailure) carries the original and
shrunk values, the seed, the run index, the shrink-step count, and the failure
message.

&nbsp;

---

## Example-based runners

Example-based runners feed **explicit** values to the predicate: no generation,
no shrinking (you already chose the value). Use them for spec examples,
boundaries, and reproduced regressions, paired with `run`/`for_all` so one
predicate gets both fixed guarantees and open exploration.

### `Property::example(value, prop)`

Checks `prop` against one explicit `value`; panics on failure.

```rust
let reverses = |s: &String| reverse(&reverse(s)) == *s;
Property::new().example(String::new(), reverses);        // ""
Property::new().example("hello world".to_string(), reverses);
```

### `Property::check_example(value, prop)`

The `Result`-returning form of `example`.

```rust
let failure = Property::new()
    .check_example(7i32, |&x| x != 7)
    .unwrap_err();
assert!(!failure.generated);          // flagged as an explicit example
assert_eq!(failure.shrink_steps, 0);  // examples are not shrunk
assert_eq!(*failure.shrunk, 7);       // the exact value you supplied
```

An example failure is reported without a seed or shrink info:

```text
property failed on example
  value:  7
  reason: property returned false
```

### `Property::examples(values, prop)`

Checks `prop` against each value in an iterator, in order, stopping at the first
that fails; panics on that failure. The table-driven form.

```rust
let table = [(0i64, 0i64), (1, -1), (i64::MAX, i64::MIN)];
Property::new().examples(table, |&(a, b)| a.wrapping_add(b) == b.wrapping_add(a));
```

### `Property::check_examples(values, prop)`

The `Result`-returning form of `examples`. Returns the first failing case.

```rust
let result = Property::new().check_examples([1, 2, 3, 4], |&x| x < 3);
assert!(result.is_err());
assert_eq!(*result.unwrap_err().shrunk, 3);   // stopped at the first failure
```

### `matrix!` { #matrix }

Runs a predicate against every case in the **Cartesian product** of per-component
value lists, panicking at the first failing corner. The first argument is a
`Property`, the second the predicate, and the rest are value lists (arrays, or
anything iterable by value whose items are `Clone`).

A one-list matrix passes each value directly; an N-list matrix (N ≥ 2) passes an
N-tuple — exactly the shape a [`gen::tuple`](Generators.md#tuples-and-zip)
generator produces.

```rust
let commutes = |&(a, b): &(i32, i32)| a.wrapping_add(b) == b.wrapping_add(a);

// 3 × 3 = 9 cases; panics on the first that fails
matrix!(Property::new(), &commutes, [0, i32::MIN, i32::MAX], [0, i32::MIN, i32::MAX]);
```

`matrix!` supports up to 8 dimensions. For a single dimension or a precomputed
list of cases, use [`examples`](#propertyexamplesvalues-prop) instead.

Under the hood `matrix!` is just sugar for `.examples(product!(lists…))` — see
[`product!`](#product) if you want the grid as a plain value you can reuse,
inspect, or drop into a [predicate-first chain](#propertypred).

&nbsp;

---

## `product!` { #product }

Expands two or more per-component value lists into a `Vec` of their **Cartesian
product**, with the first list varying slowest — the same visiting order as
[`matrix!`](#matrix). Because it is an ordinary *expression*, it slots directly
into a method call argument, which is what lets a predicate-first chain stay
exhaustive without variadic generics.

```rust
// Two dimensions -> a Vec of 2-tuples.
let grid = product!([0, i32::MIN, i32::MAX], [0, 1, -1]);
// => vec![(0,0), (0,1), (0,-1), (i32::MIN,0), …, (i32::MAX,-1)]

// A single dimension yields the elements themselves, not 1-tuples.
let scalars = product!([10, 20, 30]);   // => vec![10, 20, 30]
```

It borrows each list and clones the elements it selects, so the source lists are
left intact and non-`Copy` values (e.g. `String`, `Vec`) work. `product!`
supports up to 8 dimensions.

The N-list form (N ≥ 2) produces N-tuples — exactly the shape a
[`gen::tuple`](Generators.md#tuples-and-zip) generator produces — so the same
predicate reads a `product!` grid and a `for_all` generator identically:

```rust
property(|&(a, b): &(i32, i32)| a.wrapping_add(b) == b.wrapping_add(a))
    .examples(product!([0, i32::MIN, i32::MAX], [0, 1, -1]))   // fixed corners
    .for_all(gen::tuple((gen::integral(), gen::integral())));  // then explore
```

&nbsp;

---

## `property(pred)` { #propertypred }

Binds a predicate once and returns a [`BoundProperty`](#boundproperty) whose
runners chain, so a **single** predicate carries both fixed guarantees and open
exploration. This mirrors the predicate-first stacking of cppproptest's
`property(pred).forAll().matrix()...`.

```rust
property(|&(a, b): &(i64, i64)| a.wrapping_add(b) == b.wrapping_add(a))
    .example((2, 3))                                           // one witness
    .examples(product!([0, i64::MIN, i64::MAX], [0, 1, -1]))   // a grid
    .for_all(gen::tuple((gen::integral(), gen::integral())));  // exploration
```

### `BoundProperty` { #boundproperty }

The builder returned by [`property`](#propertypred). Each runner infers its input
type from its **own** argument (the generator's value or the example value), so
no turbofish is needed, and each returns `Self` for further chaining.

| Method | Equivalent property-first call |
|--------|-------------------------------|
| `.for_all(gen)` | [`.run(gen, pred)`](#propertyrungen-prop) |
| `.example(value)` | [`.example(value, pred)`](#propertyexamplevalue-prop) |
| `.examples(iter)` | [`.examples(iter, pred)`](#propertyexamplesvalues-prop) |
| `.seed(n)` / `.runs(n)` / `.max_shrink_steps(n)` | the matching [`Property`](#property) setter |

All runners **panic** on failure (there are no `check_*` forms on the builder —
reach for [`Property::check`](#propertycheckgen-prop) and friends when you want a
`Result` back). Config setters apply to every runner that follows them:

```rust
property(|s: &String| reverse(&reverse(s)) == *s)
    .runs(500)
    .seed(12345)
    .for_all(gen::ascii_string(0, 64));
```

> **Singular vs. plural.** Use `.example(v)` for a hand-picked witness (it reports
> "property failed on example" with that exact value); use `.examples(..)` /
> `product!` for a table or grid. Don't wrap a single case as
> `.examples([v])` — `.example(v)` says what you mean.

&nbsp;

---

## Attribute macros { #attribute-macros-1 }

`#[for_all]` and `#[matrix_of]` are proptest-style sugar over the functional
runners. Put the inputs in the attribute as `name in <generator-or-list>`
bindings, leave the function's parameter list **empty**, and the names are
injected into the body as owned, by-value locals. The macro rewrites the function
into a `#[test]`, so the annotated function *is* the test.

```rust
use kind_proptest::prelude::*;

#[for_all(x in int_range(0i64, 1000), y in integral::<i64>())]
fn add_commutes() {
    assert_eq!(x.wrapping_add(y), y.wrapping_add(x));   // random exploration
}

#[matrix_of(a in [0i64, i64::MIN, i64::MAX], b in [0i64, 1, -1, i64::MAX])]
fn add_commutes_on_corners() {
    assert_eq!(a.wrapping_add(b), b.wrapping_add(a));   // exhaustive over the grid
}
```

| Attribute | Expands to | Runner |
|-----------|------------|--------|
| `#[for_all(x in g, y in h)]` | `for_all(gen::tuple((g, h)), \|v\| …)` | random, shrinks |
| `#[matrix_of(x in [..], y in [..])]` | `Property::new().examples(product!([..], [..]), \|v\| …)` | Cartesian product, no shrinking |

A single binding skips the `tuple`/`product!` wrapping. The body may end in `()`,
a `bool`, or a `Result<(), E>`, and may assert with ordinary `assert!` — a panic
is caught and (for `#[for_all]`) shrunk, exactly as with the functional runners.
Component types must be `Clone` (generated values generally are). Other
attributes pass through, so `#[should_panic]`, `#[ignore]`, and doc comments work
on the annotated function.

> **Why `#[matrix_of]` and not `#[matrix]`?** An attribute macro shares the
> *macro namespace* with the existing [`matrix!`](#matrix) bang macro, so
> `#[matrix]` would collide with it. The attribute keeps the `matrix` root and
> appends `_of` (read "the matrix *of* these axes"). `#[for_all]` needs no suffix:
> its namesake [`for_all`](#for_allgen-prop) is a *function* (value namespace), so
> the macro slot was free. The rule: an attribute reuses its functional name, and
> appends `_of` only when that name is already a bang macro.

&nbsp;

---

## `PropertyFailure<T>` { #propertyfailure }

Returned by `check`, `check_example`, and `check_examples`. Public fields:

| Field | Meaning |
|-------|---------|
| `seed: u64` | Resolved seed for the failing run (`0` for examples). |
| `run: usize` | Zero-based index of the generated case that failed (`0` for examples). |
| `original: Rc<T>` | The value as first generated (equals `shrunk` for examples). |
| `shrunk: Rc<T>` | The simplest failing value found. |
| `shrink_steps: usize` | Candidates tried while shrinking (`0` for examples). |
| `shrink_stopped_at_budget: bool` | True if shrinking hit `max_shrink_steps` with work left. |
| `message: String` | Why the predicate failed (panic message, `false`, or `Err`). |
| `generated: bool` | `false` when the value came from `example`/`matrix!`. |

`PropertyFailure<T>` implements `Display` (the report you see on a panic) and
`Debug`.

&nbsp;

---

## Assertions

`kind-proptest` does not ship assertion macros. Use Rust's standard
`assert!`, `assert_eq!`, and `assert_ne!` inside a `()`-returning predicate, or
return `bool` / `Result`. A panic from any source (including arithmetic overflow
in debug builds) is caught and reported as a failure, so the predicate body is
free to use ordinary Rust.

```rust
for_all(gen::tuple((gen::integral::<i32>(), gen::integral::<i32>())), |&(a, b)| {
    assert_eq!(a.wrapping_add(b), b.wrapping_add(a), "addition should commute");
});
```

&nbsp;

---

## Usage examples

### Basic property test

```rust
#[test]
fn addition_is_commutative() {
    for_all(gen::tuple((gen::integral::<i32>(), gen::integral::<i32>())), |&(a, b)| {
        a.wrapping_add(b) == b.wrapping_add(a)
    });
}
```

### Custom generators and configuration

```rust
#[test]
fn reverse_round_trips() {
    Property::new()
        .runs(500)
        .seed(12345)
        .run(gen::ascii_string(0, 64), |s| reverse(&reverse(s)) == *s);
}
```

### Asserting a bug is found and minimal

```rust
#[test]
fn sum_boundary_shrinks_small() {
    let failure = Property::new()
        .seed(4)
        .check(gen::vec_of(gen::int_range(0i32, 100), 0, 40), |v| v.iter().sum::<i32>() < 150)
        .unwrap_err();
    assert_eq!(failure.shrunk.iter().sum::<i32>(), 150);
}
```

### Boundary cases with `matrix!`

```rust
#[test]
fn addition_commutes_on_boundaries() {
    matrix!(
        Property::new(),
        |&(a, b): &(i32, i32)| a.wrapping_add(b) == b.wrapping_add(a),
        [i32::MIN, 0, i32::MAX],
        [i32::MIN, 0, i32::MAX]
    );
}
```

### Guarantees and exploration in one chain

```rust
#[test]
fn addition_commutes() {
    property(|&(a, b): &(i64, i64)| a.wrapping_add(b) == b.wrapping_add(a))
        .examples(product!([0, i64::MIN, i64::MAX], [0, 1, -1]))   // exhaustive corners
        .for_all(gen::tuple((gen::integral(), gen::integral())));  // random search
}
```

&nbsp;

---

## Related topics

- [Walkthrough](Walkthrough.md)
- [Generators](Generators.md)
- [`Arbitrary` and derive](Arbitrary.md)
- [Combinators](Combinators.md)
- [Shrinking](Shrinking.md)
- [Stateful testing](StatefulTesting.md)
- [Concurrency testing](ConcurrencyTesting.md)
