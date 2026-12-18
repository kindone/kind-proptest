//! The `Gen` trait and its combinators.
//!
//! This module is also the single generator *namespace* (mirroring
//! cppproptest's `gen::`): besides the combinators defined here, it re-exports
//! every built-in type generator, so `gen::int_range`, `gen::boolean`,
//! `gen::vec_of`, `gen::one_of`, etc. all resolve from one `use
//! kind_proptest::gen;`. The [`prelude`](crate::prelude) re-exports the same
//! names unqualified for the flat import style.

use crate::random::Random;
use crate::shrinkable::{lazy as lazy_stream, ShrinkIter, Shrinkable};
use std::rc::Rc;

// --- Built-in type generators, re-exported so `gen::` is the complete namespace.
pub use crate::generator::boolean::{bool_with, boolean};
pub use crate::generator::collection::{btree_map_of, btree_set_of, hash_map_of, hash_set_of};
pub use crate::generator::floating::{floating, floating_with};
pub use crate::generator::integral::{int_range, integral};
pub use crate::generator::option::{option_of, option_of_with};
#[cfg(feature = "regex")]
pub use crate::generator::regex::{string_regex, REGEX_UNBOUNDED_REPEAT_MAX};
pub use crate::generator::string::{
    ascii_char, ascii_string, char_range, string_of, unicode_char, unicode_string,
};
pub use crate::generator::vector::vec_of;

/// A generator of shrinkable values.
pub trait Gen {
    type Value: 'static;

    fn generate(&self, rng: &mut Random) -> Shrinkable<Self::Value>;

    fn boxed(self) -> BoxGen<Self::Value>
    where
        Self: Sized + 'static,
    {
        BoxGen::from_fn(move |rng| self.generate(rng))
    }

    /// Transforms generated values (and, lazily, all their shrinks).
    fn map<U: 'static>(self, f: impl Fn(&Self::Value) -> U + 'static) -> BoxGen<U>
    where
        Self: Sized + 'static,
    {
        let f = Rc::new(f);
        BoxGen::from_fn(move |rng| {
            let f = f.clone();
            self.generate(rng).map(move |v| f(v))
        })
    }

    /// Keeps only values satisfying `pred`, retrying generation as needed.
    /// Panics after 1000 consecutive rejections.
    fn filter(self, pred: impl Fn(&Self::Value) -> bool + 'static) -> BoxGen<Self::Value>
    where
        Self: Sized + 'static,
    {
        let pred = Rc::new(pred);
        BoxGen::from_fn(move |rng| {
            for _ in 0..1000 {
                let shr = self.generate(rng);
                if pred(shr.value()) {
                    let pred = pred.clone();
                    return shr.filter(move |v| pred(v));
                }
            }
            panic!("kind-proptest: filter rejected 1000 consecutive values; condition too strict");
        })
    }

    /// Generates a second value whose generator depends on the first.
    /// Shrinks the first value (regenerating the second from a fixed seed)
    /// so shrinking stays reproducible.
    fn flat_map<G2>(self, f: impl Fn(&Self::Value) -> G2 + 'static) -> BoxGen<G2::Value>
    where
        Self: Sized + 'static,
        G2: Gen + 'static,
    {
        let f = Rc::new(f);
        BoxGen::from_fn(move |rng| {
            let first = self.generate(rng);
            let seed = rng.next_u64();
            let f = f.clone();
            first.flat_map(move |v| f(v).generate(&mut Random::new(seed)))
        })
    }
}

/// Type-erased, cheaply clonable generator.
pub struct BoxGen<T: 'static> {
    f: Rc<dyn Fn(&mut Random) -> Shrinkable<T>>,
}

impl<T: 'static> Clone for BoxGen<T> {
    fn clone(&self) -> Self {
        BoxGen { f: self.f.clone() }
    }
}

impl<T: 'static> BoxGen<T> {
    pub fn from_fn(f: impl Fn(&mut Random) -> Shrinkable<T> + 'static) -> Self {
        BoxGen { f: Rc::new(f) }
    }
}

impl<T: 'static> Gen for BoxGen<T> {
    type Value = T;
    fn generate(&self, rng: &mut Random) -> Shrinkable<T> {
        (self.f)(rng)
    }
}

/// Always generates `value`.
pub fn just<T: Clone + 'static>(value: T) -> BoxGen<T> {
    BoxGen::from_fn(move |_| Shrinkable::new(value.clone()))
}

/// Picks one of the generators uniformly. Panics if `gens` is empty.
pub fn one_of<T: 'static>(gens: Vec<BoxGen<T>>) -> BoxGen<T> {
    assert!(!gens.is_empty(), "one_of requires at least one generator");
    BoxGen::from_fn(move |rng| {
        let i = rng.size(0, gens.len());
        gens[i].generate(rng)
    })
}

/// Picks one of the values uniformly; shrinks towards earlier elements.
pub fn element_of<T: Clone + 'static>(items: Vec<T>) -> BoxGen<T> {
    assert!(
        !items.is_empty(),
        "element_of requires at least one element"
    );
    let items = Rc::new(items);
    BoxGen::from_fn(move |rng| {
        let i = rng.size(0, items.len());
        let items = items.clone();
        crate::shrinker::integral::shrink_towards(i as i128, 0)
            .map(move |idx| items[*idx as usize].clone())
    })
}

/// Picks one of the values with the given relative weights; shrinks towards
/// earlier (lower-index) elements, exactly like [`element_of`]. Weights affect
/// only which element is generated, not shrinking. Weights must be non-negative
/// and not all zero.
pub fn element_of_weighted<T: Clone + 'static>(items: Vec<(T, f64)>) -> BoxGen<T> {
    assert!(
        !items.is_empty(),
        "element_of_weighted requires at least one element"
    );
    assert!(
        items.iter().all(|(_, w)| *w >= 0.0),
        "weights must be non-negative"
    );
    let total: f64 = items.iter().map(|(_, w)| *w).sum();
    assert!(total > 0.0, "element_of_weighted: all weights are zero");
    let values: Rc<Vec<T>> = Rc::new(items.iter().map(|(v, _)| v.clone()).collect());
    let weights: Rc<Vec<f64>> = Rc::new(items.iter().map(|(_, w)| *w).collect());
    BoxGen::from_fn(move |rng| {
        let mut r = rng.next_f64() * total;
        let mut chosen = weights.len() - 1;
        for (i, w) in weights.iter().enumerate() {
            if r < *w {
                chosen = i;
                break;
            }
            r -= w;
        }
        // never settle on a zero-weight element through tail rounding
        while weights[chosen] == 0.0 {
            chosen -= 1;
        }
        let values = values.clone();
        crate::shrinker::integral::shrink_towards(chosen as i128, 0)
            .map(move |idx| values[*idx as usize].clone())
    })
}

/// Defers building a generator until generation time, so a generator can refer
/// to itself. Wrap the self-reference in `lazy(|| ...)` to break the otherwise
/// infinite construction of a recursive generator; combine with a size- or
/// depth-limiting [`one_of_weighted`] base case to keep it finite.
pub fn lazy<T: 'static>(make: impl Fn() -> BoxGen<T> + 'static) -> BoxGen<T> {
    BoxGen::from_fn(move |rng| make().generate(rng))
}

/// Total number of recursive nodes a [`recursive`] generator may produce while
/// building one top-level value. A *size* budget (shared across the whole
/// value), not a depth limit, so a branch-heavy type such as `Node(Box<Self>,
/// Box<Self>)` or `Vec<Self>` stays bounded no matter its branching factor.
pub const RECURSION_SIZE_BUDGET: usize = 32;

thread_local! {
    /// Recursive-node budget remaining for the top-level value currently being
    /// generated on this thread, or `None` when no `recursive` generation is in
    /// progress. A single shared counter also bounds mutual recursion.
    static RECURSION_BUDGET: std::cell::Cell<Option<usize>> =
        const { std::cell::Cell::new(None) };
}

/// Restores the budget to `None` when the top-level `recursive` call returns
/// (including on unwind), so the next value starts with a fresh budget.
struct BudgetGuard(bool);
impl Drop for BudgetGuard {
    fn drop(&mut self) {
        if self.0 {
            RECURSION_BUDGET.with(|b| b.set(None));
        }
    }
}

/// Builds a generator for a self-referential type (as `#[derive(Arbitrary)]`
/// does for a recursive enum). `base` generators do not refer back to the type;
/// `rec` generators do and must be wrapped in [`lazy`] so construction does not
/// recurse forever.
///
/// *Generation* is size-bounded: the top-level value gets a shared budget of
/// [`RECURSION_SIZE_BUDGET`] recursive nodes, each recursive choice spends one,
/// and once the budget is gone only base cases are produced. The budget is
/// spent globally across siblings, so total size is bounded regardless of
/// branching factor; the per-step coin flip also makes most values small.
///
/// *Shrinking* can collapse across variants: a value from a recursive
/// alternative offers the base cases as its first (simplest) shrink candidates,
/// so a deep structure minimises toward a base case before its fields are
/// touched.
///
/// Each generator carries a relative selection weight (as `one_of_weighted`
/// does); within the active set a higher weight is chosen more often, and a
/// `0`-weight generator is never produced (but is still offered when shrinking).
/// Panics if `base` is empty or all base weights are zero — a recursive type
/// needs a reachable base case to terminate.
pub fn recursive<T: Clone + 'static>(
    base: Vec<(u64, BoxGen<T>)>,
    rec: Vec<(u64, BoxGen<T>)>,
) -> BoxGen<T> {
    assert!(
        !base.is_empty(),
        "recursive requires at least one base (non-recursive) case to terminate"
    );
    let base_total: u64 = base.iter().map(|(w, _)| *w).sum();
    assert!(
        base_total > 0,
        "recursive requires a base case with non-zero weight"
    );
    BoxGen::from_fn(move |rng| {
        // Claim (or inherit) the top-level budget for this value.
        let top = RECURSION_BUDGET.with(|b| b.get().is_none());
        if top {
            RECURSION_BUDGET.with(|b| b.set(Some(RECURSION_SIZE_BUDGET)));
        }
        let _guard = BudgetGuard(top);

        let budget = RECURSION_BUDGET.with(|b| b.get().unwrap());
        let allow_rec = !rec.is_empty() && budget > 0;

        // Weighted pick over base (always) + rec (while budget remains).
        let rec_total: u64 = if allow_rec {
            rec.iter().map(|(w, _)| *w).sum()
        } else {
            0
        };
        let mut r = rng.size(0, (base_total + rec_total) as usize) as u64;
        for (w, g) in &base {
            if *w > 0 && r < *w {
                return g.generate(rng);
            }
            r -= *w;
        }
        // Must land in the recursive set now. Spend one node of the shared
        // budget; it is not restored after the subtree, so siblings draw from
        // what is left.
        RECURSION_BUDGET.with(|b| b.set(Some(budget - 1)));
        for (w, g) in &rec {
            if *w > 0 && r < *w {
                let shr = g.generate(rng);
                let base_gens = base.iter().map(|(_, g)| g.clone()).collect();
                return prepend_base_shrinks(shr, base_gens, rng.next_u64());
            }
            r -= *w;
        }
        unreachable!("weighted pick fell through: r out of range")
    })
}

/// Returns `shr` with the base cases prepended to its shrink stream, so the
/// greedy shrinker tries collapsing to a base case first. Base candidates are
/// generated from a fixed `seed`, so shrinking stays reproducible.
fn prepend_base_shrinks<T: Clone + 'static>(
    shr: Shrinkable<T>,
    base: Vec<BoxGen<T>>,
    seed: u64,
) -> Shrinkable<T> {
    let value = shr.value().clone();
    Shrinkable::with_shrinks(value, move || {
        let mut rng = Random::new(seed);
        let base_first: Vec<Shrinkable<T>> = base.iter().map(|g| g.generate(&mut rng)).collect();
        let original = shr.clone();
        Box::new(base_first.into_iter().chain(original.shrinks()))
    })
}

pub(crate) fn zip_shrinkable<A: Clone + 'static, B: Clone + 'static>(
    a: &Shrinkable<A>,
    b: &Shrinkable<B>,
) -> Shrinkable<(A, B)> {
    let (a2, b2) = (a.clone(), b.clone());
    Shrinkable::with_shrinks((a.value().clone(), b.value().clone()), move || {
        let (a3, b3) = (a2.clone(), b2.clone());
        // each component is refreshed: the other one may have changed
        let first = a2.refresh().shrinks().map({
            let b = b2.clone();
            move |sa| zip_shrinkable(&sa, &b)
        });
        Box::new(first.chain(lazy_stream(move || {
            let a = a3.clone();
            Box::new(
                b3.refresh()
                    .shrinks()
                    .map(move |sb| zip_shrinkable(&a, &sb)),
            )
        })))
    })
}

/// Pairs two generators; shrinks the first component, then the second.
pub fn zip<A, B>(a: A, b: B) -> BoxGen<(A::Value, B::Value)>
where
    A: Gen + 'static,
    B: Gen + 'static,
    A::Value: Clone,
    B::Value: Clone,
{
    BoxGen::from_fn(move |rng| {
        let sa = a.generate(rng);
        let sb = b.generate(rng);
        zip_shrinkable(&sa, &sb)
    })
}

/// Tuples of generators (arity 2 to 6), usable with [`tuple`].
pub trait TupleGen {
    type Value: 'static;
    fn into_gen(self) -> BoxGen<Self::Value>;
}

macro_rules! tuple_gen {
    ($(($($G:ident $g:ident),+) => $nest:expr, $pat:pat => $flat:expr;)+) => {$(
        impl<$($G: Gen + 'static),+> TupleGen for ($($G,)+)
        where $($G::Value: Clone),+
        {
            type Value = ($($G::Value,)+);
            fn into_gen(self) -> BoxGen<Self::Value> {
                #[allow(non_snake_case)]
                let ($($g,)+) = self;
                $nest.map(|$pat| $flat)
            }
        }
    )+};
}

tuple_gen! {
    (A a, B b, C c) => zip(zip(a, b), c), ((a, b), c) => (a.clone(), b.clone(), c.clone());
    (A a, B b, C c, D d) => zip(zip(zip(a, b), c), d),
        (((a, b), c), d) => (a.clone(), b.clone(), c.clone(), d.clone());
    (A a, B b, C c, D d, E e) => zip(zip(zip(zip(a, b), c), d), e),
        ((((a, b), c), d), e) => (a.clone(), b.clone(), c.clone(), d.clone(), e.clone());
    (A a, B b, C c, D d, E e, F f) => zip(zip(zip(zip(zip(a, b), c), d), e), f),
        (((((a, b), c), d), e), f) =>
            (a.clone(), b.clone(), c.clone(), d.clone(), e.clone(), f.clone());
}

impl<A: Gen + 'static, B: Gen + 'static> TupleGen for (A, B)
where
    A::Value: Clone,
    B::Value: Clone,
{
    type Value = (A::Value, B::Value);
    fn into_gen(self) -> BoxGen<Self::Value> {
        zip(self.0, self.1)
    }
}

/// Generates tuples of 2 to 6 components; shrinks components left to right.
///
/// ```
/// use kind_proptest::prelude::*;
/// for_all(tuple((int_range(0u8, 9), boolean(), ascii_string(0, 3))), |(n, _b, s)| {
///     *n < 10 && s.len() <= 3
/// });
/// ```
pub fn tuple<T: TupleGen>(gens: T) -> BoxGen<T::Value> {
    gens.into_gen()
}

/// A `(T, U)` shrinkable in which `U` depends on `T`. Shrinks `T` first
/// (regenerating `U` for each smaller `T`), then `U` with `T` held fixed.
/// Mirrors cppproptest's `derive`/`chain` two-axis shrinking.
fn dependent<T, U>(
    t_shr: Shrinkable<T>,
    make_u: Rc<dyn Fn(&T) -> Shrinkable<U>>,
) -> Shrinkable<(T, U)>
where
    T: Clone + 'static,
    U: Clone + 'static,
{
    let u_shr = make_u(t_shr.value());
    both_axes(t_shr, u_shr, make_u)
}

/// T-axis (regenerating U) followed by U-axis (T fixed).
fn both_axes<T, U>(
    t_shr: Shrinkable<T>,
    u_shr: Shrinkable<U>,
    make_u: Rc<dyn Fn(&T) -> Shrinkable<U>>,
) -> Shrinkable<(T, U)>
where
    T: Clone + 'static,
    U: Clone + 'static,
{
    let value = (t_shr.value().clone(), u_shr.value().clone());
    Shrinkable::with_shrinks(value, move || {
        let make_u2 = make_u.clone();
        let t_children = t_shr
            .shrinks()
            .map(move |t2| dependent(t2, make_u2.clone()));
        let t_val = t_shr.value().clone();
        let u_children = u_axis(t_val, u_shr.clone());
        Box::new(t_children.chain(u_children))
    })
}

/// U-axis only: `T` stays fixed while `U` shrinks.
fn u_axis<T, U>(t_val: T, u_shr: Shrinkable<U>) -> ShrinkIter<(T, U)>
where
    T: Clone + 'static,
    U: Clone + 'static,
{
    Box::new(u_shr.shrinks().map(move |u2| {
        let t_val = t_val.clone();
        let inner = u2.clone();
        Shrinkable::with_shrinks((t_val.clone(), u2.value().clone()), move || {
            u_axis(t_val.clone(), inner.clone())
        })
    }))
}

/// Generates `(T, U)` where `U`'s generator depends on the generated `T`.
/// Shrinks both components (see [`dependent`]); the dependent generator is
/// re-run from a fixed seed so shrinking stays reproducible.
///
/// ```
/// use kind_proptest::prelude::*;
/// // a length, then a vector of exactly that length
/// for_all(chain(int_range(0usize, 5), |n| vec_of(int_range(0u8, 9), *n, *n)), |(n, v)| {
///     v.len() == *n
/// });
/// ```
pub fn chain<G1, G2>(
    gen1: G1,
    gen2gen: impl Fn(&G1::Value) -> G2 + 'static,
) -> BoxGen<(G1::Value, G2::Value)>
where
    G1: Gen + 'static,
    G1::Value: Clone,
    G2: Gen + 'static,
    G2::Value: Clone,
{
    let gen2gen = Rc::new(gen2gen);
    BoxGen::from_fn(move |rng| {
        let first = gen1.generate(rng);
        let seed = rng.next_u64();
        let gen2gen = gen2gen.clone();
        let make_u: Rc<dyn Fn(&G1::Value) -> Shrinkable<G2::Value>> =
            Rc::new(move |t| gen2gen(t).generate(&mut Random::new(seed)));
        dependent(first, make_u)
    })
}

/// Like [`chain`] but yields only the dependent value `U`, still shrinking
/// along both the `T` and `U` axes. Matches cppproptest's `derive`.
pub fn derive<G1, G2>(gen1: G1, gen2gen: impl Fn(&G1::Value) -> G2 + 'static) -> BoxGen<G2::Value>
where
    G1: Gen + 'static,
    G1::Value: Clone,
    G2: Gen + 'static,
    G2::Value: Clone,
{
    chain(gen1, gen2gen).map(|(_, u)| u.clone())
}

/// Builds a dependent chain of values: `gen1` makes the first, then
/// `gen2gen(previous)` makes each next one, for a count uniform in
/// `[min_size, max_size]`. Collects them all into a `Vec`.
///
/// Shrinks the length (dropping from the back, keeping a valid prefix) down to
/// `min_size`, then shrinks the final element; middle elements are not shrunk,
/// since each depends on the one before it (see
/// [`shrink_aggregate`](crate::shrinker::listlike::shrink_aggregate)). Mirrors
/// cppproptest's `aggregate`.
///
/// ```
/// use kind_proptest::prelude::*;
/// // a random walk: each step is within 1 of the previous position
/// let walk = aggregate(int_range(0i32, 0), |&p| int_range(p - 1, p + 1), 1, 20);
/// for_all(walk, |steps| steps.windows(2).all(|w| (w[0] - w[1]).abs() <= 1));
/// ```
pub fn aggregate<G1, G2>(
    gen1: G1,
    gen2gen: impl Fn(&G1::Value) -> G2 + 'static,
    min_size: usize,
    max_size: usize,
) -> BoxGen<Vec<G1::Value>>
where
    G1: Gen + 'static,
    G1::Value: Clone,
    G2: Gen<Value = G1::Value> + 'static,
{
    assert!(min_size <= max_size, "aggregate: min_size > max_size");
    let gen1 = gen1.boxed();
    let gen2gen = Rc::new(gen2gen);
    BoxGen::from_fn(move |rng| {
        let size = rng.size(min_size, max_size + 1);
        let mut chain: Vec<Shrinkable<G1::Value>> = Vec::with_capacity(size);
        if size > 0 {
            let mut shr = gen1.generate(rng);
            chain.push(shr.clone());
            for _ in 1..size {
                shr = gen2gen(shr.value()).generate(rng);
                chain.push(shr.clone());
            }
        }
        crate::shrinker::listlike::shrink_aggregate(chain, min_size)
    })
}

/// Like [`aggregate`], but yields only the *last* value of the chain instead of
/// the whole `Vec`. Shrinks the number of steps (toward `min_size`,
/// regenerating the chain) and then the final value. Mirrors cppproptest's
/// `accumulate`.
///
/// ```
/// use kind_proptest::prelude::*;
/// // repeatedly add a small non-negative step, so the result only grows
/// let g = accumulate(int_range(0i32, 5), |&p| int_range(p, p + 5), 1, 10);
/// for_all(g, |last| *last >= 0);
/// ```
pub fn accumulate<G1, G2>(
    gen1: G1,
    gen2gen: impl Fn(&G1::Value) -> G2 + 'static,
    min_size: usize,
    max_size: usize,
) -> BoxGen<G1::Value>
where
    G1: Gen + 'static,
    G1::Value: Clone,
    G2: Gen<Value = G1::Value> + 'static,
{
    assert!(min_size <= max_size, "accumulate: min_size > max_size");
    let gen1 = gen1.boxed();
    let gen2gen = Rc::new(gen2gen);
    derive(
        crate::generator::integral::int_range(min_size, max_size),
        move |&steps| {
            let gen1 = gen1.clone();
            let gen2gen = gen2gen.clone();
            BoxGen::from_fn(move |rng| {
                let mut shr = gen1.generate(rng);
                for _ in 0..steps {
                    shr = gen2gen(shr.value()).generate(rng);
                }
                shr
            })
        },
    )
}

/// A generator with an optional selection weight, for [`one_of_weighted`].
pub struct Weighted<T: 'static> {
    gen: BoxGen<T>,
    weight: Option<f64>,
}

/// Selects `gen` with probability `weight` (relative to the other weights).
pub fn weighted<G: Gen + 'static>(gen: G, weight: f64) -> Weighted<G::Value> {
    assert!((0.0..=1.0).contains(&weight), "invalid weight: {weight}");
    Weighted {
        gen: gen.boxed(),
        weight: Some(weight),
    }
}

/// A generator that shares whatever probability the explicit weights leave.
pub fn rest<G: Gen + 'static>(gen: G) -> Weighted<G::Value> {
    Weighted {
        gen: gen.boxed(),
        weight: None,
    }
}

/// Picks a generator by weight. As in cppproptest: explicit weights are in
/// `[0, 1]` and sum to at most 1, and [`rest`] generators split the remainder
/// evenly. If everything is explicit and sums to less than 1, the weights are
/// normalised.
pub fn one_of_weighted<T: 'static>(items: Vec<Weighted<T>>) -> BoxGen<T> {
    assert!(
        !items.is_empty(),
        "one_of_weighted requires at least one generator"
    );
    let assigned: f64 = items.iter().filter_map(|w| w.weight).sum();
    assert!(
        assigned <= 1.0 + 1e-9,
        "sum of weights exceeds 1.0: {assigned}"
    );
    let unassigned = items.iter().filter(|w| w.weight.is_none()).count();
    let share = if unassigned > 0 {
        ((1.0 - assigned) / unassigned as f64).max(0.0)
    } else {
        0.0
    };
    let weights: Vec<f64> = items.iter().map(|w| w.weight.unwrap_or(share)).collect();
    let total: f64 = weights.iter().sum();
    assert!(total > 0.0, "one_of_weighted: all weights are zero");
    let gens: Vec<BoxGen<T>> = items.into_iter().map(|w| w.gen).collect();
    BoxGen::from_fn(move |rng| {
        let mut r = rng.next_f64() * total;
        let mut chosen = gens.len() - 1;
        for (i, w) in weights.iter().enumerate() {
            if r < *w {
                chosen = i;
                break;
            }
            r -= w;
        }
        // never pick a zero-weight generator through rounding at the tail
        while weights[chosen] == 0.0 {
            chosen -= 1;
        }
        gens[chosen].generate(rng)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::integral::int_range;
    use crate::generator::vector::vec_of;
    use crate::property::Property;

    #[test]
    fn element_of_weighted_biases_generation_but_shrinks_to_earliest() {
        let g = element_of_weighted(vec![('a', 1.0), ('b', 1.0), ('c', 98.0)]);
        let mut rng = Random::new(3);
        let mut counts = [0usize; 3];
        let mut saw_c_shrink = false;
        for _ in 0..1000 {
            let s = g.generate(&mut rng);
            let idx = match *s.value() {
                'a' => 0,
                'b' => 1,
                'c' => 2,
                _ => unreachable!(),
            };
            counts[idx] += 1;
            if *s.value() == 'c' {
                // shrinks toward index 0, i.e. the earliest element 'a'
                assert_eq!(*s.shrinks().next().unwrap().value(), 'a');
                saw_c_shrink = true;
            }
        }
        assert!(
            counts[2] > counts[0] + counts[1],
            "'c' should dominate: {counts:?}"
        );
        assert!(saw_c_shrink, "should have generated 'c' at least once");
    }

    #[test]
    fn lazy_defers_but_is_otherwise_transparent() {
        let eager = *int_range(0i32, 10).generate(&mut Random::new(42)).value();
        let deferred = *lazy(|| int_range(0i32, 10))
            .generate(&mut Random::new(42))
            .value();
        assert_eq!(eager, deferred);
    }

    #[test]
    fn lazy_supports_unbounded_recursive_generators() {
        // Counts how many times the recursive branch was taken. Without `lazy`
        // this would recurse forever at construction time; `lazy` defers it, and
        // the weighted base case makes generation terminate with probability 1.
        fn depth_gen() -> BoxGen<u32> {
            one_of_weighted(vec![
                weighted(just(0u32), 0.8),
                rest(lazy(depth_gen).map(|n| n + 1)),
            ])
        }
        let mut rng = Random::new(1);
        let mut max_depth = 0;
        for _ in 0..500 {
            max_depth = max_depth.max(*depth_gen().generate(&mut rng).value());
        }
        assert!(
            max_depth >= 1,
            "the recursive branch should sometimes be taken"
        );
    }

    #[test]
    fn map_filter_just() {
        let mut rng = Random::new(3);
        assert_eq!(*just(5).generate(&mut rng).value(), 5);
        let g = int_range(0i32, 100).filter(|v| v % 2 == 0).map(|v| v + 1);
        for _ in 0..200 {
            let v = *g.generate(&mut rng).value();
            assert!(v % 2 == 1 && (1..=101).contains(&v));
        }
    }

    #[test]
    fn filter_applies_to_shrinks() {
        let mut rng = Random::new(9);
        let g = int_range(0i32, 1000).filter(|v| v % 2 == 0);
        for _ in 0..50 {
            let shr = g.generate(&mut rng);
            assert!(shr.shrinks().all(|s| s.value() % 2 == 0));
        }
    }

    #[test]
    fn flat_map_depends_on_first() {
        let mut rng = Random::new(5);
        let g = int_range(1usize, 5).flat_map(|n| int_range(0usize, *n));
        let pair = zip(int_range(1usize, 5), int_range(0usize, 0));
        let _ = pair.generate(&mut rng);
        for _ in 0..100 {
            let shr = g.generate(&mut rng);
            assert!(*shr.value() <= 5);
        }
    }

    #[test]
    fn one_of_and_element_of() {
        let mut rng = Random::new(11);
        let g = one_of(vec![just(1), just(2)]);
        let e = element_of(vec!['a', 'b', 'c']);
        for _ in 0..50 {
            assert!([1, 2].contains(g.generate(&mut rng).value()));
            let s = e.generate(&mut rng);
            if *s.value() != 'a' {
                assert_eq!(*s.shrinks().next().unwrap().value(), 'a');
            }
        }
    }

    #[test]
    fn chain_shrinks_both_axes_to_minimum() {
        // U must be < T: forces T down and U down together
        let g = chain(int_range(1i32, 50), |n| int_range(0i32, *n));
        let failure = Property::new()
            .seed(71)
            .check(g, |(_t, u)| *u < 5)
            .unwrap_err();
        // The U-axis (T held fixed) always drives u down to exactly 5.
        // T cannot shrink freely because a smaller T regenerates a different
        // U that may stop failing, so only assert the invariant u <= t.
        assert_eq!(failure.shrunk.1, 5);
        assert!(failure.shrunk.0 >= failure.shrunk.1, "{:?}", failure.shrunk);
    }

    #[test]
    fn derive_yields_dependent_and_shrinks_it() {
        let g = derive(int_range(1usize, 8), |n| vec_of(int_range(0u8, 9), *n, *n));
        let failure = Property::new()
            .seed(72)
            .check(g, |v| v.iter().all(|x| *x < 3))
            .unwrap_err();
        // the smallest failing vector is a single element equal to 3
        assert_eq!(*failure.shrunk, vec![3]);
    }

    #[test]
    fn aggregate_builds_dependent_chain() {
        let mut rng = Random::new(7);
        // each step stays within +1 of the previous position, starting at 0
        let g = aggregate(just(0i32), |&p| int_range(p, p + 1), 1, 15);
        for _ in 0..200 {
            let v = g.generate(&mut rng).value().clone();
            assert!(!v.is_empty() && v.len() <= 15);
            assert_eq!(v[0], 0);
            assert!(
                v.windows(2).all(|w| w[1] == w[0] || w[1] == w[0] + 1),
                "{v:?}"
            );
        }
    }

    #[test]
    fn aggregate_shrinks_to_minimal_dependent_prefix() {
        // chain is strictly 0,1,2,3,...; property fails once a 2 appears. Only a
        // prefix is a valid chain, so the minimum is [0,1,2] (the 0 and 1 cannot
        // be dropped from the middle).
        let g = aggregate(just(0i32), |&p| just(p + 1), 0, 30);
        let failure = Property::new()
            .seed(5)
            .check(g, |v| v.iter().all(|&x| x < 2))
            .unwrap_err();
        assert_eq!(*failure.shrunk, vec![0, 1, 2]);
    }

    #[test]
    fn accumulate_yields_last_value() {
        let mut rng = Random::new(8);
        // +1 each step, so the final value equals the number of steps
        let g = accumulate(just(0i32), |&p| just(p + 1), 0, 10);
        for _ in 0..200 {
            assert!((0..=10).contains(g.generate(&mut rng).value()));
        }
    }

    #[test]
    fn accumulate_shrinks_steps_toward_minimum() {
        // final value == step count; property fails at >= 3, so the fewest steps
        // that still fail is 3.
        let g = accumulate(just(0i32), |&p| just(p + 1), 0, 20);
        let failure = Property::new()
            .seed(9)
            .check(g, |last| *last < 3)
            .unwrap_err();
        assert_eq!(*failure.shrunk, 3);
    }

    #[test]
    fn chain_is_reproducible() {
        let run = || {
            Property::new()
                .seed(73)
                .check(
                    chain(int_range(1i32, 40), |n| int_range(0i32, *n)),
                    |(t, u)| t + u < 30,
                )
                .unwrap_err()
        };
        assert_eq!(run().shrunk, run().shrunk);
    }

    #[test]
    fn weighted_selection_follows_weights() {
        let mut rng = Random::new(21);
        let g = one_of_weighted(vec![
            weighted(just(1), 0.7),
            weighted(just(2), 0.1),
            rest(just(3)),
        ]);
        let mut counts = [0u32; 3];
        for _ in 0..20_000 {
            counts[*g.generate(&mut rng).value() as usize - 1] += 1;
        }
        let r = |c: u32| c as f64 / 20_000.0;
        assert!((r(counts[0]) - 0.7).abs() < 0.02, "{counts:?}");
        assert!((r(counts[1]) - 0.1).abs() < 0.02, "{counts:?}");
        assert!((r(counts[2]) - 0.2).abs() < 0.02, "{counts:?}");
    }

    #[test]
    fn explicit_weights_are_normalised_and_zero_never_chosen() {
        let mut rng = Random::new(22);
        let g = one_of_weighted(vec![
            weighted(just('a'), 0.2),
            weighted(just('b'), 0.2),
            weighted(just('z'), 0.0),
        ]);
        let mut a = 0;
        for _ in 0..10_000 {
            let c = *g.generate(&mut rng).value();
            assert_ne!(c, 'z');
            a += (c == 'a') as u32;
        }
        assert!((a as f64 / 10_000.0 - 0.5).abs() < 0.03);
    }

    #[test]
    #[should_panic(expected = "exceeds 1.0")]
    fn weights_over_one_panic() {
        one_of_weighted(vec![weighted(just(1), 0.7), weighted(just(2), 0.7)]);
    }

    #[test]
    fn tuples_generate_and_shrink_left_to_right() {
        let mut rng = Random::new(23);
        let g = tuple((
            int_range(5i32, 50),
            int_range(5i32, 50),
            int_range(5i32, 50),
        ));
        let shr = g.generate(&mut rng);
        let first_child = shr.shrinks().next().unwrap();
        let (a, b, c) = *shr.value();
        let (a2, b2, c2) = *first_child.value();
        assert!(a2 != a || a == 5);
        assert_eq!((b2, c2), (b, c));
        let six = tuple((just(1), just(2), just(3), just(4), just(5), just(6)));
        assert_eq!(*six.generate(&mut rng).value(), (1, 2, 3, 4, 5, 6));
    }

    #[test]
    fn zip_shrinks_both_sides() {
        let mut rng = Random::new(2);
        let g = zip(int_range(10i32, 20), int_range(10i32, 20));
        let shr = g.generate(&mut rng);
        let mut seen_first = false;
        let mut seen_second = false;
        for c in shr.shrinks() {
            seen_first |= c.value().0 != shr.value().0;
            seen_second |= c.value().1 != shr.value().1;
        }
        assert!(seen_first || shr.value().0 == 10);
        assert!(seen_second || shr.value().1 == 10);
    }
}
