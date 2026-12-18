//! kind-proptest: property-based testing for Rust, ported from cppproptest.
//!
//! ```
//! use kind_proptest::prelude::*;
//!
//! for_all(int_range(0i32, 1000), |x| x + 1 > *x);
//!
//! // the README example
//! for_all(zip(ascii_string(0, 20), vec_of(integral::<i32>(), 0, 10)), |(s, v)| {
//!     s.len() <= 20 && v.len() <= 10
//! });
//! for_all(floating::<f64>(), |x| x.is_finite());
//! let _special = floating_with::<f64>(0.1, 0.05, 0.05);
//! ```

pub mod arbitrary;
pub mod concurrent;
pub mod gen;
pub mod generator;
pub mod property;
pub mod random;
pub mod shrinkable;
pub mod shrinker;
pub mod stateful;

/// Derive macro for [`Arbitrary`](arbitrary::Arbitrary). Shares its name with
/// the trait (different namespaces), so one import brings both.
pub use kind_proptest_macros::Arbitrary;

// --- Driver API at the crate root (cppproptest's `proptest::` role).
//
// Generators live in the [`gen`] namespace; the runner, derive, and the
// stateful/concurrent drivers are re-exported here so a namespaced import reads
// `use kind_proptest::{gen, for_all, matrix, Property};`. The [`matrix!`] macro
// is already at the crate root via `#[macro_export]`.
pub use crate::arbitrary::{Arbitrary, DEFAULT_MAX_LEN};
pub use crate::concurrent::{concurrent, CcAction, ConcurrentFailure, ConcurrentProperty};
pub use crate::property::{
    for_all, property, BoundProperty, Property, PropertyFailure, PropertyResult,
    DEFAULT_MAX_SHRINK_STEPS, DEFAULT_RUNS,
};
pub use crate::random::Random;
pub use crate::shrinkable::Shrinkable;
pub use crate::stateful::{stateful, Action, StatefulFailure, StatefulProperty};
// Attribute-macro forms of the runners. `#[for_all]` lives in the macro
// namespace, so it coexists with the `for_all` *function* of the same name.
// The matrix runner's attribute is `#[matrix_of]`: an attribute named `matrix`
// would clash with the `matrix!` bang macro (both in the macro namespace), so
// the attribute keeps the root and appends `_of`.
pub use kind_proptest_macros::{for_all, matrix_of};

pub mod prelude {
    pub use crate::arbitrary::{Arbitrary, DEFAULT_MAX_LEN};
    pub use crate::concurrent::{concurrent, CcAction, ConcurrentFailure, ConcurrentProperty};
    pub use crate::gen::{
        accumulate, aggregate, chain, derive, element_of, element_of_weighted, just, lazy, one_of,
        one_of_weighted, recursive, rest, tuple, weighted, zip, BoxGen, Gen, TupleGen, Weighted,
        RECURSION_SIZE_BUDGET,
    };
    pub use crate::generator::boolean::{bool_with, boolean};
    pub use crate::generator::collection::{btree_map_of, btree_set_of, hash_map_of, hash_set_of};
    pub use crate::generator::floating::{floating, floating_with};
    pub use crate::generator::integral::{int_range, integral};
    pub use crate::generator::option::{option_of, option_of_with};
    #[cfg(feature = "regex")]
    pub use crate::generator::regex::{string_regex, REGEX_UNBOUNDED_REPEAT_MAX};
    pub use crate::generator::string::{
        ascii_char, ascii_string, char_range, string_of, unicode_char, unicode_string,
    };
    pub use crate::generator::vector::vec_of;
    pub use crate::property::{
        for_all, property, BoundProperty, Property, PropertyFailure, PropertyResult,
        DEFAULT_MAX_SHRINK_STEPS, DEFAULT_RUNS,
    };
    pub use crate::random::Random;
    pub use crate::shrinkable::Shrinkable;
    pub use crate::stateful::{stateful, Action, StatefulFailure, StatefulProperty};
    pub use crate::{matrix, product};
    pub use kind_proptest_macros::Arbitrary;
    pub use kind_proptest_macros::{for_all, matrix_of};
}
