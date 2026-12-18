# Generators

A generator produces random values of some type together with a *shrink tree*
(how to simplify that value). In `kind-proptest` the type is `BoxGen<T>` — a
boxed generator of `T` — and every built-in lives in the `gen` namespace.

```rust
use kind_proptest::{gen, gen::Gen, for_all};

for_all(gen::int_range(0u8, 100), |n| *n <= 100);
```

`gen::Gen` is the generator trait; importing it makes the combinator methods
(`.map`, `.filter`, `.flat_map`) callable. The [`prelude`](GettingStarted.md#imports)
re-exports every `gen::` name unqualified if you prefer the flat style.

## Quick reference

| Generator | Produces |
|-----------|----------|
| `gen::boolean()` | `bool`, 50/50 |
| `gen::bool_with(p_true)` | `bool`, `true` with probability `p_true` |
| `gen::integral::<T>()` | any `T` across its full range, edge-biased |
| `gen::int_range(min, max)` | `T` in `[min, max]`, edge-biased |
| `gen::floating::<F>()` | finite `f32`/`f64` |
| `gen::floating_with::<F>(nan, pos_inf, neg_inf)` | floats with the given special-value probabilities |
| `gen::ascii_char()` / `gen::unicode_char()` | a `char` |
| `gen::char_range(min, max)` | a `char` in `[min, max]` (skips the surrogate gap) |
| `gen::ascii_string(min, max)` / `gen::unicode_string(min, max)` | a `String` with length in `[min, max]` |
| `gen::string_of(char_gen, min, max)` | a `String` of chars from `char_gen` |
| `gen::string_regex(pattern)` *(feature `regex`)* | a `String` matching a regular expression |
| `gen::vec_of(elem, min, max)` | `Vec<T>` |
| `gen::btree_set_of` / `gen::hash_set_of` `(elem, min, max)` | a set |
| `gen::btree_map_of` / `gen::hash_map_of` `(key, val, min, max)` | a map |
| `gen::option_of(inner)` / `gen::option_of_with(inner, p_some)` | `Option<T>` |
| `gen::tuple((a, b, …))` | a tuple, up to 6 components |
| `gen::zip(a, b)` | a 2-tuple |
| `gen::just(v)` | the constant `v` |
| `gen::element_of(vec)` / `gen::one_of(vec)` | one of a set of values / generators |

For building new generators from these, see [Combinators](Combinators.md). For
your own types, see [`Arbitrary`](Arbitrary.md).

&nbsp;

## Basic type generators

### `gen::boolean()` and `gen::bool_with(p_true)`

`gen::boolean()` yields `true`/`false` with equal probability.
`gen::bool_with(0.9)` yields `true` ~90% of the time. Both shrink `true` →
`false`.

### Integer generators

`gen::integral::<T>()` generates any value of an integer type `T` (`u8`…`u128`,
`i8`…`i128`, `usize`, `isize`), biased toward edge values (min, max, 0, ±1) so
boundary bugs surface quickly. `gen::int_range(min, max)` restricts to an
inclusive range with the same edge bias. Integers shrink toward 0 (and toward
the range's nearest in-bounds value).

```rust
for_all(gen::integral::<i32>(), |x| x.checked_abs().is_none() || x.wrapping_abs() >= 0);
for_all(gen::int_range(1u32, 6), |d| (1..=6).contains(d));   // a die roll
```

### Floating-point generators

`gen::floating::<F>()` (`F` = `f32` or `f64`) generates **finite** values only —
no NaN or infinity — which is what most properties want.

`gen::floating_with::<F>(nan_prob, pos_inf_prob, neg_inf_prob)` injects the
special values at the given probabilities (the three must sum to ≤ 1; the
remainder is finite). Use it to check that code handles NaN/∞ deliberately.

```rust
for_all(gen::floating::<f64>(), |x| x.is_finite());
let maybe_special = gen::floating_with::<f64>(0.1, 0.05, 0.05);  // 10% NaN, 5% +∞, 5% −∞
```

### Character and string generators

`gen::ascii_char()` draws a printable-range ASCII `char`; `gen::unicode_char()`
draws any scalar value. `gen::char_range(min, max)` draws from an inclusive range
and correctly skips the UTF-16 surrogate gap (`U+D800`..=`U+DFFF`).

`gen::ascii_string(min, max)` and `gen::unicode_string(min, max)` build a
`String` whose length is in `[min, max]`. `gen::string_of(char_gen, min, max)`
builds one from an arbitrary char generator. Strings shrink by removing
characters (toward the minimum length) and simplifying the characters that
remain.

```rust
for_all(gen::ascii_string(0, 32), |s| s.len() <= 32);
let vowels = gen::string_of(gen::element_of(vec!['a', 'e', 'i', 'o', 'u']), 1, 8);
```

#### Regex strings (`regex` feature)

With the optional `regex` feature enabled, `gen::string_regex(pattern)` builds a
`String` generator for every string matching a regular expression:

```rust
// Cargo.toml: kind-proptest = { version = "…", features = ["regex"] }
for_all(gen::string_regex(r"[a-z]{1,8}@example\.(com|org)"), |addr| {
    parse_email(addr).is_ok()
});
```

The pattern is parsed and compiled into a generator built from the ordinary
combinators (`one_of`, `char_range`, `vec_of`, …), so **shrinking is integrated
for free** — a counterexample minimizes toward fewer repetitions, earlier
alternation branches, and lower code points. An unbounded quantifier (`*`, `+`,
`{n,}`) is capped at `n + gen::REGEX_UNBOUNDED_REPEAT_MAX` repetitions so
generation terminates; anchors and look-around (`^`, `$`, `\b`) are treated as
empty. An invalid pattern panics at construction (it is almost always a
literal). The feature is off by default to keep the core dependency-free.

&nbsp;

## Container generators

All container generators take an element generator and an inclusive length range
`[min, max]`. They shrink by removing elements (down to `min`) and simplifying
the elements that remain.

```rust
for_all(gen::vec_of(gen::int_range(0u8, 9), 0, 16), |v| v.len() <= 16);
for_all(gen::btree_set_of(gen::int_range(0u8, 100), 0, 8), |s| s.len() <= 8);
for_all(gen::btree_map_of(gen::int_range(0u8, 9), gen::boolean(), 0, 8), |m| m.len() <= 8);
```

| Generator | Type |
|-----------|------|
| `gen::vec_of(elem, min, max)` | `Vec<T>` |
| `gen::btree_set_of(elem, min, max)` | `BTreeSet<T>` |
| `gen::hash_set_of(elem, min, max)` | `HashSet<T>` |
| `gen::btree_map_of(key, val, min, max)` | `BTreeMap<K, V>` |
| `gen::hash_map_of(key, val, min, max)` | `HashMap<K, V>` |

`gen::option_of(inner)` yields `Some`/`None`; `gen::option_of_with(inner, p_some)`
controls the `Some` probability. Both shrink `Some(x)` → `None` first, then
shrink `x`.

&nbsp;

## Tuples and zip

`gen::tuple((g1, g2, …))` combines up to six generators into a tuple generator,
shrinking components left to right (and independently). `gen::zip(a, b)` is the
two-component case.

```rust
for_all(gen::tuple((gen::integral::<i32>(), gen::ascii_string(0, 8), gen::boolean())), |(n, s, _b)| {
    *n == *n && s.len() <= 8
});
for_all(gen::zip(gen::int_range(0i32, 10), gen::int_range(0i32, 10)), |&(a, b)| a + b <= 20);
```

A tuple is exactly the shape [`matrix!`](PropertyAPI.md#matrix) produces for an
N-component grid, so the same predicate works with both.

&nbsp;

## The `Gen` trait

Every generator implements the `Gen` trait (`gen::Gen`), which provides the
combinator methods `map`, `filter`, `flat_map`, and `boxed`. Bring it into scope
to call them. See [Combinators](Combinators.md).

```rust
let even = gen::int_range(0i32, 100).filter(|n| n % 2 == 0);
let labelled = gen::int_range(0i32, 100).map(|n| format!("n={n}"));
```

&nbsp;

## Related topics

- [`Arbitrary` and `#[derive(Arbitrary)]`](Arbitrary.md) — default generators per type.
- [Combinators](Combinators.md) — build new generators from these.
- [Shrinking](Shrinking.md) — how each generator simplifies its values.
