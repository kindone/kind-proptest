//! Sets and maps. Elements (or keys) are generated distinct, so the generated
//! size is exact; shrinking never drops below `min_len`.

use crate::gen::{zip_shrinkable, BoxGen, Gen};
use crate::random::Random;
use crate::shrinkable::Shrinkable;
use crate::shrinker::listlike::shrink_vector;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::Hash;

/// Draws `target` values whose identity (as judged by `is_new`) is distinct.
/// Panics rather than looping forever when the generator cannot supply enough
/// distinct values.
///
/// cppproptest uses a flat 1024-attempt cap, but its default maximum container
/// size is 200 — and filling a *dense* request (the universe of distinct values
/// barely larger than `target`) is the coupon-collector problem, whose expected
/// draw count is `target · H(target) ≈ target · ln(target)`. For `target = 200`
/// that is ≈1175 draws, so cppproptest's cap makes a full-size dense set fail
/// outright more often than not. The budget here instead scales as a multiple
/// of `target · log2(target)` (with the same 1024 floor), giving several times
/// the coupon-collector expectation — spurious failure is astronomically
/// unlikely for realistic sizes, while a genuinely impossible request
/// (`target` greater than the universe) still fails fast once it is exhausted.
fn generate_distinct<G: Gen>(
    rng: &mut Random,
    gen: &G,
    target: usize,
    mut is_new: impl FnMut(&G::Value) -> bool,
    what: &str,
) -> Vec<Shrinkable<G::Value>> {
    // log2(target)+1 ≥ ln(target) for all target ≥ 1; 0 when target == 0.
    let log2_plus = (usize::BITS - target.leading_zeros()) as usize;
    let budget = 6usize
        .saturating_mul(target)
        .saturating_mul(log2_plus)
        .max(1024);
    let mut out = Vec::with_capacity(target);
    let mut attempts = 0;
    while out.len() < target && attempts < budget {
        attempts += 1;
        let cand = gen.generate(rng);
        if is_new(cand.value()) {
            out.push(cand);
        }
    }
    assert!(
        out.len() == target,
        "could not generate {target} distinct {what} after {budget} attempts; found {}",
        out.len()
    );
    out
}

fn check_bounds(min_len: usize, max_len: usize) {
    assert!(min_len <= max_len, "min_len {min_len} > max_len {max_len}");
}

/// `BTreeSet` with `min_len..=max_len` distinct elements. Shrinks by removing
/// members only (elements are not shrunk, as in cppproptest).
pub fn btree_set_of<G>(elem: G, min_len: usize, max_len: usize) -> BoxGen<BTreeSet<G::Value>>
where
    G: Gen + 'static,
    G::Value: Ord + Clone,
{
    check_bounds(min_len, max_len);
    BoxGen::from_fn(move |rng| {
        let size = rng.size(min_len, max_len + 1);
        let mut seen = BTreeSet::new();
        let elems = generate_distinct(rng, &elem, size, |v| seen.insert(v.clone()), "set elements");
        shrink_vector(elems, min_len, false, true).map(|v| v.iter().cloned().collect())
    })
}

/// `HashSet` counterpart of [`btree_set_of`].
pub fn hash_set_of<G>(elem: G, min_len: usize, max_len: usize) -> BoxGen<HashSet<G::Value>>
where
    G: Gen + 'static,
    G::Value: Hash + Eq + Clone,
{
    check_bounds(min_len, max_len);
    BoxGen::from_fn(move |rng| {
        let size = rng.size(min_len, max_len + 1);
        let mut seen = HashSet::new();
        let elems = generate_distinct(rng, &elem, size, |v| seen.insert(v.clone()), "set elements");
        shrink_vector(elems, min_len, false, true).map(|v| v.iter().cloned().collect())
    })
}

/// Generates `(key, value)` pairs with distinct keys.
fn pairs<K, V>(
    rng: &mut Random,
    key: &BoxGen<K>,
    value: &BoxGen<V>,
    size: usize,
    mut is_new: impl FnMut(&K) -> bool,
) -> Vec<Shrinkable<(K, V)>>
where
    K: Clone + 'static,
    V: Clone + 'static,
{
    let pair_gen = BoxGen::from_fn({
        let (key, value) = (key.clone(), value.clone());
        move |rng: &mut Random| {
            let k = key.generate(rng);
            let v = value.generate(rng);
            zip_shrinkable(&k, &v)
        }
    });
    generate_distinct(rng, &pair_gen, size, |p| is_new(&p.0), "map keys")
}

/// `BTreeMap` with `min_len..=max_len` distinct keys. Shrinks by removing
/// entries and by shrinking keys and values; candidates in which two keys would
/// collide are discarded, so every step really is simpler.
pub fn btree_map_of<K, V>(
    key: impl Gen<Value = K> + 'static,
    value: impl Gen<Value = V> + 'static,
    min_len: usize,
    max_len: usize,
) -> BoxGen<BTreeMap<K, V>>
where
    K: Ord + Clone + 'static,
    V: Clone + 'static,
{
    check_bounds(min_len, max_len);
    let (key, value) = (key.boxed(), value.boxed());
    BoxGen::from_fn(move |rng| {
        let size = rng.size(min_len, max_len + 1);
        let mut seen = BTreeSet::new();
        let entries = pairs(rng, &key, &value, size, |k| seen.insert(k.clone()));
        shrink_vector(entries, min_len, true, true)
            // a key shrunk onto another key would hide an entry: discard it
            .filter(|v| v.iter().map(|e| &e.0).collect::<BTreeSet<_>>().len() == v.len())
            .map(|v| v.iter().cloned().collect::<BTreeMap<K, V>>())
    })
}

/// `HashMap` counterpart of [`btree_map_of`].
pub fn hash_map_of<K, V>(
    key: impl Gen<Value = K> + 'static,
    value: impl Gen<Value = V> + 'static,
    min_len: usize,
    max_len: usize,
) -> BoxGen<HashMap<K, V>>
where
    K: Hash + Eq + Clone + 'static,
    V: Clone + 'static,
{
    check_bounds(min_len, max_len);
    let (key, value) = (key.boxed(), value.boxed());
    BoxGen::from_fn(move |rng| {
        let size = rng.size(min_len, max_len + 1);
        let mut seen = HashSet::new();
        let entries = pairs(rng, &key, &value, size, |k| seen.insert(k.clone()));
        shrink_vector(entries, min_len, true, true)
            .filter(|v| v.iter().map(|e| &e.0).collect::<HashSet<_>>().len() == v.len())
            .map(|v| v.iter().cloned().collect::<HashMap<K, V>>())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::integral::int_range;

    fn all_nodes<T: 'static>(s: &Shrinkable<T>, budget: &mut usize, f: &mut dyn FnMut(&T)) {
        if *budget == 0 {
            return;
        }
        *budget -= 1;
        f(s.value());
        for c in s.shrinks() {
            all_nodes(&c, budget, f);
        }
    }

    #[test]
    fn sets_have_exact_size_in_bounds_including_shrinks() {
        let mut rng = Random::new(31);
        let g = btree_set_of(int_range(0i32, 20), 3, 8);
        for _ in 0..30 {
            let shr = g.generate(&mut rng);
            assert!((3..=8).contains(&shr.value().len()));
            let mut n = 3000;
            all_nodes(&shr, &mut n, &mut |s| assert!(s.len() >= 3 && s.len() <= 8));
        }
    }

    #[test]
    fn maps_keep_min_len_through_shrinking() {
        let mut rng = Random::new(32);
        // few possible keys so that key shrinking collides often
        let g = btree_map_of(int_range(0i32, 6), int_range(0i32, 100), 2, 5);
        for _ in 0..30 {
            let shr = g.generate(&mut rng);
            assert!((2..=5).contains(&shr.value().len()));
            let mut n = 3000;
            all_nodes(&shr, &mut n, &mut |m| assert!(m.len() >= 2 && m.len() <= 5));
        }
    }

    #[test]
    fn hash_variants_work() {
        let mut rng = Random::new(33);
        let s = hash_set_of(int_range(0u8, 50), 4, 4).generate(&mut rng);
        assert_eq!(s.value().len(), 4);
        let m = hash_map_of(int_range(0u8, 50), int_range(0u8, 5), 4, 4).generate(&mut rng);
        assert_eq!(m.value().len(), 4);
    }

    #[test]
    #[should_panic(expected = "could not generate 5 distinct set elements")]
    fn impossible_distinct_request_fails_loudly() {
        let mut rng = Random::new(34);
        btree_set_of(int_range(0i32, 2), 5, 5).generate(&mut rng);
    }

    #[test]
    fn dense_sets_can_be_filled() {
        let mut rng = Random::new(35);
        // needs many attempts: all 200 of 200 possible values
        let s = btree_set_of(int_range(0i32, 199), 200, 200).generate(&mut rng);
        assert_eq!(s.value().len(), 200);
    }

    /// Reliability property (`¬∃ seed: a feasible dense request fails`): a set
    /// that demands the entire universe of `n` distinct values must fill
    /// exactly, for every seed. This is the coupon-collector worst case and the
    /// exact scenario cppproptest's flat 1024-attempt cap fails. Generation is
    /// seed-deterministic, so passing across this fixed seed sweep locks the
    /// budget in as sufficient.
    #[test]
    fn dense_requests_never_spuriously_fail() {
        for n in [16usize, 50, 100, 200] {
            for seed in 0..64 {
                let mut rng = Random::new(seed);
                let s = btree_set_of(int_range(0i32, n as i32 - 1), n, n).generate(&mut rng);
                assert_eq!(s.value().len(), n, "n={n} seed={seed}");
                // and it really is the whole universe
                assert_eq!(*s.value().iter().min().unwrap(), 0);
                assert_eq!(*s.value().iter().max().unwrap(), n as i32 - 1);
            }
        }
    }
}
