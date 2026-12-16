//! Shared **execution-profile** constants for the integration tests.
//!
//! These control *how much* a test explores, never *what* it asserts. Scaling
//! any of them means "explore more of the same domain" — it must not change a
//! requirement. Semantic domain constants (range bounds, thresholds that are
//! part of a contract) stay next to the test that owns them, not here.
#![allow(dead_code)] // each test binary uses only the profiles it needs

/// Draws for a reachability check ("every value / variant / shape appears").
/// Large enough that each targeted outcome shows up with overwhelming
/// probability at the small domains these tests use.
pub const REACH_DRAWS: usize = 2_000;

/// Draws for a statistical *frequency* check (a probability or weight ratio).
/// Needs tight sampling error, so an order of magnitude above `REACH_DRAWS`.
pub const FREQ_DRAWS: usize = 20_000;

/// Distinct seeds for a shrink / robustness sweep — enough independent failing
/// cases to trust a minimal-counterexample claim.
pub const SWEEP_SEEDS: u64 = 64;

/// A wider seed sweep, for claims that must be seen across *every* branch of a
/// multi-way choice (e.g. all enum variants reaching their own minimum).
pub const WIDE_SWEEP_SEEDS: u64 = 300;
