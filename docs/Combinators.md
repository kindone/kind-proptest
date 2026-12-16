# Generator Combinators

A combinator builds a new generator from existing ones. Between the
[built-in generators](Generators.md) and the combinators here you can describe
almost any input domain without writing a generator from scratch.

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
| `just(v)` | the constant `v` |
| `element_of(vec)` | one value chosen from a list |
| `element_of_weighted(vec_of_(val, w))` | one value, weighted |
| `one_of(vec_of_gens)` | a value from one of several generators (uniform) |
| `one_of_weighted(vec_of_weighted)` | a value from one of several generators, weighted |
| `tuple((a, b, …))` / `zip(a, b)` | a tuple |
| `chain(g, \|&t\| gen_u)` | `(t, u)` where `u` depends on `t` |
| `derive(g, \|&t\| gen_u)` | `u` where `u` depends on `t` (drops `t`) |
| `aggregate(seed, step, min, max)` | a `Vec` chain, each element from the previous |
| `accumulate(seed, step, min, max)` | the last value of such a chain |
| `lazy(\|\| gen)` | a generator built on demand (enables recursion) |
| `recursive(base, rec)` | a size-bounded recursive generator |

&nbsp;

## Methods on every generator

### `.map(f)`

Transforms each generated value. Shrinking still happens on the *source*
generator, so mapped values shrink as their sources do.

```rust
let labelled = int_range(0i32, 100).map(|n| format!("item #{n}"));
```

### `.filter(pred)`

Keeps only values satisfying `pred`, re-drawing otherwise. Shrinks are filtered
too, so the property never sees a value outside the predicate. Use a filter when
most random values are valid; if it rejects too often, generate valid values
directly instead.

```rust
let even = int_range(0i32, 1_000).filter(|n| n % 2 == 0);
```

### `.flat_map(f)`

A dependent generator: generate a value, then use it to choose the next
generator. This is how you express "a length, then a vector of that length", or
"a tag, then a payload for that tag".

```rust
// a length 1..=10, then a vector of exactly that many bytes
let sized = int_range(1usize, 10).flat_map(|&n| vec_of(int_range(0u8, 255), n, n));
```

### `.boxed()`

Erases a generator's concrete type to `BoxGen<T>`. The built-ins already return
`BoxGen<T>`; you need `.boxed()` mainly when writing a function that returns a
generator of some fixed type.

&nbsp;

## Constants and selection

### `just(v)`

A generator that always yields `v` (and never shrinks). The building block for
fixed sub-values inside a larger generator.

### `element_of(items)` and `element_of_weighted(items)`

Pick one value from a list. `element_of` is uniform; `element_of_weighted` takes
`(value, weight)` pairs. Both shrink toward the earliest (first-listed) item.

```rust
let suit = element_of(vec!['♣', '♦', '♥', '♠']);
let loaded = element_of_weighted(vec![('a', 1.0), ('b', 2.0), ('c', 3.0)]);
```

### `one_of(gens)` and `one_of_weighted(gens)`

Choose one of several *generators*. `one_of` is uniform over a
`Vec<BoxGen<T>>`; `one_of_weighted` takes a `Vec<Weighted<T>>` built with
`weighted(gen, w)` and (optionally) `rest(gen)` to absorb the leftover weight.

```rust
// mostly small numbers, occasionally a boundary value
let n = one_of_weighted(vec![
    weighted(int_range(0i32, 9), 0.8),
    rest(element_of(vec![i32::MIN, i32::MAX])),
]);
```

&nbsp;

## Dependent and recursive generators

### `chain` and `derive`

`chain(g, |&t| gen_u)` generates a `t`, then a `u` from a generator chosen using
`t`, yielding the pair `(t, u)`. `derive` is the same but keeps only `u`. Both
shrink the dependency correctly (the second value re-derives as the first
shrinks).

```rust
// a vector and a valid index into it
let vec_and_index = chain(vec_of(integral::<u8>(), 1, 8), |v| int_range(0usize, v.len() - 1));
```

### `aggregate` and `accumulate`

Build a dependent *chain*: start from a seed generator, then repeatedly feed the
last value into a step generator, for a length in `[min, max]`.
`aggregate` yields the whole `Vec`; `accumulate` yields only the last value.

```rust
// a bounded random walk of 1..=12 steps, each within ±2 of the previous
let walk = aggregate(just(0i32), |&p| int_range(p - 2, p + 2), 1, 12);

// the endpoint of such a walk
let endpoint = accumulate(just(0i32), |&p| int_range(p - 2, p + 2), 1, 12);
```

### `lazy` and `recursive`

`lazy(|| gen)` defers building a generator until it is needed, which is what
makes a self-referential (recursive) generator possible. `recursive(base, rec)`
wraps that pattern with a size budget so recursion always terminates: `base` is a
list of weighted non-recursive generators (at least one), `rec` a list of
weighted recursive ones. A shared budget of recursive nodes
(`RECURSION_SIZE_BUDGET`) is spent across the whole value, and shrinking collapses
toward the base cases first.

```rust
// a count via a recursive natural-number generator
fn nat() -> BoxGen<u32> {
    one_of_weighted(vec![
        weighted(just(0u32), 0.7),
        rest(lazy(nat).map(|n| n + 1)),
    ])
}
```

Most of the time you get recursion for free through
[`#[derive(Arbitrary)]`](Arbitrary.md#recursive-enums) on a recursive enum,
which uses `recursive` under the hood.

&nbsp;

## Related topics

- [Generators](Generators.md) — the built-ins these combine.
- [`Arbitrary`](Arbitrary.md) — deriving a generator for your own types.
- [Shrinking](Shrinking.md) — how combined generators shrink.
