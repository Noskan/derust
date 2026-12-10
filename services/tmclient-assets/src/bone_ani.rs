//! Safe parsers and batch matrix-to-quaternion kernels for WYD `.bon` skeletons,
//! `.ani` keyframe matrix streams, `Mesh\BoneAni4.txt`, `Mesh\ValidIndex.bin`, and
//! the `60x60x56` `MeshManager::m_sAnimationArray` weapon/motion lookup table.
//!
//! ## Latent Bugs Eliminated
//! - **Unchecked `nCount >= MAX_BONE_ANIMATION_LIST` (`100`)** (`MeshManager.cpp:113`).
//! - **`_filelength(-1)` -> `malloc(-1)` (`4 GB`) on missing `.bon`** (`MeshManager.cpp:121-126`).
//! - **Negative `nWeapon = nArrayIndex / 100 - 1` / `nAnimation = nArrayIndex % 100 - 1` array
//!   underflow** into `m_sAnimationArray[60][60][56]` (`MeshManager.cpp:195-198`).

use crate::binary_cursor::BinaryCursor;
use crate::error::AssetError;

/// Maximum skeleton definitions in `MeshManager::m_BoneAnimationList`.
pub const MAX_BONE_ANIMATION_LIST: usize = 100;
/// Maximum animation slots per skeleton in `ValidIndex.bin`.
pub const MAX_VALID_ANI_SLOTS: usize = 186;
/// Maximum animated frame nodes per `TMSkinMesh` (`m_pframeToAnimate[100]`).
pub const MAX_FRAME_TO_ANIMATE: u32 = 100;
/// Class dimension of `m_sAnimationArray[60][60][56]`.
pub const MAX_ANI_CLASS: usize = 60;
/// Weapon/type dimension of `m_sAnimationArray[60][60][56]`.
pub const MAX_ANI_TYPE: usize = 60;
/// Motion dimension of `m_sAnimationArray[60][60][56]`.
pub const MAX_ANI_MOTION: usize = 56;

/// Parent-to-child bone hierarchy edge decoded from a `.bon` file (`8` bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoneLink {
    /// Raw parent ID from `.bon` (`-1` for root children).
    pub raw_parent_id: i32,
    /// Normalized parent frame ID (`0` when `raw_parent_id == -1` or `< 0`).
    pub effective_parent_id: u32,
    /// Target bone frame ID (`my_ID`).
    pub bone_id: u32,
}

/// Entry parsed from `Mesh\BoneAni4.txt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoneAniCatalogEntry {
    /// Skeleton slot index (`0..100`).
    pub slot: usize,
    /// Number of animation variations (`0..=186`).
    pub num_ani_types: usize,
    /// Number of equippable/body mesh parts (`numParts`).
    pub num_parts: u32,
    /// Relative asset prefix (e.g. `mesh\ch01`).
    pub ani_prefix: String,
}

/// Decodes a binary `.bon` skeleton file (`N * 8` bytes of `(i32 parent, u32 bone_id)`).
pub fn parse_bon_skeleton(buf: &[u8]) -> Result<Vec<BoneLink>, AssetError> {
    if (buf.len() & 7) != 0 {
        return Err(AssetError::InvalidHeader {
            reason: ".bon byte size is not a multiple of 8",
        });
    }
    let count = buf.len() / 8;
    let mut cur = BinaryCursor::new(buf);
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let raw_parent = cur.read_i32_le("bon parent_id")?;
        let bone_id = cur.read_u32_le("bon my_id")?;
        let effective_parent = if raw_parent < 0 { 0 } else { raw_parent as u32 };
        out.push(BoneLink {
            raw_parent_id: raw_parent,
            effective_parent_id: effective_parent,
            bone_id,
        });
    }
    Ok(out)
}

/// Parses `Mesh\BoneAni4.txt`, safely ignoring out-of-range slot indices (`>= 100`).
pub fn parse_bone_ani_catalog(text: &str) -> Vec<BoneAniCatalogEntry> {
    let mut entries = Vec::new();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let (Some(s_slot), Some(s_types), Some(s_parts), Some(prefix)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let (Ok(slot), Ok(ani_types), Ok(num_parts)) = (
            s_slot.parse::<usize>(),
            s_types.parse::<usize>(),
            s_parts.parse::<u32>(),
        ) else {
            continue;
        };
        if slot < MAX_BONE_ANIMATION_LIST {
            entries.push(BoneAniCatalogEntry {
                slot,
                num_ani_types: ani_types.min(MAX_VALID_ANI_SLOTS),
                num_parts,
                ani_prefix: prefix.to_owned(),
            });
        }
    }
    entries
}

/// Parses `Mesh\ValidIndex.bin` (`100 x 186` little-endian `i32`s = `74,400` bytes).
pub fn parse_valid_index_bin(buf: &[u8]) -> Result<Vec<[i32; MAX_VALID_ANI_SLOTS]>, AssetError> {
    let needed = MAX_BONE_ANIMATION_LIST * MAX_VALID_ANI_SLOTS * 4;
    if buf.len() < needed {
        return Err(AssetError::Truncated {
            context: "ValidIndex.bin",
            needed,
            available: buf.len(),
        });
    }
    const VALID_ROW_BYTES: usize = MAX_VALID_ANI_SLOTS * 4;
    let mut table = vec![[0_i32; MAX_VALID_ANI_SLOTS]; MAX_BONE_ANIMATION_LIST];
    for (row_dst, row_src) in table.iter_mut().zip(buf.as_chunks::<VALID_ROW_BYTES>().0) {
        for (cell_dst, c) in row_dst.iter_mut().zip(row_src.as_chunks::<4>().0) {
            *cell_dst = i32::from_le_bytes(*c);
        }
    }
    Ok(table)
}

/// Direct3D9 row-vector Shepperd conversion (`D3DXQuaternionRotationMatrix`) mapping a
/// `4x4` row-major bone rotation matrix into `[qx, qy, qz, qw]`.
///
/// # Examples
///
/// ```
/// use tmclient_assets::bone_ani::quat_from_d3d_matrix;
///
/// let identity = [
///     1.0_f32, 0.0, 0.0, 0.0,
///     0.0, 1.0, 0.0, 0.0,
///     0.0, 0.0, 1.0, 0.0,
///     0.0, 0.0, 0.0, 1.0,
/// ];
/// let q = quat_from_d3d_matrix(&identity);
/// assert!((q[0]).abs() < 1e-6 && (q[1]).abs() < 1e-6 && (q[2]).abs() < 1e-6);
/// assert!((q[3] - 1.0).abs() < 1e-6);
/// ```
#[inline]
pub fn quat_from_d3d_matrix(m: &[f32; 16]) -> [f32; 4] {
    let (m11, m12, m13) = (m[0], m[1], m[2]);
    let (m21, m22, m23) = (m[4], m[5], m[6]);
    let (m31, m32, m33) = (m[8], m[9], m[10]);
    let tr = m11 + m22 + m33;
    if tr + 1.0 > 0.0 {
        let s = (tr + 1.0).sqrt();
        let qw = 0.5 * s;
        let inv = 0.5 / s;
        [(m23 - m32) * inv, (m31 - m13) * inv, (m12 - m21) * inv, qw]
    } else if m11 >= m22 && m11 >= m33 {
        let s = (1.0 + m11 - m22 - m33).max(0.0).sqrt();
        let qx = 0.5 * s;
        let inv = if s > 0.0 { 0.5 / s } else { 0.0 };
        [qx, (m12 + m21) * inv, (m13 + m31) * inv, (m23 - m32) * inv]
    } else if m22 > m33 {
        let s = (1.0 + m22 - m11 - m33).max(0.0).sqrt();
        let qy = 0.5 * s;
        let inv = if s > 0.0 { 0.5 / s } else { 0.0 };
        [(m12 + m21) * inv, qy, (m23 + m32) * inv, (m31 - m13) * inv]
    } else {
        let s = (1.0 + m33 - m11 - m22).max(0.0).sqrt();
        let qz = 0.5 * s;
        let inv = if s > 0.0 { 0.5 / s } else { 0.0 };
        [(m13 + m31) * inv, (m23 + m32) * inv, qz, (m12 - m21) * inv]
    }
}

/// Returns `true` when all 16 floats of a `4x4` `.ani` bone matrix are finite and bounded
/// (rejecting uninitialized MSVC debug-heap `0xCDCDCDCD = -4.316e8` slots found in legacy `.ani` assets).
#[inline]
#[must_use]
pub fn is_valid_ani_matrix(mat: &[f32; 16]) -> bool {
    mat.iter().all(|v| v.is_finite() && v.abs() <= 1.0e4)
}

/// Decodes a binary `.ani` file (`u32 num_ticks`, `u32 num_frames`, followed by
/// `num_ticks * num_frames` `4x4` `f32` matrices) directly into `out_quats`, repairing any
/// uninitialized `0xCDCDCDCD` matrices from the nearest valid tick for the same bone (or identity).
pub fn parse_ani_quaternions_into(buf: &[u8], out_quats: &mut Vec<[f32; 4]>) -> Result<(u32, u32), AssetError> {
    let mut cur = BinaryCursor::new(buf);
    let num_ticks = cur.read_u32_le("ani numAniTick")?;
    let num_frames = cur.read_u32_le("ani numAniFrame")?;
    let total_mats = (num_ticks as usize)
        .checked_mul(num_frames as usize)
        .ok_or(AssetError::InvalidHeader {
            reason: "ani matrix count overflow",
        })?;
    let mat_bytes = total_mats.checked_mul(64).ok_or(AssetError::InvalidHeader {
        reason: "ani byte size overflow",
    })?;
    let raw = cur.read_slice(mat_bytes, "ani 4x4 matrix stream")?;

    out_quats.clear();
    out_quats.reserve(total_mats);
    let mut valid_mask = Vec::with_capacity(total_mats);
    for chunk in raw.as_chunks::<64>().0 {
        let mut mat = [0.0_f32; 16];
        for (dst, src4) in mat.iter_mut().zip(chunk.as_chunks::<4>().0) {
            *dst = f32::from_le_bytes(*src4);
        }
        let ok = is_valid_ani_matrix(&mat);
        valid_mask.push(ok);
        out_quats.push(if ok {
            quat_from_d3d_matrix(&mat)
        } else {
            [0.0, 0.0, 0.0, 1.0]
        });
    }
    let (nt, nf) = (num_ticks as usize, num_frames as usize);
    if nf > 0 && valid_mask.iter().any(|&ok| !ok) {
        for bone in 0..nf {
            let fallback = (0..nt)
                .find(|&t| valid_mask[t * nf + bone])
                .map_or([0.0, 0.0, 0.0, 1.0], |t| out_quats[t * nf + bone]);
            let mut last = fallback;
            for t in 0..nt {
                let idx = t * nf + bone;
                if valid_mask[idx] {
                    last = out_quats[idx];
                } else {
                    out_quats[idx] = last;
                }
            }
        }
    }
    Ok((num_ticks, num_frames))
}

/// Safe `60 x 60 x 56` (`class x weapon_type x motion`) animation clip index table
/// (`MeshManager::m_sAnimationArray`).
#[derive(Debug, Clone)]
pub struct AnimationLookupTable {
    grid: Vec<i16>,
}

impl Default for AnimationLookupTable {
    fn default() -> Self {
        Self {
            grid: vec![0_i16; MAX_ANI_CLASS * MAX_ANI_TYPE * MAX_ANI_MOTION],
        }
    }
}

impl AnimationLookupTable {
    #[inline]
    const fn flat_idx(class_id: usize, weapon: usize, motion: usize) -> usize {
        (class_id * MAX_ANI_TYPE + weapon) * MAX_ANI_MOTION + motion
    }

    /// Reads the clip index for `(class_id, weapon, motion)` (`0` if out of bounds).
    #[inline]
    pub fn get(&self, class_id: usize, weapon: usize, motion: usize) -> i16 {
        if class_id >= MAX_ANI_CLASS || weapon >= MAX_ANI_TYPE || motion >= MAX_ANI_MOTION {
            return 0;
        }
        self.grid[Self::flat_idx(class_id, weapon, motion)]
    }

    #[inline]
    fn set(&mut self, class_id: usize, weapon: usize, motion: usize, val: i16) {
        if class_id < MAX_ANI_CLASS && weapon < MAX_ANI_TYPE && motion < MAX_ANI_MOTION {
            let idx = Self::flat_idx(class_id, weapon, motion);
            self.grid[idx] = val;
        }
    }

    fn copy_weapon0_to_all(&mut self, class_id: usize) {
        for wt in 1..MAX_ANI_TYPE {
            for mo in 0..MAX_ANI_MOTION {
                let v = self.get(class_id, 0, mo);
                self.set(class_id, wt, mo, v);
            }
        }
    }

    /// Applies the legacy weapon/motion fallback propagation rules from
    /// `MeshManager::InitBoneAnimation` lines 193–343 with full bounds checking.
    pub fn register_loaded_clip(&mut self, class_id: usize, valid_id_zero_based: i32, file_idx: i16) {
        if class_id >= MAX_ANI_CLASS {
            return;
        }
        let array_index = valid_id_zero_based.saturating_add(1);
        let raw_w = array_index / 100 - 1;
        let raw_m = array_index % 100 - 1;

        if matches!(class_id, 0..=5) {
            if raw_w < 0 || raw_m < 0 {
                return;
            }
            let (w, m) = (raw_w as usize, raw_m as usize);
            if w >= MAX_ANI_TYPE || m >= MAX_ANI_MOTION {
                return;
            }
            self.set(class_id, w, m, file_idx);

            match class_id {
                0 => {
                    if (4..9).contains(&m) {
                        for rem in (m + 1)..10 {
                            self.set(0, w, rem, file_idx);
                        }
                    }
                    if (25..29).contains(&m) {
                        for rem in (m + 1)..30 {
                            self.set(0, w, rem, file_idx);
                        }
                    }
                    if w >= 12 {
                        for fixed_m in [11, 12, 14] {
                            let v = self.get(0, 11, fixed_m);
                            self.set(0, w, fixed_m, v);
                        }
                    }
                    if array_index == 138 {
                        self.copy_weapon0_to_all(0);
                    }
                }
                1 => {
                    if (4..9).contains(&m) {
                        for rem in (m + 1)..10 {
                            self.set(1, w, rem, file_idx);
                        }
                    }
                    if (25..29).contains(&m) {
                        for rem in (m + 1)..30 {
                            self.set(1, w, rem, file_idx);
                        }
                    }
                    if w == 2 && m == 4 {
                        for rem in 0..4 {
                            let v = self.get(1, 1, rem);
                            self.set(1, 2, rem, v);
                        }
                    }
                    if array_index == 137 {
                        self.copy_weapon0_to_all(1);
                    }
                }
                2 => {
                    if m == 3 {
                        self.set(2, w, 4, file_idx);
                    }
                    if array_index == 307 {
                        for mo in 0..MAX_ANI_MOTION {
                            let v = self.get(2, 2, mo);
                            self.set(2, 3, mo, v);
                        }
                    }
                    if array_index == 107 {
                        self.copy_weapon0_to_all(2);
                    }
                }
                3 => {
                    if array_index == 108 {
                        self.copy_weapon0_to_all(3);
                    }
                }
                4 => {
                    if m == 3 {
                        self.set(4, w, 4, file_idx);
                    }
                    if array_index == 108 {
                        self.copy_weapon0_to_all(4);
                    }
                }
                5 if array_index == 111 => {
                    self.copy_weapon0_to_all(5);
                }
                _ => {}
            }
        } else if (class_id == 7 || class_id == 28) && valid_id_zero_based == 107 {
            self.copy_weapon0_to_all(class_id);
        }
    }
}
