//! Shrinking of list-like containers: membership-wise (port of cppproptest's
//! `shrinkFrontAndThenMid`) and element-wise shrinking, both offered at every node.
//!
//! Note: element-wise shrinking here is the simple one-element-at-a-time
//! variant, not cppproptest's bulk (power/offset) variant yet.

use crate::shrinkable::{empty, ShrinkIter, Shrinkable};
use crate::shrinker::integral::search_tree;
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
    search_tree((max_front - min_front) as i128, 0)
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

/// The shrink tree of a list. *Every* node offers member removals first and
/// then element shrinks, and a node produced by shrinking an element offers
/// both again, because a smaller value can make a new removal possible.
///
/// The same list can therefore be reached along different paths; the property
/// runner never *tries* a value twice.
fn list_tree<E: 'static>(
    elems: Elems<E>,
    min_size: usize,
    elementwise_enabled: bool,
    membershipwise_enabled: bool,
) -> Shrinkable<Elems<E>> {
    let root = Shrinkable::new(elems);
    let shr = if membershipwise_enabled {
        shrink_membershipwise(&root, min_size)
    } else {
        root
    };
    let shr = if elementwise_enabled {
        // `concat`, not `and_then`: `and_then` would only offer element shrinks
        // where no removal is left, which a shrinker usually never reaches.
        shr.concat(move |node| elementwise(node, min_size, membershipwise_enabled))
    } else {
        shr
    };
    shr.regrowable(Rc::new(move |v| {
        list_tree(
            v.clone(),
            min_size,
            elementwise_enabled,
            membershipwise_enabled,
        )
    }))
}

/// Shrinks one element at a time, simplest candidate first.
fn elementwise<E: 'static>(
    parent: &Shrinkable<Elems<E>>,
    min_size: usize,
    membershipwise_enabled: bool,
) -> ShrinkIter<Elems<E>> {
    let base = parent.value_rc();
    let len = base.len();
    Box::new((0..len).flat_map(move |i| {
        let base = base.clone();
        // fresh: other elements may have changed since this one was shrunk
        let elem_shrinks = base[i].refresh().shrinks();
        elem_shrinks.map(move |replacement| {
            let mut v: Elems<E> = (*base).clone();
            v[i] = replacement;
            list_tree(v, min_size, true, membershipwise_enabled)
        })
    }))
}

/// Membership-wise and element-wise shrinking of a vector of shrinkable
/// elements, mapped to the plain `Vec<E>` value.
pub fn shrink_vector<E: Clone + 'static>(
    elems: Elems<E>,
    min_size: usize,
    elementwise_enabled: bool,
    membershipwise_enabled: bool,
) -> Shrinkable<Vec<E>> {
    list_tree(elems, min_size, elementwise_enabled, membershipwise_enabled)
        .map(|v| v.iter().map(|s| s.value().clone()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shrinker::integral::shrink_integral;

    fn elems(v: &[i32]) -> Elems<i32> {
        v.iter().map(|x| shrink_integral(*x)).collect()
    }

    /// All values down to `depth` steps (the full tree has many paths).
    fn walk(s: &Shrinkable<Vec<i32>>, depth: usize, out: &mut Vec<Vec<i32>>) {
        out.push(s.value().clone());
        if depth > 0 {
            for c in s.shrinks() {
                walk(&c, depth - 1, out);
            }
        }
    }

    fn all_values(s: &Shrinkable<Vec<i32>>, out: &mut Vec<Vec<i32>>) {
        walk(s, 4, out);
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
    fn values_shrink_while_removals_are_still_possible() {
        let s = shrink_vector(elems(&[9, 8, 7]), 0, true, true);
        let children: Vec<Vec<i32>> = s.shrinks().map(|c| c.value().clone()).collect();
        for want in [vec![], vec![9], vec![0, 8, 7], vec![9, 0, 7], vec![9, 8, 0]] {
            assert!(children.contains(&want), "missing {want:?} in {children:?}");
        }
        // removals come first
        assert_eq!(children[0], Vec::<i32>::new());
        // and after a value shrinks, members can still be removed
        let shrunk = s.shrinks().find(|c| *c.value() == vec![0, 8, 7]).unwrap();
        assert!(shrunk.shrinks().any(|c| *c.value() == vec![0]));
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
