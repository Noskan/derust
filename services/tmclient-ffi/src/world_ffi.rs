//! C ABI FFI lifecycle, `.trn` loader, and chunk seam stitching for Wave 4 Front 2 (`TMGround`).

use std::ptr;
use std::slice;

use tmclient_world::{
    AttachSide, ChecksumMatrix, GroundChunkSoA, attach_enable_flags, dungeon_zone_for_pos, get_tile_coord,
};

/// Opaque handle owning a 64-byte-aligned [`GroundChunkSoA`] terrain chunk.
pub struct TmGroundHandle {
    pub inner: GroundChunkSoA,
}

/// C-compatible water volume snapshot (`TMSea` rectangle + elevation + dynamic wave offset).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct TmSeaSnapshotC {
    pub present: i32,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub height: f32,
    pub wave_delta: f32,
}

/// Allocates a new [`TmGroundHandle`] (`TMGround::TMGround`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_ground_new() -> *mut TmGroundHandle {
    Box::into_raw(Box::new(TmGroundHandle {
        inner: GroundChunkSoA::default(),
    }))
}

/// Frees a [`TmGroundHandle`] (`TMGround::~TMGround`).
///
/// # Safety
/// `handle` must be null or a pointer returned by [`tmclient_ground_new`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ground_free(handle: *mut TmGroundHandle) {
    if !handle.is_null() {
        drop(unsafe { Box::from_raw(handle) });
    }
}

/// Resolves static `TileCoordList` / `BackTileCoordList` UV coordinates (`TMGround::GetTileCoord`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_ground_get_tile_coord(coord: u8) -> *const [f32; 2] {
    get_tile_coord(coord).as_ptr()
}

/// Updates chunk grid position `(nx, ny)`, returning the dungeon zone `0..=5` (`TMGround::SetPos`, Bug #3 fixed).
///
/// # Safety
/// `handle` may be null; `out_offset` (when non-null) must point to 2 mutable `f32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ground_set_pos(
    handle: *mut TmGroundHandle,
    nx: i32,
    ny: i32,
    out_offset: *mut f32,
) -> i32 {
    let zone = dungeon_zone_for_pos(nx, ny, false);
    let ox = (nx as f32 * 2.0) * 64.0;
    let oy = (ny as f32 * 2.0) * 64.0;
    if !out_offset.is_null() {
        let out = unsafe { slice::from_raw_parts_mut(out_offset, 2) };
        out[0] = ox;
        out[1] = oy;
    }
    if let Some(h) = unsafe { handle.as_mut() } {
        h.inner.set_pos(nx, ny, false);
    }
    zone
}

/// Evaluates `TMGround::SetAttatchEnable(nx, ny)`, writing `[left, right, up, down]` when `(nx, ny)` matches.
///
/// # Safety
/// `inout_flags4` must point to 4 mutable `i8` values (`[left, right, up, down]`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ground_set_attach_enable(
    handle: *mut TmGroundHandle,
    nx: i32,
    ny: i32,
    inout_flags4: *mut i8,
) {
    if let Some(flags) = attach_enable_flags(nx, ny) {
        if !inout_flags4.is_null() {
            let dst = unsafe { slice::from_raw_parts_mut(inout_flags4, 4) };
            dst.copy_from_slice(&flags);
        }
        if let Some(h) = unsafe { handle.as_mut() } {
            h.inner.attach_enable = flags;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn export_chunk_to_c(
    chunk: &GroundChunkSoA,
    out_map_name128: *mut u8,
    out_pos_xy: *mut i32,
    out_offset_xy: *mut f32,
    out_dungeon: *mut i32,
    out_attach4: *mut i8,
    out_tiles4096: *mut u8,
    out_normals4096: *mut f32,
    out_mask128x128: *mut i8,
) {
    if !out_map_name128.is_null() {
        let dst = unsafe { slice::from_raw_parts_mut(out_map_name128, 128) };
        dst.copy_from_slice(&chunk.map_name);
    }
    if !out_pos_xy.is_null() {
        let dst = unsafe { slice::from_raw_parts_mut(out_pos_xy, 2) };
        dst.copy_from_slice(&chunk.offset_index);
    }
    if !out_offset_xy.is_null() {
        let dst = unsafe { slice::from_raw_parts_mut(out_offset_xy, 2) };
        dst.copy_from_slice(&chunk.offset);
    }
    if !out_dungeon.is_null() {
        unsafe { *out_dungeon = chunk.dungeon };
    }
    if !out_attach4.is_null() {
        let dst = unsafe { slice::from_raw_parts_mut(out_attach4, 4) };
        dst.copy_from_slice(&chunk.attach_enable);
    }
    if !out_tiles4096.is_null() {
        let dst = unsafe { slice::from_raw_parts_mut(out_tiles4096, 4096 * 12) };
        for i in 0..4096usize {
            let off = i * 12;
            dst[off] = chunk.raw_heights[i] as u8;
            dst[off + 1] = chunk.tile_uv_coords[i][0];
            dst[off + 2] = chunk.tile_uv_coords[i][1];
            dst[off + 3] = 0;
            dst[off + 4..off + 6].copy_from_slice(&chunk.tile_indices[i].to_le_bytes());
            dst[off + 6..off + 8].copy_from_slice(&chunk.back_tile_indices[i].to_le_bytes());
            dst[off + 8..off + 12].copy_from_slice(&chunk.raw_colors[i].to_le_bytes());
        }
    }
    if !out_normals4096.is_null() {
        let dst = unsafe { slice::from_raw_parts_mut(out_normals4096, 4096 * 3) };
        for i in 0..4096usize {
            dst[i * 3] = chunk.normal_x.0[i];
            dst[i * 3 + 1] = chunk.normal_y.0[i];
            dst[i * 3 + 2] = chunk.normal_z.0[i];
        }
    }
    if !out_mask128x128.is_null() {
        let dst = unsafe { slice::from_raw_parts_mut(out_mask128x128, 128 * 128) };
        for (y, row) in chunk.mask_data.iter().enumerate() {
            dst[y * 128..(y + 1) * 128].copy_from_slice(row);
        }
    }
}

/// Parses `.trn` bytes into [`GroundChunkSoA`] and exports synchronized render buffers to C++.
///
/// Returns `1` on success, `-1` on checksum mismatch, or `0` on malformed `.trn` data.
///
/// # Safety
/// All non-null pointers must reference buffers of the documented `TMGround` field capacities.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ground_load_trn(
    handle: *mut TmGroundHandle,
    trn_bytes: *const u8,
    trn_len: usize,
    checksum_i32_64x32: *const i32,
    verify_checksum: bool,
    initial_attach4: *const i8,
    out_map_name128: *mut u8,
    out_pos_xy: *mut i32,
    out_offset_xy: *mut f32,
    out_dungeon: *mut i32,
    out_attach4: *mut i8,
    out_tiles4096: *mut u8,
    out_normals4096: *mut f32,
    out_mask128x128: *mut i8,
) -> i32 {
    let Some(h) = (unsafe { handle.as_mut() }) else {
        return 0;
    };
    if trn_bytes.is_null() {
        return 0;
    }
    if !initial_attach4.is_null() {
        let init_a = unsafe { slice::from_raw_parts(initial_attach4, 4) };
        h.inner.attach_enable.copy_from_slice(init_a);
    }
    let bytes = unsafe { slice::from_raw_parts(trn_bytes, trn_len) };
    let cmat = if verify_checksum && !checksum_i32_64x32.is_null() {
        let raw_i32 = unsafe { slice::from_raw_parts(checksum_i32_64x32, 64 * 32) };
        let mut grid = [[0i32; 32]; 64];
        for (y, row) in grid.iter_mut().enumerate() {
            row.copy_from_slice(&raw_i32[y * 32..(y + 1) * 32]);
        }
        Some(ChecksumMatrix { entries: grid })
    } else {
        None
    };

    match h.inner.load_trn_bytes(bytes, cmat.as_ref(), false) {
        Ok(()) => {
            export_chunk_to_c(
                &h.inner,
                out_map_name128,
                out_pos_xy,
                out_offset_xy,
                out_dungeon,
                out_attach4,
                out_tiles4096,
                out_normals4096,
                out_mask128x128,
            );
            1
        }
        Err(tmclient_world::TrnError::ChecksumMismatch { .. })
        | Err(tmclient_world::TrnError::ChunkCoordsOutOfBounds { .. }) => -1,
        Err(_) => 0,
    }
}

/// Stitches adjacent chunk boundaries (`TMGround::Attach`), returning `1..=4` (Right/Left/Down/Up) or `0`.
///
/// # Safety
/// `self_h` and `other_h` must be distinct valid [`TmGroundHandle`] pointers; render buffer pointers valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ground_attach(
    self_h: *mut TmGroundHandle,
    other_h: *mut TmGroundHandle,
    self_tiles: *mut u8,
    self_normals: *mut f32,
    self_minimap: *mut i32,
    other_tiles: *mut u8,
    other_normals: *mut f32,
    other_minimap: *mut i32,
) -> i32 {
    if self_h.is_null() || other_h.is_null() || ptr::eq(self_h, other_h) {
        return 0;
    }
    let s = unsafe { &mut *self_h };
    let o = unsafe { &mut *other_h };
    let Some(side) = s.inner.attach_neighbor(&mut o.inner) else {
        return 0;
    };
    if !self_minimap.is_null() {
        unsafe { *self_minimap = s.inner.minimap_pos };
    }
    if !other_minimap.is_null() {
        unsafe { *other_minimap = o.inner.minimap_pos };
    }
    export_chunk_to_c(
        &s.inner,
        ptr::null_mut(),
        ptr::null_mut(),
        ptr::null_mut(),
        ptr::null_mut(),
        ptr::null_mut(),
        self_tiles,
        self_normals,
        ptr::null_mut(),
    );
    export_chunk_to_c(
        &o.inner,
        ptr::null_mut(),
        ptr::null_mut(),
        ptr::null_mut(),
        ptr::null_mut(),
        ptr::null_mut(),
        other_tiles,
        other_normals,
        ptr::null_mut(),
    );
    match side {
        AttachSide::Right => 1,
        AttachSide::Left => 2,
        AttachSide::Down => 3,
        AttachSide::Up => 4,
    }
}
