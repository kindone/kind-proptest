# Stateful Testing

Some code is best described not by a single input/output property but by how it
*behaves over a sequence of operations* — a counter, a cache, a connection pool,
a data structure. Stateful testing generates random sequences of actions, runs
them against your system under test (SUT) while mirroring them on a simple
reference **model**, and checks that the two agree. On failure it shrinks the
*sequence* to the shortest one that still diverges.

```text
init → [action, action, action, …]        each action advances SUT and model,
                                            then asserts they still agree
```

## The pieces

Call `stateful` with three closures:

```rust
pub fn stateful<S, M>(
    init:    impl Fn() -> S,                          // fresh SUT per run
    model:   impl Fn(&S) -> M,                        // initial model from that SUT
    actions: impl Fn(&S, &M) -> BoxGen<Action<S, M>>, // a generator of valid actions
) -> StatefulProperty<S, M>
```

- `init` builds a fresh SUT for every run and every shrink candidate.
- `model` builds the initial reference model.
- `actions` returns a generator of `Action`s valid in the current state — it
  receives the current SUT and model so it can offer only applicable actions.

An `Action<S, M>` has a name (for the report) and a closure that applies the
operation to both SUT and model and asserts consistency:

```rust
Action::new("inc", move |s: &mut Counter, m: &mut i64| {
    s.increment();
    *m += 1;
    assert_eq!(s.value(), *m, "counter diverged after inc");
})
```

A model-free style is available by using `()` (or any trivial type) as the model
and asserting invariants directly on the SUT.

## A worked example

```rust
use kind_proptest::{gen, gen::Gen, stateful, Action};

#[derive(Default)]
struct Counter { v: i64 }

fn counter_actions() -> impl Fn(&Counter, &i64) -> gen::BoxGen<Action<Counter, i64>> {
    |_sut, _model| {
        gen::one_of(vec![
            gen::int_range(1i64, 5).map(|&n| {
                Action::new(format!("inc({n})"), move |s: &mut Counter, m: &mut i64| {
                    s.v += n;
                    *m += n;
                    assert_eq!(s.v, *m, "diverged after inc");
                })
            }),
            gen::just(Action::new("reset", |s: &mut Counter, m: &mut i64| {
                s.v = 0;
                *m = 0;
                assert_eq!(s.v, *m, "diverged after reset");
            })),
        ])
    }
}

#[test]
fn counter_matches_its_model() {
    stateful(Counter::default, |_| 0i64, counter_actions())
        .seed(1)
        .run();
}
```

## State-dependent actions

Because `actions` sees the current SUT and model, it can offer operations only
when they are valid — for example, `pop` only when a stack is non-empty, or an
index within the current length. The actions themselves should also guard their
preconditions (`if i < s.len()`), so they stay safe when earlier actions are
dropped during shrinking.

```rust
|sut, _model| {
    let push = gen::int_range(0u32, 100).map(|&v| Action::new(format!("push({v})"), move |s: &mut Vec<u32>, m: &mut Vec<u32>| {
        s.push(v); m.push(v); assert_eq!(s, m);
    }));
    if sut.is_empty() {
        return push;                       // no index actions on an empty list
    }
    let len = sut.len();
    let set = gen::tuple((gen::int_range(0usize, len - 1), gen::int_range(0u32, 100))).map(move |&(i, v)| {
        Action::new(format!("set({i},{v})"), move |s: &mut Vec<u32>, m: &mut Vec<u32>| {
            if i < s.len() { s[i] = v; m[i] = v; }
            assert_eq!(s, m);
        })
    });
    gen::one_of(vec![push, set])
}
```

## Running and failures

| Method | Description |
|--------|-------------|
| `.run()` | Runs; panics with a report on failure. |
| `.check()` | Runs; returns `Result<(), StatefulFailure>`. |

`StatefulFailure` carries the shrunk action sequence and more:

| Field | Meaning |
|-------|---------|
| `actions: Vec<String>` | the minimal failing sequence, by action name |
| `message: String` | the assertion that fired |
| `seed`, `run` | reproduction info |
| `original_len` | length of the sequence before shrinking |
| `shrink_steps`, `shrink_stopped_at_budget` | shrink accounting |

```rust
let failure = stateful(/* buggy SUT */ ..).seed(2).check().unwrap_err();
assert_eq!(failure.actions, vec!["dec".to_string()]);   // smallest reproducer
```

## How stateful shrinking works

The runner shrinks the action *sequence*: it removes actions (down to the
minimum length), re-runs every candidate from a fresh `init`, and also shrinks
each action's own parameters. Because actions guard their preconditions and are
re-generated against the replayed state, the shrunk sequence stays valid. The
result is the shortest sequence of the simplest actions that still diverges.

## Configuration

| Method | Default |
|--------|---------|
| `.action_count(min, max)` | `0..=50` |
| `.seed(u64)` | clock / `KIND_PROPTEST_SEED` |
| `.runs(usize)` | 200 |
| `.max_shrink_steps(usize)` | 100_000 |

```rust
stateful(init, model, actions)
    .action_count(0, 40)
    .runs(500)
    .seed(7)
    .run();
```

## Related topics

- [Property API Reference](PropertyAPI.md) — the shared seed / run / shrink config.
- [Concurrency testing](ConcurrencyTesting.md) — sequences run across threads.
- [Shrinking](Shrinking.md) — the general shrinking model.
