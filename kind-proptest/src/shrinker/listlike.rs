//! Shrinking of list-like containers: membership-wise (port of cppproptest's
//! `shrinkFrontAndThenMid`) followed by element-wise shrinking.
//!
//! Note: element-wise shrinking here is the simple one-element-at-a-time
//! variant, not cppproptest's bulk (power/offset) variant yet.

use crate::shrinkable::{empty, lazy, ShrinkIter, Shrinkable};
use crate::shrinker::integral::shrink_towards;
use std::rc::Rc;

type Elems<E> = Vec<Shrinkable<E>>;

/// Membership-wise shrinking: tries to remove as much of the front as
/// possible while keeping `rear_size` trailing elements, then fixes one more
/// element to the rear and repeats.
pub fn shrink_membershipwise<E: 'static>(
    shr: &Shrinkable<Elems<E>>,
    min_size: usize,
) -> Shrinkable<Elems<E>> {
    front_and_then_mid(shr, min_size, 0)
}

fn front_and_then_mid<E: 'static>(
    shr: &Shrinkable<Elems<E>>,
    min_size: usize,
    rear_size: usize,
) -> Shrinkable<Elems<E>> {
    let len = shr.value().len();
    let min_front = min_size.saturating_sub(rear_size);
    let max_front = len - rear_size;
    let source = shr.clone();
    shrink_towards((max_front - min_front) as i128, 0)
        .map(move |s| *s as usize + min_front)
        .flat_map(move |front| {
            let cont = source.value();
            let mut v: Elems<E> = cont[..*front].to_vec();
            v.extend_from_slice(&cont[max_front..]);
            Shrinkable::new(v)
        })
        .concat(move |parent| {
            let parent_size = parent.value().len();
            if parent_size <= min_size || parent_size <= rear_size {
                return empty();
            }
            front_and_then_mid(parent, min_size, rear_size + 1).shrinks()
        })
}

/// Shrinks one element at a time, simplest candidate first, recursively.
fn elementwise<E: 'static>(parent: &Shrinkable<Elems<E>>) -> ShrinkIter<Elems<E>> {
    let base = parent.value_rc();
    let len = base.len();
    Box::new((0..len).flat_map(move |i| {
        let base = base.clone();
        let elem_shrinks = base[i].shrinks();
        elem_shrinks.map(move |replacement| {
            let mut v: Elems<E> = (*base).clone();
            v[i] = replacement;
            let node = Shrinkable::new(v);
            node.with({
                let node = node.clone();
                move || lazy({
                    let node = node.clone();
                    move || elementwise(&node)
                })
            })
        })
    }))
}

/// Membership-wise then element-wise shrinking of a vector of shrinkable
/// elements, finally mapped to the plain `Vec<E>` value.
pub fn shrink_vector<E: Clone + 'static>(
    elems: Elems<E>,
    min_size: usize,
    elementwise_enabled: bool,
    membershipwise_enabled: bool,
) -> Shrinkable<Vec<E>> {
    let root = Shrinkable::new(elems);
    let mut shr = if membershipwise_enabled {
        shrink_membershipwise(&root, min_size)
    } else {
        root
    };
    if elementwise_enabled {
        shr = shr.and_then(|leaf| elementwise(leaf));
    }
    let to_values: Rc<dyn Fn(&Elems<E>) -> Vec<E>> =
        Rc::new(|v| v.iter().map(|s| s.value().clone()).collect());
    shr.map(move |v| to_values(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shrinker::integral::shrink_integral;

    fn elems(v: &[i32]) -> Elems<i32> {
        v.iter().map(|x| shrink_integral(*x)).collect()
    }

    fn all_values(s: &Shrinkable<Vec<i32>>, out: &mut Vec<Vec<i32>>) {
        out.push(s.value().clone());
        for c in s.shrinks() {
            all_values(&c, out);
        }
    }

    #[test]
    fn first_shrink_is_empty_when_allowed() {
        let s = shrink_vector(elems(&[3, 4, 5]), 0, true, true);
        assert_eq!(s.shrinks().next().unwrap().value(), &Vec::<i32>::new());
    }

    #[test]
    fn respects_min_size() {
        let s = shrink_vector(elems(&[3, 4, 5, 6]), 2, true, true);
        let mut all = vec![];
        all_values(&s, &mut all);
        assert!(all.iter().all(|v| v.len() >= 2));
        assert!(all.contains(&vec![0, 0]));
    }

    #[test]
    fn reaches_every_subsequence_of_two() {
        let s = shrink_vector(elems(&[1, 2]), 0, false, true);
        let mut all = vec![];
        all_values(&s, &mut all);
        for want in [vec![], vec![1], vec![2], vec![1, 2]] {
            assert!(all.contains(&want), "missing {want:?} in {all:?}");
        }
    }

    #[test]
    fn elementwise_shrinks_values() {
        let s = shrink_vector(elems(&[5]), 1, true, true);
        let mut all = vec![];
        all_values(&s, &mut all);
        assert!(all.contains(&vec![0]));
        assert!(all.iter().all(|v| v.len() == 1));
    }
}
