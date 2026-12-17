use crate::gen::BoxGen;
use crate::shrinkable::Shrinkable;
use crate::shrinker::floating::{shrink_float, Float};

/// Finite `f32`/`f64` values over the whole finite range (including
/// subnormals). Never NaN or infinite.
pub fn floating<F: Float>() -> BoxGen<F> {
    floating_with(0.0, 0.0, 0.0)
}

/// Like [`floating`], additionally producing NaN, +inf and -inf with the given
/// probabilities. Panics unless each is in `[0, 1]` and their sum is at most 1.
pub fn floating_with<F: Float>(nan_prob: f64, pos_inf_prob: f64, neg_inf_prob: f64) -> BoxGen<F> {
    for (name, p) in [
        ("nan_prob", nan_prob),
        ("pos_inf_prob", pos_inf_prob),
        ("neg_inf_prob", neg_inf_prob),
    ] {
        assert!(
            (0.0..=1.0).contains(&p),
            "{name} must be in [0, 1], got {p}"
        );
    }
    let total = nan_prob + pos_inf_prob + neg_inf_prob;
    assert!(
        total <= 1.0,
        "probabilities must sum to at most 1, got {total}"
    );

    BoxGen::from_fn(move |rng| {
        if total > 0.0 {
            let r = rng.next_f64();
            if r < nan_prob {
                return Shrinkable::new(F::NAN);
            } else if r < nan_prob + pos_inf_prob {
                return Shrinkable::new(F::INFINITY);
            } else if r < total {
                return Shrinkable::new(F::NEG_INFINITY);
            }
        }
        loop {
            let v = F::from_random_bits(rng.next_u64());
            if v.to_f64().is_finite() {
                return shrink_float(v);
            }
        }
    })
}
