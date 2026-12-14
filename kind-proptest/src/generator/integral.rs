use crate::gen::BoxGen;
use crate::shrinker::integral::{shrink_towards, Integral};
use std::rc::Rc;

/// Probability that a generated integer is drawn from the edge set rather than
/// uniformly. Matches cppproptest's boundary-value probability (0.3).
const EDGE_PROB: f64 = 0.3;

/// "Interesting" values worth hitting far more often than uniform sampling
/// would: the range's own endpoints and their neighbours, small magnitudes
/// around zero, and the signed/unsigned extremes of every standard integer
/// width (which catch truncation and sign-handling bugs) — all filtered to
/// `[lo, hi]`. Always contains at least `lo` and `hi`, so it is never empty.
///
/// cppproptest applies boundary bias only when the range is the full type
/// range; here it applies to any range (biasing toward that range's own edges),
/// which is where off-by-one bugs usually hide. Only the generated
/// *distribution* changes — shrinking is still `shrink_towards`, so shrink trees
/// (and the cross-port contract tests) are unaffected.
fn edge_candidates(lo: i128, hi: i128) -> Vec<i128> {
    let mut seeds = vec![0i128, -1, 1, -2, 2, lo, hi];
    if lo < hi {
        seeds.push(lo + 1);
        seeds.push(hi - 1);
    }
    for b in [
        i8::MIN as i128,
        i8::MAX as i128,
        u8::MAX as i128,
        i16::MIN as i128,
        i16::MAX as i128,
        u16::MAX as i128,
        i32::MIN as i128,
        i32::MAX as i128,
        u32::MAX as i128,
        i64::MIN as i128,
        i64::MAX as i128,
        u64::MAX as i128,
    ] {
        seeds.push(b - 1);
        seeds.push(b);
        seeds.push(b + 1);
    }
    seeds.retain(|&v| lo <= v && v <= hi);
    seeds.sort_unstable();
    seeds.dedup();
    seeds
}

/// Integer in `[min, max]`, shrinking towards zero (or the nearest bound if
/// zero is outside the range). Generation is biased towards edge values
/// (range endpoints, zero, and type-width extremes that fall in range) with
/// probability [`EDGE_PROB`]; otherwise uniform.
pub fn int_range<T: Integral>(min: T, max: T) -> BoxGen<T> {
    let (lo, hi) = (min.to_i128(), max.to_i128());
    assert!(lo <= hi, "int_range: min {min:?} > max {max:?}");
    let target = 0i128.clamp(lo, hi);
    let edges = Rc::new(edge_candidates(lo, hi));
    BoxGen::from_fn(move |rng| {
        let v = if rng.bool(EDGE_PROB) {
            edges[rng.size(0, edges.len())]
        } else {
            rng.range_i128(lo, hi)
        };
        shrink_towards(v, target).map(|x| T::from_i128(*x))
    })
}

/// Integer over the whole range of `T`, with edge-value bias (see
/// [`int_range`]).
pub fn integral<T: Integral>() -> BoxGen<T> {
    int_range(T::from_i128(T::MIN_I128), T::from_i128(T::MAX_I128))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gen::Gen;
    use crate::random::Random;

    #[test]
    fn stays_within_range() {
        let mut rng = Random::new(1);
        let g = int_range(-7i32, 42);
        for _ in 0..5000 {
            let v = *g.generate(&mut rng).value();
            assert!((-7..=42).contains(&v), "{v} out of range");
        }
    }

    #[test]
    fn edge_values_are_over_represented() {
        // With uniform sampling, hitting exactly min/max of a wide range is
        // astronomically unlikely; edge bias should make it common.
        let mut rng = Random::new(2);
        let g = int_range(-1_000_000i64, 1_000_000);
        let (mut lo_hits, mut hi_hits, mut zero_hits) = (0, 0, 0);
        for _ in 0..10_000 {
            match *g.generate(&mut rng).value() {
                -1_000_000 => lo_hits += 1,
                1_000_000 => hi_hits += 1,
                0 => zero_hits += 1,
                _ => {}
            }
        }
        assert!(lo_hits > 50, "min under-represented: {lo_hits}");
        assert!(hi_hits > 50, "max under-represented: {hi_hits}");
        assert!(zero_hits > 50, "zero under-represented: {zero_hits}");
    }

    #[test]
    fn candidates_cover_endpoints_and_in_range_extremes() {
        let c = edge_candidates(-10, 300);
        for want in [-10, -2, -1, 0, 1, 2, 300, i8::MAX as i128, u8::MAX as i128] {
            assert!(c.contains(&want), "missing {want} in {c:?}");
        }
        // out-of-range extremes are excluded
        assert!(!c.contains(&(i16::MAX as i128)));
        assert!(!c.contains(&(i8::MIN as i128)));
    }

    #[test]
    fn single_value_range_is_degenerate_but_valid() {
        let mut rng = Random::new(3);
        let g = int_range(5u8, 5);
        for _ in 0..100 {
            assert_eq!(*g.generate(&mut rng).value(), 5);
        }
    }

    #[test]
    fn full_unsigned_range_generates_extremes() {
        let mut rng = Random::new(4);
        let g = integral::<u8>();
        let (mut saw_min, mut saw_max) = (false, false);
        for _ in 0..2000 {
            match *g.generate(&mut rng).value() {
                0 => saw_min = true,
                255 => saw_max = true,
                _ => {}
            }
        }
        assert!(saw_min && saw_max, "full u8 range should hit 0 and 255");
    }
}
