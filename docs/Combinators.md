# Generator Combinators

A combinator builds a new generator from existing ones. Between the
[built-in generators](Generators.md) and the combinators here you can describe
almost any input domain without writing a generator from scratch.

```rust
use kind_proptest::{gen, gen::Gen, for_all};
```

`gen::Gen` must be in scope for the method-style combinators (`.map`, `.filter`,
`.flat_map`, `.boxed`); the standalone combinators are plain `gen::` functions.

## Quick reference

### `Gen` methods (on any generator)

| Method | Builds |
|--------|--------|
| `.map(\|&t\| u)` | a generator of the mapped value |
| `.filter(\|&t\| bool)` | a generator that keeps only values passing the predicate |
| `.flat_map(\|&t\| gen_of_u)` | a generator whose second stage depends on the first value |
| `.boxed()` | erases the concrete type to `BoxGen<T>` |

### Standalone combinators

| Combinator | Builds |
|------------|--------|
| `gen::just(v)` | the constant `v` |
| `gen::element_of(vec)` | one value chosen from a list |
| `gen::element_of_weighted(vec_of_(val, w))` | one value, weighted |
| `gen::one_of(vec_of_gens)` | a value from one of several generators (uniform) |
| `gen::one_of_weighted(vec_of_weighted)` | a value from one of several generators, weighted |
| `gen::tuple((a, b, …))` / `gen::zip(a, b)` | a tuple |
| `gen::chain(g, \|&t\| gen_u)` | `(t, u)` where `u` depends on `t` |
| `gen::derive(g, \|&t\| gen_u)` | `u` where `u` depends on `t` (drops `t`) |
| `gen::aggregate(seed, step, min, max)` | a `Vec` chain, each element from the previous |
| `gen::accumulate(seed, step, min, max)` | the last value of such a chain |
| `gen::lazy(\|\| gen)` | a generator built on demand (enables recursion) |
| `gen::recursive(base, rec)` | a size-bounded recursive generator |

&nbsp;

## Methods on every generator

### `.map(f)`

Transforms each generated value. Shrinking still happens on the *source*
generator, so mapped values shrink as their sources do.

```rust
let labelled = gen::int_range(0i32, 100).map(|n| format!("item #{n}"));
```

### `.filter(pred)`

Keeps only values satisfying `pred`, re-drawing otherwise. Shrinks are filtered
too, so the property never sees a value outside the predicate. Use a filter when
most random values are valid; if it rejects too often, generate valid values
directly instead.

```rust
let even = gen::int_range(0i32, 1_000).filter(|n| n % 2 == 0);
```

### `.flat_map(f)`

A dependent generator: generate a value, then use it to choose the next
generator. This is how you express "a length, then a vector of that length", or
"a tag, then a payload for that tag".

```rust
// a length 1..=10, then a vector of exactly that many bytes
let sized = gen::int_range(1usize, 10).flat_map(|&n| gen::vec_of(gen::int_range(0u8, 255), n, n));
```

### `.boxed()`

Erases a generator's concrete type to `BoxGen<T>`. The built-ins already return
`BoxGen<T>`; you need `.boxed()` mainly when writing a function that returns a
generator of some fixed type.

&nbsp;

## Constants and selection

### `gen::just(v)`

A generator that always yields `v` (and never shrinks). The building block for
fixed sub-values inside a larger generator.

### `gen::element_of(items)` and `gen::element_of_weighted(items)`

Pick one value from a list. `gen::element_of` is uniform;
`gen::element_of_weighted` takes `(value, weight)` pairs. Both shrink toward the
earliest (first-listed) item.

```rust
let suit = gen::element_of(vec!['♣', '♦', '♥', '♠']);
let loaded = gen::element_of_weighted(vec![('a', 1.0), ('b', 2.0), ('c', 3.0)]);
```

### `gen::one_of(gens)` and `gen::one_of_weighted(gens)`

Choose one of several *generators*. `gen::one_of` is uniform over a
`Vec<BoxGen<T>>`; `gen::one_of_weighted` takes a `Vec<Weighted<T>>` built with
`gen::weighted(gen, w)` and (optionally) `gen::rest(gen)` to absorb the leftover
weight.

```rust
// mostly small numbers, occasionally a boundary value
let n = gen::one_of_weighted(vec![
    gen::weighted(gen::int_range(0i32, 9), 0.8),
    gen::rest(gen::element_of(vec![i32::MIN, i32::MAX])),
]);
```

&nbsp;

## Dependent and recursive generators

### `gen::chain` and `gen::derive`

`gen::chain(g, |&t| gen_u)` generates a `t`, then a `u` from a generator chosen
using `t`, yielding the pair `(t, u)`. `gen::derive` is the same but keeps only
`u`. Both shrink the dependency correctly (the second value re-derives as the
first shrinks).

```rust
// a vector and a valid index into it
let vec_and_index = gen::chain(gen::vec_of(gen::integral::<u8>(), 1, 8), |v| gen::int_range(0usize, v.len() - 1));
```

### `gen::aggregate` and `gen::accumulate`

Build a dependent *chain*: start from a seed generator, then repeatedly feed the
last value into a step generator, for a length in `[min, max]`.
`gen::aggregate` yields the whole `Vec`; `gen::accumulate` yields only the last
value.

```rust
// a bounded random walk of 1..=12 steps, each within ±2 of the previous
let walk = gen::aggregate(gen::just(0i32), |&p| gen::int_range(p - 2, p + 2), 1, 12);

// the endpoint of such a walk
let endpoint = gen::accumulate(gen::just(0i32), |&p| gen::int_range(p - 2, p + 2), 1, 12);
```

For worked examples using these to build constrained values — valid dates,
fixed-point decimals, stateful sequences — see
[Generating real-world inputs](RealWorldInputs.md).

### `gen::lazy` and `gen::recursive`

`gen::lazy(|| gen)` defers building a generator until it is needed, which is what
makes a self-referential (recursive) generator possible. `gen::recursive(base,
rec)` wraps that pattern with a size budget so recursion always terminates:
`base` is a list of weighted non-recursive generators (at least one), `rec` a
list of weighted recursive ones. A shared budget of recursive nodes
(`gen::RECURSION_SIZE_BUDGET`) is spent across the whole value, and shrinking
collapses toward the base cases first.

```rust
// a count via a recursive natural-number generator
fn nat() -> gen::BoxGen<u32> {
    gen::one_of_weighted(vec![
        gen::weighted(gen::just(0u32), 0.7),
        gen::rest(gen::lazy(nat).map(|n| n + 1)),
    ])
}
```

Most of the time you get recursion for free through
[`#[derive(Arbitrary)]`](Arbitrary.md#recursive-enums) on a recursive enum,
which uses `gen::recursive` under the hood. For using these to generate
expressions, SQL, and other nested syntax, see
[Generating syntactically-valid inputs](SyntaxGeneration.md).

&nbsp;

## Related topics

- [Generators](Generators.md) — the built-ins these combine.
- [`Arbitrary`](Arbitrary.md) — deriving a generator for your own types.
- [Shrinking](Shrinking.md) — how combined generators shrink.
