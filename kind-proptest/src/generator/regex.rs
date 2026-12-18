//! Generate strings that match a regular expression.
//!
//! The pattern is parsed into [`regex_syntax`]'s high-level IR (HIR) and each
//! node is mapped to an ordinary generator built from the existing combinators
//! ([`just`], [`one_of_weighted`], [`char_range`], [`vec_of`], [`zip`]). Because
//! the result is composed entirely of those, **shrinking is integrated for
//! free**: a counterexample minimizes toward fewer repetitions, earlier
//! alternation branches, and lower code points, exactly like any other
//! generator.
//!
//! ```
//! use kind_proptest::{gen, for_all};
//!
//! for_all(gen::string_regex(r"[a-z]{1,8}"), |s| {
//!     s.chars().all(|c| c.is_ascii_lowercase()) && (1..=8).contains(&s.len())
//! });
//! ```
//!
//! # Supported constructs and limitations
//!
//! * Literals, character classes, concatenation, alternation, groups, and
//!   repetition (`*`, `+`, `?`, `{n}`, `{n,}`, `{n,m}`) are supported.
//! * An **unbounded** repetition (`*`, `+`, `{n,}`) is capped at `n +`
//!   [`REGEX_UNBOUNDED_REPEAT_MAX`] repetitions, so generation always
//!   terminates and counterexamples stay small.
//! * Anchors and look-around (`^`, `$`, `\b`) are treated as empty — the
//!   generator produces the *body* of the match, so an anchored pattern yields
//!   the same strings as its unanchored form.
//! * Full Unicode classes are honoured (`.` is any character except newline,
//!   `\w`/`\d` span their Unicode ranges). Byte classes map each byte to the
//!   corresponding `char` (best effort for a `String` target).

use crate::gen::{
    char_range, just, one_of_weighted, rest, vec_of, weighted, zip, BoxGen, Gen, Weighted,
};
use regex_syntax::hir::{Class, Hir, HirKind, Literal};

/// Repetitions added past the minimum for an unbounded quantifier (`*`, `+`,
/// `{n,}`). Keeps generation finite and counterexamples readable.
pub const REGEX_UNBOUNDED_REPEAT_MAX: usize = 16;

/// A generator of strings matching `pattern`.
///
/// Panics if `pattern` is not a valid regular expression — the pattern is
/// almost always a literal, so an invalid one is a test-authoring bug.
pub fn string_regex(pattern: &str) -> BoxGen<String> {
    let hir = regex_syntax::parse(pattern)
        .unwrap_or_else(|e| panic!("string_regex: invalid pattern {pattern:?}: {e}"));
    hir_to_gen(&hir)
}

fn hir_to_gen(hir: &Hir) -> BoxGen<String> {
    match hir.kind() {
        // Anchors / look-around contribute nothing to the generated text.
        HirKind::Empty | HirKind::Look(_) => just(String::new()),
        HirKind::Literal(Literal(bytes)) => just(String::from_utf8_lossy(bytes).into_owned()),
        HirKind::Class(class) => class_to_gen(class),
        HirKind::Repetition(rep) => {
            let inner = hir_to_gen(&rep.sub);
            let min = rep.min as usize;
            let max = match rep.max {
                Some(m) => m as usize,
                None => min + REGEX_UNBOUNDED_REPEAT_MAX,
            };
            vec_of(inner, min, max).map(|parts: &Vec<String>| parts.concat())
        }
        HirKind::Capture(cap) => hir_to_gen(&cap.sub),
        HirKind::Concat(hirs) => {
            // Fold the fragments with `zip`, which keeps both sides' shrink
            // trees, so every fragment shrinks independently.
            let mut acc = just(String::new());
            for h in hirs {
                let part = hir_to_gen(h);
                acc = zip(acc, part).map(|(a, b): &(String, String)| {
                    let mut s = a.clone();
                    s.push_str(b);
                    s
                });
            }
            acc
        }
        HirKind::Alternation(hirs) => {
            // Equal-weight choice; each branch shrinks within itself, and the
            // chosen branch shrinks toward the earliest.
            let gens: Vec<BoxGen<String>> = hirs.iter().map(hir_to_gen).collect();
            crate::gen::one_of(gens)
        }
    }
}

/// A single character drawn from `class`, as a one-character string. Branches
/// are weighted by range size so the overall distribution is (near) uniform over
/// the class's characters: `one_of_weighted` takes probabilities summing to ≤ 1,
/// so each range gets `size / total` and the last takes the remainder via
/// [`rest`] (dodging floating-point rounding past 1.0).
fn class_to_gen(class: &Class) -> BoxGen<String> {
    let ranges: Vec<(BoxGen<char>, f64)> = match class {
        Class::Unicode(cls) => cls
            .ranges()
            .iter()
            .map(|r| {
                let size = (r.end() as u32 - r.start() as u32 + 1) as f64;
                (char_range(r.start(), r.end()), size)
            })
            .collect(),
        Class::Bytes(cls) => cls
            .ranges()
            .iter()
            .map(|r| {
                let size = (r.end() as u32 - r.start() as u32 + 1) as f64;
                (char_range(char::from(r.start()), char::from(r.end())), size)
            })
            .collect(),
    };
    match ranges.len() {
        0 => just(String::new()),
        1 => ranges
            .into_iter()
            .next()
            .unwrap()
            .0
            .map(|c: &char| c.to_string()),
        n => {
            let total: f64 = ranges.iter().map(|(_, s)| *s).sum();
            let items: Vec<Weighted<char>> = ranges
                .into_iter()
                .enumerate()
                .map(|(i, (g, s))| {
                    if i + 1 == n {
                        rest(g)
                    } else {
                        weighted(g, s / total)
                    }
                })
                .collect();
            one_of_weighted(items).map(|c: &char| c.to_string())
        }
    }
}
