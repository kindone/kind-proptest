//! Float shrinking, port of cppproptest's `floatShrinks`: shrink the binary
//! exponent, then try a fraction of 0.5, then drop the fractional part.

use crate::shrinkable::{empty, lazy, ShrinkIter, Shrinkable};
use crate::shrinker::integral::search_tree;
use std::fmt::Debug;
use std::rc::Rc;

/// `f32` or `f64`.
pub trait Float: Copy + Debug + PartialOrd + 'static {
    const MAX: Self;
    const MIN: Self;
    const NAN: Self;
    const INFINITY: Self;
    const NEG_INFINITY: Self;
    fn to_f64(self) -> f64;
    fn from_f64(v: f64) -> Self;
    /// Reinterprets random bits as a float (may be NaN or infinite).
    fn from_random_bits(bits: u64) -> Self;
}

macro_rules! impl_float {
    ($t:ident, $from_bits:expr) => {
        impl Float for $t {
            const MAX: Self = $t::MAX;
            const MIN: Self = $t::MIN;
            const NAN: Self = $t::NAN;
            const INFINITY: Self = $t::INFINITY;
            const NEG_INFINITY: Self = $t::NEG_INFINITY;
            fn to_f64(self) -> f64 {
                self as f64
            }
            fn from_f64(v: f64) -> Self {
                v as $t
            }
            fn from_random_bits(bits: u64) -> Self {
                $from_bits(bits)
            }
        }
    };
}
impl_float!(f32, |b: u64| f32::from_bits((b >> 32) as u32));
impl_float!(f64, f64::from_bits);

/// C's `frexp` for finite values: `v = fraction * 2^exp` with
/// `|fraction|` in `[0.5, 1)`, or `(0, 0)` for zero.
fn frexp(v: f64) -> (f64, i32) {
    if v == 0.0 || !v.is_finite() {
        return (v, 0);
    }
    let biased = ((v.to_bits() >> 52) & 0x7ff) as i32;
    if biased == 0 {
        // subnormal: scale into the normal range first
        let (f, e) = frexp(v * pow2(64));
        return (f, e - 64);
    }
    let fraction = f64::from_bits((v.to_bits() & !(0x7ffu64 << 52)) | (1022u64 << 52));
    (fraction, biased - 1022)
}

/// `2^e` for `e` in the normal exponent range.
fn pow2(e: i32) -> f64 {
    debug_assert!((-1022..=1023).contains(&e));
    f64::from_bits(((1023 + e) as u64) << 52)
}

/// C's `ldexp`.
fn ldexp(mut v: f64, mut e: i32) -> f64 {
    while e > 1000 {
        v *= pow2(1000);
        e -= 1000;
    }
    while e < -1000 {
        v *= pow2(-1000);
        e += 1000;
    }
    v * pow2(e)
}

fn compose<F: Float>(fraction: f64, exp: i32) -> F {
    F::from_f64(ldexp(fraction, exp))
}

fn one<F: Float>(v: F) -> ShrinkIter<F> {
    Box::new(std::iter::once(Shrinkable::new(v)))
}

fn float_shrinks<F: Float>(value: F) -> ShrinkIter<F> {
    let v = value.to_f64();
    if v == 0.0 {
        return empty();
    }
    if v.is_nan() {
        return one(F::from_f64(0.0));
    }
    let basis = if v == f64::INFINITY {
        F::MAX.to_f64()
    } else if v == f64::NEG_INFINITY {
        F::MIN.to_f64()
    } else {
        v
    };
    let (fraction, exp) = frexp(basis);

    // shrink the exponent, with 0.0 prepended
    let by_exp: Shrinkable<F> =
        search_tree(exp as i128, 0).map(move |e| compose::<F>(fraction, *e as i32));
    let inner = by_exp.clone();
    by_exp
        .with(move || {
            let inner = inner.clone();
            Box::new(
                std::iter::once(Shrinkable::new(F::from_f64(0.0)))
                    .chain(lazy(move || inner.shrinks())),
            )
        })
        // shrink the fraction to 0.5
        .and_then(|shr| {
            let v = shr.value().to_f64();
            if v == 0.0 {
                return empty();
            }
            let (_, exp) = frexp(v);
            one(compose::<F>(0.5f64.copysign(v), exp))
        })
        // drop the fractional part
        .and_then(|shr| {
            let v = shr.value().to_f64();
            let whole = v.trunc();
            if whole != 0.0 && whole.abs() < v.abs() {
                one(F::from_f64(whole))
            } else {
                empty()
            }
        })
        .shrinks()
}

/// Shrinks a float towards zero.
pub fn shrink_float<F: Float>(value: F) -> Shrinkable<F> {
    Shrinkable::with_shrinks(value, move || float_shrinks(value))
        .regrowable(Rc::new(|v| shrink_float(*v)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frexp_ldexp_roundtrip() {
        for v in [
            1.0,
            -3.75,
            f64::MAX,
            f64::MIN,
            f64::MIN_POSITIVE,
            f64::from_bits(1),
            1e-310,
        ] {
            let (f, e) = frexp(v);
            assert!((0.5..1.0).contains(&f.abs()), "{v}: fraction {f}");
            assert_eq!(ldexp(f, e).to_bits(), v.to_bits(), "{v}");
        }
    }

    #[test]
    fn zero_is_minimal_and_first() {
        assert!(shrink_float(0.0f64).shrinks().next().is_none());
        for v in [8.5f64, -1234.5, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(*shrink_float(v).shrinks().next().unwrap().value(), 0.0);
        }
    }

    fn walk(s: &Shrinkable<f64>, depth: usize, out: &mut Vec<f64>) {
        out.push(*s.value());
        if depth > 0 {
            for c in s.shrinks() {
                walk(&c, depth - 1, out);
            }
        }
    }

    #[test]
    fn finite_values_shrink_to_finite_values() {
        for v in [f64::MAX, f64::MIN, 123.456, -0.001, 1e-310] {
            let mut out = vec![];
            walk(&shrink_float(v), 3, &mut out);
            assert!(out.iter().all(|x| x.is_finite()), "{v}");
        }
        for c in shrink_float(f32::MAX).shrinks() {
            assert!(c.value().is_finite());
        }
    }
}
