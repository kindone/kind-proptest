# Differences from cppproptest

`kind-proptest` is a port of [cppproptest](https://github.com/kindone/cppproptest2),
but it is not a line-for-line translation. Where Rust idioms, the shrinking
philosophy (greedy, simplest-first, logarithmic jumps), or bugs found along the
way justified it, behaviour diverges. Every divergence below is intentional and
covered by tests. Shrink-*tree* differences never affect the cross-port contract
tests in `tests/shrink_contracts.rs`; distribution-only differences change which
values are generated, not how they shrink.

## Shrinkers

- **List element-wise shrinking is offered at every node**, as a whole-list
  *lockstep* step (cppproptest's `shrinkBulk(_, 0, 0)`) followed by a
  one-at-a-time sweep, chained to member removal with `concat` (not `andThen`).
  cppproptest wires the lockstep step more narrowly and gates element shrinks
  behind removal exhaustion; here a long uniform counterexample collapses toward
  its target in O(depth) steps and single-element shrinks stay reachable from
  every node.
- **Integral shrinking targets any value**, not just zero — the binary search is
  generalised so range/offset generators reuse one shrinker.
- **The runner never tries a value twice** (global dedup by `Debug` text), so the
  redundant paths created by offering removal + element shrinks everywhere cost
  nothing.

## Bugs fixed here (and upstreamed to cppproptest/js/python)

- A string shrink step could make the string *longer*; fixed.
- `minSize > 0` strings/containers could not reach all valid shorter values; fixed.
- A map could shrink to itself after two keys collided; collisions are discarded.
- List element-wise shrinking used `andThen` (only after removal exhaustion)
  instead of `concat`; fixed so value shrinks are reachable while removals remain.

## Generators

- **Edge-value bias applies to any range.** cppproptest biases toward boundary
  values (0, ±1, ±2, type extremes) only when the range is the *full* type range
  — its code flags this with a `// TODO: trueProb arg for boundary values`. Here
  the 30%-of-the-time edge set also includes the requested range's own endpoints
  and their neighbours, so off-by-one bugs at custom bounds are hit often.
  Distribution-only: shrinking is unchanged. `char_range` and the string
  generators inherit this through `int_range`.
- **Distinct-generation budget scales with size.** cppproptest caps distinct
  element/key generation at a flat 1024 attempts, but its default max container
  size is 200 — above the coupon-collector expectation (`target · ln target ≈
  1175`) for a dense set, so full-size dense sets fail there more often than not.
  Here the budget is `≈ 6 · target · log2(target)` (1024 floor): feasible dense
  requests fill reliably, impossible ones still fail fast.

## Combinators

- **`aggregate`/`accumulate` use chain-aware shrinking via `concat`.** A dependent
  chain shrinks length by dropping a suffix (only a prefix is a valid chain) and
  then shrinks the last element; offering the last-element shrinks with `concat`
  (not cppproptest's `andThen`) makes them reachable at every length, not only
  once length can no longer shrink.
- **No `construct` combinator.** Rust has no variadic constructor; `tuple(...)
  .map(ctor)` covers it, and `#[derive(Arbitrary)]` generates exactly that.

## Derive macros

- **`#[derive(Arbitrary)]` instead of hand-written `Arbitrary<T>` specialisations.**
  cppproptest registers a per-type `Arbitrary<T>` and builds composite generators
  with `construct<T>(gens…)`. Rust has no reflection but has proc-macros, so here
  an `Arbitrary` trait (`fn arbitrary() -> BoxGen<Self>`) has built-in impls for
  the primitives/containers, and the derive composes a struct's fields with
  `tuple(...).map(...)` — the same role `construct` played, generated at compile
  time (as the `arbitrary` / `proptest` crates do). Values shrink field-by-field
  for free.
- **Enums derive too.** Each variant becomes its own generator (`just` for a
  fieldless variant, `tuple(...).map(ctor)` for data variants). A non-recursive
  enum combines its variants with `one_of`: uniform choice, and shrinking stays
  *within* the chosen variant (fields minimise, but one variant is never
  rewritten into another).
- **Recursive enums are size-bounded and collapse when shrinking.** A variant
  whose field mentions the enum (e.g. `Cons(u8, Box<Self>)`) is detected
  syntactically; such variants are split from the base cases and the generator
  is built with a new `recursive(base, rec)` combinator. Generation draws from a
  shared per-value budget of `RECURSION_SIZE_BUDGET` recursive nodes — a *size*
  budget spent globally across siblings, not a depth limit — so the total stays
  bounded even for a branch-heavy type like `Node(Box<Self>, Box<Self>)` or
  `Vec<Self>`, and the per-step coin flip keeps most values small. cppproptest
  instead leans on a hand-written `size`/base-case in the `Arbitrary`
  specialisation. Shrinking prepends the base cases as the first (simplest)
  candidates, so a deep value collapses toward a base case before its fields are
  touched — giving cross-variant shrinking that plain `one_of` does not. A
  recursive enum with no base case is a compile error.
- **Field generator overrides via an attribute.** `#[proptest(gen = EXPR)]` on a
  struct field or enum-variant field swaps in a custom `Gen` (e.g.
  `#[proptest(gen = int_range(1, 10))]`) in place of the field's `Arbitrary`
  default. The override shrinks like any other field. This is the Rust analogue
  of cppproptest passing explicit per-argument generators to `construct<T>(...)`.
- **Variant weights via an attribute.** `#[proptest(weight = N)]` on an enum
  variant sets its relative selection frequency (default `1`, and `0` is never
  generated). A non-recursive enum switches from `one_of` to the normalised
  `one_of_weighted`; a recursive enum carries the weights into `recursive`, so
  weighting the recursive variant heavier makes larger values (bounded by the
  size budget) — a reachable base variant with non-zero weight is required.
- **Pinned fields via an attribute.** `#[proptest(default)]` (or
  `#[proptest(default = EXPR)]`) on a struct field or variant field fixes it to
  a constant (`Default::default()`, or `EXPR`): it is never generated, never
  shrunk, needs no `Arbitrary` impl, and does not count toward the 6-field
  tuple limit — the escape hatch for a non-`Arbitrary` field (a handle,
  `PhantomData`, third-party type) or a value you want held fixed while fuzzing
  the rest. `gen` and `default` are mutually exclusive (a field is generated or
  pinned). We deliberately did *not* add a `skip` keyword: on a field it would
  duplicate `default`, and on a variant it would duplicate `weight = 0` — one
  spelling per concept.
- **Smart generic bounds.** The derive bounds `Arbitrary + Clone` only on the
  type parameters that a *generated* field uses; a parameter appearing solely in
  pinned fields (e.g. `PhantomData<T>`) gets a bare `'static` bound, so a type
  like `struct Tagged<T> { v: u32, #[proptest(default)] _p: PhantomData<T> }`
  can be instantiated with a `T` that is not `Arbitrary`. (serde-style "bound
  only what you use", without a manual `bound = "..."` escape hatch.)

## Stateful testing

- **Shrinking removes middle actions.** cppproptest only suffix-prunes an action
  sequence and relies on its "PrefixParams" phase (regenerating each middle action
  from a per-slot RNG bookmark against the replayed prefix) to keep middle actions
  valid. Here the ordinary list shrinker removes any member, and every candidate
  is **re-executed from a fresh initial state**, so only sequences that still
  reproduce the failure survive. Actions are expected to be self-contained (guard
  their own preconditions).
- **No bookmark replay.** Porting cppproptest's PrefixParams phase was tried and
  reverted: under this crate's greedy, globally-deduplicating shrinker it regresses
  minimisation. Regenerating a slot from its bookmark reproduces the slot's
  *original* (un-shrunk) action, whose shrink tree overshoots an already-minimised
  slot and traps the search one step short of the minimum. Membership-wise removal
  + re-run already reaches valid minimal sequences without it. See the
  "Why no bookmark replay" note in `src/stateful.rs`.

## Concurrency testing

- **Shared SUT is `Send + Sync`; actions take `&S`.** cppproptest passes a mutable
  `ObjectType&` to every thread and relies on the structure being internally
  synchronised (a data race otherwise). Rust forbids sharing `&mut` across
  threads, so `CcAction` is `Fn(&S) + Send + Sync` and the SUT supplies its own
  synchronisation (`Mutex`, atomics, lock-free). Only actions and state cross
  threads; the shrink tree stays single-threaded, so `Shrinkable` need not change.
- **Front + rear execution with a start barrier and best-effort retries.** A
  sequential front sets up shared state, then `threads` rear sequences run on
  worker threads released together from a `Barrier`. Each case is executed
  `retries` times because an interleaving bug is probabilistic; shrinking is
  therefore best-effort. A final `postcheck(&S)` validates consistency.
- **State-independent action generation** (the live concurrent state is racing),
  versus cppproptest's state-threaded rear generation against simulated copies.

## Implementation

- **`Shrinkable` is `Rc`-based and single-threaded.** cppproptest uses
  `shared_ptr` + type-erased `Any`; here each node is `Rc<T>` + lazy shrink
  closures. A `Send + Sync` (`Arc`) variant for concurrency testing is future work.
- **Failures are reported, not thrown.** `Property::check` returns a
  `PropertyFailure` (with `shrink_stopped_at_budget` when the step budget cut
  shrinking short — cppproptest has no such flag); `run`/`for_all` panic with a
  readable, seed-reproducible report.
