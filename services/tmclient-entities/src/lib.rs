//! `#![forbid(unsafe_code)]` Safe Rust entity animation resolver, `AniSound4.txt`
//! table parser and frame-trigger sound engine, and Struct-of-Arrays projectile
//! ballistics for the WYD 7662 / Global DirectX 9 client (**Wave 9 / Frente B**).
//!
//! ## Architecture & Latent Bug Fixes
//!
//! `tmclient-entities` isolates pure character, mount, monster, and projectile
//! kinematics from Direct3D9 (`TMSkinMesh`, `TMMesh`, `CSoundManager`) behind a
//! strict *Humble Entity* boundary:
//!
//! - [`motion_fsm`]: Pure `TMHuman::SetRace` and `TMHuman::SetAnimation` state
//!   machine fixing the fatal `*(int*)eMotion += 3` null-page pointer dereference
//!   crash (`TMHuman_Animation.cpp:107-108`) on `SkinMeshType == 31` attacks, the
//!   negative-float-to-`u32` UB / zero-FPS divide-by-zero in dynamic walk/run
//!   speed scaling, and `g_MobAniTableEx[4][2]` out-of-bounds class indexing.
//! - [`anisound_table`]: Bounds-checked `AniSound4.txt` parser replacing unbounded
//!   `fscanf("%s")` stack buffers and unclamped `nObjType` writes, paired with
//!   frame-offset sound trigger resolution (`TMHuman::AnimationFrame`).
//! - [`projectile_soa`]: Deterministic linear, wave, parabolic-arc, homing, and
//!   triple-spiral trajectory steppers (`TMArrow::FrameMove`) with contiguous
//!   Struct-of-Arrays batch stepping ([`projectile_soa::ProjectileBatchSoA`]) and
//!   safe `Type 151` color cycling (fixing negative `(nLevel % 3) - 1` OOB reads).
//! - [`workload`]: 100-seed `SplitMix64` + `Fnv1a64` A/B parity and PGO benchmark
//!   corpus comparing scalar AoS against zero-allocation SoA execution.
//!
//! # Examples
//!
//! ```
//! use tmclient_entities::motion_fsm::{
//!     MOTION_ATTACK01, MOTION_ATTACK04, MotionRemapInput, compute_dynamic_walk_fps,
//!     compute_race_scale, resolve_motion_remap,
//! };
//!
//! // Fixes *(int*)eMotion += 3 null-page crash on SkinMeshType 31 attacks (4..=6 -> 7..=9):
//! let mut req = MotionRemapInput::default();
//! req.skin_mesh_type = 31;
//! req.requested_motion = MOTION_ATTACK01;
//! req.scale = 1.0;
//! let out = resolve_motion_remap(&req).unwrap();
//! assert_eq!(out.resolved_motion, MOTION_ATTACK04);
//!
//! assert_eq!(compute_dynamic_walk_fps(10.0, 1.5), 18);
//! assert!((compute_race_scale(25, 1.0, 100) - 1.3).abs() < 1e-6);
//! ```

#![forbid(unsafe_code)]

pub mod anisound_table;
pub mod anisound_triggers;
pub mod motion_fsm;
pub mod motion_post;
pub mod projectile_batch;
pub mod projectile_soa;
pub mod workload;
pub mod workload_prng;
