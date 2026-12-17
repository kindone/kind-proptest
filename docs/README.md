# kind-proptest

```text
  example-based test                 property-based test
  ------------------                 -------------------
  let enc = Encoder::new();          for_all(gen::ascii_string(0, 64), |orig| {
  let dec = Decoder::new();              let enc = Encoder::new();
  let e = enc.encode("dummy");           let dec = Decoder::new();
  let d = dec.decode(&e);                let e = enc.encode(orig);
  assert_eq!(d, "dummy");                let d = dec.decode(&e);
                                         assert_eq!(&d, orig);
  one hand-picked input              });
                                     hundreds of generated inputs, auto-shrunk
```

`kind-proptest` is a property-based testing library for Rust, ported from
[cppproptest](https://github.com/kindone/cppproptest2) and a sibling of
`jsproptest`, `python-proptest`, and `dartproptest`. The crate is imported as
`kind_proptest`; the derive macro lives in `kind-proptest-macros`.

It focuses on usability, with a small, composable surface:

* Out-of-box [generators](Generators.md) for primitives, strings, and standard
  containers, all under the [`gen`](Generators.md) namespace.
* A set of [generator combinators](Combinators.md) for building new generators
  from existing ones — `.map`, `.filter`, `.flat_map`, `gen::one_of`,
  `gen::chain`, `gen::aggregate`, and more.
* [`#[derive(Arbitrary)]`](Arbitrary.md) for your own structs and enums,
  including recursive enums.
* [Shrinking](Shrinking.md) that reduces a failure to a small, readable
  counterexample and prints a reproducing seed.
* Explicit, deterministic [`example` / `matrix!`](PropertyAPI.md#example-based-runners)
  runners that pin spec cases, boundaries, and past regressions alongside random
  exploration.
* [Stateful testing](StatefulTesting.md) and [concurrency testing](ConcurrencyTesting.md)
  for state machines and shared, synchronized structures.

Get started on the [Getting Started](GettingStarted.md) page, or follow the
[Walkthrough](Walkthrough.md) to build your first test step by step.

## Two import styles

Generators live in the `gen` namespace; the runner, derive, and the
stateful/concurrent drivers are at the crate root. Throughout these docs we use
the **namespaced** style, which keeps a generator's provenance explicit and
avoids name collisions with your own code:

```rust
use kind_proptest::{gen, gen::Gen, for_all, matrix, Property};

for_all(gen::int_range(0u8, 100), |n| *n <= 100);
```

(`gen::Gen` brings the generator trait into scope so the `.map`/`.filter`/
`.flat_map` methods are callable.) If you prefer the flat style, a single glob
import brings every name in unqualified — handy for a crate's own test module:

```rust
use kind_proptest::prelude::*;

for_all(int_range(0u8, 100), |n| *n <= 100);
```

&nbsp;

# Why Property-Based Testing?

## Clear separation of variants and invariants

A traditional example-based test mixes the thing under test (the invariant)
with one arbitrary input (the variant):

```rust
// a text encoded and then decoded must equal the original
let encoder = MyEncoder::new();
let decoder = MyDecoder::new();
let encoded = encoder.encode("Some dummy content that hopefully proves this works");
let decoded = decoder.decode(&encoded);
assert_eq!(decoded, "Some dummy content that hopefully proves this works");
```

The dummy string looks meaningful but carries none. Turn it into a free
variable and the test generalizes:

```rust
use kind_proptest::{gen, for_all};

for_all(gen::ascii_string(0, 64), |original| {
    let encoder = MyEncoder::new();
    let decoder = MyDecoder::new();
    let encoded = encoder.encode(original);
    let decoded = decoder.decode(&encoded);
    assert_eq!(&decoded, original);
});
```

`for_all` now calls the property many times (200 by default) with generated
strings, instead of one hand-picked value. The free variable `original` is the
**input domain** (the variant); everything else is the invariant.

## Convenience and versatility

Built-in generators and combinators let you describe an input domain by range,
constraint, union, transformation, composition, or dependency with little
effort:

```rust
use kind_proptest::{gen, gen::Gen, for_all};

// even numbers only, mapped to strings like "<0>", "<-232>", "<493284>"
let tagged = gen::int_range(i32::MIN, i32::MAX)
    .filter(|n| n % 2 == 0)
    .map(|n| format!("<{n}>"));

for_all(tagged, |s| s.starts_with('<') && s.ends_with('>'));
```

You describe *what* to test; the framework handles *how* — generation,
iteration, and shrinking.

## Fixed guarantees *and* exploration

Random exploration and hand-picked cases are not either/or. Write the property
once and drive it both ways: `matrix!`/`example` pins the cases that must always
hold (spec corners, boundaries, reproduced bugs) while `for_all` roams the rest
of the domain. See [example-based runners](PropertyAPI.md#example-based-runners).

&nbsp;

# Further Topics and Details

* [Getting Started](GettingStarted.md)
    * [Step-by-Step Walkthrough](Walkthrough.md)
* [Property API Reference](PropertyAPI.md)
* [Generators](Generators.md)
    * [`Arbitrary` and `#[derive(Arbitrary)]`](Arbitrary.md)
* [Generator combinators](Combinators.md)
* [Counterexamples and shrinking](Shrinking.md)
* [Printing — the `Debug` requirement](Printing.md)
* [Stateful testing](StatefulTesting.md)
* [Concurrency testing](ConcurrencyTesting.md)
* [kind-proptest vs. proptest](VsProptest.md) — affordance and philosophy

For where (and why) behaviour diverges from cppproptest, see
[`../DIFFERENCES.md`](../DIFFERENCES.md).
