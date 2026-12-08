//! Asset checksum kernels (`BASE_GetSum`, `BASE_GetSum2`) and deterministic hit-rate table.
//!
//! Legacy `Basedef.cpp::BASE_GetSum` and `BASE_GetSum2` execute signed integer divisions
//! and modulo operations on every input byte, and contain a subtle non-exclusive `if`
//! chain where the trailing `else` (`+ p[i] / 3` or `+ p[i] / 5`) executes for every
//! `mod != 5`. Because WYD Global asset files (`AttributeMap.dat`, `strdef.bin`,
//! `SkillData.bin`) pin these exact checksums, this module provides:
//!
//! 1. [`get_sum_scalar`] / [`get_sum2_scalar`]: Direct safe ports for Stage 2 (`safe_rust`).
//! 2. [`get_sum`] / [`get_sum2`]: Compile-time `7x256` and `9x256` lookup tables unrolled
//!    across 7-byte and 9-byte blocks, eliminating all runtime divisions, modulos, and
//!    data-dependent branches while remaining 100% bit-identical.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::checksum::{get_sum, get_sum2, get_sum2_scalar, get_sum_scalar};
//!
//! let sample = b"abc\xb0\xc1XYZ123456789";
//! assert_eq!(get_sum(sample), get_sum_scalar(sample));
//! assert_eq!(get_sum2(sample), get_sum2_scalar(sample));
//! ```

/// Computes a single byte's contribution to `BASE_GetSum` at phase `mod7` (`0..7`),
/// preserving signed `char` promotion and the legacy `mod != 5` fallthrough.
#[inline]
const fn sum_term(mod7: usize, byte: u8) -> i32 {
    let v = (byte as i8) as i32;
    let mut s: i32 = 0;
    if mod7 == 0 {
        s += v / 2;
    }
    if mod7 == 1 {
        s += v ^ 0xFF;
    }
    if mod7 == 2 {
        s += 3 * v;
    }
    if mod7 == 3 {
        s += 2 * v;
    }
    if mod7 == 4 {
        s -= v / 7;
    }
    if mod7 == 5 {
        s -= v;
    } else {
        s += v / 3;
    }
    s
}

/// Computes a single byte's contribution to `BASE_GetSum2` at phase `mod9` (`0..9`),
/// preserving signed `char` promotion and the legacy `mod != 5` fallthrough.
#[inline]
const fn sum2_term(mod9: usize, byte: u8) -> i32 {
    let v = (byte as i8) as i32;
    let mut s: i32 = 0;
    if mod9 == 0 {
        s += 2 * v;
    }
    if mod9 == 1 {
        s += v ^ 0xFF;
    }
    if mod9 == 2 {
        s += v / 3;
    }
    if mod9 == 3 {
        s += 2 * v;
    }
    if mod9 == 4 {
        s -= v ^ 0x5A;
    }
    if mod9 == 5 {
        s -= v;
    } else {
        s += v / 5;
    }
    s
}

const fn build_sum_lut() -> [[i32; 256]; 7] {
    let mut lut = [[0i32; 256]; 7];
    let mut m = 0;
    while m < 7 {
        let mut b = 0;
        while b < 256 {
            lut[m][b] = sum_term(m, b as u8);
            b += 1;
        }
        m += 1;
    }
    lut
}

const fn build_sum2_lut() -> [[i32; 256]; 9] {
    let mut lut = [[0i32; 256]; 9];
    let mut m = 0;
    while m < 9 {
        let mut b = 0;
        while b < 256 {
            lut[m][b] = sum2_term(m, b as u8);
            b += 1;
        }
        m += 1;
    }
    lut
}

/// Precomputed `7x256` lookup table (`7 KB`, L1-resident) for [`get_sum`].
pub static SUM_LUT: [[i32; 256]; 7] = build_sum_lut();

/// Precomputed `9x256` lookup table (`9 KB`, L1-resident) for [`get_sum2`].
pub static SUM2_LUT: [[i32; 256]; 9] = build_sum2_lut();

/// Scalar reference implementation of `BASE_GetSum` (Stage 2 `safe_rust` baseline).
pub fn get_sum_scalar(bytes: &[u8]) -> i32 {
    let mut sum: i32 = 0;
    for (i, &b) in bytes.iter().enumerate() {
        sum = sum.wrapping_add(sum_term(i % 7, b));
    }
    sum
}

/// Branchless, division-free `BASE_GetSum` accelerated via [`SUM_LUT`] unrolled by 7 bytes.
pub fn get_sum(bytes: &[u8]) -> i32 {
    let mut sum: i32 = 0;
    let (chunks, rem) = bytes.as_chunks::<7>();
    for c in chunks {
        let block = SUM_LUT[0][c[0] as usize]
            + SUM_LUT[1][c[1] as usize]
            + SUM_LUT[2][c[2] as usize]
            + SUM_LUT[3][c[3] as usize]
            + SUM_LUT[4][c[4] as usize]
            + SUM_LUT[5][c[5] as usize]
            + SUM_LUT[6][c[6] as usize];
        sum = sum.wrapping_add(block);
    }
    for (m, &b) in rem.iter().enumerate() {
        sum = sum.wrapping_add(SUM_LUT[m][b as usize]);
    }
    sum
}

/// Scalar reference implementation of `BASE_GetSum2` (Stage 2 `safe_rust` baseline).
pub fn get_sum2_scalar(bytes: &[u8]) -> i32 {
    let mut sum: i32 = 0;
    for (i, &b) in bytes.iter().enumerate() {
        sum = sum.wrapping_add(sum2_term(i % 9, b));
    }
    sum
}

/// Branchless, division-free `BASE_GetSum2` accelerated via [`SUM2_LUT`] unrolled by 9 bytes.
pub fn get_sum2(bytes: &[u8]) -> i32 {
    let mut sum: i32 = 0;
    let (chunks, rem) = bytes.as_chunks::<9>();
    for c in chunks {
        let block = SUM2_LUT[0][c[0] as usize]
            + SUM2_LUT[1][c[1] as usize]
            + SUM2_LUT[2][c[2] as usize]
            + SUM2_LUT[3][c[3] as usize]
            + SUM2_LUT[4][c[4] as usize]
            + SUM2_LUT[5][c[5] as usize]
            + SUM2_LUT[6][c[6] as usize]
            + SUM2_LUT[7][c[7] as usize]
            + SUM2_LUT[8][c[8] as usize];
        sum = sum.wrapping_add(block);
    }
    for (m, &b) in rem.iter().enumerate() {
        sum = sum.wrapping_add(SUM2_LUT[m][b as usize]);
    }
    sum
}

/// Builds the 1024-entry deterministic pseudo-random hit/critical table (`BASE_InitializeHitRate`).
///
/// # Examples
///
/// ```
/// use tmclient_common::checksum::initialize_hit_rate;
///
/// let table = initialize_hit_rate();
/// assert_eq!(table[0], 512);
/// assert_eq!(table[512], 512);
/// ```
pub const fn initialize_hit_rate() -> [i32; 1024] {
    let mut hit_rate = [0i32; 1024];
    let mut jump: usize = 512;
    let mut start: i32 = 0;
    let mut quad: i32 = 0;

    while jump > 0 {
        let mut i: usize = 0;
        while i < 1024 {
            if hit_rate[i] == 0 {
                let mut val = if quad == 0 {
                    start
                } else if quad == 1 {
                    512 - start
                } else if quad == 2 {
                    start + 512
                } else {
                    1024 - start
                };
                if val > 999 {
                    val = 999;
                }
                hit_rate[i] = val;
                quad += 1;
                if quad >= 4 {
                    quad = 0;
                }
                if quad == 0 {
                    start += 1;
                }
            }
            i += jump;
        }
        jump /= 2;
    }

    hit_rate[0] = 512;
    hit_rate
}

/// Compile-time constant instance of [`initialize_hit_rate`].
pub static DEFAULT_HIT_RATE: [i32; 1024] = initialize_hit_rate();
