# kind-proptest TODO

## Done (v0 core)
- `Random` (xoshiro256**), `Shrinkable<T>` (`map`, `flat_map`, `filter`, `concat`, `and_then`)
- Shrinkers: integral (port of cppproptest binary search, any target), list-like
  membership-wise (`shrinkFrontAndThenMid` port) + element-wise (whole-list
  lockstep bulk, cppproptest's `shrinkBulk(_, 0, 0)`, then a one-at-a-time
  sweep), both offered at every node (differs from cppproptest); the runner
  never tries a value twice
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

## Done since v0 core
- Upstream shrinker fixes (ported here and fixed in the C++/JS/Python repos):
  cppproptest string/stringlike (a shrink step could lengthen the string; `minSize>0`
  reachability), map key-collision (could shrink to itself), list element-wise
  `andThen`→`concat`; python-proptest `shrink_string` minSize and list element
  chaining; jsproptest string suffix reachability. See `tests/shrink_contracts.rs`.
- Shrinking reports when it stopped at `max_shrink_steps`
  (`PropertyFailure::shrink_stopped_at_budget`); simplest-first ordering means an
  early stop only skips the least valuable near-original refinements.
- `aggregate`/`accumulate` (dependent-chain sequence combinators): `aggregate`
  collects the whole chain, `accumulate` keeps only the last value. Chain-aware
  shrinking (`shrinker::listlike::shrink_aggregate`) drops a suffix to shrink
  length (only a prefix of a dependent chain is valid) then shrinks the last
  element, via `concat` not `and_then` so it's reachable at every length.
- `lazy` (recursive generators); `construct` is just `tuple(...).map(ctor)` in
  Rust (no variadic constructor), so no separate combinator is needed.
- Edge-value bias for integers (`generator::integral`): 30% of the time a value
  is drawn from an edge set (range endpoints ±1, 0/±1/±2, in-range signed/unsigned
  extremes of every integer width) instead of uniformly. cppproptest biases only
  on the full type range; here it applies to any range. Distribution-only change;
  shrink trees are unaffected. `char_range`/string generators inherit it.
- Distinct-generation budget: cppproptest's flat 1024 attempts can't fill a dense
  set near its default max size 200 (coupon-collector expectation ≈1175). Budget
  here scales as ≈`6 · target · log2(target)` (1024 floor), with a reliability
  test (`dense_requests_never_spuriously_fail`).
- Property tests for all the above: `tests/generators.rs` (combinator/distribution
  contracts) and new `aggregate` shrink-tree contracts in `tests/shrink_contracts.rs`.

## Next
- Byte/CESU-8/UTF-16 string types: N/A for Rust as a first pass — `String` is
  UTF-8 and bytes are `Vec<u8>` via `vec_of(integral::<u8>(), ..)`. Revisit only
  if a concrete need appears.
- Cross-check shrink trees against more cppproptest2 test cases.

## Later
- Stateful and concurrency testing (`Arc`-based variant for `Send + Sync`)
- Attribute/derive macros in `kind-proptest-macros`
- Decide `Rc` vs `Arc` for `Shrinkable` (currently single-threaded `Rc`)
