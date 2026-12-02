//! `AttributeMap.dat` loader and scalar/banded `BASE_ApplyAttribute` implementations.
//!
//! Ported from `server/common/BaseLoaders.cpp::BASE_InitializeAttribute` and
//! `server/common/Basedef.cpp::BASE_ApplyAttribute` safely under `#![forbid(unsafe_code)]`.

use std::fs;
use std::io;
use std::path::Path;

use crate::tables::ATTRIBUTE_MAP_DIM;

use super::terrain::{AttributeMap, HeightMap};

/// Expected byte size of `AttributeMap.dat` (`1024 * 1024`).
pub const ATTRIBUTE_MAP_BYTES: usize = ATTRIBUTE_MAP_DIM * ATTRIBUTE_MAP_DIM;

/// Decodes an [`AttributeMap`] from raw `AttributeMap.dat` bytes (zero-pads short buffers).
#[must_use]
pub fn attribute_map_from_bytes(raw: &[u8]) -> AttributeMap {
    let mut map = AttributeMap::new();
    let copy_len = raw.len().min(ATTRIBUTE_MAP_BYTES);
    map.as_mut_slice()[..copy_len].copy_from_slice(&raw[..copy_len]);
    map
}

/// Loads `AttributeMap.dat` from `path` (replaces `BASE_InitializeAttribute`).
pub fn load_attribute_map_file(path: &Path) -> io::Result<AttributeMap> {
    let raw = fs::read(path)?;
    Ok(attribute_map_from_bytes(&raw))
}

/// Stamps blocked height (`127`) onto `height_map` cells where attribute bit `2` is set
/// (`Basedef.cpp::BASE_ApplyAttribute`).
pub fn apply_attribute_scalar(attr: &AttributeMap, height_map: &mut HeightMap, size: i32) {
    if size <= 0 || height_map.width <= 0 {
        return;
    }
    let px = height_map.pos_x;
    let py = height_map.pos_y;
    let stride = height_map.width as usize;
    let cells = height_map.cells_mut();
    let endx = px + size;
    let endy = py + size;
    let attr_cells = attr.as_slice();

    for y in py..endy {
        let yy = ((y >> 2) & 0x3FF) as usize;
        let row_off = ((y - py) as usize) * stride;
        let attr_row = yy << 10;
        for x in px..endx {
            let xx = ((x >> 2) & 0x3FF) as usize;
            if (attr_cells[attr_row | xx] & 2) != 0 {
                let dst = row_off + ((x - px) as usize);
                if let Some(cell) = cells.get_mut(dst) {
                    *cell = 127;
                }
            }
        }
    }
}

/// Banded 4-pixel-run `BASE_ApplyAttribute` fast path exploiting the 4×4 tile shift.
///
/// Matches [`apply_attribute_scalar`] byte-for-byte while reducing attribute lookups by up to 4x.
pub fn apply_attribute_soa(attr: &AttributeMap, height_map: &mut HeightMap, size: i32) {
    if size <= 0 || height_map.width <= 0 {
        return;
    }
    let px = height_map.pos_x;
    let py = height_map.pos_y;
    let usize_sz = size as usize;
    let stride = height_map.width as usize;
    if usize_sz > stride {
        apply_attribute_scalar(attr, height_map, size);
        return;
    }
    let cells = height_map.cells_mut();
    if cells.len() < usize_sz.saturating_sub(1) * stride + usize_sz {
        apply_attribute_scalar(attr, height_map, size);
        return;
    }
    let attr_cells = attr.as_slice();

    for dy in 0..usize_sz {
        let yy = (((py + dy as i32) >> 2) & 0x3FF) as usize;
        let attr_row = &attr_cells[(yy << 10)..((yy + 1) << 10)];
        let row = &mut cells[(dy * stride)..(dy * stride + usize_sz)];

        let mut dx = 0usize;
        while dx < usize_sz {
            let wx = px + dx as i32;
            let xx = ((wx >> 2) & 0x3FF) as usize;
            let rem_in_tile = (4 - (wx.rem_euclid(4)) as usize).min(usize_sz - dx);
            if (attr_row[xx] & 2) != 0 {
                row[dx..dx + rem_in_tile].fill(127);
            }
            dx += rem_in_tile;
        }
    }
}
