//! Binary-search integer shrinking (port of cppproptest's
//! `binarySearchShrinkable`), generalised to shrink towards any target.

use crate::shrinkable::{empty, lazy, ShrinkIter, Shrinkable};
use std::fmt::Debug;
use std::rc::Rc;

/// Primitive integers usable with the integral generators/shrinkers.
pub trait Integral: Copy + Debug + 'static {
    const MIN_I128: i128;
    const MAX_I128: i128;
    fn to_i128(self) -> i128;
    fn from_i128(v: i128) -> Self;
}

macro_rules! impl_integral {
    ($($t:ty),*) => {$(
        impl Integral for $t {
            const MIN_I128: i128 = <$t>::MIN as i128;
            const MAX_I128: i128 = <$t>::MAX as i128;
            fn to_i128(self) -> i128 { self as i128 }
            fn from_i128(v: i128) -> Self { v as $t }
        }
    )*};
}
impl_integral!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);

/// Candidates strictly between `min` and `max`, ordered from the end nearest
/// the target to the farthest. `toward_min` says the target is `min`.
fn gen_stream(min: i128, max: i128, toward_min: bool) -> ShrinkIter<i128> {
    if min + 1 >= max {
        return empty();
    }
    let mid = if toward_min {
        min + (max - min) / 2
    } else {
        max - (max - min) / 2
    };
    if min + 2 >= max {
        return Box::new(std::iter::once(Shrinkable::new(mid)));
    }
    let (child, sibling) = if toward_min {
        ((min, mid), (mid, max))
    } else {
        ((mid, max), (min, mid))
    };
    let head = Shrinkable::with_shrinks(mid, move || gen_stream(child.0, child.1, toward_min));
    Box::new(
        std::iter::once(head).chain(lazy(move || gen_stream(sibling.0, sibling.1, toward_min))),
    )
}

/// Shrinks `value` towards `target`: first `target` itself, then a binary
/// search between the two.
pub fn shrink_towards(value: i128, target: i128) -> Shrinkable<i128> {
    search_tree(value, target).regrowable(Rc::new(move |v| shrink_towards(*v, target)))
}

/// The bare search tree, for shrinkers that only use it to pick positions and
/// must not inherit its [`Shrinkable::refresh`].
pub(crate) fn search_tree(value: i128, target: i128) -> Shrinkable<i128> {
    Shrinkable::with_shrinks(value, move || {
        if value == target {
            empty()
        } else if value > target {
            Box::new(
                std::iter::once(Shrinkable::new(target))
                    .chain(lazy(move || gen_stream(target, value, true))),
            )
        } else {
            Box::new(
                std::iter::once(Shrinkable::new(target))
                    .chain(lazy(move || gen_stream(value, target, false))),
            )
        }
    })
}

/// Shrinks an integer towards zero.
pub fn shrink_integral<T: Integral>(value: T) -> Shrinkable<T> {
    shrink_towards(value.to_i128(), 0).map(|v| T::from_i128(*v))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first_level(s: &Shrinkable<i128>) -> Vec<i128> {
        s.shrinks().map(|c| *c.value()).collect()
    }

    #[test]
    fn zero_has_no_shrinks() {
        assert!(first_level(&shrink_towards(0, 0)).is_empty());
    }

    #[test]
    fn positive_starts_with_zero_then_halves() {
        let v = first_level(&shrink_towards(8, 0));
        assert_eq!(v, vec![0, 4, 6, 7]);
    }

    #[test]
    fn negative_mirrors_positive() {
        let v = first_level(&shrink_towards(-8, 0));
        assert_eq!(v, vec![0, -4, -6, -7]);
    }

    #[test]
    fn other_target() {
        let v = first_level(&shrink_towards(20, 10));
        assert_eq!(v, vec![10, 15, 17, 18, 19]);
    }

    #[test]
    fn every_smaller_magnitude_is_reachable() {
        // DFS over the whole tree from 40 must be able to reach every 0..40.
        fn collect(s: &Shrinkable<i128>, out: &mut std::collections::BTreeSet<i128>) {
            out.insert(*s.value());
            for c in s.shrinks() {
                collect(&c, out);
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        collect(&shrink_towards(40, 0), &mut seen);
        assert_eq!(seen.len(), 41);
    }

    #[test]
    fn typed_unsigned() {
        let s = shrink_integral(9u8);
        assert_eq!(*s.value(), 9u8);
        assert_eq!(*s.shrinks().next().unwrap().value(), 0u8);
    }
}
