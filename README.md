# kind-proptest

`kind-proptest` is a property-based testing library for Rust, ported from
[cppproptest](https://github.com/kindone/cppproptest2) and a sibling of
`jsproptest`, `python-proptest` and `dartproptest`.

Import it as `kind_proptest`.

Documentation lives in [`docs/`](docs/README.md): start with
[Getting Started](docs/GettingStarted.md) or the
[Walkthrough](docs/Walkthrough.md), and see the
[Property API Reference](docs/PropertyAPI.md) for the full runner API.

Status: early. See `TODO.md` for the roadmap. Where (and why) behaviour diverges
from cppproptest is documented in `kind-proptest-differences.md` in the overarching
property-based-testing workspace, alongside the other ports.

Generators live in the `gen` namespace; the runner and the `Arbitrary` derive are
at the crate root. (A flat `use kind_proptest::prelude::*;` is also available —
see [Getting Started](docs/GettingStarted.md#imports).)

```rust
use kind_proptest::{gen, for_all, property, product, Arbitrary};

// strings, vectors and integers shrink to small counterexamples
for_all(gen::zip(gen::ascii_string(0, 20), gen::vec_of(gen::integral::<i32>(), 0, 10)), |(s, v)| {
    s.len() <= 20 && v.len() <= 10
});

// one predicate, both fixed guarantees and open exploration, in a single chain
property(|&(a, b): &(i32, i32)| a.wrapping_add(b) == b.wrapping_add(a))
    .examples(product!([0, i32::MIN, i32::MAX], [0, 1, -1]))   // exhaustive corners
    .for_all(gen::tuple((gen::integral(), gen::integral())));  // random search

// floats are finite unless you ask for NaN / +inf / -inf
for_all(gen::floating::<f64>(), |x| x.is_finite());
let _special = gen::floating_with::<f64>(0.1, 0.05, 0.05);

// derive a generator for your own types; it shrinks field-by-field
#[derive(Debug, Clone, Arbitrary)]
struct Rect { w: u8, h: u8, label: String }
for_all(Rect::arbitrary(), |r| r.label.chars().count() <= 16);

// enums work too: one generator per variant, picked uniformly
#[derive(Debug, Clone, Arbitrary)]
enum Shape { Dot, Circle(u8), Rect { w: u8, h: u8 } }
for_all(Shape::arbitrary(), |_s| true);

// recursive enums are size-bounded when generating and collapse toward the
// base case when shrinking
#[derive(Debug, Clone, Arbitrary)]
enum Tree { Leaf(u8), Node(Box<Tree>, Box<Tree>) }
for_all(Tree::arbitrary(), |_t| true);

// override any field's generator with #[proptest(gen = ...)]
#[derive(Debug, Clone, Arbitrary)]
struct Percent { #[proptest(gen = gen::int_range(0u8, 100))] value: u8 }
for_all(Percent::arbitrary(), |p| p.value <= 100);

// bias enum variant selection with #[proptest(weight = N)] (default 1)
#[derive(Debug, Clone, Arbitrary)]
enum Load { #[proptest(weight = 9)] Light, #[proptest(weight = 1)] Heavy }
for_all(Load::arbitrary(), |_l| true);

// pin a field to a constant with #[proptest(default)] — it is never generated
// or shrunk, and its type need not implement Arbitrary
#[derive(Debug, Clone, Arbitrary)]
struct Session { user: u32, #[proptest(default)] cache: Vec<u8> }
for_all(Session::arbitrary(), |s| s.cache.is_empty());
```

## License

MIT. See [LICENSE](LICENSE).
