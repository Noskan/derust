//! # `tmclient-world` — Safe Rust Terrain Chunk & Spatial Query Engine
//!
//! Replaces legacy C++17 `client/src/world/TMGround.cpp` and `TMGround_Tables.cpp`
//! (`3,671` LOC) with a `100%` Safe Rust (`#![forbid(unsafe_code)]`) data-oriented
//! terrain engine while leaving Direct3D 9 vertex drawing (`TMGround_Render.cpp`)
//! in the C++ Humble View layer.
//!
//! ## Architecture & Memory Safety Fixes
//! - **[`tables`]**: Static UV lookup tables (`TILE_COORD_LIST`, `BACK_TILE_COORD_LIST`),
//!   safe fallback `get_tile_coord`, dungeon zone classifier (fixing the legacy
//!   `nY <= 12` typo in `TMGround::SetPos`), 97-entry chunk seam connectivity map
//!   (`attach_enable_flags`), and texture-range tile type classifier (fixing the
//!   legacy impossible `&&` chain in `TMGround::GetTileType`).
//! - **[`trn_codec`]**: Zero-UB binary `.trn` terrain parser (`FileTileInfo`,
//!   `ChecksumMatrix` for `cdata.bin`, `parse_trn_bytes`, `build_mask_data`, and
//!   `SeaRect` water intersection helpers), eliminating the 1-byte `m_MapName[128]`
//!   stack overflow and unchecked `m_nCheckSum[bPosY][bPosX]` indexing.
//! - **[`ground_scalar`]**: Idiomatic Safe Rust scalar terrain chunk (`GroundChunkScalar`)
//!   implementing 3D Möller–Trumbore ray-triangle picking (`intersect_tri_3d`),
//!   cross-product surface normals, seam stitching (`attach_neighbor`), and bounds-checked
//!   corner queries (fixing the `(63, 63)` out-of-bounds reads in `GetHeight` and
//!   `GetNormalInGround`).
//! - **[`ground_soa`]**: Cache-aligned Struct-of-Arrays terrain chunk (`GroundChunkSoA`)
//!   storing 64-byte-aligned pre-scaled `f32` height, RGB color, and normal planes,
//!   replacing per-query 3D ray-triangle intersection with branch-minimal 2D half-cell
//!   barycentric plane interpolation.

#![forbid(unsafe_code)]

pub mod geometry_mask;
pub mod ground_scalar;
pub mod ground_soa;
pub mod tables;
pub mod trn_codec;

pub use geometry_mask::{
    SeaRect, build_mask_data, build_tile_normals, clamp_edge_heights, compute_normal_in_ground, get_water_height,
    intersect_tri_3d, is_in_water,
};
pub use ground_scalar::{AttachSide, GroundChunkScalar, GroundColorRgba};
pub use ground_soa::{AlignedF32Plane, GroundChunkSoA};
pub use tables::{
    BACK_TILE_COORD_LIST, BACK_TILE_TEXTURE_BASE, TILE_COORD_LIST, TILE_TEXTURE_BASE, attach_enable_flags,
    classify_tile_type, default_checksum_matrix, dungeon_zone_for_pos, get_tile_coord,
};
pub use trn_codec::{ChecksumMatrix, FileTileInfo, ParsedTrnChunk, TrnError, parse_trn_bytes};
