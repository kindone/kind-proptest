//! Model-based stateful testing: action sequences against a reference model.
//!
//! Pattern (from the property-test playbook): `initial → action_sequence →
//! per-action checks`. Each action asserts SUT/model consistency after it runs,
//! so an invariant violation fails the whole sequence, which then shrinks to a
//! minimal reproducing sequence of actions.

use kind_proptest::prelude::*;

// --- Execution budgets ------------------------------------------------------
// Longest action sequence a bug-hunting run builds. Long enough to interleave
// the few state-dependent actions a minimal counterexample needs before
// shrinking drives the sequence back down. The consistency ("correct holds")
// tests keep the library's default length range, since they only need broad
// sampling, not a particular schedule.
const MAX_ACTIONS: usize = 40;
// Runs for a bug-finding + shrinking test: enough that the probabilistic bug
// surfaces and drives to its minimum on effectively every execution.
const BUG_HUNT_RUNS: usize = 800;

/// SUT: a counter that can be told to be buggy (clamps `dec` at zero while the
/// model does not). Model: a plain `i64`.
#[derive(Default)]
struct Counter {
    v: i64,
    clamp_dec_at_zero: bool,
}

fn counter_actions() -> impl Fn(&Counter, &i64) -> BoxGen<Action<Counter, i64>> {
    move |_sut, _model| {
        one_of(vec![
            // inc(n): add a small amount
            int_range(1i64, 5).map(|&n| {
                Action::new(format!("inc({n})"), move |s: &mut Counter, m: &mut i64| {
                    s.v += n;
                    *m += n;
                    assert_eq!(s.v, *m, "counter diverged after inc");
                })
            }),
            // dec: subtract one
            just(Action::new("dec", move |s: &mut Counter, m: &mut i64| {
                if s.clamp_dec_at_zero && s.v == 0 {
                    // BUG: SUT refuses to go negative, model does
                } else {
                    s.v -= 1;
                }
                *m -= 1;
                assert_eq!(s.v, *m, "counter diverged after dec");
            })),
            // reset
            just(Action::new("reset", |s: &mut Counter, m: &mut i64| {
                s.v = 0;
                *m = 0;
                assert_eq!(s.v, *m, "counter diverged after reset");
            })),
        ])
    }
}

// Feature:  a correct SUT/model pair stays consistent for every action sequence.
// Spec:     ∀ seed, ∀ action sequence (default length range): no action's consistency
//           assertion ever fires. (Per-action check — crash/consistency
//           tolerance over long sequences.)
// @type:    stateful  @quality: correctness
#[test]
fn correct_counter_holds_over_all_sequences() {
    stateful(Counter::default, |_| 0i64, counter_actions())
        .seed(1)
        .run();
}

// Feature:  a genuine bug is found and shrunk to the smallest sequence.
// Spec:     the clamp-at-zero bug surfaces, and because a single `dec` from the
//           initial state 0 already diverges (SUT 0, model -1), the minimal
//           reproducing sequence is exactly ["dec"].
// @type:    stateful  @quality: correctness (shrinking)
#[test]
fn buggy_counter_shrinks_to_single_dec() {
    let failure = stateful(
        || Counter {
            v: 0,
            clamp_dec_at_zero: true,
        },
        |_| 0i64,
        counter_actions(),
    )
    .action_count(0, MAX_ACTIONS)
    .seed(2)
    .runs(BUG_HUNT_RUNS)
    .check()
    .unwrap_err();
    assert_eq!(failure.actions, vec!["dec".to_string()], "{failure}");
    assert!(failure.message.contains("diverged after dec"));
}

// Feature:  reproducibility — a fixed seed yields the same minimal sequence.
// Spec:     ∀ two runs with the same seed: identical minimal action sequence.
// @type:    stateful  @quality: reliability
#[test]
fn same_seed_reproduces_minimal_sequence() {
    let run = || {
        stateful(
            || Counter {
                v: 0,
                clamp_dec_at_zero: true,
            },
            |_| 0i64,
            counter_actions(),
        )
        .action_count(0, MAX_ACTIONS)
        .seed(7)
        .check()
        .unwrap_err()
    };
    let (a, b) = (run(), run());
    assert_eq!(a.actions, b.actions);
    assert_eq!(a.message, b.message);
}

/// A map SUT checked against a `BTreeMap` model, exercising element-wise param
/// shrinking (keys/values) alongside member removal.
#[derive(Default)]
struct Dict {
    data: std::collections::BTreeMap<u8, u8>,
    /// BUG when true: overwriting an existing key is ignored.
    ignore_overwrite: bool,
}

fn dict_actions() -> impl Fn(
    &Dict,
    &std::collections::BTreeMap<u8, u8>,
) -> BoxGen<Action<Dict, std::collections::BTreeMap<u8, u8>>> {
    // A deliberately small key space (0..=KEY_MAX) so that two independent puts
    // land on the same key often enough for the overwrite bug to surface.
    const KEY_MAX: u8 = 20;
    const VAL_MAX: u8 = 20;
    |_s, _m| {
        one_of(vec![
            tuple((int_range(0u8, KEY_MAX), int_range(0u8, VAL_MAX))).map(|&(k, v)| {
                Action::new(
                    format!("put({k},{v})"),
                    move |s: &mut Dict, m: &mut std::collections::BTreeMap<u8, u8>| {
                        if s.ignore_overwrite && s.data.contains_key(&k) {
                            // BUG: drop the overwrite
                        } else {
                            s.data.insert(k, v);
                        }
                        m.insert(k, v);
                        assert_eq!(s.data, *m, "dict diverged after put");
                    },
                )
            }),
            int_range(0u8, KEY_MAX).map(|&k| {
                Action::new(
                    format!("remove({k})"),
                    move |s: &mut Dict, m: &mut std::collections::BTreeMap<u8, u8>| {
                        s.data.remove(&k);
                        m.remove(&k);
                        assert_eq!(s.data, *m, "dict diverged after remove");
                    },
                )
            }),
        ])
    }
}

// Feature:  a correct map stays consistent for every sequence of put/remove.
// @type:    stateful  @quality: correctness
#[test]
fn correct_dict_holds() {
    stateful(
        Dict::default,
        |_| std::collections::BTreeMap::new(),
        dict_actions(),
    )
    .seed(3)
    .run();
}

// Feature:  the overwrite bug shrinks to two puts on the same key with
//           different values — the smallest sequence that overwrites.
// Spec:     minimal sequence is exactly [put(k,a), put(k,b)] with a != b; the
//           keys match and it needs exactly two actions.
// @type:    stateful  @quality: correctness (shrinking)
#[test]
fn overwrite_bug_shrinks_to_two_puts_same_key() {
    let failure = stateful(
        || Dict {
            data: Default::default(),
            ignore_overwrite: true,
        },
        |_| std::collections::BTreeMap::new(),
        dict_actions(),
    )
    .action_count(0, MAX_ACTIONS)
    .seed(4)
    .runs(BUG_HUNT_RUNS)
    .check()
    .unwrap_err();

    assert_eq!(failure.actions.len(), 2, "expected two puts, got {failure}");
    // both actions are puts to the same key with differing values
    let parse = |a: &str| -> (u8, u8) {
        let inner = a.strip_prefix("put(").unwrap().strip_suffix(")").unwrap();
        let (k, v) = inner.split_once(',').unwrap();
        (k.parse().unwrap(), v.parse().unwrap())
    };
    let (k0, v0) = parse(&failure.actions[0]);
    let (k1, v1) = parse(&failure.actions[1]);
    assert_eq!(k0, k1, "keys should match: {failure}");
    assert_ne!(v0, v1, "values should differ: {failure}");
    assert!(failure.message.contains("diverged after put"));
}

// ----- state-dependent action generation -----------------------------------
//
// `set(i, v)` is only offered when the list is non-empty, and its index range
// `[0, len)` depends on the current length. Shrinking still reaches the true
// minimum without any bookmark-replay machinery: member removal plus per-action
// parameter shrinking (indices shrink toward 0, which stays in range) plus
// re-execution of every candidate. Actions guard their own preconditions
// (`i < len`), so they stay safe when earlier actions are removed.

type List = Vec<u32>;

fn list_actions() -> impl Fn(&List, &List) -> BoxGen<Action<List, List>> {
    |sut, _m| {
        let push = int_range(0u32, 100).map(|&v| {
            Action::new(format!("push({v})"), move |s: &mut List, m: &mut List| {
                s.push(v);
                m.push(v);
                assert_eq!(s, m, "list diverged after push");
            })
        });
        if sut.is_empty() {
            return push;
        }
        let len = sut.len();
        let set = tuple((int_range(0usize, len - 1), int_range(0u32, 100))).map(move |&(i, v)| {
            Action::new(
                format!("set({i},{v})"),
                move |s: &mut List, m: &mut List| {
                    if i < s.len() {
                        s[i] = v;
                        m[i] = v;
                        // BUG: a non-last set also duplicates the element in the SUT
                        if i + 1 < s.len() {
                            s.push(v);
                        }
                    }
                    assert_eq!(s, m, "list diverged after set");
                },
            )
        });
        one_of(vec![push, set])
    }
}

// Feature:  a state-dependent generator still shrinks to a tight, *valid*
//           minimum. The length-divergence bug needs a non-last set, which needs
//           at least two prior pushes; values and the index all shrink to zero.
// Spec:     minimal sequence is exactly [push(0), push(0), set(0,0)].
// @type:    stateful  @quality: correctness (state-aware shrinking)
#[test]
fn state_dependent_set_bug_shrinks_to_minimum() {
    let failure = stateful(List::new, |_| List::new(), list_actions())
        .action_count(0, MAX_ACTIONS)
        .seed(5)
        .runs(BUG_HUNT_RUNS)
        .check()
        .unwrap_err();
    assert_eq!(
        failure.actions,
        vec![
            "push(0)".to_string(),
            "push(0)".to_string(),
            "set(0,0)".to_string()
        ],
        "{failure}"
    );
    assert!(failure.message.contains("diverged after set"));
}
