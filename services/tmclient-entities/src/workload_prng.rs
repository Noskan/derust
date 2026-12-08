//! Deterministic `Fnv1a64` digest accumulator, `SplitMix64` PRNG stream, and
//! `AniSound4.txt` corpus loader/synthesizer for `tmclient-entities` parity & PGO.

use std::fs;
use std::path::Path;

use crate::anisound_table::{MAX_ANI_MOTION, MAX_ANI_TYPE};

/// Deterministic 64-bit FNV-1a digest accumulator.
#[derive(Debug, Clone, Copy)]
pub struct Fnv1a64 {
    /// Current 64-bit FNV-1a state.
    pub h: u64,
}

impl Default for Fnv1a64 {
    fn default() -> Self {
        Self::new()
    }
}

impl Fnv1a64 {
    /// Initializes FNV-1a with offset basis `14695981039346656037`.
    #[inline]
    pub const fn new() -> Self {
        Self {
            h: 14695981039346656037_u64,
        }
    }

    /// Feeds one byte into the FNV-1a state.
    #[inline]
    pub fn u8(&mut self, v: u8) {
        self.h ^= u64::from(v);
        self.h = self.h.wrapping_mul(1099511628211_u64);
    }

    /// Feeds a 32-bit unsigned integer in little-endian order.
    #[inline]
    pub fn u32(&mut self, v: u32) {
        for b in v.to_le_bytes() {
            self.u8(b);
        }
    }

    /// Feeds a 32-bit signed integer in little-endian two's-complement order.
    #[inline]
    pub fn i32(&mut self, v: i32) {
        self.u32(v as u32);
    }

    /// Feeds a quantized IEEE-754 `f32` (`round(v * 10_000.0)`).
    #[inline]
    pub fn f32_q(&mut self, v: f32) {
        let q = (f64::from(v) * 10_000.0).round() as i64;
        self.i32(q as i32);
    }
}

/// Deterministic `SplitMix64` PRNG stream matching the C++17 golden harness.
#[derive(Debug, Clone, Copy)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    /// Seeds a `SplitMix64` generator.
    #[inline]
    pub const fn new(seed: u64) -> Self {
        Self {
            state: seed.wrapping_add(0x9E37_79B9_7F4A_7C15),
        }
    }

    /// Advances state and returns the next 64-bit word.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Low 32 bits of [`Self::next_u64`].
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        self.next_u64() as u32
    }

    /// Uniform modulo sample in `0..hi` (`0` if `hi == 0`).
    #[inline]
    pub fn range(&mut self, hi: u32) -> u32 {
        if hi == 0 { 0 } else { self.next_u32() % hi }
    }
}

/// Synthesizes a complete 60-block (`56` motions each) `AniSound4.txt` byte fixture.
pub fn build_synthetic_anisound_bytes() -> Vec<u8> {
    let mut out = String::with_capacity(64 * 1024);
    for obj in 0..MAX_ANI_TYPE {
        out.push_str(&format!("OBJ_{obj:02} {obj}\n"));
        for m in 0..MAX_ANI_MOTION {
            let snd = 100 + ((obj * 7 + m * 3) % 260);
            if obj < 2 {
                let a0 = (m % 28) + 1;
                let s0 = 18 + ((m * 5 + obj) % 24);
                out.push_str(&format!(
                    "MOT_{m:02} {a0} {s0} {} {} {} {} {} {} {snd}\n",
                    a0 + 1,
                    s0 + 2,
                    a0 + 2,
                    s0 + 4,
                    a0 + 3,
                    s0 + 6
                ));
            } else {
                let a = (m % 18) + 1;
                let s = 15 + ((obj * 3 + m * 2) % 30);
                out.push_str(&format!("MOT_{m:02} {a} {s} {snd}\n"));
            }
        }
    }
    out.into_bytes()
}

/// Loads `AniSound4.txt` from `candidate_path` or `data/global/AniSound4.txt` if present,
/// falling back cleanly to [`build_synthetic_anisound_bytes`].
pub fn load_or_build_anisound_corpus(candidate_path: Option<&Path>) -> Vec<u8> {
    if let Some(p) = candidate_path
        && let Ok(bytes) = fs::read(p)
    {
        return bytes;
    }
    for rel in ["data/global/AniSound4.txt", "build/derust-cliente/Derust/AniSound4.txt"] {
        if let Ok(bytes) = fs::read(rel) {
            return bytes;
        }
    }
    build_synthetic_anisound_bytes()
}
