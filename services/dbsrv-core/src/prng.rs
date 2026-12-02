//! Deterministic PRNG and hashing utilities matching the legacy C++17 `Platform.cpp`.
//!
//! Provides [`W2Rng`], an exact implementation of Microsoft CRT's 32-bit LCG (`W2Rand`)
//! yielding 15-bit outputs (`0..=0x7FFF`), and [`Fnv1a64`], a deterministic 64-bit
//! digest used to verify bit-exact parity across C++17 and Safe Rust workloads.

/// Deterministic Microsoft-CRT-compatible LCG (`W2Rand` in `server/common/Platform.cpp`).
///
/// Advances `state = state.wrapping_mul(214_013).wrapping_add(2_531_011)` and yields
/// bits `16..=30` (`0..=0x7FFF`).
///
/// # Examples
///
/// ```rust
/// use dbsrv_core::prng::W2Rng;
///
/// let mut rng = W2Rng::new(1);
/// assert_eq!(rng.next_u16(), 41);
/// assert_eq!(rng.next_u16(), 18_467);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct W2Rng {
    state: u32,
}

impl W2Rng {
    /// Creates a new generator seeded with `seed` (matches `W2Srand(seed)`).
    #[must_use]
    pub const fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    /// Generates the next 15-bit integer in `0..=0x7FFF` (matches `W2Rand()`).
    #[inline]
    pub fn next_u16(&mut self) -> u16 {
        self.state = self.state.wrapping_mul(214_013).wrapping_add(2_531_011);
        ((self.state >> 16) & 0x7FFF) as u16
    }

    /// Convenience helper returning the next value as `usize` for bounded modulo indexing.
    #[inline]
    pub fn next_usize(&mut self) -> usize {
        self.next_u16() as usize
    }

    /// Generates the next `i32` in `0..=0x7FFF`.
    #[inline]
    pub fn next_i32(&mut self) -> i32 {
        i32::from(self.next_u16())
    }
}

/// 64-bit FNV-1a hasher (`offset = 0xcbf29ce484222325`, `prime = 0x100000001b3`).
///
/// Used identically in C++17 and Safe Rust harnesses to compute compact 64-bit
/// deterministic digests over packet frames, account selections, item serials,
/// ranking tables, and Prometheus text output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fnv1a64 {
    hash: u64,
}

impl Default for Fnv1a64 {
    fn default() -> Self {
        Self::new()
    }
}

impl Fnv1a64 {
    /// Standard 64-bit FNV-1a offset basis.
    pub const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    /// Standard 64-bit FNV-1a prime multiplier.
    pub const PRIME: u64 = 0x0100_0000_01b3;

    /// Initializes a fresh FNV-1a state.
    #[must_use]
    pub const fn new() -> Self {
        Self { hash: Self::OFFSET }
    }

    /// Feeds a single byte into the digest.
    #[inline]
    pub fn write_u8(&mut self, byte: u8) {
        self.hash ^= u64::from(byte);
        self.hash = self.hash.wrapping_mul(Self::PRIME);
    }

    /// Feeds an arbitrary byte slice into the digest.
    #[inline]
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u8(b);
        }
    }

    /// Feeds a little-endian `u16`.
    #[inline]
    pub fn write_u16(&mut self, val: u16) {
        self.write_bytes(&val.to_le_bytes());
    }

    /// Feeds a little-endian `i32`.
    #[inline]
    pub fn write_i32(&mut self, val: i32) {
        self.write_bytes(&val.to_le_bytes());
    }

    /// Feeds a little-endian `u64`.
    #[inline]
    pub fn write_u64(&mut self, val: u64) {
        self.write_bytes(&val.to_le_bytes());
    }

    /// Feeds a little-endian `i64`.
    #[inline]
    pub fn write_i64(&mut self, val: i64) {
        self.write_bytes(&val.to_le_bytes());
    }

    /// Returns the finalized 64-bit FNV-1a digest.
    #[must_use]
    pub const fn finish(self) -> u64 {
        self.hash
    }
}
