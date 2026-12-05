//! kind-proptest: property-based testing for Rust, ported from cppproptest.
//!
//! ```
//! use kind_proptest::prelude::*;
//!
//! for_all(int_range(0i32, 1000), |x| x + 1 > *x);
//! ```

pub mod gen;
pub mod generator;
pub mod property;
pub mod random;
pub mod shrinkable;
pub mod shrinker;

pub mod prelude {
    pub use crate::gen::{element_of, just, one_of, zip, BoxGen, Gen};
    pub use crate::generator::boolean::{bool_with, boolean};
    pub use crate::generator::integral::{int_range, integral};
    pub use crate::generator::option::{option_of, option_of_with};
    pub use crate::generator::vector::vec_of;
    pub use crate::property::{for_all, Property, PropertyFailure, PropertyResult};
    pub use crate::random::Random;
    pub use crate::shrinkable::Shrinkable;
}
