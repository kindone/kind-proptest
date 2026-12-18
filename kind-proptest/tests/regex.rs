//! `gen::string_regex` — generated strings must match their pattern, respect
//! repetition bounds, and shrink to a minimal match. The last test oracle-tests
//! our generator against proptest's `string_regex` over a shared corpus, with
//! the `regex` crate as the authoritative matcher.
#![cfg(feature = "regex")]

use kind_proptest::gen::{string_regex, Gen};
use kind_proptest::{Property, Random};
use regex::Regex;

/// Patterns both kind-proptest and proptest support.
const PATTERNS: &[&str] = &[
    r"[a-z]{1,8}",
    r"\d{3}-\d{4}",
    r"(foo|bar|baz)+",
    r"[A-Za-z0-9_]{0,10}",
    r"a*b+c?",
    r"[0-9]{2,4}\.[0-9]{2}",
    r"(ab|cd)*",
    r"x{5}",
    r"[aeiou]",
];

/// `n` samples from our generator for `pattern`.
fn samples(pattern: &str, n: usize, seed: u64) -> Vec<String> {
    let g = string_regex(pattern);
    let mut rng = Random::new(seed);
    (0..n)
        .map(|_| g.generate(&mut rng).value().clone())
        .collect()
}

/// Anchored matcher: the *whole* string must be described by the pattern.
fn whole_match(pattern: &str) -> Regex {
    Regex::new(&format!("^(?:{pattern})$")).unwrap()
}

#[test]
fn generated_strings_match_their_pattern() {
    for &pat in PATTERNS {
        let re = whole_match(pat);
        for s in samples(pat, 200, 42) {
            assert!(re.is_match(&s), "pattern {pat:?} produced non-match {s:?}");
        }
    }
}

#[test]
fn repetition_bounds_are_respected() {
    // ASCII class -> one byte per char, so byte length equals the repeat count.
    for s in samples(r"[a-c]{2,4}", 300, 7) {
        assert!(
            (2..=4).contains(&s.len()),
            "length {} outside 2..=4 for {s:?}",
            s.len()
        );
    }
}

#[test]
fn unbounded_repetition_is_capped() {
    use kind_proptest::gen::REGEX_UNBOUNDED_REPEAT_MAX;
    // `a*` has min 0, so the cap is 0 + REGEX_UNBOUNDED_REPEAT_MAX.
    for s in samples(r"a*", 500, 11) {
        assert!(
            s.len() <= REGEX_UNBOUNDED_REPEAT_MAX,
            "produced {} 'a's, over the cap {REGEX_UNBOUNDED_REPEAT_MAX}",
            s.len()
        );
    }
}

#[test]
fn shrinks_to_a_minimal_matching_string() {
    // The property "len < 3" fails for any match of [a-z]{3,6}. Shrinking should
    // minimize length toward the lower bound (3) and each char toward 'a'.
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

/// Oracle / differential test: for a shared corpus, proptest (a trusted, mature
/// generator) and our generator must both produce only strings that the `regex`
/// crate accepts as a whole match, and both must accept every pattern.
#[test]
fn oracle_matches_proptest_on_a_corpus() {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::TestRunner;

    for &pat in PATTERNS {
        let re = whole_match(pat);

        // proptest must accept the pattern and only produce whole matches.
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

        // Ours must accept the same pattern (samples() would panic otherwise)
        // and likewise produce only whole matches.
        for s in samples(pat, 100, 99) {
            assert!(
                re.is_match(&s),
                "kind-proptest produced non-match {s:?} for {pat:?}"
            );
        }
    }
}
