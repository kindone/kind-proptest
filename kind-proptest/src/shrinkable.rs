//! `Shrinkable<T>`: a value together with a lazily evaluated tree of simpler
//! values. Mirrors cppproptest's `Shrinkable` (`map`, `flatMap`, `filter`,
//! `concat`, `andThen`).

use std::rc::Rc;

/// Lazy stream of shrink candidates, simplest first.
pub type ShrinkIter<T> = Box<dyn Iterator<Item = Shrinkable<T>>>;

type ShrinksFn<T> = Rc<dyn Fn() -> ShrinkIter<T>>;
type RegrowFn<T> = Rc<dyn Fn() -> Shrinkable<T>>;

pub struct Shrinkable<T: 'static> {
    value: Rc<T>,
    shrinks: ShrinksFn<T>,
    /// Builds a fresh tree for `value`; see [`Shrinkable::refresh`].
    regrow: Option<RegrowFn<T>>,
}

impl<T: 'static> Clone for Shrinkable<T> {
    fn clone(&self) -> Self {
        Shrinkable {
            value: self.value.clone(),
            shrinks: self.shrinks.clone(),
            regrow: self.regrow.clone(),
        }
    }
}

/// An empty shrink stream.
pub fn empty<T: 'static>() -> ShrinkIter<T> {
    Box::new(std::iter::empty())
}

/// Defers building a stream until it is first polled.
pub fn lazy<T: 'static>(f: impl FnOnce() -> ShrinkIter<T> + 'static) -> ShrinkIter<T> {
    let mut f = Some(f);
    Box::new(std::iter::once(()).flat_map(move |_| (f.take().expect("polled once"))()))
}

impl<T: 'static> Shrinkable<T> {
    /// A value with no shrinks.
    pub fn new(value: T) -> Self {
        Shrinkable {
            value: Rc::new(value),
            shrinks: Rc::new(empty),
            regrow: None,
        }
    }

    pub fn with_shrinks(value: T, shrinks: impl Fn() -> ShrinkIter<T> + 'static) -> Self {
        Shrinkable {
            value: Rc::new(value),
            shrinks: Rc::new(shrinks),
            regrow: None,
        }
    }

    pub fn value(&self) -> &T {
        &self.value
    }

    pub fn value_rc(&self) -> Rc<T> {
        self.value.clone()
    }

    pub fn shrinks(&self) -> ShrinkIter<T> {
        (self.shrinks)()
    }

    /// The same value with a fresh shrink tree, if the node knows how to build
    /// one (otherwise a clone).
    ///
    /// A node deep in a tree only offers candidates that were not already
    /// rejected on the way there. Those rejections stop being valid when
    /// something *else* in a tuple or list changes, so containers refresh a
    /// component before shrinking it.
    pub fn refresh(&self) -> Self {
        match &self.regrow {
            Some(grow) => grow(),
            None => self.clone(),
        }
    }

    /// Makes `grow(value)` the fresh tree of this node and, lazily, of every
    /// descendant that does not already have its own.
    pub(crate) fn regrowable(self, grow: Rc<dyn Fn(&T) -> Shrinkable<T>>) -> Self {
        if self.regrow.is_some() {
            return self;
        }
        let shrinks = self.shrinks.clone();
        let value = self.value.clone();
        let g = grow.clone();
        Shrinkable {
            value: self.value,
            shrinks: Rc::new(move || {
                let g = g.clone();
                Box::new(shrinks().map(move |c| c.regrowable(g.clone())))
            }),
            regrow: Some(Rc::new(move || grow(&value))),
        }
    }

    /// Same value, different shrinks.
    pub fn with(&self, shrinks: impl Fn() -> ShrinkIter<T> + 'static) -> Self {
        Shrinkable {
            value: self.value.clone(),
            shrinks: Rc::new(shrinks),
            regrow: None,
        }
    }

    pub fn map<U: 'static>(&self, f: impl Fn(&T) -> U + 'static) -> Shrinkable<U> {
        self.map_rc(Rc::new(f))
    }

    fn map_rc<U: 'static>(&self, f: Rc<dyn Fn(&T) -> U>) -> Shrinkable<U> {
        let shrinks = self.shrinks.clone();
        let value = Rc::new(f(&self.value));
        let regrow = self.regrow.is_some().then(|| {
            let (source, f) = (self.clone(), f.clone());
            Rc::new(move || source.refresh().map_rc(f.clone())) as RegrowFn<U>
        });
        Shrinkable {
            value,
            regrow,
            shrinks: Rc::new(move || {
                let f = f.clone();
                Box::new(shrinks().map(move |s| s.map_rc(f.clone())))
            }),
        }
    }

    /// Replaces the value with `f(value)`'s value, shrinking along `self`'s
    /// shrink tree (re-applying `f` at every node). Like cppproptest, the
    /// shrinks of `f(value)` itself are discarded.
    pub fn flat_map<U: 'static>(&self, f: impl Fn(&T) -> Shrinkable<U> + 'static) -> Shrinkable<U> {
        self.flat_map_rc(Rc::new(f))
    }

    fn flat_map_rc<U: 'static>(&self, f: Rc<dyn Fn(&T) -> Shrinkable<U>>) -> Shrinkable<U> {
        let shrinks = self.shrinks.clone();
        let result = f(&self.value);
        let regrow = self.regrow.is_some().then(|| {
            let (source, f) = (self.clone(), f.clone());
            Rc::new(move || source.refresh().flat_map_rc(f.clone())) as RegrowFn<U>
        });
        let f2 = f.clone();
        let mut out = result.with(move || {
            let f = f2.clone();
            Box::new(shrinks().map(move |s| s.flat_map_rc(f.clone())))
        });
        out.regrow = regrow;
        out
    }

    /// Keeps only shrinks satisfying `pred` (recursively). The value itself
    /// is assumed to satisfy it.
    pub fn filter(&self, pred: impl Fn(&T) -> bool + 'static) -> Shrinkable<T> {
        self.filter_rc(Rc::new(pred))
    }

    fn filter_rc(&self, pred: Rc<dyn Fn(&T) -> bool>) -> Shrinkable<T> {
        let shrinks = self.shrinks.clone();
        let regrow = self.regrow.is_some().then(|| {
            let (source, pred) = (self.clone(), pred.clone());
            Rc::new(move || source.refresh().filter_rc(pred.clone())) as RegrowFn<T>
        });
        Shrinkable {
            value: self.value.clone(),
            regrow,
            shrinks: Rc::new(move || {
                let p1 = pred.clone();
                let p2 = pred.clone();
                Box::new(
                    shrinks()
                        .filter(move |s| p1(s.value()))
                        .map(move |s| s.filter_rc(p2.clone())),
                )
            }),
        }
    }

    /// Appends `then(node)` after the shrinks of every node in the tree
    /// (continues after a *horizontal* dead end).
    pub fn concat(
        &self,
        then: impl Fn(&Shrinkable<T>) -> ShrinkIter<T> + 'static,
    ) -> Shrinkable<T> {
        self.concat_rc(Rc::new(then))
    }

    fn concat_rc(&self, then: Rc<dyn Fn(&Shrinkable<T>) -> ShrinkIter<T>>) -> Shrinkable<T> {
        let copy = self.clone();
        Shrinkable {
            value: self.value.clone(),
            regrow: None,
            shrinks: Rc::new(move || {
                let t1 = then.clone();
                let t2 = then.clone();
                let parent = copy.clone();
                let mapped = copy.shrinks().map(move |s| s.concat_rc(t1.clone()));
                Box::new(mapped.chain(lazy(move || t2(&parent))))
            }),
        }
    }

    /// Continues with `then(leaf)` once a leaf of the tree is reached
    /// (continues after a *vertical* dead end).
    pub fn and_then(
        &self,
        then: impl Fn(&Shrinkable<T>) -> ShrinkIter<T> + 'static,
    ) -> Shrinkable<T> {
        self.and_then_rc(Rc::new(then))
    }

    fn and_then_rc(&self, then: Rc<dyn Fn(&Shrinkable<T>) -> ShrinkIter<T>>) -> Shrinkable<T> {
        let copy = self.clone();
        let is_leaf = self.shrinks().next().is_none();
        if is_leaf {
            Shrinkable {
                value: self.value.clone(),
                regrow: None,
                shrinks: Rc::new(move || then(&copy)),
            }
        } else {
            let shrinks = self.shrinks.clone();
            Shrinkable {
                value: self.value.clone(),
                regrow: None,
                shrinks: Rc::new(move || {
                    let t = then.clone();
                    Box::new(shrinks().map(move |s| s.and_then_rc(t.clone())))
                }),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn countdown(n: i32) -> Shrinkable<i32> {
        Shrinkable::with_shrinks(n, move || {
            if n == 0 {
                empty()
            } else {
                Box::new(std::iter::once(countdown(n - 1)))
            }
        })
    }

    fn values(s: &Shrinkable<i32>) -> Vec<i32> {
        s.shrinks().map(|c| *c.value()).collect()
    }

    #[test]
    fn map_applies_through_tree() {
        let m = countdown(2).map(|v| v * 10);
        assert_eq!(*m.value(), 20);
        let child = m.shrinks().next().unwrap();
        assert_eq!(*child.value(), 10);
        assert_eq!(*child.shrinks().next().unwrap().value(), 0);
    }

    #[test]
    fn filter_drops_rejected_shrinks() {
        let s = Shrinkable::with_shrinks(10, || {
            Box::new(vec![Shrinkable::new(3), Shrinkable::new(4)].into_iter())
        });
        let f = s.filter(|v| v % 2 == 0);
        assert_eq!(values(&f), vec![4]);
    }

    #[test]
    fn flat_map_follows_source_tree() {
        let s = countdown(2).flat_map(|v| Shrinkable::new(*v + 100));
        assert_eq!(*s.value(), 102);
        assert_eq!(values(&s), vec![101]);
    }

    #[test]
    fn concat_appends_at_every_node() {
        let s = countdown(1).concat(|_| Box::new(std::iter::once(Shrinkable::new(-1))));
        // root: [countdown(0) with concat, -1]
        assert_eq!(values(&s), vec![0, -1]);
        let child = s.shrinks().next().unwrap();
        assert_eq!(values(&child), vec![-1]);
    }

    #[test]
    fn and_then_only_at_leaves() {
        let s = countdown(1).and_then(|_| Box::new(std::iter::once(Shrinkable::new(-1))));
        assert_eq!(values(&s), vec![0]);
        let leaf = s.shrinks().next().unwrap();
        assert_eq!(values(&leaf), vec![-1]);
    }
}
