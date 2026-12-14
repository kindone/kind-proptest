//! The [`Arbitrary`] trait: a type's default generator. Implemented for the
//! primitives and standard containers here; derive it for your own types with
//! `#[derive(Arbitrary)]` (see [`macro@crate::Arbitrary`]).
//!
//! ```
//! use kind_proptest::prelude::*;
//! // the built-in impls compose, so a whole type has a generator for free
//! for_all(<(u8, Option<bool>, Vec<i16>)>::arbitrary(), |(_n, _o, v)| v.len() <= 16);
//! ```

use crate::gen::{BoxGen, Gen};
use crate::generator::boolean::boolean;
use crate::generator::collection::{btree_map_of, btree_set_of, hash_map_of, hash_set_of};
use crate::generator::floating::floating;
use crate::generator::integral::integral;
use crate::generator::option::option_of;
use crate::generator::string::{unicode_char, unicode_string};
use crate::generator::vector::vec_of;
use crate::gen::{just, tuple};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::Hash;

/// Default upper bound for the length of generated collections and strings.
/// Override per field with `#[proptest(gen = ...)]` or by writing the
/// generator explicitly.
pub const DEFAULT_MAX_LEN: usize = 16;

/// A type that has a canonical default generator.
///
/// `#[derive(Arbitrary)]` implements this by generating each field (or enum
/// variant) with its own `Arbitrary` generator and composing them.
pub trait Arbitrary: Sized + 'static {
    /// The default generator for `Self`.
    fn arbitrary() -> BoxGen<Self>;
}

macro_rules! arbitrary_int {
    ($($t:ty),*) => {$(
        impl Arbitrary for $t {
            fn arbitrary() -> BoxGen<Self> { integral::<$t>() }
        }
    )*};
}
arbitrary_int!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);

impl Arbitrary for bool {
    fn arbitrary() -> BoxGen<Self> {
        boolean()
    }
}

impl Arbitrary for char {
    fn arbitrary() -> BoxGen<Self> {
        unicode_char()
    }
}

impl Arbitrary for f32 {
    fn arbitrary() -> BoxGen<Self> {
        floating::<f32>()
    }
}

impl Arbitrary for f64 {
    fn arbitrary() -> BoxGen<Self> {
        floating::<f64>()
    }
}

impl Arbitrary for String {
    fn arbitrary() -> BoxGen<Self> {
        unicode_string(0, DEFAULT_MAX_LEN)
    }
}

impl<T: Arbitrary> Arbitrary for Option<T>
where
    T: Clone,
{
    fn arbitrary() -> BoxGen<Self> {
        option_of(T::arbitrary())
    }
}

impl<T: Arbitrary + Clone> Arbitrary for Vec<T> {
    fn arbitrary() -> BoxGen<Self> {
        vec_of(T::arbitrary(), 0, DEFAULT_MAX_LEN)
    }
}

impl<T: Arbitrary + Clone> Arbitrary for Box<T> {
    fn arbitrary() -> BoxGen<Self> {
        T::arbitrary().map(|v| Box::new(v.clone()))
    }
}

impl<T: Arbitrary + Clone + Ord> Arbitrary for BTreeSet<T> {
    fn arbitrary() -> BoxGen<Self> {
        btree_set_of(T::arbitrary(), 0, DEFAULT_MAX_LEN)
    }
}

impl<T: Arbitrary + Clone + Eq + Hash> Arbitrary for HashSet<T> {
    fn arbitrary() -> BoxGen<Self> {
        hash_set_of(T::arbitrary(), 0, DEFAULT_MAX_LEN)
    }
}

impl<K: Arbitrary + Clone + Ord, V: Arbitrary + Clone> Arbitrary for BTreeMap<K, V> {
    fn arbitrary() -> BoxGen<Self> {
        btree_map_of(K::arbitrary(), V::arbitrary(), 0, DEFAULT_MAX_LEN)
    }
}

impl<K: Arbitrary + Clone + Eq + Hash, V: Arbitrary + Clone> Arbitrary for HashMap<K, V> {
    fn arbitrary() -> BoxGen<Self> {
        hash_map_of(K::arbitrary(), V::arbitrary(), 0, DEFAULT_MAX_LEN)
    }
}

macro_rules! arbitrary_tuple {
    ($(($($T:ident),+)),+ $(,)?) => {$(
        impl<$($T: Arbitrary + Clone),+> Arbitrary for ($($T,)+) {
            fn arbitrary() -> BoxGen<Self> {
                tuple(($($T::arbitrary(),)+))
            }
        }
    )+};
}
arbitrary_tuple!(
    (A, B),
    (A, B, C),
    (A, B, C, D),
    (A, B, C, D, E),
    (A, B, C, D, E, F),
);

impl Arbitrary for () {
    fn arbitrary() -> BoxGen<Self> {
        just(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::random::Random;

    #[test]
    fn primitives_generate_in_type_range() {
        let mut rng = Random::new(1);
        for _ in 0..100 {
            let _ = *u8::arbitrary().generate(&mut rng).value();
            let _ = *bool::arbitrary().generate(&mut rng).value();
            assert!(f64::arbitrary().generate(&mut rng).value().is_finite());
        }
    }

    #[test]
    fn containers_compose() {
        let mut rng = Random::new(2);
        let g = <Vec<Option<u8>>>::arbitrary();
        for _ in 0..100 {
            let v = g.generate(&mut rng).value().clone();
            assert!(v.len() <= DEFAULT_MAX_LEN);
        }
        let m = <BTreeMap<u8, bool>>::arbitrary();
        assert!(m.generate(&mut rng).value().len() <= DEFAULT_MAX_LEN);
    }

    #[test]
    fn tuples_are_arbitrary() {
        let mut rng = Random::new(3);
        let g = <(u8, bool, i16)>::arbitrary();
        let _ = g.generate(&mut rng).value().clone();
    }
}
