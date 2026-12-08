//! `#![forbid(unsafe_code)]` Safe Rust Struct-of-Arrays (SoA) sword-swing ribbon trails,
//! camera/ground/beam/screen billboard steppers, effect-mesh & particle-emitter kernels, and
//! visual skill kinematics for the WYD DirectX 9 client (**Wave 10 / Frente C & Wave 13 / Frente 3**).
//!
//! ## Architecture Overview
//!
//! `tmclient-vfx` isolates deterministic frame-stepped VFX math, spline geometry generation,
//! and saturating ARGB color packing behind a *Humble VFX Renderer* boundary while Direct3D9
//! COM render states, vertex buffer locks, and audio hooks remain in C++17:
//!
//! - [`d3d_math`]: Direct3D9 row-major `4x4` matrix, Shepperd quaternion, Slerp, Catmull-Rom,
//!   and `24`-byte `FVF-322` (`RDLVERTEX`) primitives.
//! - [`sw_swing_soa`]: Pure SoA weapon base/tip bone history ring (`48` frames), spline &
//!   quaternion-Slerp triangle-strip builders, and refine/element/sanc color tinting.
//! - [`billboard_soa`] & [`billboard_trajectory`]: Single and SoA batch steppers for
//!   camera-facing billboards (`TMEffectBillBoard.cpp`) with saturating `0..=255` ARGB clamping.
//! - [`effect_mesh_soa`]: Pure transform/scale/UV/color/alpha & charge-diffuse (`dwA | dwR | dwG | dwB`
//!   alpha-preserving!) kinematics for `TMEffect`, `TMEffectMesh`, `TMEffectMeshRotate`,
//!   `TMEffectSkinMesh`, `TMEffectCharge`, `TMEffectStart`, and `TMEffectLevelUp` (**Wave 13**).
//! - [`particle_emitters_soa`]: Deterministic SoA particle/spark/dust/fire/firework/gold velocity,
//!   gravity, radial burst, and ARGB fade kernels plus `TMEffectBillBoard2..4` (**Wave 13**).
//! - [`skill_kinematics`], [`skills_melee_magic`], & [`skills_aoe_buffs`]: All 24 visual skills
//!   (Wave 10 `TMSkillMagicArrow`/`TMSkillMeteorStorm` + Wave 13 remaining 22 skills) with safe
//!   `0..=4` / `0..=2` lightmap & child-spawn bounds guards.
//! - [`workload`]: Deterministic 100-seed `SplitMix64` + `FNV-1a` A/B parity and PGO workload.
//!
//! # Examples
//!
//! ```
//! use tmclient_vfx::billboard_soa::{clamp_u8_from_f32, pack_argb_f32};
//! use tmclient_vfx::effect_mesh_soa::{ChargeStepInput, step_effect_charge};
//! use tmclient_vfx::skills_melee_magic::resolve_magic_shield_spawn_pos;
//!
//! assert_eq!(clamp_u8_from_f32(-0.001), 0);
//! assert_eq!(pack_argb_f32(300.0, 128.0, 64.0, -5.0), 0xFF80_4000);
//! assert_eq!(resolve_magic_shield_spawn_pos(1, [10.0, 25.0], 2.0), [10.0, 2.0, 25.0]);
//! let chg = step_effect_charge(&ChargeStepInput {
//!     server_time: 1500, start_time: 1000, life_time: 1000, rgba: [180, 90, 45, 20],
//!     ..ChargeStepInput::default()
//! });
//! assert_eq!((chg.diffuse >> 24) & 0xFF, 180);
//! ```
//!
//! ## Wave 13 Latent C++ Bug Guards
//!
//! - **`TMSkillMagicShield` Spawn Z (`TMSkillMagicShield.cpp:18-19`)**:
//!   [`skills_melee_magic::resolve_magic_shield_spawn_pos`] reads `owner_xy[1]` rather than the
//!   self-referential zero-initialized `this->m_vecPosition.y`.
//! - **`TMSkillDoubleSwing` & `TMSkillExplosion2` Null-Child Bounds (`0..=4` / `0..=2`)**:
//!   [`skills_melee_magic::resolve_double_swing_config`] and
//!   [`skills_aoe_buffs::resolve_explosion2_fire_spec`] emit explicit `has_lightmap` / `valid`
//!   flags so out-of-range levels never dereference `nullptr` lightmaps or child effects.
//! - **`TMEffectCharge` Alpha Channel (`TMEffectCharge.cpp:164-185`)**:
//!   [`effect_mesh_soa::step_effect_charge`] packs `dwA | dwR | dwG | dwB` instead of dropping
//!   the scaled `dwA` byte.
//!
//! ```
//! use tmclient_vfx::skills_aoe_buffs::resolve_explosion2_fire_spec;
//! use tmclient_vfx::skills_melee_magic::resolve_double_swing_config;
//!
//! assert_eq!(resolve_double_swing_config([0.0; 3], [5.0; 3], 99).has_lightmap, 0);
//! assert_eq!(resolve_explosion2_fire_spec(-3, 0x1122).valid, 0);
//! ```

#![forbid(unsafe_code)]

pub mod billboard_batch_soa;
pub mod billboard_ext_soa;
pub mod billboard_soa;
pub mod billboard_trajectory;
pub mod d3d_math;
pub mod effect_charge_start;
pub mod effect_mesh_batch_soa;
pub mod effect_mesh_soa;
pub mod effect_skin_soa;
pub mod particle_batch_soa;
pub mod particle_emitters_soa;
pub mod skill_batch_soa;
pub mod skill_kinematics;
pub mod skill_meteor;
pub mod skills_aoe_buffs;
pub mod skills_melee_magic;
pub mod skills_portal_auras;
pub mod skills_projectiles_beams;
pub mod skills_wave13_batch_soa;
pub mod sw_swing_soa;
pub mod sw_swing_trail;
pub mod workload;
pub(crate) mod workload_kernels;
pub(crate) mod workload_wave13_kernels;
pub(crate) mod workload_wave13_skills;
