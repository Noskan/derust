//! WYD symmetric stream cipher (`PKEYWORD`) with both scalar and phase-aligned SoA/SIMD kernels.
//!
//! ## Phase-Aligned Keystream Algebra (`soa_simd`)
//!
//! In `CPSock.cpp`, byte offset `i = 4 + k` (`k >= 0`) uses:
//! - keystream table index `rst = (base_pos + k) & 0xFF`, where `base_pos = PKEYWORD[keyword * 2]`,
//! - lane selector `mod = i & 3 = k & 3`.
//!
//! Because `256` is an exact multiple of `4`, `rst = (base_pos + k) & 0xFF` satisfies
//! `(rst.wrapping_sub(phase)) & 3 == k & 3` for fixed `phase = base_pos & 3`! Consequently, all
//! shifts (`<< 1`, `>> 3`, `<< 2`, `>> 5`), sign flips, strided `r * 2 + 1` gathers, and 4-way
//! branches collapse into **four contiguous 512-byte keystream lanes** (`ENC_STREAM: [[u8; 512]; 4]`
//! and `DEC_STREAM: [[u8; 512]; 4]`, 4 KB total in L1D). Any chunk up to 256 bytes becomes a pure
//! contiguous slice `wrapping_add` + byte-sum reduction, auto-vectorized by LLVM into `vpaddb` and
//! `vpsadbw`.

use crate::NetError;
use crate::header::{CIPHER_START_OFFSET, HEADER_SIZE, PacketHeader};

/// Legacy 512-byte symmetric key table (`pKeyWord` in `client/src/net/CPSock.cpp`).
#[rustfmt::skip]
pub const PKEYWORD: [u8; 512] = [
    0x84, 0x87, 0x37, 0xd7, 0xea, 0x79, 0x91, 0x7d, 0x4b, 0x4b, 0x85, 0x7d, 0x87, 0x81, 0x91, 0x7c, 0x0f, 0x73, 0x91, 0x91, 0x87, 0x7d, 0x0d, 0x7d, 0x86, 0x8f, 0x73, 0x0f, 0xe1, 0xdd, 0x85, 0x7d,
    0x05, 0x7d, 0x85, 0x83, 0x87, 0x9c, 0x85, 0x33, 0x0d, 0xe2, 0x87, 0x19, 0x0f, 0x79, 0x85, 0x86, 0x37, 0x7d, 0xd7, 0xdd, 0xe9, 0x7d, 0xd7, 0x7d, 0x85, 0x79, 0x05, 0x7d, 0x0f, 0xe1, 0x87, 0x7e,
    0x23, 0x87, 0xf5, 0x79, 0x5f, 0xe3, 0x4b, 0x83, 0xa3, 0xa2, 0xae, 0x0e, 0x14, 0x7d, 0xde, 0x7e, 0x85, 0x7a, 0x85, 0xaf, 0xcd, 0x7d, 0x87, 0xa5, 0x87, 0x7d, 0xe1, 0x7d, 0x88, 0x7d, 0x15, 0x91,
    0x23, 0x7d, 0x87, 0x7c, 0x0d, 0x7a, 0x85, 0x87, 0x17, 0x7c, 0x85, 0x7d, 0xac, 0x80, 0xbb, 0x79, 0x84, 0x9b, 0x5b, 0xa5, 0xd7, 0x8f, 0x05, 0x0f, 0x85, 0x7e, 0x85, 0x80, 0x85, 0x98, 0xf5, 0x9d,
    0xa3, 0x1a, 0x0d, 0x19, 0x87, 0x7c, 0x85, 0x7d, 0x84, 0x7d, 0x85, 0x7e, 0xe7, 0x97, 0x0d, 0x0f, 0x85, 0x7b, 0xea, 0x7d, 0xad, 0x80, 0xad, 0x7d, 0xb7, 0xaf, 0x0d, 0x7d, 0xe9, 0x3d, 0x85, 0x7d,
    0x87, 0xb7, 0x23, 0x7d, 0xe7, 0xb7, 0xa3, 0x0c, 0x87, 0x7e, 0x85, 0xa5, 0x7d, 0x76, 0x35, 0xb9, 0x0d, 0x6f, 0x23, 0x7d, 0x87, 0x9b, 0x85, 0x0c, 0xe1, 0xa1, 0x0d, 0x7f, 0x87, 0x7d, 0x84, 0x7a,
    0x84, 0x7b, 0xe1, 0x86, 0xe8, 0x6f, 0xd1, 0x79, 0x85, 0x19, 0x53, 0x95, 0xc3, 0x47, 0x19, 0x7d, 0xe7, 0x0c, 0x37, 0x7c, 0x23, 0x7d, 0x85, 0x7d, 0x4b, 0x79, 0x21, 0xa5, 0x87, 0x7d, 0x19, 0x7d,
    0x0d, 0x7d, 0x15, 0x91, 0x23, 0x7d, 0x87, 0x7c, 0x85, 0x7a, 0x85, 0xaf, 0xcd, 0x7d, 0x87, 0x7d, 0xe9, 0x3d, 0x85, 0x7d, 0x15, 0x79, 0x85, 0x7d, 0xc1, 0x7b, 0xea, 0x7d, 0xb7, 0x7d, 0x85, 0x7d,
    0x85, 0x7d, 0x0d, 0x7d, 0xe9, 0x73, 0x85, 0x79, 0x05, 0x7d, 0xd7, 0x7d, 0x85, 0xe1, 0xb9, 0xe1, 0x0f, 0x65, 0x85, 0x86, 0x2d, 0x7d, 0xd7, 0xdd, 0xa3, 0x8e, 0xe6, 0x7d, 0xde, 0x7e, 0xae, 0x0e,
    0x0f, 0xe1, 0x89, 0x7e, 0x23, 0x7d, 0xf5, 0x79, 0x23, 0xe1, 0x4b, 0x83, 0x0c, 0x0f, 0x85, 0x7b, 0x85, 0x7e, 0x8f, 0x80, 0x85, 0x98, 0xf5, 0x7a, 0x85, 0x1a, 0x0d, 0xe1, 0x0f, 0x7c, 0x89, 0x0c,
    0x85, 0x0b, 0x23, 0x69, 0x87, 0x7b, 0x23, 0x0c, 0x1f, 0xb7, 0x21, 0x7a, 0x88, 0x7e, 0x8f, 0xa5, 0x7d, 0x80, 0xb7, 0xb9, 0x18, 0xbf, 0x4b, 0x19, 0x85, 0xa5, 0x91, 0x80, 0x87, 0x81, 0x87, 0x7c,
    0x0f, 0x73, 0x91, 0x91, 0x84, 0x87, 0x37, 0xd7, 0x86, 0x79, 0xe1, 0xdd, 0x85, 0x7a, 0x73, 0x9b, 0x05, 0x7d, 0x0d, 0x83, 0x87, 0x9c, 0x85, 0x33, 0x87, 0x7d, 0x85, 0x0f, 0x87, 0x7d, 0x0d, 0x7d,
    0xf6, 0x7e, 0x87, 0x7d, 0x88, 0x19, 0x89, 0xf5, 0xd1, 0xdd, 0x85, 0x7d, 0x8b, 0xc3, 0xea, 0x7a, 0xd7, 0xb0, 0x0d, 0x7d, 0x87, 0xa5, 0x87, 0x7c, 0x73, 0x7e, 0x7d, 0x86, 0x87, 0x23, 0x85, 0x10,
    0xd7, 0xdf, 0xed, 0xa5, 0xe1, 0x7a, 0x85, 0x23, 0xea, 0x7e, 0x85, 0x98, 0xad, 0x79, 0x86, 0x7d, 0x85, 0x7d, 0xd7, 0x7d, 0xe1, 0x7a, 0xf5, 0x7d, 0x85, 0xb0, 0x2b, 0x37, 0xe1, 0x7a, 0x87, 0x79,
    0x84, 0x7d, 0x73, 0x73, 0x87, 0x7d, 0x23, 0x7d, 0xe9, 0x7d, 0x85, 0x7e, 0x02, 0x7d, 0xdd, 0x2d, 0x87, 0x79, 0xe7, 0x79, 0xad, 0x7c, 0x23, 0xda, 0x87, 0x0d, 0x0d, 0x7b, 0xe7, 0x79, 0x9b, 0x7d,
    0xd7, 0x8f, 0x05, 0x7d, 0x0d, 0x34, 0x8f, 0x7d, 0xad, 0x87, 0xe9, 0x7c, 0x85, 0x80, 0x85, 0x79, 0x8a, 0xc3, 0xe7, 0xa5, 0xe8, 0x6b, 0x0d, 0x74, 0x10, 0x73, 0x33, 0x17, 0x0d, 0x37, 0x21, 0x19,
];

/// Compile-time `4 × 512B` phase-aligned additive encryption keystream (`cipher = plain + delta`).
const ENC_STREAM: [[u8; 512]; 4] = {
    let mut table = [[0u8; 512]; 4];
    let mut phase = 0usize;
    while phase < 4 {
        let mut idx = 0usize;
        while idx < 512 {
            let t = PKEYWORD[(idx & 0xFF) * 2 + 1];
            let lane = idx.wrapping_sub(phase) & 3;
            table[phase][idx] = match lane {
                0 => t.wrapping_shl(1),
                1 => (t >> 3).wrapping_neg(),
                2 => t.wrapping_shl(2),
                _ => (t >> 5).wrapping_neg(),
            };
            idx += 1;
        }
        phase += 1;
    }
    table
};

/// Compile-time `4 × 512B` phase-aligned additive decryption keystream (`plain = cipher + delta`).
const DEC_STREAM: [[u8; 512]; 4] = {
    let mut table = [[0u8; 512]; 4];
    let mut phase = 0usize;
    while phase < 4 {
        let mut idx = 0usize;
        while idx < 512 {
            table[phase][idx] = ENC_STREAM[phase][idx].wrapping_neg();
            idx += 1;
        }
        phase += 1;
    }
    table
};

/// Idiomatic scalar Safe Rust packet encryption (`Stage 2: safe_rust` reference kernel).
///
/// Stamps `size`, `keyword`, `checksum = 0`, and `tick` into `plain[0..12]` (matching
/// `CPSock::AddMessage` in-place header update) and writes the encrypted wire frame into `wire`.
///
/// # Errors
///
/// Returns [`NetError::PacketTooSmall`] if `plain.len() < HEADER_SIZE` or `wire.len() < plain.len()`.
pub fn encrypt_packet_scalar(plain: &mut [u8], wire: &mut [u8], keyword: u8, tick: u32) -> Result<usize, NetError> {
    let len = plain.len();
    if len < HEADER_SIZE {
        return Err(NetError::PacketTooSmall {
            needed: HEADER_SIZE,
            available: len,
        });
    }
    if wire.len() < len {
        return Err(NetError::PacketTooSmall {
            needed: len,
            available: wire.len(),
        });
    }

    let size_u16 = len as u16;
    plain[0..2].copy_from_slice(&size_u16.to_le_bytes());
    plain[2] = keyword;
    plain[3] = 0;
    plain[8..12].copy_from_slice(&tick.to_le_bytes());

    let mut pos: u8 = PKEYWORD[usize::from(keyword) << 1];
    let mut sum1: u8 = 0;
    let mut sum2: u8 = 0;

    for (k, (w, &p)) in wire[CIPHER_START_OFFSET..len]
        .iter_mut()
        .zip(&plain[CIPHER_START_OFFSET..len])
        .enumerate()
    {
        sum1 = sum1.wrapping_add(p);
        let trans = PKEYWORD[(usize::from(pos) << 1) | 1];
        let enc = match k & 3 {
            0 => p.wrapping_add(trans.wrapping_shl(1)),
            1 => p.wrapping_sub(trans >> 3),
            2 => p.wrapping_add(trans.wrapping_shl(2)),
            _ => p.wrapping_sub(trans >> 5),
        };
        *w = enc;
        sum2 = sum2.wrapping_add(enc);
        pos = pos.wrapping_add(1);
    }

    let checksum = sum2.wrapping_sub(sum1);
    plain[3] = checksum;
    wire[0..CIPHER_START_OFFSET].copy_from_slice(&plain[0..CIPHER_START_OFFSET]);
    Ok(len)
}

/// Idiomatic scalar Safe Rust packet decryption (`Stage 2: safe_rust` reference kernel).
///
/// Decrypts `wire` into `out` and returns `Ok(true)` if the header checksum matches.
///
/// # Errors
///
/// Returns [`NetError::PacketTooSmall`] if `wire.len() < HEADER_SIZE` or `out.len() < wire.len()`.
pub fn decrypt_packet_scalar(wire: &[u8], out: &mut [u8]) -> Result<bool, NetError> {
    let len = wire.len();
    if len < HEADER_SIZE {
        return Err(NetError::PacketTooSmall {
            needed: HEADER_SIZE,
            available: len,
        });
    }
    if out.len() < len {
        return Err(NetError::PacketTooSmall {
            needed: len,
            available: out.len(),
        });
    }

    out[0..CIPHER_START_OFFSET].copy_from_slice(&wire[0..CIPHER_START_OFFSET]);
    let keyword = wire[2];
    let expected_checksum = wire[3];
    let mut pos: u8 = PKEYWORD[usize::from(keyword) << 1];
    let mut sum_plain: u8 = 0;
    let mut sum_cipher: u8 = 0;

    for (k, (o, &c)) in out[CIPHER_START_OFFSET..len]
        .iter_mut()
        .zip(&wire[CIPHER_START_OFFSET..len])
        .enumerate()
    {
        sum_cipher = sum_cipher.wrapping_add(c);
        let trans = PKEYWORD[(usize::from(pos) << 1) | 1];
        let dec = match k & 3 {
            0 => c.wrapping_sub(trans.wrapping_shl(1)),
            1 => c.wrapping_add(trans >> 3),
            2 => c.wrapping_sub(trans.wrapping_shl(2)),
            _ => c.wrapping_add(trans >> 5),
        };
        *o = dec;
        sum_plain = sum_plain.wrapping_add(dec);
        pos = pos.wrapping_add(1);
    }

    Ok(sum_cipher.wrapping_sub(sum_plain) == expected_checksum)
}

/// Phase-aligned SoA/SIMD packet encryption (`Stage 3: soa_simd` production kernel).
///
/// Processes up to 256 contiguous bytes per slice iteration against [`ENC_STREAM`], enabling LLVM
/// auto-vectorization (`vpaddb` + `vpsadbw`) with zero per-byte branches or table gathers.
///
/// # Examples
///
/// ```rust
/// use tmclient_net::cipher::{decrypt_packet_simd, encrypt_packet_simd};
///
/// let mut plain = [0u8; 64];
/// plain[4..6].copy_from_slice(&0x036Cu16.to_le_bytes());
/// plain[12..20].copy_from_slice(b"SIMDTEST");
/// let mut wire = [0u8; 64];
/// encrypt_packet_simd(&mut plain, &mut wire, 0x7B, 999).unwrap();
///
/// let mut out = [0u8; 64];
/// assert!(decrypt_packet_simd(&wire, &mut out).unwrap());
/// assert_eq!(&out[12..20], b"SIMDTEST");
/// ```
///
/// # Errors
///
/// Returns [`NetError::PacketTooSmall`] if `plain.len() < HEADER_SIZE` or `wire.len() < plain.len()`.
#[inline]
pub fn encrypt_packet_simd(plain: &mut [u8], wire: &mut [u8], keyword: u8, tick: u32) -> Result<usize, NetError> {
    let len = plain.len();
    if len < HEADER_SIZE {
        return Err(NetError::PacketTooSmall {
            needed: HEADER_SIZE,
            available: len,
        });
    }
    if wire.len() < len {
        return Err(NetError::PacketTooSmall {
            needed: len,
            available: wire.len(),
        });
    }

    let size_u16 = len as u16;
    plain[0..2].copy_from_slice(&size_u16.to_le_bytes());
    plain[2] = keyword;
    plain[3] = 0;
    plain[8..12].copy_from_slice(&tick.to_le_bytes());

    let mut pos = usize::from(PKEYWORD[usize::from(keyword) * 2]);
    let lane = &ENC_STREAM[pos & 3];

    let mut src = &plain[CIPHER_START_OFFSET..len];
    let mut dst = &mut wire[CIPHER_START_OFFSET..len];
    let mut sum_plain: u32 = 0;
    let mut sum_cipher: u32 = 0;

    while !src.is_empty() {
        let chunk = src.len().min(256);
        let key_slice = &lane[pos..pos + chunk];
        for ((d, &s), &k) in dst[..chunk].iter_mut().zip(&src[..chunk]).zip(key_slice) {
            let enc = s.wrapping_add(k);
            *d = enc;
            sum_plain = sum_plain.wrapping_add(u32::from(s));
            sum_cipher = sum_cipher.wrapping_add(u32::from(enc));
        }
        pos = (pos + chunk) & 0xFF;
        src = &src[chunk..];
        dst = &mut dst[chunk..];
    }

    let checksum = (sum_cipher.wrapping_sub(sum_plain) & 0xFF) as u8;
    plain[3] = checksum;
    wire[0..CIPHER_START_OFFSET].copy_from_slice(&plain[0..CIPHER_START_OFFSET]);
    Ok(len)
}

/// Phase-aligned SoA/SIMD packet decryption (`Stage 3: soa_simd` production kernel).
///
/// Decrypts `wire` into `out` using contiguous 256-byte slices from [`DEC_STREAM`] and returns
/// `Ok(true)` if the header checksum matches `(sum_cipher - sum_plain) & 0xFF`.
///
/// # Errors
///
/// Returns [`NetError::PacketTooSmall`] if `wire.len() < HEADER_SIZE` or `out.len() < wire.len()`.
#[inline]
pub fn decrypt_packet_simd(wire: &[u8], out: &mut [u8]) -> Result<bool, NetError> {
    let len = wire.len();
    if len < HEADER_SIZE {
        return Err(NetError::PacketTooSmall {
            needed: HEADER_SIZE,
            available: len,
        });
    }
    if out.len() < len {
        return Err(NetError::PacketTooSmall {
            needed: len,
            available: out.len(),
        });
    }

    let hdr = PacketHeader::decode(wire)?;
    out[0..CIPHER_START_OFFSET].copy_from_slice(&wire[0..CIPHER_START_OFFSET]);

    let mut pos = usize::from(PKEYWORD[usize::from(hdr.keyword) * 2]);
    let lane = &DEC_STREAM[pos & 3];

    let mut src = &wire[CIPHER_START_OFFSET..len];
    let mut dst = &mut out[CIPHER_START_OFFSET..len];
    let mut sum_plain: u32 = 0;
    let mut sum_cipher: u32 = 0;

    while !src.is_empty() {
        let chunk = src.len().min(256);
        let key_slice = &lane[pos..pos + chunk];
        for ((d, &c), &k) in dst[..chunk].iter_mut().zip(&src[..chunk]).zip(key_slice) {
            let dec = c.wrapping_add(k);
            *d = dec;
            sum_cipher = sum_cipher.wrapping_add(u32::from(c));
            sum_plain = sum_plain.wrapping_add(u32::from(dec));
        }
        pos = (pos + chunk) & 0xFF;
        src = &src[chunk..];
        dst = &mut dst[chunk..];
    }

    let actual = (sum_cipher.wrapping_sub(sum_plain) & 0xFF) as u8;
    Ok(actual == hdr.checksum)
}
