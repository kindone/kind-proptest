# kind-proptest

Property-based testing for Rust: you describe *what* must hold for a whole
domain of inputs, and the framework generates hundreds of cases, finds a
counterexample, and shrinks it to a small, readable one.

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

`kind-proptest` is a port of
[cppproptest](https://github.com/kindone/cppproptest2). The crate is imported as
`kind_proptest`; the `#[derive(Arbitrary)]` macro lives in the companion
`kind-proptest-macros` crate.

> **Status: early.** The surface is usable and tested, but still moving. See
> [`TODO.md`](TODO.md) for the roadmap.

## The property-testing family

`kind-proptest` is the Rust member of a family of sibling libraries that share
one design — Hypothesis/cppproptest-style **integrated shrinking** (every
generated value carries its own shrink tree, so `.map`/`.filter`/composition
shrink correctly for free) and a small, composable, usability-first surface:

| Library | Language | Role |
|---|---|---|
| [`cppproptest2`](https://github.com/kindone/cppproptest2) | C++ | reference implementation |
| [`python-proptest`](https://github.com/kindone/python-proptest) | Python | published on PyPI |
| [`jsproptest`](https://github.com/kindone/jsproptest) | TypeScript / JavaScript | published on npm |
| `dartproptest` | Dart | port of jsproptest |
| **`kind-proptest`** | **Rust** | **this crate** |

Ports are not line-for-line translations: where Rust idioms, the shrinking
philosophy, or bugs found along the way justified it, behaviour diverges
intentionally. Those divergences from cppproptest are tracked in
`kind-proptest-differences.md` in the overarching property-based-testing
workspace, alongside the other ports.

## Highlights

* Out-of-box [generators](docs/Generators.md) for primitives, strings, and
  standard containers, all under the `gen` namespace.
* [Generator combinators](docs/Combinators.md) — `.map`, `.filter`,
  `.flat_map`, `gen::one_of`, `gen::chain`, `gen::aggregate`, and more.
* [`#[derive(Arbitrary)]`](docs/Arbitrary.md) for your own structs and enums,
  including recursive ones.
* [Shrinking](docs/Shrinking.md) that reduces a failure to a small
  counterexample and prints a reproducing seed.
* Deterministic [`example` / `matrix!`](docs/PropertyAPI.md#example-based-runners)
  runners that pin spec cases, boundaries, and past regressions next to random
  exploration — plus one-line
  [`#[for_all]` / `#[matrix_of]`](docs/PropertyAPI.md#attribute-macros-1)
  attribute macros.
* [Stateful](docs/StatefulTesting.md) and [concurrency](docs/ConcurrencyTesting.md)
  testing for state machines and shared, synchronized structures.

## At a glance

The lowest-ceremony form is the `#[for_all]` attribute: list the inputs, use the
names in the body, and the function becomes a property test.

```rust
use kind_proptest::prelude::*;

#[for_all(a in integral::<i32>(), b in integral::<i32>())]
fn add_commutes() {
    assert_eq!(a.wrapping_add(b), b.wrapping_add(a));
}
```

The functional runners give more control — one predicate can drive both pinned
cases and random search:

```rust
use kind_proptest::{gen, for_all, property, product, Arbitrary};

property(|&(a, b): &(i32, i32)| a.wrapping_add(b) == b.wrapping_add(a))
    .examples(product!([0, i32::MIN, i32::MAX], [0, 1, -1]))   // exhaustive corners
    .for_all(gen::tuple((gen::integral(), gen::integral())));  // random search

// derive a generator for your own types; it shrinks field-by-field, and
// #[proptest(...)] attributes override per-field generators, bias enum
// variants, or pin fields — see the Arbitrary docs
#[derive(Debug, Clone, Arbitrary)]
struct Rect { w: u8, h: u8, label: String }
for_all(Rect::arbitrary(), |r| r.label.chars().count() <= 16);
```

Generators live in the `gen` namespace; the runner and the `Arbitrary` derive
are at the crate root. A flat `use kind_proptest::prelude::*;` brings every name
in unqualified — see [Getting Started](docs/GettingStarted.md#imports).

## Documentation

Full docs live in [`docs/`](docs/README.md):

* [Getting Started](docs/GettingStarted.md) · [Walkthrough](docs/Walkthrough.md)
* [Property API Reference](docs/PropertyAPI.md)
* [Generators](docs/Generators.md) · [`Arbitrary`](docs/Arbitrary.md) · [Combinators](docs/Combinators.md)
* [Generating real-world inputs](docs/RealWorldInputs.md) — dates, decimals, stateful sequences
* [Generating syntactically-valid inputs](docs/SyntaxGeneration.md) — expressions, SQL, nested syntax
* [Shrinking](docs/Shrinking.md) · [Printing](docs/Printing.md)
* [Stateful testing](docs/StatefulTesting.md) · [Concurrency testing](docs/ConcurrencyTesting.md)
* [kind-proptest vs. proptest](docs/VsProptest.md) — affordance and philosophy

## License

MIT. See [LICENSE](LICENSE).
