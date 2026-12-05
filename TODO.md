# kind-proptest TODO

## Done (v0 core)
- `Random` (xoshiro256**), `Shrinkable<T>` (`map`, `flat_map`, `filter`, `concat`, `and_then`)
- Shrinkers: integral (port of cppproptest binary search, any target), list-like
  membership-wise (`shrinkFrontAndThenMid` port) + simple element-wise
- Generators: bool, integral (`int_range`, `integral`), `vec_of`, `option_of`
- Combinators: `map`, `filter`, `flat_map`, `one_of`, `element_of`, `just`, `zip`
- Property runner: panics/`false`/`Err` as failures, greedy shrinking, seed
  reproduction (`KIND_PROPTEST_SEED`)

## Next
- Float generator: finite by default, nan/inf probabilities
  (see ../propertybasedtesting/TODO.md); float shrinker
- String generators (ASCII, UTF-8, unicode) and string shrinker
- Element-wise list shrinking: port cppproptest's bulk (power/offset) variant
- Tuples beyond pairs, maps, sets
- Weighted `one_of`, `chain`/`dependency`/`aggregate`/`accumulate`/`lazy`
- Edge-value bias for integers (check what cppproptest does first)
- Cross-check shrink trees against cppproptest2 test cases

## Later
- Stateful and concurrency testing (`Arc`-based variant for `Send + Sync`)
- Attribute/derive macros in `kind-proptest-macros`
- Decide `Rc` vs `Arc` for `Shrinkable` (currently single-threaded `Rc`)
