//! Deterministic, zero-dependency PRNG (`SplitMix64`) for repeatable bot plans and actions.

/// Fast, high-quality deterministic PRNG used for bot planning and per-bot behavior.
#[derive(Debug, Clone, Copy)]
pub struct BotRng {
    state: u64,
}

impl BotRng {
    /// Seeds the generator from an arbitrary 64-bit integer.
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Generates the next 64-bit pseudo-random value.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Generates a uniform value in `0..bound` (returns `0` when `bound <= 0`).
    #[inline]
    pub fn range_i32(&mut self, bound: i32) -> i32 {
        if bound <= 0 {
            return 0;
        }
        (self.next_u64() % (bound as u64)) as i32
    }

    /// Generates a uniform `usize` in `0..bound` (returns `0` when `bound == 0`).
    #[inline]
    pub fn range_usize(&mut self, bound: usize) -> usize {
        if bound == 0 {
            return 0;
        }
        (self.next_u64() as usize) % bound
    }
}
