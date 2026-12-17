//! Shrink-tree contracts for containers, checked as property tests over
//! generated inputs. Extends the ideas in cppproptest's
//! `test_shrink_tree_contracts.cpp` (minimum size, no duplicate values).
//!
//! | contract     | meaning                                                     |
//! |--------------|-------------------------------------------------------------|
//! | domain       | every node satisfies the generator's constraints            |
//! | progress     | every child is strictly simpler than its parent, so no      |
//! |              | value repeats along a path and shrinking terminates         |
//! | uniqueness   | removal-only trees hold each value exactly once             |
//! | reachability | every valid simpler value is somewhere in the tree          |
//! | minimality   | the shrunk result has no failing one-step simplification    |

mod common;
use common::SWEEP_SEEDS;
use kind_proptest::prelude::*;
use kind_proptest::shrinker::integral::shrink_integral;
use kind_proptest::shrinker::listlike::shrink_vector;
use kind_proptest::shrinker::string::shrink_string;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;

// --- Execution budgets ------------------------------------------------------
// Random shrink-trees walked per contract. Each run fully enumerates one tree,
// and the helper generators below use deliberately *small* domains (short
// lengths, tiny value ranges) so that 2^len subset enumeration and whole-tree
// walks stay cheap. Keeping the domains small is what makes exhaustive
// comparison against a hand-computed oracle tractable.
const TREE_SAMPLES: usize = 100;
// The minimality sweeps assert only on runs that actually produce a
// counterexample, so they sample more widely to collect enough failing cases.
const MINIMALITY_SAMPLES: usize = 300;

/// Upper bound on nodes any walk will visit. Not a contract — a safety valve so
/// a shrinker bug that made a tree blow up fails loudly instead of hanging.
const NODE_BUDGET: usize = 2_000_000;

/// Walks the whole tree, checking `step(parent, child)` on every edge. A strict
/// order as `step` also proves that no value repeats along a path. Returns
/// every node value (preorder).
/// Fails if the tree is larger than the budget, so coverage is never partial.
fn walk<T: Clone + PartialEq + Debug + 'static>(
    root: &Shrinkable<T>,
    step: &dyn Fn(&T, &T) -> bool,
) -> Vec<T> {
    fn go<T: Clone + PartialEq + Debug + 'static>(
        node: &Shrinkable<T>,
        step: &dyn Fn(&T, &T) -> bool,
        out: &mut Vec<T>,
    ) {
        assert!(out.len() < NODE_BUDGET, "shrink tree exceeds node budget");
        out.push(node.value().clone());
        for child in node.shrinks() {
            assert!(
                step(node.value(), child.value()),
                "not simpler: {:?} -> {:?}",
                node.value(),
                child.value()
            );
            go(&child, step, out);
        }
    }
    let mut out = vec![];
    go(root, step, &mut out);
    out
}

/// Like [`walk`], but explores each distinct value's subtree only once and
/// returns the set of reachable values. Element-wise shrink trees reach each
/// value along many paths, so a full preorder walk is exponential; reachability
/// only cares about the distinct values, and every edge's `step` is still
/// checked. Used where the tree is large.
fn walk_distinct<T: Clone + Ord + Debug + 'static>(
    root: &Shrinkable<T>,
    step: &dyn Fn(&T, &T) -> bool,
) -> BTreeSet<T> {
    fn go<T: Clone + Ord + Debug + 'static>(
        node: &Shrinkable<T>,
        step: &dyn Fn(&T, &T) -> bool,
        seen: &mut BTreeSet<T>,
    ) {
        assert!(seen.len() < NODE_BUDGET, "shrink tree exceeds node budget");
        for child in node.shrinks() {
            assert!(
                step(node.value(), child.value()),
                "not simpler: {:?} -> {:?}",
                node.value(),
                child.value()
            );
            if seen.insert(child.value().clone()) {
                go(&child, step, seen);
            }
        }
    }
    let mut seen = BTreeSet::new();
    seen.insert(root.value().clone());
    go(root, step, &mut seen);
    seen
}

/// `child` is `parent` with members removed and/or values lowered (towards 0).
fn dominated(child: &[u8], parent: &[u8]) -> bool {
    let mut rest = parent.iter();
    child.iter().all(|c| rest.any(|p| c <= p))
}

fn strictly_simpler_list(parent: &Vec<u8>, child: &Vec<u8>) -> bool {
    child != parent && dominated(child, parent)
}

/// Every subsequence of `items` with at least `min` members.
fn subsequences<T: Clone>(items: &[T], min: usize) -> Vec<Vec<T>> {
    (0..1u32 << items.len())
        .map(|mask| {
            (0..items.len())
                .filter(|i| mask >> i & 1 == 1)
                .map(|i| items[i].clone())
                .collect::<Vec<T>>()
        })
        .filter(|s| s.len() >= min)
        .collect()
}

/// Every vector obtained from `v` by removing members (down to `min`) and
/// lowering values.
fn all_simplifications(v: &[u8], min: usize) -> BTreeSet<Vec<u8>> {
    let mut out = BTreeSet::new();
    for sub in subsequences(v, min) {
        let mut acc: Vec<Vec<u8>> = vec![vec![]];
        for x in sub {
            acc = acc
                .iter()
                .flat_map(|prefix| {
                    (0..=x).map(move |y| {
                        let mut next = prefix.clone();
                        next.push(y);
                        next
                    })
                })
                .collect();
        }
        out.extend(acc);
    }
    out
}

fn list_tree(v: &[u8], min: usize, elementwise: bool) -> Shrinkable<Vec<u8>> {
    shrink_vector(
        v.iter().map(|x| shrink_integral(*x)).collect(),
        min,
        elementwise,
        true,
    )
}

/// A generated list together with a valid `min_len` for it.
fn list_and_min(max_len: usize, max_value: u8) -> BoxGen<(Vec<u8>, usize)> {
    vec_of(int_range(0u8, max_value), 0, max_len).flat_map(|v| {
        let v = v.clone();
        int_range(0, v.len()).map(move |min| (v.clone(), *min))
    })
}

/// Accepts every edge, for contracts that only care which values exist.
fn any_step<T>(_: &T, _: &T) -> bool {
    true
}

// ---- lists ---------------------------------------------------------------

#[test]
fn list_removal_tree_holds_each_subsequence_exactly_once() {
    // distinct members, so different subsequences are different values
    let input = int_range(0usize, 7).flat_map(|n| {
        int_range(0, *n).map({
            let n = *n;
            move |min| (n, *min)
        })
    });
    Property::new()
        .seed(1)
        .runs(TREE_SAMPLES)
        .run(input, |(n, min)| {
            let v: Vec<u8> = (1..=*n as u8).collect();
            let mut seen = walk(&list_tree(&v, *min, false), &strictly_simpler_list);
            assert_eq!(seen[0], v, "root is the generated value");
            seen.sort();
            let mut want = subsequences(&v, *min);
            want.sort();
            assert_eq!(seen, want);
        });
}

#[test]
fn list_tree_reaches_exactly_the_valid_simplifications() {
    Property::new()
        .seed(2)
        .runs(TREE_SAMPLES)
        .run(list_and_min(3, 3), |(v, min)| {
            let seen = walk_distinct(&list_tree(v, *min, true), &strictly_simpler_list);
            assert_eq!(seen, all_simplifications(v, *min));
        });
}

#[test]
fn list_nodes_offer_every_element_shrink() {
    Property::new()
        .seed(3)
        .runs(TREE_SAMPLES)
        .run(list_and_min(4, 6), |(v, min)| {
            let root = list_tree(v, *min, true);
            // check the root and its children (which include non-leaf removals)
            for node in std::iter::once(root.clone()).chain(root.shrinks()) {
                let value = node.value().clone();
                let children: BTreeSet<Vec<u8>> =
                    node.shrinks().map(|c| c.value().clone()).collect();
                for (i, x) in value.iter().enumerate() {
                    for smaller in shrink_integral(*x).shrinks() {
                        let mut want = value.clone();
                        want[i] = *smaller.value();
                        assert!(
                            children.contains(&want),
                            "{value:?} does not offer {want:?}"
                        );
                    }
                }
            }
        });
}

// ---- strings -------------------------------------------------------------

/// A length up to 7 and a `min_len` for it.
fn len_and_min() -> BoxGen<(usize, usize)> {
    int_range(0usize, 7).flat_map(|n| {
        let n = *n;
        int_range(0, n).map(move |min| (n, *min))
    })
}

fn string_tree(n: usize, min: usize) -> (String, Shrinkable<String>) {
    let s: String = "abcdefg".chars().take(n).collect();
    let tree = shrink_string(s.chars().collect(), min);
    (s, tree)
}

#[test]
fn string_tree_reaches_exactly_the_valid_substrings() {
    Property::new()
        .seed(4)
        .runs(TREE_SAMPLES)
        .run(len_and_min(), |(n, min)| {
            let (s, tree) = string_tree(*n, *min);
            let seen: BTreeSet<String> = walk(&tree, &any_step).into_iter().collect();
            let want: BTreeSet<String> = (0..=s.len())
                .flat_map(|i| (i..=s.len()).map(move |j| (i, j)))
                .filter(|(i, j)| j - i >= *min)
                .map(|(i, j)| s[i..j].to_string())
                .collect();
            assert_eq!(seen, want);
        });
}

#[test]
fn string_tree_only_gets_shorter() {
    Property::new()
        .seed(4)
        .runs(TREE_SAMPLES)
        .run(len_and_min(), |(n, min)| {
            let (_, tree) = string_tree(*n, *min);
            let shorter = |p: &String, c: &String| c.len() < p.len() && p.contains(c.as_str());
            walk(&tree, &shorter);
        });
}

// ---- sets and maps (through the generators) ------------------------------

#[test]
fn set_tree_holds_each_valid_subset_exactly_once() {
    let input = tuple((int_range(0u64, u64::MAX), int_range(0usize, 4)));
    Property::new()
        .seed(5)
        .runs(TREE_SAMPLES)
        .run(input, |(seed, min)| {
            let g = btree_set_of(int_range(0u8, 30), *min, 6);
            let tree = g.generate(&mut Random::new(*seed));
            let root: Vec<u8> = tree.value().iter().copied().collect();
            let fewer = |p: &BTreeSet<u8>, c: &BTreeSet<u8>| c.len() < p.len() && c.is_subset(p);
            let mut seen: Vec<Vec<u8>> = walk(&tree, &fewer)
                .iter()
                .map(|s| s.iter().copied().collect())
                .collect();
            seen.sort();
            let mut want = subsequences(&root, *min);
            want.sort();
            assert_eq!(seen, want);
        });
}

type Map = BTreeMap<u8, u8>;

/// Fewer entries, or the same number with a smaller sum of keys and values.
fn simpler_map(parent: &Map, child: &Map) -> bool {
    let weight = |m: &Map| {
        (
            m.len(),
            m.iter().map(|(k, v)| *k as u32 + *v as u32).sum::<u32>(),
        )
    };
    weight(child) < weight(parent)
}

/// A seed and a `min_len`; few keys and small values, so key shrinks collide.
fn seed_and_min() -> BoxGen<(u64, usize)> {
    tuple((int_range(0u64, u64::MAX), int_range(0usize, 3)))
}

fn map_tree(seed: u64, min: usize) -> Shrinkable<Map> {
    btree_map_of(int_range(0u8, 3), int_range(0u8, 2), min, 3).generate(&mut Random::new(seed))
}

#[test]
fn map_tree_is_bounded_and_reaches_submaps_and_smaller_values() {
    Property::new()
        .seed(6)
        .runs(TREE_SAMPLES)
        .run(seed_and_min(), |(seed, min)| {
            let tree = map_tree(*seed, *min);
            let root = tree.value().clone();
            let seen: BTreeSet<Map> = walk_distinct(&tree, &any_step);

            assert!(seen
                .iter()
                .all(|m| m.len() >= *min && m.len() <= root.len()));
            let entries: Vec<(u8, u8)> = root.clone().into_iter().collect();
            for sub in subsequences(&entries, *min) {
                assert!(seen.contains(&sub.into_iter().collect::<Map>()));
            }
            for (k, v) in &entries {
                for smaller in 0..*v {
                    let mut want = root.clone();
                    want.insert(*k, smaller);
                    assert!(seen.contains(&want), "{root:?} never reaches {want:?}");
                }
            }
        });
}

#[test]
fn map_tree_always_progresses() {
    Property::new()
        .seed(6)
        .runs(TREE_SAMPLES)
        .run(seed_and_min(), |(seed, min)| {
            walk_distinct(&map_tree(*seed, *min), &simpler_map);
        });
}

// ---- aggregate (dependent chain) ------------------------------------------

/// Builds a dependent-chain shrinkable from explicit element values, each using
/// the integral shrinker (target 0), exactly as `aggregate` does internally.
///
/// NOTE: these two `aggregate_tree_*` tests are *white-box* — they exercise the
/// `shrink_aggregate` shrinker directly rather than through the public
/// `aggregate` generator, so they can feed fixed chains and assert the tree
/// structure precisely. The black-box behaviour of `aggregate` (valid chains,
/// minimal prefix) is covered in `tests/generators.rs`; keep both.
fn aggregate_tree(values: &[i32], min: usize) -> Shrinkable<Vec<i32>> {
    use kind_proptest::shrinker::listlike::shrink_aggregate;
    shrink_aggregate(values.iter().map(|x| shrink_integral(*x)).collect(), min)
}

/// A random chain and a `min_size` within its length.
fn chain_and_min() -> BoxGen<(Vec<i32>, usize)> {
    chain(vec_of(int_range(-30i32, 30), 1, 8), |v| {
        int_range(0usize, v.len())
    })
}

/// Progress: every edge strictly decreases `(length, |last element|)`. Length
/// shrinks drop a whole element; last-element shrinks reduce the final
/// magnitude toward zero. So the tree is well-founded and shrinking terminates.
#[test]
fn aggregate_tree_always_progresses() {
    let measure = |v: &Vec<i32>| (v.len(), v.last().map(|x| x.unsigned_abs()).unwrap_or(0));
    let step = move |p: &Vec<i32>, c: &Vec<i32>| measure(c) < measure(p);
    Property::new()
        .seed(21)
        .runs(TREE_SAMPLES)
        .run(chain_and_min(), move |(v, min)| {
            walk_distinct(&aggregate_tree(v, *min), &step);
        });
}

/// Domain: a dependent chain only ever shrinks to a *prefix*, optionally with a
/// smaller last element. Every reached node keeps `min_size ≤ len ≤ original`,
/// and its leading `len-1` positions are exactly the original chain's — no
/// interior element is dropped or altered.
#[test]
fn aggregate_tree_keeps_every_prefix_element_fixed() {
    Property::new()
        .seed(22)
        .runs(TREE_SAMPLES)
        .run(chain_and_min(), |(v, min)| {
            for node in walk_distinct(&aggregate_tree(v, *min), &any_step) {
                assert!(node.len() >= *min && node.len() <= v.len(), "{node:?}");
                if !node.is_empty() {
                    let keep = node.len() - 1;
                    assert_eq!(node[..keep], v[..keep], "prefix element changed: {node:?}");
                }
            }
        });
}

// ---- minimality of what the runner reports --------------------------------

/// Failing predicates: (kind, threshold).
fn fails(kind: u8, k: u32, v: &[u8]) -> bool {
    match kind {
        0 => v.len() as u32 >= k % 5,
        1 => v.iter().map(|x| *x as u32).sum::<u32>() >= k,
        2 => v.iter().filter(|x| **x as u32 >= k % 40).count() >= 2,
        _ => v.windows(2).any(|w| w[0] as u32 > w[1] as u32 + k % 10),
    }
}

/// Shrinks a random failing list and hands the reported result to `check`.
/// Guards that at least one counterexample was actually produced, so the
/// minimality assertions can never pass vacuously if generation stops failing.
fn for_shrunk_lists(check: impl Fn(u8, u32, &[u8])) {
    use std::cell::Cell;
    let failures = Cell::new(0u32);
    let input = tuple((
        int_range(0u64, u64::MAX),
        int_range(0u8, 3),
        int_range(0u32, 100),
    ));
    Property::new()
        .seed(7)
        .runs(MINIMALITY_SAMPLES)
        .run(input, |(seed, kind, k)| {
            let inner = Property::new().seed(*seed);
            let list = vec_of(int_range(0u8, 50), 0, 8);
            if let Err(failure) = inner.check(list, |v| !fails(*kind, *k, v)) {
                failures.set(failures.get() + 1);
                check(*kind, *k, &failure.shrunk);
            }
        });
    assert!(
        failures.get() > 0,
        "no counterexample was produced; minimality went unchecked"
    );
}

#[test]
fn shrunk_list_has_no_removable_member() {
    for_shrunk_lists(|kind, k, v| {
        for i in 0..v.len() {
            let mut removed = v.to_vec();
            removed.remove(i);
            assert!(
                !fails(kind, k, &removed),
                "{v:?}: can still remove index {i}"
            );
        }
    });
}

#[test]
fn shrunk_list_has_no_lowerable_value() {
    for_shrunk_lists(|kind, k, v| {
        for i in 0..v.len() {
            for smaller in shrink_integral(v[i]).shrinks() {
                let mut lowered = v.to_vec();
                lowered[i] = *smaller.value();
                assert!(
                    !fails(kind, k, &lowered),
                    "{v:?}: can still lower to {lowered:?}"
                );
            }
        }
    });
}

#[test]
fn shrunk_string_cannot_be_trimmed_at_either_end() {
    use std::cell::Cell;
    let checked = Cell::new(0u32);
    let input = tuple((
        int_range(0u64, u64::MAX),
        int_range(0u8, 2),
        int_range(0u32, 100),
    ));
    Property::new()
        .seed(8)
        .runs(MINIMALITY_SAMPLES)
        .run(input, |(seed, kind, k)| {
            // failing predicates over strings made of a, b and c
            let fails = |s: &str| match kind {
                0 => s.len() as u32 >= k % 7,
                1 => s.matches('a').count() as u32 > k % 3,
                _ => s.contains(["ab", "bc", "ca"][*k as usize % 3]),
            };
            let strings = string_of(char_range('a', 'c'), 0, 10);
            if let Err(f) = Property::new().seed(*seed).check(strings, |s| !fails(s)) {
                let s = f.shrunk;
                if !s.is_empty() {
                    checked.set(checked.get() + 1);
                    assert!(!fails(&s[1..]), "{s:?}: first char can go");
                    assert!(!fails(&s[..s.len() - 1]), "{s:?}: last char can go");
                }
            }
        });
    assert!(
        checked.get() > 0,
        "no non-empty counterexample was produced; minimality unchecked"
    );
}

#[test]
fn shrunk_tuple_has_no_lowerable_component() {
    use std::cell::Cell;
    let checked = Cell::new(0u32);
    let input = tuple((
        int_range(0u64, u64::MAX),
        int_range(0u8, 2),
        int_range(0u32, 60),
    ));
    Property::new()
        .seed(9)
        .runs(MINIMALITY_SAMPLES)
        .run(input, |(seed, kind, k)| {
            // predicates that couple the components
            let fails = |a: u8, b: u8, c: u8| match kind {
                0 => a as u32 > b as u32 + k,
                1 => a as u32 + b as u32 + c as u32 >= *k,
                _ => c > b && a as u32 >= *k,
            };
            let g = tuple((
                int_range(0u8, 100),
                int_range(0u8, 100),
                int_range(0u8, 100),
            ));
            let Err(f) = Property::new()
                .seed(*seed)
                .check(g, |(a, b, c)| !fails(*a, *b, *c))
            else {
                return;
            };
            checked.set(checked.get() + 1);
            let (a, b, c) = *f.shrunk;
            for x in shrink_integral(a).shrinks() {
                assert!(
                    !fails(*x.value(), b, c),
                    "({a},{b},{c}): a can be {}",
                    x.value()
                );
            }
            for x in shrink_integral(b).shrinks() {
                assert!(
                    !fails(a, *x.value(), c),
                    "({a},{b},{c}): b can be {}",
                    x.value()
                );
            }
            for x in shrink_integral(c).shrinks() {
                assert!(
                    !fails(a, b, *x.value()),
                    "({a},{b},{c}): c can be {}",
                    x.value()
                );
            }
        });
    assert!(
        checked.get() > 0,
        "no counterexample was produced; minimality unchecked"
    );
}

#[test]
fn shrunk_nested_list_is_minimal() {
    // The bug: "fewer than MIN_TOTAL elements in total". The simplest failure is
    // therefore exactly MIN_TOTAL elements, each inner list non-empty, all zeros.
    const MIN_TOTAL: usize = 4;
    // needs both outer and inner removals and then value shrinks
    let mut checked = 0u32;
    for seed in 0..SWEEP_SEEDS {
        let g = vec_of(vec_of(int_range(0u8, 100), 0, 5), 0, 5);
        let result = Property::new()
            .seed(seed)
            .check(g, |v| v.iter().map(|x| x.len()).sum::<usize>() < MIN_TOTAL);
        if let Err(f) = result {
            checked += 1;
            assert_eq!(
                f.shrunk.iter().map(|x| x.len()).sum::<usize>(),
                MIN_TOTAL,
                "{:?}",
                f.shrunk
            );
            assert!(f.shrunk.iter().all(|x| !x.is_empty()), "{:?}", f.shrunk);
            assert!(f.shrunk.iter().flatten().all(|x| *x == 0), "{:?}", f.shrunk);
        }
    }
    assert!(
        checked > 0,
        "no counterexample was produced; minimality unchecked"
    );
}

/// A long list of large values. Whole-list lockstep shrinking must drive every
/// element to its minimum without exhausting the shrink-step budget — the
/// one-element-at-a-time sweep left such lists only partly shrunk.
#[test]
fn long_list_of_large_values_shrinks_fully_within_budget() {
    // Long enough and valued high enough that the old one-element-at-a-time
    // sweep ran out of shrink budget before reaching the minimum; whole-list
    // lockstep shrinking must still finish.
    const LIST_LEN: usize = 200;
    const LARGE_VALUE_CAP: u32 = 1_000_000;

    // Fixed length (min == max): no removals, so only element-wise shrinking
    // can minimise the counterexample.
    let gen = vec_of(int_range(0u32, LARGE_VALUE_CAP), LIST_LEN, LIST_LEN);
    let failure = Property::new()
        .seed(123)
        .check(gen, |v| v.iter().all(|&x| x == 0))
        .expect_err("a random long list is not all zeros");
    let shrunk: &Vec<u32> = &failure.shrunk;
    assert_eq!(shrunk.len(), LIST_LEN, "length is fixed at {LIST_LEN}");
    // Minimal failing value: exactly one element is 1, the rest 0.
    assert_eq!(
        shrunk.iter().filter(|&&x| x != 0).count(),
        1,
        "not minimal: {shrunk:?}"
    );
    assert_eq!(
        shrunk.iter().copied().max().unwrap(),
        1,
        "the one nonzero is 1"
    );
    assert!(
        failure.shrink_steps < DEFAULT_MAX_SHRINK_STEPS,
        "exhausted the shrink-step budget: {} steps",
        failure.shrink_steps
    );
}
