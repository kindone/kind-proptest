# kind-proptest TODO

## Done (v0 core)
- `Random` (xoshiro256**), `Shrinkable<T>` (`map`, `flat_map`, `filter`, `concat`, `and_then`)
- Shrinkers: integral (port of cppproptest binary search, any target), list-like
  membership-wise (`shrinkFrontAndThenMid` port) + simple element-wise, both
  offered at every node (differs from cppproptest); the runner never tries a
  value twice
- Generators: bool, integral (`int_range`, `integral`), `vec_of`, `option_of`
- Floats: finite by default, NaN/±inf probabilities; float shrinker port
- Strings: `char_range`, ASCII/unicode chars and strings, `string_of`;
  string shrinker port; front removal never goes below `min_len`
- Tuples of 2-6 generators (`tuple`), `btree_set_of`/`hash_set_of`,
  `btree_map_of`/`hash_map_of` (distinct elements/keys, exact cardinality)
- `one_of_weighted` with `weighted`/`rest` (cppproptest weight semantics)
- Combinators: `map`, `filter`, `flat_map`, `one_of`, `one_of_weighted`,
  `element_of`, `just`, `zip`, `tuple`, `chain`/`derive` (two-axis shrinking)
- Property runner: panics/`false`/`Err` as failures, greedy shrinking, seed
  reproduction (`KIND_PROPTEST_SEED`)

## Next
- Upstream (cppproptest): a string shrink step can make the string longer, and a
  map can shrink to itself after keys collide. Fixed here; see
  `tests/shrink_contracts.rs`
- Upstream gap (cppproptest after defac55): string shrinking with `minSize` > 0
  never offers the longest allowed front removal, so e.g. "bcd" is unreachable
  from ("abcd", 3). Rust offers it; consider the same in cppproptest/stringlike
- Upstream: python-proptest `shrink_string` has the original minSize bug (unused
  by its generators)
- Byte/CESU-8/UTF-16 string types, if wanted in Rust
- Element-wise list shrinking: port cppproptest's bulk (power/offset) variant.
  Needed for long counterexamples: with a minimum length of 200, shrinking hits
  the 100000-step cap and leaves values unshrunk
- Report when shrinking stopped at `max_shrink_steps`
- Upstream: cppproptest attaches element-wise shrinking with `andThen`, so list
  values are not shrunk while members can still be removed
- `aggregate`/`accumulate`/`lazy`/`construct`
- Weighted `element_of`
- Distinct-generation budget differs from cppproptest (1024 attempts total there;
  here `max(1024, 16 * target)`) so dense sets can be filled
- Edge-value bias for integers (check what cppproptest does first)
- Cross-check shrink trees against cppproptest2 test cases

## Later
- Stateful and concurrency testing (`Arc`-based variant for `Send + Sync`)
- Attribute/derive macros in `kind-proptest-macros`
- Decide `Rc` vs `Arc` for `Shrinkable` (currently single-threaded `Rc`)
