//! The `Gen` trait and its combinators.

use crate::random::Random;
use crate::shrinkable::{lazy, Shrinkable};
use std::rc::Rc;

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
    assert!(!items.is_empty(), "element_of requires at least one element");
    let items = Rc::new(items);
    BoxGen::from_fn(move |rng| {
        let i = rng.size(0, items.len());
        let items = items.clone();
        crate::shrinker::integral::shrink_towards(i as i128, 0)
            .map(move |idx| items[*idx as usize].clone())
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
        Box::new(first.chain(lazy(move || {
            let a = a3.clone();
            Box::new(b3.refresh().shrinks().map(move |sb| zip_shrinkable(&a, &sb)))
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
    assert!(!items.is_empty(), "one_of_weighted requires at least one generator");
    let assigned: f64 = items.iter().filter_map(|w| w.weight).sum();
    assert!(assigned <= 1.0 + 1e-9, "sum of weights exceeds 1.0: {assigned}");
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
    fn weighted_selection_follows_weights() {
        let mut rng = Random::new(21);
        let g = one_of_weighted(vec![weighted(just(1), 0.7), weighted(just(2), 0.1), rest(just(3))]);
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
        let g = one_of_weighted(vec![weighted(just('a'), 0.2), weighted(just('b'), 0.2), weighted(just('z'), 0.0)]);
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
        let g = tuple((int_range(5i32, 50), int_range(5i32, 50), int_range(5i32, 50)));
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
