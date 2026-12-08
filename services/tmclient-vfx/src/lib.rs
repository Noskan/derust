//! `#![forbid(unsafe_code)]` Safe Rust Struct-of-Arrays (SoA) sword-swing ribbon trails,
//! camera-facing billboard steppers, and visual skill kinematics for the WYD DirectX 9
//! client (**Wave 10 / Frente C**).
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
//!   quaternion-Slerp triangle-strip builders, and refine/element/sanc color tinting (fixing
//!   the `m_cMixEffect == 144` stack over-read in `TMEffectSWSwing.cpp:762`).
//! - [`billboard_soa`] & [`billboard_trajectory`]: Single and SoA batch steppers for
//!   camera-facing billboards (`TMEffectBillBoard.cpp`) with saturating `0..=255` ARGB
//!   clamping eliminating negative-float UB and channel-wrap flicker.
//! - [`skill_kinematics`] & [`skill_meteor`]: Homing magic-arrow, parabolic/spiral meteor,
//!   texture-frame phase timers, and staggered multi-meteor volley schedules.
//! - [`workload`]: Deterministic 100-seed `SplitMix64` + `FNV-1a` A/B parity and PGO workload.
//!
//! # Examples
//!
//! ```
//! use tmclient_vfx::billboard_soa::{clamp_u8_from_f32, pack_argb_f32};
//! use tmclient_vfx::sw_swing_soa::{Fvf322Vertex, SW_SWING_VERTEX_COUNT, init_sw_swing_strip_vertices};
//!
//! let mut strip = [Fvf322Vertex::default(); SW_SWING_VERTEX_COUNT];
//! init_sw_swing_strip_vertices(&mut strip);
//! assert_eq!(core::mem::size_of::<Fvf322Vertex>(), 24);
//! assert!((strip[0].tu - 1.0).abs() < 1e-6);
//! assert_eq!(clamp_u8_from_f32(-0.001), 0);
//! assert_eq!(pack_argb_f32(300.0, 128.0, 64.0, -5.0), 0xFF80_4000);
//! ```

#![forbid(unsafe_code)]

pub mod billboard_batch_soa;
pub mod billboard_soa;
pub mod billboard_trajectory;
pub mod d3d_math;
pub mod skill_batch_soa;
pub mod skill_kinematics;
pub mod skill_meteor;
pub mod sw_swing_soa;
pub mod sw_swing_trail;
pub mod workload;
pub(crate) mod workload_kernels;
