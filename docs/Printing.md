# Printing — the `Debug` Requirement

Where cppproptest has a dedicated `show`/printer facility, `kind-proptest` uses
Rust's standard [`Debug`](https://doc.rust-lang.org/std/fmt/trait.Debug.html)
trait. Any value a property is checked against must implement `Debug`, because:

- Failure reports print the original and shrunk values with `{:?}`.
- The shrinker identifies already-tried values by their `Debug` text (see
  [Shrinking](Shrinking.md#the-debug-identity-caveat)).

For your own types, derive it alongside `Arbitrary`:

```rust
use kind_proptest::{for_all, Arbitrary};

#[derive(Debug, Clone, Arbitrary)]
struct Point { x: i32, y: i32 }

for_all(Point::arbitrary(), |p| p.x == p.x && p.y == p.y);
```

## Make `Debug` faithful

The shrinker treats two values with identical `Debug` output as the same value.
If a hand-written `Debug` hides a field that actually varies, the shrinker may
skip a distinct candidate and report a slightly less minimal counterexample. It
never reports a *wrong* one — but for the tightest results, let `Debug` reflect
every field that the generator varies. The derived `Debug` always does.

## Custom formatting

A custom `Debug` is fine (and sometimes clearer in reports) as long as it is
faithful:

```rust
use std::fmt;

#[derive(Clone, Arbitrary)]
struct Celsius(f64);

impl fmt::Debug for Celsius {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}°C", self.0)   // faithful: shows the one varying field
    }
}
```

## Related topics

- [Shrinking](Shrinking.md) — why `Debug` identity matters.
- [`Arbitrary`](Arbitrary.md) — deriving generators for custom types.
