//! Deterministic Microsoft-CRT LCG (`rand()`) and 64-bit FNV-1a digest utilities.
//!
//! [`W2Rng`] reproduces the exact 15-bit output sequence (`0..=0x7FFF`) of the Windows
//! `msvcrt.dll` linear congruential generator used by `CPSock::AddMessage` when picking random
//! packet keywords (`rand() % 256`), enabling bit-exact A/B parity verification against C++17.

/// Microsoft-CRT compatible 32-bit LCG (`state = state * 214013 + 2531011`).
///
/// # Examples
///
/// ```rust
/// use tmclient_net::prng::W2Rng;
///
/// let mut rng = W2Rng::new(1);
/// assert_eq!(rng.next_u16(), 41);
/// assert_eq!(rng.next_u16(), 18_467);
/// let mut preview = rng;
/// assert_eq!(rng.next_keyword(), (preview.next_u16() & 0xFF) as u8);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct W2Rng {
    state: u32,
}

impl W2Rng {
    /// Creates a deterministic generator seeded with `seed` (matches `srand(seed)`).
    #[must_use]
    pub const fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    /// Advances the LCG and yields the next 15-bit value in `0..=0x7FFF` (matches `rand()`).
    #[inline]
    pub fn next_u16(&mut self) -> u16 {
        self.state = self.state.wrapping_mul(214_013).wrapping_add(2_531_011);
        ((self.state >> 16) & 0x7FFF) as u16
    }

    /// Advances the LCG and returns `i32` in `0..=0x7FFF`.
    #[inline]
    pub fn next_i32(&mut self) -> i32 {
        i32::from(self.next_u16())
    }

    /// Picks the next packet `KeyWord` byte (`(rand() % 256) as u8`).
    #[inline]
    pub fn next_keyword(&mut self) -> u8 {
        (self.next_u16() & 0xFF) as u8
    }
}

/// 64-bit FNV-1a streaming digest (`offset = 0xcbf29ce484222325`, `prime = 0x100000001b3`).
///
/// # Examples
///
/// ```rust
/// use tmclient_net::prng::Fnv1a64;
///
/// let mut h = Fnv1a64::new();
/// h.write(b"WYD");
/// assert_ne!(h.finish(), 0xcbf29ce484222325);
/// ```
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
    /// Initializes a new FNV-1a 64-bit hasher at the standard offset basis.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            hash: 0xcbf29ce484222325,
        }
    }

    /// Feeds arbitrary bytes into the rolling FNV-1a state.
    #[inline]
    pub fn write(&mut self, bytes: &[u8]) {
        let mut h = self.hash;
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100000001b3);
        }
        self.hash = h;
    }

    /// Feeds a 32-bit unsigned integer in little-endian byte order.
    #[inline]
    pub fn write_u32(&mut self, v: u32) {
        self.write(&v.to_le_bytes());
    }

    /// Feeds a 32-bit signed integer in little-endian byte order.
    #[inline]
    pub fn write_i32(&mut self, v: i32) {
        self.write(&v.to_le_bytes());
    }

    /// Feeds a 64-bit unsigned integer in little-endian byte order.
    #[inline]
    pub fn write_u64(&mut self, v: u64) {
        self.write(&v.to_le_bytes());
    }

    /// Returns the finalized 64-bit digest.
    #[must_use]
    #[inline]
    pub const fn finish(self) -> u64 {
        self.hash
    }
}
