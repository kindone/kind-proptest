//! Built-in generators, split by type like cppproptest's `generator/`.

pub mod boolean;
pub mod collection;
pub mod floating;
pub mod integral;
pub mod option;
#[cfg(feature = "regex")]
pub mod regex;
pub mod string;
pub mod vector;
