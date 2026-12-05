use crate::gen::{BoxGen, Gen};
use crate::shrinkable::Shrinkable;

/// `Some` with probability `p_some`; `Some(x)` shrinks to `None` first, then
/// shrinks `x`.
pub fn option_of_with<G>(inner: G, p_some: f64) -> BoxGen<Option<G::Value>>
where
    G: Gen + 'static,
    G::Value: Clone,
{
    assert!((0.0..=1.0).contains(&p_some), "probability out of range");
    BoxGen::from_fn(move |rng| {
        if !rng.bool(p_some) {
            return Shrinkable::new(None);
        }
        let inner_shr = inner.generate(rng);
        let some = inner_shr.map(|v| Some(v.clone()));
        let for_shrinks = some.clone();
        some.with(move || {
            let rest = for_shrinks.shrinks();
            Box::new(std::iter::once(Shrinkable::new(None)).chain(rest))
        })
    })
}

/// `Option` with 80% `Some`.
pub fn option_of<G>(inner: G) -> BoxGen<Option<G::Value>>
where
    G: Gen + 'static,
    G::Value: Clone,
{
    option_of_with(inner, 0.8)
}
