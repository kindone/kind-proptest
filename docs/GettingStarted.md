# Getting Started with `kind-proptest`

`kind-proptest` is a regular Cargo crate. Add it as a dev-dependency (tests
only) or a dependency, alongside the derive-macro crate:

```toml
[dev-dependencies]
kind-proptest = { path = "path/to/kind-proptest/kind-proptest" }
# or, once published:
# kind-proptest = "0.1"
```

## Imports

Generators live in the `gen` namespace; the runner, the `Arbitrary` derive, and
the stateful/concurrent drivers are at the crate root. These docs use the
**namespaced** style, which keeps a generator's provenance explicit and avoids
colliding with names in your own code:

```rust
use kind_proptest::{gen, gen::Gen, for_all, matrix, Property};
```

`gen::Gen` brings the generator trait into scope so the combinator methods
(`.map`, `.filter`, `.flat_map`) are callable. Add `stateful`/`Action` or
`concurrent`/`CcAction` when you need them.

A flat glob import is also available — convenient for a crate's own test module,
where collisions are not a concern:

```rust
use kind_proptest::prelude::*;   // every name, unqualified
```

## Your first test

Property tests are ordinary `#[test]` functions. Inside, call `for_all` with a
generator and a predicate. The predicate may return `()` (using `assert!`),
`bool`, or `Result<(), E>`.

```rust
use kind_proptest::{gen, for_all};

#[test]
fn addition_is_commutative() {
    for_all(gen::tuple((gen::integral::<i32>(), gen::integral::<i32>())), |&(a, b)| {
        a.wrapping_add(b) == b.wrapping_add(a)
    });
}
```

`for_all` generates 200 inputs by default, runs the predicate on each, and — if
one fails — shrinks it to a small counterexample and panics with a report (which
`#[test]` turns into a test failure).

## Using assertions

Returning `()` and using the standard assertion macros works too; a panic is
treated as a failure and the panic message appears in the report:

```rust
#[test]
fn addition_is_commutative_with_assertions() {
    for_all(gen::tuple((gen::integral::<i32>(), gen::integral::<i32>())), |&(a, b)| {
        assert_eq!(a.wrapping_add(b), b.wrapping_add(a));
    });
}
```

## The one-attribute shortcut

For the least ceremony, skip the explicit `#[test]` + `for_all` and annotate a
plain function with `#[for_all]`. List the inputs as `name in <generator>`
bindings, leave the parameter list empty, and use the names directly in the
body. The macro rewrites the function into a `#[test]` that runs the property
and shrinks any failure:

```rust
use kind_proptest::prelude::*;

#[for_all(a in integral::<i32>(), b in integral::<i32>())]
fn addition_is_commutative() {
    assert_eq!(a.wrapping_add(b), b.wrapping_add(a));
}
```

This is exactly the test above with the wiring hidden. See
[Attribute macros](PropertyAPI.md#attribute-macros-1) for the full rules (return
types, `#[should_panic]`, single-binding forms).

## Pinning specific cases

When specific values matter — a spec example, a boundary, or a reproduced bug —
pin them with `matrix!` (a Cartesian product of per-component lists) or
`example` (a single case), using the *same* predicate:

```rust
use kind_proptest::{gen, matrix, Property};

#[test]
fn addition_is_commutative_everywhere() {
    let commutes = |&(a, b): &(i32, i32)| a.wrapping_add(b) == b.wrapping_add(a);
    // guaranteed corners
    matrix!(Property::new(), &commutes, [0, i32::MIN, i32::MAX], [0, 1, -1]);
    // open exploration, same predicate
    Property::new().run(gen::tuple((gen::integral::<i32>(), gen::integral::<i32>())), &commutes);
}
```

The attribute form of this is `#[matrix_of]`, which runs the function once per
combination of the listed values:

```rust
#[matrix_of(a in [0, i32::MIN, i32::MAX], b in [0, 1, -1])]
fn addition_is_commutative_on_corners() {
    assert_eq!(a.wrapping_add(b), b.wrapping_add(a));
}
```

## Reproducing a failure

A failure report ends with `reproduce with KIND_PROPTEST_SEED=<n>`. Re-run the
test with that environment variable set to replay the exact run:

```shell
KIND_PROPTEST_SEED=1234567890 cargo test addition_is_commutative
```

**Next steps:**
- [Step-by-Step Walkthrough](Walkthrough.md) — build up a property test feature by feature.
- [Property API Reference](PropertyAPI.md) — the full runner API.
