//! # `tmclient-world` — Safe Rust Terrain, Ground Objects, Sky Cycle & Weather SoA Engine
//!
//! Replaces legacy C++17 `TMGround*.cpp`, `TMObjectContainer.cpp`, `TMSky.cpp`, `TMSun.cpp`,
//! `TMSea.cpp`, `TMRain.cpp`, and `TMSnow.cpp` pure domain/math kernels with a `100%` Safe Rust
//! (`#![forbid(unsafe_code)]`) data-oriented engine while keeping Direct3D 9 draw calls in the
//! C++17 Humble View layer.
//!
//! ## Modules & Latent Memory-Safety Fixes
//! - **[`tables`] & [`trn_codec`]**: `.trn` terrain parser, UV/zone tables, and `cdata.bin` verifier.
//! - **[`ground_scalar`] & [`ground_soa`]**: Scalar 3D ray-triangle vs cache-aligned 2D barycentric SoA terrain.
//! - **[`field_objects`]**: Bounds-safe `Env/Field*.dat` binary parser eliminating the 8–35 byte heap
//!   buffer over-read on 28-byte non-extended object records (`TMObjectContainer.cpp:89-97`) and
//!   unchecked `m_nCheckSum[y + 32][x]` indexing.
//! - **[`sky_cycle`]**: Day/night/weather state interpolator (`TMSky::m_LightVal`, `TMSky::FogList`),
//!   clamping negative `(tex - 67)` table indices (`TMSky.cpp:474`) and computing sun/moon fades.
//! - **[`weather_soa`] & [`sea_soa`]**: 1D-separable SoA water wave/UV stepper (`TMSea`), bounds-checked
//!   50-drop rain SoA (`TMRain`, fixing unchecked `g_pAttribute` reads), and 200-flake snow SoA (`TMSnow`,
//!   eliminating 200 per-frame `sinf` calls and signed-`char` alpha overflow).

#![forbid(unsafe_code)]

pub mod field_classifiers;
pub mod field_objects;
pub mod geometry_mask;
pub mod ground_pick_batch;
pub mod ground_scalar;
pub mod ground_soa;
pub mod ground_vis_minimap;
pub mod sea_soa;
pub mod sky_cycle;
pub mod sky_tables;
pub mod structures_gate_tree;
pub mod structures_soa;
pub mod tables;
pub mod trn_codec;
pub mod weather_soa;
pub mod workload;
pub mod workload_corpus;

pub use field_objects::{
    BASE_OBJECT_RECORD_BYTES, EXT_OBJECT_RECORD_BYTES, FieldObjectError, FieldObjectRecord, FieldObjectSoA,
    MAX_FIELD_OBJECTS, ParsedFieldObjects, SCALE_EXT_BYTES, blend_lamp_ground_color, compute_field_object_sum,
    compute_leaf_vattr_coords, compute_spatial_key, has_scale_extension, is_alpha_object, is_null_object,
    is_tree_object, parse_field_objects, parse_field_objects_soa, resolve_companion_effect_mesh, resolve_house_type,
    verify_field_object_checksum,
};
pub use geometry_mask::{
    SeaRect, build_mask_data, build_tile_normals, clamp_edge_heights, compute_normal_in_ground, get_water_height,
    intersect_tri_3d, is_in_water,
};
pub use ground_pick_batch::{
    GroundPickInput, MinimapUvRect, TileVisWindow, TileVisWindowInput, clamp_pick_tile_window,
    compute_ground_quake_offset_y, compute_minimap_atlas_slot, compute_minimap_uv_window, compute_tile_lod_ticks,
    compute_tile_vis_window, intersect_tri_barycentric, lerp_voodoo_tile_color, pick_ground_ray_scalar,
    pick_ground_ray_soa,
};
pub use ground_scalar::{AttachSide, GroundChunkScalar, GroundColorRgba};
pub use ground_soa::{AlignedF32Plane, GroundChunkSoA};
pub use sky_cycle::{
    MOON_BASE_OFFSET, SCENE_TYPE_DEMO, SCENE_TYPE_FIELD, SCENE_TYPE_SELCHAR, SCENE_TYPE_SELECT_SERVER,
    SKY_BASE_TEXTURE_INDEX, SKY_CLEAR_RGB, SKY_FOG_LIST, SKY_LIGHT_VAL, STAR_COLOR_PALETTE, SUN_FLARE_SPECS,
    SkyFrameInput, SkyFrameOutput, SunFlareQuad, SunFlareSpec, WeatherTransitionOut, compute_star_dome_y,
    compute_sun_direction, compute_sun_flare_quad, evaluate_sky_frame, resolve_weather_transition, sky_slot_from_state,
    sky_slot_from_texture,
};
pub use structures_soa::{
    GATE_STATE_CLOSED, GATE_STATE_CLOSING, GATE_STATE_LOCKED, GATE_STATE_LOCKING, GATE_STATE_OPEN, GATE_STATE_OPENING,
    GateProfile, GateStepOut, HouseRoofFade, HouseWaterfallTick, STRUCTURE_BATCH_LEN, StructureBatchSoA, TreeFrameOut,
    compute_house_dual_wheel_offsets, compute_ship_heading_and_bob, compute_windmill_angle, evaluate_house_roof_fade,
    evaluate_house_waterfall_timer, evaluate_sun_occlusion_and_alpha, evaluate_tree_frame, hit_test_gate_ray,
    resolve_gate_profile, resolve_house_water_index, resolve_tree_look, resolve_war_clan_tree_type,
    step_gate_interpolation, transition_gate_state,
};
pub use tables::{
    BACK_TILE_COORD_LIST, BACK_TILE_TEXTURE_BASE, TILE_COORD_LIST, TILE_TEXTURE_BASE, attach_enable_flags,
    classify_tile_type, default_checksum_matrix, dungeon_zone_for_pos, get_tile_coord,
};
pub use trn_codec::{ChecksumMatrix, FileTileInfo, ParsedTrnChunk, TrnError, parse_trn_bytes};
pub use weather_soa::{
    ATTR_MAP_BYTES, ATTR_MAP_DIM, ATTR_ROOF_MASK, RAIN_PARTICLE_COUNT, RainSoA, RainSplashSpawn, RainStepParams,
    SEA_OUTSIDE_HEIGHT, SEA_PI_F32, SNOW_PARTICLE_COUNT, SeaVertexAoS, SnowSoA, SnowStepParams, compute_rain_splash_y,
    compute_snow_diffuse, init_sea_grid_indices, init_sea_grid_vertices, is_fog_sea_zone, is_roof_blocked,
    sea_wave_height_at, step_sea_vertices_scalar, step_sea_vertices_soa,
};
