use crate::gen::BoxGen;
use crate::shrinkable::{empty, Shrinkable};

/// Booleans with `true` probability `p_true`; `true` shrinks to `false`.
pub fn bool_with(p_true: f64) -> BoxGen<bool> {
    assert!((0.0..=1.0).contains(&p_true), "probability out of range");
    BoxGen::from_fn(move |rng| {
        let v = rng.bool(p_true);
        Shrinkable::with_shrinks(v, move || {
            if v {
                Box::new(std::iter::once(Shrinkable::new(false)))
            } else {
                empty()
            }
        })
    })
}

/// Fair booleans.
pub fn boolean() -> BoxGen<bool> {
    bool_with(0.5)
}
