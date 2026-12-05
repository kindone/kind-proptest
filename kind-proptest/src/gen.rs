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

fn zip_shrinkable<A: Clone + 'static, B: Clone + 'static>(
    a: &Shrinkable<A>,
    b: &Shrinkable<B>,
) -> Shrinkable<(A, B)> {
    let (a2, b2) = (a.clone(), b.clone());
    Shrinkable::with_shrinks((a.value().clone(), b.value().clone()), move || {
        let (a3, b3) = (a2.clone(), b2.clone());
        let first = a2.shrinks().map({
            let b = b2.clone();
            move |sa| zip_shrinkable(&sa, &b)
        });
        Box::new(first.chain(lazy(move || {
            let a = a3.clone();
            Box::new(b3.shrinks().map(move |sb| zip_shrinkable(&a, &sb)))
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
