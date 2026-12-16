# Concurrency Testing

Concurrency testing checks that a shared, synchronized structure stays correct
when several threads operate on it at once. The runner generates a *front*
sequence (run first, single-threaded, to set up state) and one *rear* sequence
per worker thread (run concurrently). It executes each case many times to shake
out a losing interleaving, and on failure shrinks the sequences to a small
reproducer.

```text
          ┌─ rear 0 ─┐
 front ──→├─ rear 1 ─┤→ postcheck (final-state invariant)
          └─ rear 2 ─┘
   setup    run concurrently
```

## The pieces

Call `concurrent` with two closures:

```rust
pub fn concurrent<S>(
    init:    impl Fn() -> S,                 // fresh shared SUT per case
    actions: impl Fn() -> BoxGen<CcAction<S>>, // a generator of actions
) -> ConcurrentProperty<S>
where S: Send + Sync + 'static
```

The SUT `S` must be `Send + Sync` — it is shared across threads behind an
`Arc`, so it carries its own synchronization (a `Mutex`, atomics, a lock-free
structure). A `CcAction<S>` has a name and a closure taking `&S` (shared, not
`&mut`):

```rust
CcAction::new(format!("push({v})"), move |m: &Mutex<Vec<u8>>| {
    m.lock().unwrap().push(v);
})
```

## A worked example

```rust
use kind_proptest::{gen, gen::Gen, concurrent, CcAction};
use std::sync::Mutex;

#[test]
fn mutex_vec_keeps_every_concurrent_push() {
    concurrent(
        || Mutex::new(Vec::<u8>::new()),
        || gen::int_range(0u8, 255).map(|&v| {
            CcAction::new(format!("push({v})"), move |m: &Mutex<Vec<u8>>| {
                m.lock().unwrap().push(v);
            })
        }),
    )
    .threads(4)
    .postcheck(|m: &Mutex<Vec<u8>>| {
        // some final-state invariant checked after the workers join
        assert!(m.lock().unwrap().len() <= 1024);
    })
    .run();
}
```

## The postcheck

`.postcheck(|&S|)` installs a final-state invariant, checked once after all
workers join. A panic there is a failure. This is where you compare the SUT to a
model of what *any* valid interleaving should produce — for commutative
operations, the order-independent result.

## Finding and reporting a race

A genuine data race (e.g. a non-atomic read-modify-write) makes `.check()`
return a `ConcurrentFailure` whose report names the schedule:

| Field | Meaning |
|-------|---------|
| `front: Vec<String>` | the setup sequence |
| `rears: Vec<Vec<String>>` | one action sequence per thread |
| `message: String` | the invariant that failed |
| `seed`, `run`, `shrink_steps`, `shrink_stopped_at_budget` | reproduction / shrink info |

```rust
let failure = concurrent(init, actions)
    .threads(4)
    .retries(40)                 // a race is probabilistic; retry to provoke it
    .postcheck(/* detects lost updates */ ..)
    .check()
    .unwrap_err();
assert_eq!(failure.rears.len(), 4);          // one rear sequence per thread
```

## Running and configuration

| Method | Description | Default |
|--------|-------------|---------|
| `.threads(n)` | worker threads (rear sequences); ≥ 2 for real interleaving | 4 |
| `.action_count(min, max)` | length range for the front and each rear | `0..=16` |
| `.retries(n)` | executions per case, hunting a failing interleaving | 30 |
| `.postcheck(\|&S\|)` | final-state invariant | none |
| `.seed(u64)` | reproducibility | clock / env |
| `.runs(usize)` | generated cases | 100 |
| `.max_shrink_steps(usize)` | shrink ceiling | 100_000 |
| `.run()` / `.check()` | execute; panic / return `Result<(), ConcurrentFailure>` | — |

A run spawns roughly `runs × retries × threads` OS threads, so keep budgets
modest by default and scale them up locally to chase rarer interleavings. A race
is probabilistic: a higher `retries` makes it reproduce more reliably, while a
correctly synchronized structure passes at low `retries`.

## Related topics

- [Stateful testing](StatefulTesting.md) — sequence generation and shrinking, single-threaded.
- [Property API Reference](PropertyAPI.md) — shared seed / run / shrink config.
