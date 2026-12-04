//! Fast deterministic SplitMix64 PRNG for mutation fuzzing and seed reproducibility.

/// Deterministic 64-bit PRNG (SplitMix64).
#[derive(Debug, Clone)]
pub struct FuzzRng {
    state: u64,
}

impl FuzzRng {
    /// Creates a new PRNG seeded with `seed` (zero is remapped to a non-zero constant).
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed },
        }
    }

    /// Generates the next uniform `u64`.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Generates a uniform `usize` in `0..bound` (returns `0` when `bound == 0`).
    pub fn gen_range(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            return 0;
        }
        (self.next_u64() as usize) % bound
    }

    /// Generates a uniform `u8`.
    pub fn next_u8(&mut self) -> u8 {
        self.next_u64() as u8
    }

    /// Generates a uniform `u16`.
    pub fn next_u16(&mut self) -> u16 {
        self.next_u64() as u16
    }

    /// Generates a uniform `bool` with probability `1 / denom`.
    pub fn one_in(&mut self, denom: usize) -> bool {
        self.gen_range(denom.max(1)) == 0
    }
}

/// Computes a stable 64-bit FNV-1a hash used for crash filenames and behavioral signatures.
#[must_use]
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}
