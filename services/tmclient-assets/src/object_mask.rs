//! Safe decryptor and wrapping-checksum verifier for WYD `object.bin` (`4096 x 16 x 16`
//! 3D object footprint collision masks).
//!
//! ## Latent Bug Eliminated
//! - **Signed 32-bit integer overflow UB** (`MeshManager.cpp:428`): accumulating
//!   `m_aObjectMask[m][y][i] % 4 + 2 * y + 5 * m` over `4,096` masks reaches `10,750,500,469`
//!   (`> i32::MAX`), invoking undefined behavior in C++. Here we use defined modular
//!   32-bit `i32::wrapping_add` arithmetic (`-2,134,401,419` on WYD Global `object.bin`).

use crate::error::AssetError;

/// Number of `16x16` object footprint masks in WYD Global `object.bin`.
pub const GLOBAL_OBJECT_MASK_COUNT: usize = 4096;
/// Number of `16x16` object footprint masks in legacy WYD 7662 `object.bin`.
pub const LEGACY_OBJECT_MASK_COUNT: usize = 2048;
/// Width and height of a single object collision mask (`16 x 16 = 256` bytes).
pub const MASK_DIM: usize = 16;
/// Byte size of a single `16 x 16` object collision mask.
pub const MASK_BYTES: usize = MASK_DIM * MASK_DIM;

/// Exact 170-byte rolling cipher key table (`ObjectMaskEncKeys` in `MeshManager.h`,
/// excluding the two trailing `0x00` terminators stopped at by `strlen`).
pub const OBJECT_MASK_ENC_KEYS: [u8; 170] = [
    0xB1, 0xDD, 0xB0, 0xAD, 0xBB, 0xEA, 0xC3, 0xA3, 0xBE, 0xC6, 0xB0, 0xA1, 0xC0, 0xDA, 0xC0, 0xCF, 0xB8, 0xB8, 0xC0,
    0xCC, 0xC3, 0xB5, 0xBA, 0xC0, 0xBA, 0xBC, 0xBC, 0xF6, 0xB7, 0xCF, 0xBE, 0xC6, 0xB8, 0xA7, 0xB4, 0xE4, 0xB0, 0xED,
    0xBD, 0xC5, 0xBA, 0xF1, 0xC7, 0xCF, 0xB1, 0xB8, 0xB3, 0xAA, 0xBF, 0xEC, 0xB8, 0xAE, 0xB3, 0xAA, 0xB6, 0xF3, 0xC1,
    0xC1, 0xC0, 0xBA, 0xB3, 0xAA, 0xB6, 0xF3, 0xBB, 0xF5, 0xB3, 0xAA, 0xB6, 0xF3, 0xC0, 0xC7, 0xBE, 0xEE, 0xB8, 0xB0,
    0xC0, 0xCC, 0xB4, 0xC2, 0xC0, 0xCF, 0xC2, 0xEF, 0xC0, 0xCF, 0xBE, 0xEE, 0xB3, 0xB3, 0xB4, 0xCF, 0xB4, 0xD9, 0xC0,
    0xE1, 0xB2, 0xD9, 0xB7, 0xAF, 0xB1, 0xE2, 0xBE, 0xF8, 0xB4, 0xC2, 0xB3, 0xAA, 0xB6, 0xF3, 0xBF, 0xEC, 0xB8, 0xAE,
    0xB3, 0xAA, 0xB6, 0xF3, 0xC1, 0xC1, 0xC0, 0xBA, 0xB3, 0xAA, 0xB6, 0xF3, 0xB9, 0xAB, 0xB1, 0xC3, 0xC8, 0xAD, 0xB9,
    0xAB, 0xB1, 0xC3, 0xC8, 0xAD, 0xBF, 0xEC, 0xB8, 0xAE, 0xB3, 0xAA, 0xB6, 0xF3, 0xB2, 0xC9, 0xBB, 0xEF, 0xC3, 0xB5,
    0xB8, 0xAE, 0xB0, 0xAD, 0xBB, 0xEA, 0xBF, 0xA1, 0xBF, 0xEC, 0xB8, 0xAE, 0xB3, 0xAA, 0xB6, 0xF3, 0xB2, 0xC9,
];

/// Decrypted `N x 16 x 16` object footprint mask table.
///
/// # Examples
///
/// ```
/// use tmclient_assets::object_mask::{MASK_BYTES, OBJECT_MASK_ENC_KEYS, ObjectMaskBank};
///
/// // Encrypt 2 synthetic 16x16 masks and append the exact wrapping trailer checksum.
/// let mut raw = vec![0_u8; 2 * MASK_BYTES + 4];
/// let mut csum = 0_i32;
/// for m in 0..2_usize {
///     for y in 0..16_usize {
///         for x in 0..16_usize {
///             let j = (m * 16 + y) * 16 + x;
///             let plain = ((m + y + x) & 3) as u8;
///             let enc = plain
///                 .wrapping_add(OBJECT_MASK_ENC_KEYS[j % 170])
///                 .wrapping_add(j as u8);
///             raw[j] = enc;
///             let rem = i32::from(enc as i8) % 4;
///             csum = csum.wrapping_add(rem + (2 * y as i32) + (5 * m as i32));
///         }
///     }
/// }
/// raw[2 * MASK_BYTES..].copy_from_slice(&csum.to_le_bytes());
///
/// let bank = ObjectMaskBank::from_encrypted_bytes(&raw, 2).unwrap();
/// assert_eq!(bank.cell(1, 3, 2), Some(2));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectMaskBank {
    mask_count: usize,
    cells: Vec<u8>,
    checksum: i32,
}

impl ObjectMaskBank {
    /// Verifies the trailing 32-bit wrapping checksum and decrypts `mask_count` `16x16` masks.
    pub fn from_encrypted_bytes(buf: &[u8], mask_count: usize) -> Result<Self, AssetError> {
        let payload_len = mask_count.checked_mul(MASK_BYTES).ok_or(AssetError::InvalidHeader {
            reason: "object.bin mask_count overflow",
        })?;
        let needed = payload_len + 4;
        if buf.len() < needed {
            return Err(AssetError::Truncated {
                context: "object.bin payload + checksum",
                needed,
                available: buf.len(),
            });
        }

        let mut cells = vec![0_u8; payload_len];
        let computed = decrypt_mask_slice(&buf[..payload_len], 0, mask_count, &mut cells);
        let expected = i32::from_le_bytes([
            buf[payload_len],
            buf[payload_len + 1],
            buf[payload_len + 2],
            buf[payload_len + 3],
        ]);
        if computed != expected {
            return Err(AssetError::ChecksumMismatch { computed, expected });
        }
        Ok(Self {
            mask_count,
            cells,
            checksum: computed,
        })
    }

    /// Number of `16x16` masks in this bank.
    #[inline]
    pub const fn mask_count(&self) -> usize {
        self.mask_count
    }

    /// Verified wrapping 32-bit checksum from `object.bin`.
    #[inline]
    pub const fn checksum(&self) -> i32 {
        self.checksum
    }

    /// Flat decrypted byte buffer (`mask_count * 256` bytes).
    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        &self.cells
    }

    /// Queries decrypted collision byte at `(mask_index, y, x)` where `y, x < 16`.
    #[inline]
    pub fn cell(&self, mask_index: usize, y: usize, x: usize) -> Option<u8> {
        if mask_index >= self.mask_count || y >= MASK_DIM || x >= MASK_DIM {
            return None;
        }
        Some(self.cells[(mask_index * MASK_DIM + y) * MASK_DIM + x])
    }
}

/// Fast row-hoisted decryptor and wrapping-checksum accumulator over `mask_count` masks
/// starting at `mask_start` inside a full `object.bin` ciphertext slice.
///
/// Hoists `16 * (2 * y + 5 * m)` out of the inner 16-byte column loop and tracks the
/// rolling `0..170` key cursor without per-byte `% 170` integer division.
pub fn decrypt_mask_slice(
    full_encrypted: &[u8],
    mask_start: usize,
    mask_count: usize,
    out_decrypted: &mut [u8],
) -> i32 {
    let byte_start = mask_start * MASK_BYTES;
    let byte_len = mask_count * MASK_BYTES;
    let src = &full_encrypted[byte_start..byte_start + byte_len];
    let dst = &mut out_decrypted[..byte_len];

    let mut csum = 0_i32;
    let mut key_pos = byte_start % OBJECT_MASK_ENC_KEYS.len();
    let mut j_low = (byte_start & 0xFF) as u8;

    for (m_rel, (mask_src, mask_dst)) in src
        .as_chunks::<MASK_BYTES>()
        .0
        .iter()
        .zip(dst.as_chunks_mut::<MASK_BYTES>().0)
        .enumerate()
    {
        let m = (mask_start + m_rel) as i32;
        for (y, (row_src, row_dst)) in mask_src
            .as_chunks::<MASK_DIM>()
            .0
            .iter()
            .zip(mask_dst.as_chunks_mut::<MASK_DIM>().0)
            .enumerate()
        {
            let row_const = 16_i32.wrapping_mul(2 * (y as i32) + 5 * m);
            let mut rem_sum = 0_i32;
            for (&enc, dec_slot) in row_src.iter().zip(row_dst.iter_mut()) {
                rem_sum += i32::from(enc as i8) % 4;
                let key = OBJECT_MASK_ENC_KEYS[key_pos];
                key_pos += 1;
                if key_pos == OBJECT_MASK_ENC_KEYS.len() {
                    key_pos = 0;
                }
                *dec_slot = enc.wrapping_sub(key).wrapping_sub(j_low);
                j_low = j_low.wrapping_add(1);
            }
            csum = csum.wrapping_add(row_const.wrapping_add(rem_sum));
        }
    }
    csum
}
