use crate::gen::BoxGen;
use crate::shrinker::integral::{shrink_towards, Integral};

/// Uniform integer in `[min, max]`, shrinking towards zero (or the nearest
/// bound if zero is outside the range).
pub fn int_range<T: Integral>(min: T, max: T) -> BoxGen<T> {
    let (lo, hi) = (min.to_i128(), max.to_i128());
    assert!(lo <= hi, "int_range: min {min:?} > max {max:?}");
    let target = 0i128.clamp(lo, hi);
    BoxGen::from_fn(move |rng| {
        let v = rng.range_i128(lo, hi);
        shrink_towards(v, target).map(|x| T::from_i128(*x))
    })
}

/// Uniform integer over the whole range of `T`.
pub fn integral<T: Integral>() -> BoxGen<T> {
    int_range(T::from_i128(T::MIN_I128), T::from_i128(T::MAX_I128))
}
