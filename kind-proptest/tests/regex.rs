//! Property-based tests for `gen::string_regex`.
//!
//! The invariants, each checked over many inputs:
//!   * every generated string is a *whole* match of its pattern;
//!   * repetition bounds (`{m,n}`) and the unbounded cap are respected;
//!   * a literal pattern generates exactly that literal (round-trip);
//!   * generation is deterministic in the seed;
//!   * a counterexample shrinks to a minimal match.
//!
//! Plus a differential oracle against proptest's `string_regex`.
//!
//! The authoritative matcher is the `regex` crate, anchored with `\A…\z` (the
//! absolute string ends — unlike `$`, `\z` does not match before a trailing
//! newline, so classes that include `\n` are checked correctly).
#![cfg(feature = "regex")]

use kind_proptest::prelude::*;
use regex::Regex;

/// A corpus covering every construct: literals, all quantifiers, class forms
/// (ranges, negation, multi-range, shorthands, dot), alternation, capturing and
/// non-capturing groups, case-insensitivity, anchors, nesting, and empties.
const CORPUS: &[&str] = &[
    r"",
    r"abc",
    r"a?",
    r"a*",
    r"a+",
    r"a{3}",
    r"a{2,}",
    r"a{2,5}",
    r"a{0}",
    r"[a-z]",
    r"[^a-z]",
    r"[a-cx-z]",
    r"[aeiou]+",
    r"\d",
    r"\w{1,4}",
    r"\s",
    r".",
    r"(foo|bar|baz)",
    r"(a|b)+",
    r"(?:ab)+",
    r"(ab)(cd)",
    r"(a|)",
    r"(?i)hello",
    r"(a{2}){3}",
    r"[a-z]+@[a-z]+\.(com|org)",
    r"\d{3}-\d{4}",
];

/// Anchored whole-string matcher for `pattern`.
fn whole_match(pattern: &str) -> Regex {
    Regex::new(&format!(r"\A(?:{pattern})\z")).unwrap()
}

/// `n` samples from our generator for `pattern`.
fn samples(pattern: &str, n: usize, seed: u64) -> Vec<String> {
    let g = string_regex(pattern);
    let mut rng = Random::new(seed);
    (0..n)
        .map(|_| g.generate(&mut rng).value().clone())
        .collect()
}

/// Property: every string the generator produces is a whole match — checked by
/// running each corpus pattern as a property (200 random draws, shrinking on
/// failure to the minimal non-matching string).
#[test]
fn every_generated_string_wholly_matches_its_pattern() {
    for &pat in CORPUS {
        let re = whole_match(pat);
        Property::new().run(string_regex(pat), move |s: &String| re.is_match(s));
    }
}

/// Property: a literal pattern (any string, regex-escaped) generates exactly
/// that string and nothing else — over arbitrary Unicode inputs.
#[test]
fn literal_pattern_round_trips() {
    for_all(unicode_string(0, 12), |lit: &String| {
        let g = string_regex(&regex::escape(lit));
        // A pure literal has no randomness; any sample must equal the literal.
        let got = g.generate(&mut Random::new(0)).value().clone();
        got == *lit
    });
}

/// Property: for `[a-c]{lo,hi}` over random `lo <= hi`, every sample's length is
/// in `[lo, hi]` (ASCII class -> one byte per char).
#[test]
fn bounded_repetition_length_is_in_range() {
    for_all(
        tuple((int_range(0u32, 4), int_range(0u32, 4))),
        |&(a, b): &(u32, u32)| {
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            let g = string_regex(&format!("[a-c]{{{lo},{hi}}}"));
            let mut rng = Random::new(777);
            (0..40)
                .all(|_| (lo as usize..=hi as usize).contains(&g.generate(&mut rng).value().len()))
        },
    );
}

/// Property: for `a{min,}` over random `min`, every sample's length is in
/// `[min, min + REGEX_UNBOUNDED_REPEAT_MAX]`.
#[test]
fn unbounded_repetition_respects_min_and_cap() {
    for_all(int_range(0u32, 6), |&min: &u32| {
        let g = string_regex(&format!("a{{{min},}}"));
        let mut rng = Random::new(555);
        let (lo, hi) = (min as usize, min as usize + REGEX_UNBOUNDED_REPEAT_MAX);
        (0..40).all(|_| (lo..=hi).contains(&g.generate(&mut rng).value().len()))
    });
}

/// Generation is a pure function of the seed.
#[test]
fn same_seed_same_output() {
    let g = string_regex(r"[a-z]{1,8}(foo|bar)\d*");
    let draw = || {
        let mut r = Random::new(2024);
        (0..64)
            .map(|_| g.generate(&mut r).value().clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(draw(), draw());
}

/// Leading/trailing/boundary anchors are satisfiable and still whole-match.
#[test]
fn edge_anchors_still_whole_match() {
    for pat in [r"^abc$", r"^[a-z]+$", r"\bword\b"] {
        let re = whole_match(pat);
        for s in samples(pat, 100, 5) {
            assert!(re.is_match(&s), "pattern {pat:?} produced non-match {s:?}");
        }
    }
}

/// Shrinking lands on a minimal match: length -> lower bound, chars -> 'a'.
#[test]
fn shrinks_to_a_minimal_matching_string() {
    let failure = Property::new()
        .seed(1)
        .check(string_regex(r"[a-z]{3,6}"), |s: &String| s.len() < 3)
        .expect_err("a 3..=6 string is never shorter than 3, so this must fail");
    assert_eq!(
        failure.shrunk.len(),
        3,
        "should shrink to the minimum length"
    );
    assert!(
        failure.shrunk.chars().all(|c| c == 'a'),
        "chars should shrink to 'a', got {:?}",
        failure.shrunk
    );
}

/// An invalid pattern panics at construction.
#[test]
#[should_panic(expected = "invalid pattern")]
fn invalid_pattern_panics() {
    let _ = string_regex(r"[a-");
}

/// Differential oracle: for the shared corpus, proptest (a trusted, mature
/// generator) and ours must both produce only whole matches, and both must
/// accept every pattern.
#[test]
fn oracle_matches_proptest_on_a_corpus() {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::TestRunner;

    for &pat in CORPUS {
        let re = whole_match(pat);

        let strat = proptest::string::string_regex(pat)
            .unwrap_or_else(|e| panic!("proptest rejected corpus pattern {pat:?}: {e}"));
        let mut runner = TestRunner::default();
        for _ in 0..100 {
            let v = strat.new_tree(&mut runner).unwrap().current();
            assert!(
                re.is_match(&v),
                "proptest (oracle) produced non-match {v:?} for {pat:?}"
            );
        }

        for s in samples(pat, 100, 99) {
            assert!(
                re.is_match(&s),
                "kind-proptest produced non-match {s:?} for {pat:?}"
            );
        }
    }
}
