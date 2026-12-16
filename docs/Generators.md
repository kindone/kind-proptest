# Generators

A generator produces random values of some type together with a *shrink tree*
(how to simplify that value). In `kind-proptest` the type is
`BoxGen<T>` — a boxed generator of `T` — and every built-in returns one. You
pass generators to [`for_all`](PropertyAPI.md#for_allgen-prop) and the other
runners.

```rust
use kind_proptest::prelude::*;

for_all(int_range(0u8, 100), |n| *n <= 100);
```

## Quick reference

| Generator | Produces |
|-----------|----------|
| `boolean()` | `bool`, 50/50 |
| `bool_with(p_true)` | `bool`, `true` with probability `p_true` |
| `integral::<T>()` | any `T` across its full range, edge-biased |
| `int_range(min, max)` | `T` in `[min, max]`, edge-biased |
| `floating::<F>()` | finite `f32`/`f64` |
| `floating_with::<F>(nan, pos_inf, neg_inf)` | floats with the given special-value probabilities |
| `ascii_char()` / `unicode_char()` | a `char` |
| `char_range(min, max)` | a `char` in `[min, max]` (skips the surrogate gap) |
| `ascii_string(min, max)` / `unicode_string(min, max)` | a `String` with length in `[min, max]` |
| `string_of(char_gen, min, max)` | a `String` of chars from `char_gen` |
| `vec_of(elem, min, max)` | `Vec<T>` |
| `btree_set_of` / `hash_set_of` `(elem, min, max)` | a set |
| `btree_map_of` / `hash_map_of` `(key, val, min, max)` | a map |
| `option_of(inner)` / `option_of_with(inner, p_some)` | `Option<T>` |
| `tuple((a, b, …))` | a tuple, up to 6 components |
| `zip(a, b)` | a 2-tuple |
| `just(v)` | the constant `v` |
| `element_of(vec)` / `one_of(vec)` | one of a set of values / generators |

For building new generators from these, see [Combinators](Combinators.md). For
your own types, see [`Arbitrary`](Arbitrary.md).

&nbsp;

## Basic type generators

### `boolean()` and `bool_with(p_true)`

`boolean()` yields `true`/`false` with equal probability. `bool_with(0.9)` yields
`true` ~90% of the time. Both shrink `true` → `false`.

### Integer generators

`integral::<T>()` generates any value of an integer type `T` (`u8`…`u128`,
`i8`…`i128`, `usize`, `isize`), biased toward edge values (min, max, 0, ±1) so
boundary bugs surface quickly. `int_range(min, max)` restricts to an inclusive
range with the same edge bias. Integers shrink toward 0 (and toward the range's
nearest in-bounds value).

```rust
for_all(integral::<i32>(), |x| x.checked_abs().is_none() || x.wrapping_abs() >= 0);
for_all(int_range(1u32, 6), |d| (1..=6).contains(d));   // a die roll
```

### Floating-point generators

`floating::<F>()` (`F` = `f32` or `f64`) generates **finite** values only — no
NaN or infinity — which is what most properties want.

`floating_with::<F>(nan_prob, pos_inf_prob, neg_inf_prob)` injects the special
values at the given probabilities (the three must sum to ≤ 1; the remainder is
finite). Use it to check that code handles NaN/∞ deliberately.

```rust
for_all(floating::<f64>(), |x| x.is_finite());
let maybe_special = floating_with::<f64>(0.1, 0.05, 0.05);  // 10% NaN, 5% +∞, 5% −∞
```

### Character and string generators

`ascii_char()` draws a printable-range ASCII `char`; `unicode_char()` draws any
scalar value. `char_range(min, max)` draws from an inclusive range and correctly
skips the UTF-16 surrogate gap (`U+D800`..=`U+DFFF`).

`ascii_string(min, max)` and `unicode_string(min, max)` build a `String` whose
length is in `[min, max]`. `string_of(char_gen, min, max)` builds one from an
arbitrary char generator. Strings shrink by removing characters (toward the
minimum length) and simplifying the characters that remain.

```rust
for_all(ascii_string(0, 32), |s| s.len() <= 32);
let vowels = string_of(element_of(vec!['a', 'e', 'i', 'o', 'u']), 1, 8);
```

&nbsp;

## Container generators

All container generators take an element generator and an inclusive length range
`[min, max]`. They shrink by removing elements (down to `min`) and simplifying
the elements that remain.

```rust
for_all(vec_of(int_range(0u8, 9), 0, 16), |v| v.len() <= 16);
for_all(btree_set_of(int_range(0u8, 100), 0, 8), |s| s.len() <= 8);
for_all(btree_map_of(int_range(0u8, 9), boolean(), 0, 8), |m| m.len() <= 8);
```

| Generator | Type |
|-----------|------|
| `vec_of(elem, min, max)` | `Vec<T>` |
| `btree_set_of(elem, min, max)` | `BTreeSet<T>` |
| `hash_set_of(elem, min, max)` | `HashSet<T>` |
| `btree_map_of(key, val, min, max)` | `BTreeMap<K, V>` |
| `hash_map_of(key, val, min, max)` | `HashMap<K, V>` |

`option_of(inner)` yields `Some`/`None`; `option_of_with(inner, p_some)` controls
the `Some` probability. Both shrink `Some(x)` → `None` first, then shrink `x`.

&nbsp;

## Tuples and zip

`tuple((g1, g2, …))` combines up to six generators into a tuple generator,
shrinking components left to right (and independently). `zip(a, b)` is the
two-component case.

```rust
for_all(tuple((integral::<i32>(), ascii_string(0, 8), boolean())), |(n, s, _b)| {
    *n == *n && s.len() <= 8
});
for_all(zip(int_range(0i32, 10), int_range(0i32, 10)), |&(a, b)| a + b <= 20);
```

A tuple is exactly the shape [`matrix!`](PropertyAPI.md#matrix) produces for an
N-component grid, so the same predicate works with both.

&nbsp;

## The `Gen` trait

Every generator implements the `Gen` trait, which provides the combinator
methods `map`, `filter`, `flat_map`, and `boxed`. See
[Combinators](Combinators.md).

```rust
let even = int_range(0i32, 100).filter(|n| n % 2 == 0);
let labelled = int_range(0i32, 100).map(|n| format!("n={n}"));
```

&nbsp;

## Related topics

- [`Arbitrary` and `#[derive(Arbitrary)]`](Arbitrary.md) — default generators per type.
- [Combinators](Combinators.md) — build new generators from these.
- [Shrinking](Shrinking.md) — how each generator simplifies its values.
