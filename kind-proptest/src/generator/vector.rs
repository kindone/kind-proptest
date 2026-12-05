use crate::gen::{BoxGen, Gen};
use crate::shrinkable::Shrinkable;
use crate::shrinker::listlike::shrink_vector;

/// Vectors with length uniform in `[min_len, max_len]`.
pub fn vec_of<G>(elem: G, min_len: usize, max_len: usize) -> BoxGen<Vec<G::Value>>
where
    G: Gen + 'static,
    G::Value: Clone,
{
    assert!(min_len <= max_len, "vec_of: min_len > max_len");
    BoxGen::from_fn(move |rng| {
        let len = rng.size(min_len, max_len + 1);
        let elems: Vec<Shrinkable<G::Value>> = (0..len).map(|_| elem.generate(rng)).collect();
        shrink_vector(elems, min_len, true, true)
    })
}
