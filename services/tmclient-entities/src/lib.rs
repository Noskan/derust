//! `#![forbid(unsafe_code)]` Safe Rust entity animation resolver, `AniSound4.txt`
//! table parser and frame-trigger sound engine, Struct-of-Arrays projectile
//! ballistics, `+9..+15` & Anct/Legend/GodCos refine auras, `TMHuman` lifecycle,
//! dropped ground items, and ambient fauna SoA (**Waves 9 & 12**).
//!
//! ## Architecture & Latent Bug Fixes
//!
//! - [`motion_fsm`], [`anisound_table`], [`projectile_soa`]: Wave 9 animation FSM,
//!   `AniSound4.txt` parser, and `TMArrow` trajectory steppers.
//! - [`human_auras`]: `+9..+15` & Anct/Legend/ColorEffect/GodCos refine glow resolver,
//!   bone slot `0..11` guards, negative `sEffectIndex` OOB guard, and monster eye/breath
//!   emitters (fixing the unreachable Ice Golem snow emitter in `TMHuman_Effects.cpp`).
//! - [`human_lifecycle`]: Immutable `PICK_SIZE_TABLE[100]`, PK/Chaos name color ramp,
//!   safe `0..47` route-pair clamping (fixing `m_vecRouteBuffer[48]` OOB), and mantua rules.
//! - [`ground_item`]: Strict `< 6500` (`MAX_ITEMLIST`) item bounds guard (fixing
//!   `sIndex <= 6500` off-by-one OOB in `TMItem.cpp`), aura/billboard classifier, and
//!   safe coin label formatter.
//! - [`fauna_soa`]: Exact `TMShade` vertex/index counts (eliminating `24x` `RDLVERTEX`
//!   heap over-allocation & 2D `128x128` mask OOB), `TMButterFly` (`m_fParticleV` init fix),
//!   `TMFish`, `TMLeaf`, `TMFloat`, `TMDrop`, `TMDust`, `TMCannon`, `TMBike`, `TMFlail`,
//!   and zero-allocation [`fauna_batch::FaunaBatchSoA`].
//!
//! # Examples
//!
//! ```
//! use tmclient_entities::fauna_soa::compute_shade_counts;
//! use tmclient_entities::ground_item::is_valid_item_index;
//! use tmclient_entities::human_auras::{RefineAuraInput, resolve_refine_aura};
//!
//! assert_eq!(compute_shade_counts(3), (3, 16, 54));
//! assert!(!is_valid_item_index(6500));
//! let aura = resolve_refine_aura(&RefineAuraInput { sanc_level: 15, ..Default::default() });
//! assert_eq!(aura.effect_tex_index, 456);
//! ```

#![forbid(unsafe_code)]

pub mod anisound_table;
pub mod anisound_triggers;
pub mod fauna_batch;
pub mod fauna_kinematics;
pub mod fauna_soa;
pub mod ground_item;
pub mod ground_item_render;
pub mod human_auras;
pub mod human_emitters;
pub mod human_frame_step;
pub mod human_lifecycle;
pub mod motion_fsm;
pub mod motion_post;
pub mod projectile_batch;
pub mod projectile_soa;
pub mod workload;
pub mod workload_prng;
pub mod workload_wave12;
