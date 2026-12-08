//! Safe binary parser and `cdata.bin` checksum verifier for WYD `Env/Field*.dat` ground object files
//! (`TMObjectContainer::Load`), re-exporting spatial classifiers from [`crate::field_classifiers`].
//!
//! ## Critical Memory-Safety Fix
//! Legacy C++ (`client/src/scene/TMObjectContainer.cpp:89-97`) cast `&buff[pos]` directly to a
//! 36-byte `ObjectFileItem*` and read `fScaleH`/`fScaleV` *before* checking whether `dwObjType`
//! carries the 8-byte scale extension (`501..=506 | 511..=518 | 520..=599`). Because non-extended
//! records occupy 28 bytes on disk (and 116 of 120 real WYD Global `Field*.dat` files end with a
//! 28-byte record), legacy C++ suffered an 8-byte heap buffer over-read past `malloc(sz)` on valid
//! files and up to a 35-byte heap over-read on truncated tails (`pos < sz`).

use std::fmt;

pub use crate::field_classifiers::{
    blend_lamp_ground_color, compute_leaf_vattr_coords, compute_spatial_key, has_scale_extension, is_alpha_object,
    is_null_object, is_tree_object, resolve_companion_effect_mesh, resolve_house_type,
};
use crate::trn_codec::ChecksumMatrix;

/// Byte length of every base `Field*.dat` object record (`<I4f2i` = `28` bytes).
pub const BASE_OBJECT_RECORD_BYTES: usize = 28;
/// Byte length of the optional `(fScaleH, fScaleV)` extension (`<2f` = `8` bytes).
pub const SCALE_EXT_BYTES: usize = 8;
/// Total byte length of an extended `Field*.dat` object record (`36` bytes).
pub const EXT_OBJECT_RECORD_BYTES: usize = BASE_OBJECT_RECORD_BYTES + SCALE_EXT_BYTES;
/// Maximum number of objects loaded per terrain chunk (`MAX_OBJECT_LIST = 4096`).
pub const MAX_FIELD_OBJECTS: usize = 4096;

/// Decoded single ground object record from `Env/Field*.dat` (28-byte base + optional 8-byte scale).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FieldObjectRecord {
    pub obj_type: u32,
    pub pos_x: f32,
    pub pos_y: f32,
    pub world_x: f32,
    pub world_y: f32,
    pub height: f32,
    pub angle: f32,
    pub texture_set_index: i32,
    pub mask_index: i32,
    pub scale_h: f32,
    pub scale_v: f32,
    pub spatial_key: u32,
    pub has_scale_ext: bool,
}

/// Complete decoded `Field*.dat` object list and wrapping `i32` checksum accumulator.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedFieldObjects {
    pub records: Vec<FieldObjectRecord>,
    pub raw_checksum: i32,
    pub bytes_consumed: usize,
}

/// Cache-linear Struct-of-Arrays representation of `Field*.dat` records for batch spatial passes.
#[derive(Clone, Debug, Default)]
pub struct FieldObjectSoA {
    pub obj_types: Vec<u32>,
    pub world_x: Vec<f32>,
    pub world_y: Vec<f32>,
    pub heights: Vec<f32>,
    pub angles: Vec<f32>,
    pub tex_sets: Vec<i32>,
    pub masks: Vec<i32>,
    pub scale_h: Vec<f32>,
    pub scale_v: Vec<f32>,
    pub spatial_keys: Vec<u32>,
    pub raw_checksum: i32,
}

impl FieldObjectSoA {
    /// Clears all SoA planes while retaining allocated capacity for zero-allocation chunk streaming.
    pub fn clear(&mut self) {
        self.obj_types.clear();
        self.world_x.clear();
        self.world_y.clear();
        self.heights.clear();
        self.angles.clear();
        self.tex_sets.clear();
        self.masks.clear();
        self.scale_h.clear();
        self.scale_v.clear();
        self.spatial_keys.clear();
        self.raw_checksum = 0;
    }
}

/// Errors produced when verifying `Field*.dat` checksums against `cdata.bin`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldObjectError {
    /// Chunk coordinates `(chunk_x, chunk_y)` fall outside the `32 x 32` object half of `cdata.bin`.
    ChunkCoordsOutOfBounds { chunk_x: i32, chunk_y: i32 },
    /// `raw_checksum + chunk_x * chunk_y` did not match `cdata.bin[32 + chunk_y][chunk_x]`.
    ChecksumMismatch {
        chunk_x: i32,
        chunk_y: i32,
        expected: i32,
        computed: i32,
    },
}

impl fmt::Display for FieldObjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ChunkCoordsOutOfBounds { chunk_x, chunk_y } => {
                write!(
                    f,
                    "field object chunk ({chunk_x}, {chunk_y}) outside 32x32 cdata bounds"
                )
            }
            Self::ChecksumMismatch {
                chunk_x,
                chunk_y,
                expected,
                computed,
            } => write!(
                f,
                "field object checksum mismatch at ({chunk_x}, {chunk_y}): expected {expected}, got {computed}"
            ),
        }
    }
}

impl std::error::Error for FieldObjectError {}

#[inline]
fn decode_one_record(bytes: &[u8], pos: usize, offset_xy: [f32; 2]) -> Option<(FieldObjectRecord, i32, usize)> {
    let base = bytes.get(pos..pos + BASE_OBJECT_RECORD_BYTES)?;
    let obj_type = u32::from_le_bytes([base[0], base[1], base[2], base[3]]);
    let pos_x = f32::from_le_bytes([base[4], base[5], base[6], base[7]]);
    let pos_y = f32::from_le_bytes([base[8], base[9], base[10], base[11]]);
    let height = f32::from_le_bytes([base[12], base[13], base[14], base[15]]);
    let angle = f32::from_le_bytes([base[16], base[17], base[18], base[19]]);
    let texture_set_index = i32::from_le_bytes([base[20], base[21], base[22], base[23]]);
    let mask_index = i32::from_le_bytes([base[24], base[25], base[26], base[27]]);

    let mut next_pos = pos + BASE_OBJECT_RECORD_BYTES;
    let (mut scale_h, mut scale_v, mut has_scale_ext) = (1.0_f32, 1.0_f32, false);
    if has_scale_extension(obj_type) {
        if let Some(ext) = bytes.get(next_pos..next_pos + SCALE_EXT_BYTES) {
            scale_h = f32::from_le_bytes([ext[0], ext[1], ext[2], ext[3]]);
            scale_v = f32::from_le_bytes([ext[4], ext[5], ext[6], ext[7]]);
            has_scale_ext = true;
        }
        next_pos = next_pos.saturating_add(SCALE_EXT_BYTES).min(bytes.len());
    }

    let (world_x, world_y) = (offset_xy[0] + pos_x, offset_xy[1] + pos_y);
    let term = (obj_type as i32)
        .wrapping_add(pos_x as i32)
        .wrapping_add(pos_y as i32)
        .wrapping_add(height as i32)
        .wrapping_add(mask_index);
    let rec = FieldObjectRecord {
        obj_type,
        pos_x,
        pos_y,
        world_x,
        world_y,
        height,
        angle,
        texture_set_index,
        mask_index,
        scale_h,
        scale_v,
        spatial_key: compute_spatial_key(world_x, world_y),
        has_scale_ext,
    };
    Some((rec, term, next_pos))
}

/// Safely parses `Field*.dat` bytes into `FieldObjectRecord`s without reading past 28-byte tails.
///
/// # Examples
/// ```
/// use tmclient_world::parse_field_objects;
///
/// let mut raw = [0u8; 28];
/// raw[0..4].copy_from_slice(&331u32.to_le_bytes());
/// raw[4..8].copy_from_slice(&10.5f32.to_le_bytes());
/// raw[8..12].copy_from_slice(&20.25f32.to_le_bytes());
/// raw[12..16].copy_from_slice(&3.0f32.to_le_bytes());
/// raw[24..28].copy_from_slice(&7i32.to_le_bytes());
/// let parsed = parse_field_objects(&raw, [128.0, 256.0]);
/// assert_eq!(parsed.records[0].scale_h, 1.0);
/// assert_eq!(parsed.raw_checksum, 331 + 10 + 20 + 3 + 7);
/// ```
#[must_use]
pub fn parse_field_objects(bytes: &[u8], offset_xy: [f32; 2]) -> ParsedFieldObjects {
    let mut records = Vec::with_capacity((bytes.len() / BASE_OBJECT_RECORD_BYTES).min(MAX_FIELD_OBJECTS));
    let (mut pos, mut sum) = (0_usize, 0_i32);
    while records.len() < MAX_FIELD_OBJECTS {
        let Some((rec, term, next_pos)) = decode_one_record(bytes, pos, offset_xy) else {
            break;
        };
        sum = sum.wrapping_add(term);
        records.push(rec);
        pos = next_pos;
    }
    ParsedFieldObjects {
        records,
        raw_checksum: sum,
        bytes_consumed: pos,
    }
}

/// Parses `Field*.dat` directly into a reusable [`FieldObjectSoA`] arena with zero per-call allocations.
pub fn parse_field_objects_soa(bytes: &[u8], offset_xy: [f32; 2], out: &mut FieldObjectSoA) {
    out.clear();
    let (mut pos, mut sum) = (0_usize, 0_i32);
    while out.obj_types.len() < MAX_FIELD_OBJECTS {
        let Some((rec, term, next_pos)) = decode_one_record(bytes, pos, offset_xy) else {
            break;
        };
        sum = sum.wrapping_add(term);
        out.obj_types.push(rec.obj_type);
        out.world_x.push(rec.world_x);
        out.world_y.push(rec.world_y);
        out.heights.push(rec.height);
        out.angles.push(rec.angle);
        out.tex_sets.push(rec.texture_set_index);
        out.masks.push(rec.mask_index);
        out.scale_h.push(rec.scale_h);
        out.scale_v.push(rec.scale_v);
        out.spatial_keys.push(rec.spatial_key);
        pos = next_pos;
    }
    out.raw_checksum = sum;
}

/// Computes the exact `tools/global_client_data.py:ground_object_sum` wrapping `i32` sum in zero allocations.
#[must_use]
pub fn compute_field_object_sum(bytes: &[u8]) -> i32 {
    let (mut pos, mut count, mut sum) = (0_usize, 0_usize, 0_i32);
    while count < MAX_FIELD_OBJECTS {
        let Some((_, term, next_pos)) = decode_one_record(bytes, pos, [0.0, 0.0]) else {
            break;
        };
        sum = sum.wrapping_add(term);
        pos = next_pos;
        count += 1;
    }
    sum
}

/// Verifies `raw_checksum + chunk_x * chunk_y` against `matrix.entries[32 + chunk_y][chunk_x]`.
pub fn verify_field_object_checksum(
    matrix: &ChecksumMatrix,
    chunk_x: i32,
    chunk_y: i32,
    raw_checksum: i32,
) -> Result<i32, FieldObjectError> {
    if !(0..32).contains(&chunk_x) || !(0..32).contains(&chunk_y) {
        return Err(FieldObjectError::ChunkCoordsOutOfBounds { chunk_x, chunk_y });
    }
    let computed = raw_checksum.wrapping_add(chunk_x.wrapping_mul(chunk_y));
    let expected = matrix.entries[(chunk_y as usize) + 32][chunk_x as usize];
    if expected != computed {
        return Err(FieldObjectError::ChecksumMismatch {
            chunk_x,
            chunk_y,
            expected,
            computed,
        });
    }
    Ok(computed)
}
