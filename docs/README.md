# kind-proptest

```rust
// a property-based test: hundreds of generated inputs, each auto-shrunk on failure
for_all(gen::ascii_string(0, 64), |orig| {
    let enc = Encoder::new();
    let dec = Decoder::new();
    let e = enc.encode(orig);
    let d = dec.decode(&e);
    assert_eq!(&d, orig);
});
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
* One-line [`#[for_all]` / `#[matrix_of]`](PropertyAPI.md#attribute-macros-1)
  attribute macros that turn a plain function into a property test.
* [Stateful testing](StatefulTesting.md) and [concurrency testing](ConcurrencyTesting.md)
  for state machines and shared, synchronized structures.

Get started on the [Getting Started](GettingStarted.md) page, or follow the
[Walkthrough](Walkthrough.md) to build your first test step by step.

## The shortest path: attribute macros

If you just want a property test with the least ceremony, annotate a plain
function. List the inputs as `name in <generator>` and use the names directly in
the body — the macro rewrites it into a `#[test]`, runs it (200 cases by
default), and shrinks any failure:

```rust
use kind_proptest::prelude::*;

#[for_all(x in int_range(0i64, 1000), y in integral::<i64>())]
fn add_commutes() {
    assert_eq!(x.wrapping_add(y), y.wrapping_add(x));
}
```

Swap `#[for_all]` for `#[matrix_of]` to run every combination of fixed lists
instead of random cases — handy for spec corners and boundaries:

```rust
#[matrix_of(a in [0i64, i64::MIN, i64::MAX], b in [0i64, 1, -1])]
fn add_commutes_on_corners() {
    assert_eq!(a.wrapping_add(b), b.wrapping_add(a));
}
```

Both are thin sugar over the functional `for_all` / `matrix!` runners below, so
you can drop down to those whenever you need more control. See
[Attribute macros](PropertyAPI.md#attribute-macros-1) for the full rules.

&nbsp;

## Why Property-Based Testing?

### Clear separation of variants and invariants

A traditional example-based test leans on one hand-picked input, and often
checks it by reaching into whatever internal structure happens to be handy:

```rust
let encoder = MyEncoder::new();
let decoder = MyDecoder::new();

// assert the encoded form against a hand-computed internal layout
let encoded = encoder.encode("hi");
assert_eq!(encoded.tag, Tag::Text);
assert_eq!(encoded.bytes, vec![0x02, b'h', b'i']);

// and pin one decode to a specific literal
assert_eq!(decoder.decode(&encoded), "hi");
```

Both the input (`"hi"`) and the expected internals are hand-picked, so the test
is welded to today's encoding and says little about the general contract. The
property actually worth testing is simpler and input-independent: *anything
encoded and then decoded comes back unchanged.* State that once and let the
framework supply the inputs:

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
**input domain** (the variant); the round-trip equality is the invariant — no
internal layout in sight.

### Convenience and versatility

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

### Fixed guarantees *and* exploration

Random exploration and hand-picked cases are not either/or. Write the property
once and drive it both ways: `matrix!`/`example` pins the cases that must always
hold (spec corners, boundaries, reproduced bugs) while `for_all` roams the rest
of the domain. See [example-based runners](PropertyAPI.md#example-based-runners).

&nbsp;

## Further Topics and Details

* [Getting Started](GettingStarted.md)
    * [Step-by-Step Walkthrough](Walkthrough.md)
* [Property API Reference](PropertyAPI.md)
* [Generators](Generators.md)
    * [`Arbitrary` and `#[derive(Arbitrary)]`](Arbitrary.md)
* [Generator combinators](Combinators.md)
* [Generating real-world inputs](RealWorldInputs.md) — dates, decimals, and other constrained values
* [Generating syntactically-valid inputs](SyntaxGeneration.md) — expressions, SQL, and other nested syntax
* [Counterexamples and shrinking](Shrinking.md)
* [Printing — the `Debug` requirement](Printing.md)
* [Stateful testing](StatefulTesting.md)
* [Concurrency testing](ConcurrencyTesting.md)
* [kind-proptest vs. proptest](VsProptest.md) — affordance and philosophy

Where (and why) behaviour diverges from cppproptest is documented in
`kind-proptest-differences.md` in the overarching property-based-testing workspace, alongside
the other ports.
