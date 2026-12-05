//! Deterministic, seedable pseudo random number generator (xoshiro256**).

/// Seedable PRNG. Cloning copies the full state, which makes regeneration
/// during shrinking reproducible.
#[derive(Clone, Debug)]
pub struct Random {
    s: [u64; 4],
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Random {
    pub fn new(seed: u64) -> Self {
        let mut st = seed;
        Random {
            s: [
                splitmix64(&mut st),
                splitmix64(&mut st),
                splitmix64(&mut st),
                splitmix64(&mut st),
            ],
        }
    }

    pub fn next_u64(&mut self) -> u64 {
        let result = self.s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        result
    }

    fn next_u128(&mut self) -> u128 {
        ((self.next_u64() as u128) << 64) | self.next_u64() as u128
    }

    /// Uniform integer in `[min, max]` (inclusive). The range must span at
    /// most 2^64 values (all primitive integer types up to 64 bits qualify).
    pub fn range_i128(&mut self, min: i128, max: i128) -> i128 {
        assert!(min <= max, "empty range: {min} > {max}");
        let span = (max - min) as u128 + 1;
        assert!(span != 0 && span <= 1u128 << 64, "range too large");
        let threshold = span.wrapping_neg() % span;
        loop {
            let x = self.next_u128();
            if x >= threshold {
                return min + (x % span) as i128;
            }
        }
    }

    /// Uniform size in `[from_included, to_excluded)`.
    pub fn size(&mut self, from_included: usize, to_excluded: usize) -> usize {
        assert!(from_included < to_excluded, "empty size range");
        self.range_i128(from_included as i128, to_excluded as i128 - 1) as usize
    }

    /// Uniform double in `[0, 1)`.
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// `true` with probability `p_true`.
    pub fn bool(&mut self, p_true: f64) -> bool {
        self.next_f64() < p_true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_sequence() {
        let mut a = Random::new(42);
        let mut b = Random::new(42);
        for _ in 0..100 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
    }

    #[test]
    fn range_stays_in_bounds_and_hits_ends() {
        let mut r = Random::new(1);
        let (mut lo, mut hi) = (false, false);
        for _ in 0..2000 {
            let v = r.range_i128(-3, 3);
            assert!((-3..=3).contains(&v));
            lo |= v == -3;
            hi |= v == 3;
        }
        assert!(lo && hi);
    }

    #[test]
    fn full_u64_range() {
        let mut r = Random::new(7);
        for _ in 0..100 {
            r.range_i128(0, u64::MAX as i128);
            r.range_i128(i64::MIN as i128, i64::MAX as i128);
        }
    }
}
