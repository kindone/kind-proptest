//! String shrinking: shorter prefixes first, then shorter suffixes, and again
//! from every node. Lengths are counted in `char`s. Characters themselves are
//! not shrunk (as in cppproptest).
//!
//! Unlike cppproptest, both directions pick the number of characters *kept*,
//! so a step always makes the string shorter.

use crate::shrinkable::Shrinkable;
use crate::shrinker::integral::search_tree;
use std::rc::Rc;

/// Shrinks the string made of `chars`, never below `min_len` characters.
pub fn shrink_string(chars: Vec<char>, min_len: usize) -> Shrinkable<String> {
    assert!(chars.len() >= min_len, "string shorter than min_len");
    let end = chars.len();
    substring_tree(Rc::new(chars), 0, end, min_len)
}

/// The tree of `chars[start..end]`.
fn substring_tree(
    chars: Rc<Vec<char>>,
    start: usize,
    end: usize,
    min_len: usize,
) -> Shrinkable<String> {
    let value: String = chars[start..end].iter().collect();
    Shrinkable::with_shrinks(value, move || {
        let spare = (end - start - min_len) as i128;
        // lengths to try, shortest first: min_len, then a binary search
        let lengths = move || {
            search_tree(spare, 0)
                .shrinks()
                .map(move |extra| min_len + *extra.value() as usize)
        };
        let (front, back) = (chars.clone(), chars.clone());
        let prefixes =
            lengths().map(move |len| substring_tree(front.clone(), start, start + len, min_len));
        let suffixes = lengths()
            // the empty string is already among the prefixes
            .filter(|len| *len > 0)
            .map(move |len| substring_tree(back.clone(), end - len, end, min_len));
        Box::new(prefixes.chain(suffixes))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk(s: &Shrinkable<String>, out: &mut std::collections::BTreeSet<String>) {
        out.insert(s.value().clone());
        for c in s.shrinks() {
            walk(&c, out);
        }
    }

    #[test]
    fn prefixes_come_first() {
        let s = shrink_string("abc".chars().collect(), 0);
        let first: Vec<String> = s.shrinks().map(|c| c.value().clone()).collect();
        assert_eq!(&first[..3], ["", "a", "ab"]);
    }

    #[test]
    fn reaches_all_substrings() {
        let mut seen = Default::default();
        walk(&shrink_string("abcd".chars().collect(), 0), &mut seen);
        for want in ["", "a", "d", "bc", "cd", "bcd", "abcd"] {
            assert!(seen.contains(want), "missing {want:?}");
        }
    }

    #[test]
    fn never_shorter_than_min_len() {
        for min in 0..=5 {
            let mut seen = Default::default();
            walk(&shrink_string("abcde".chars().collect(), min), &mut seen);
            assert!(
                seen.iter().all(|s: &String| s.len() >= min),
                "min {min}: {seen:?}"
            );
        }
    }

    #[test]
    fn min_len_values_are_reachable() {
        // every substring of length >= min_len must be reachable
        let mut seen = Default::default();
        walk(&shrink_string("abcdef".chars().collect(), 3), &mut seen);
        for want in ["abc", "bcd", "cde", "def", "abcd", "bcde", "cdef", "bcdef"] {
            assert!(seen.contains(want), "missing {want:?} in {seen:?}");
        }
    }

    #[test]
    fn counts_chars_not_bytes() {
        let mut seen = Default::default();
        walk(&shrink_string("é한😀".chars().collect(), 2), &mut seen);
        assert!(seen.iter().all(|s: &String| s.chars().count() >= 2));
        assert!(seen.contains("한😀"));
    }
}
