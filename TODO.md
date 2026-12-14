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

## Next
- Upstream (cppproptest): a string shrink step can make the string longer, and a
  map can shrink to itself after keys collide. Fixed here; see
  `tests/shrink_contracts.rs`. Also fixed upstream now: cppproptest
  string/stringlike (lengthening + `minSize`>0 reachability), map key-collision,
  and list element-wise `andThen`→`concat`; python-proptest `shrink_string`
  minSize and list element chaining; jsproptest string suffix reachability
- Shrinking reports when it stopped at `max_shrink_steps`
  (`PropertyFailure::shrink_stopped_at_budget`); simplest-first ordering means an
  early stop only skips the least valuable near-original refinements
- Byte/CESU-8/UTF-16 string types, if wanted in Rust
- `aggregate`/`accumulate` done (dependent-chain sequence combinators):
  `aggregate` collects the whole chain, `accumulate` keeps only the last value.
  Chain-aware shrinking (`shrinker::listlike::shrink_aggregate`) drops a suffix
  to shrink length (only a prefix of a dependent chain is valid) then shrinks
  the last element, via `concat` not `and_then` so it's reachable at every
  length. `lazy` done (recursive generators); `construct` is just
  `tuple(...).map(ctor)` in Rust (no variadic constructor), so no separate
  combinator is needed
- Distinct-generation budget differs from cppproptest (1024 attempts total there;
  here `max(1024, 16 * target)`) so dense sets can be filled
- Edge-value bias for integers done (`generator::integral`): 30% of the time a
  value is drawn from an edge set (range endpoints ±1, 0/±1/±2, and in-range
  signed/unsigned extremes of every integer width) instead of uniformly.
  cppproptest biases only on the full type range; here it applies to any range
  (biasing to that range's own edges, where off-by-one bugs hide). Only the
  generated distribution changes — shrink trees are unaffected. `char_range`
  (and the string generators) inherit endpoint bias for free
- Cross-check shrink trees against cppproptest2 test cases

## Later
- Stateful and concurrency testing (`Arc`-based variant for `Send + Sync`)
- Attribute/derive macros in `kind-proptest-macros`
- Decide `Rc` vs `Arc` for `Shrinkable` (currently single-threaded `Rc`)
