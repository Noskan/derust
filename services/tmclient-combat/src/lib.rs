//! # `tmclient-combat` — Safe Rust Tactical Combat & AutoSkill Engine
//!
//! Replaces legacy C++17 `client/src/scene/TMFieldScene_AutoSkill.cpp` (`1,177` LOC)
//! and `TMFieldScene_Combat.cpp` (`2,747` LOC) with a `100%` Safe Rust
//! (`#![forbid(unsafe_code)]`) data-oriented combat engine.
//!
//! ## Modules & Architectural Upgrades
//! - **[`packets`]**: Wire-exact binary encoders for `MSG_Attack` (`168B`, `0x367`),
//!   `MSG_AttackTwo` (`80B`, `0x39E`), `MSG_AttackOne` (`72B`, `0x39D`), `MSG_Action`
//!   (`52B`, `0x366`/`0x368`/`0x36C`), and `MSG_MOVESTOP` (`36B`, `0x2CB`).
//! - **[`arena_soa`]**: Contiguous Struct-of-Arrays combat arena (`CombatArenaSoA`)
//!   replacing pointer-chasing `TreeNode::m_pNextLink` traversals with dense parallel
//!   arrays (`ids`, `pos_x`, `pos_y`, `tile_x`, `tile_y`, `guilds`, `mantuas`, `flags`,
//!   and pre-sampled `attr_pk_town`).
//! - **[`rules`]**: Cooldowns, safe mastery lookup (fixing unclamped `Special[..]` OOB),
//!   dual-wield weapon damage (fixing negative `sIndex` OOB), swing texture colors,
//!   and auto-skill belt rotation (`inc_skill_sel`).
//! - **[`area_targets`]**: `TargetType 5` `atan2f` cone AoE (fixing the legacy `&&` LOS
//!   bug in production), `TargetType 3/4/6` grid AoE, `Skill 29/44` party distance sort,
//!   and `SendAreaAttack` cleave (fixing null `m_pDown` crash and skipped last node).
//! - **[`autoskill_engine`]**, **[`skill_engine`]**, **[`melee_move`]**: Deterministic
//!   `auto_skill_use`, `skill_use`, `mob_attack`, `mob_move`, and `mob_stop` state machines.

#![forbid(unsafe_code)]

pub mod area_grid;
pub mod area_grid_manual;
pub mod area_targets;
pub mod arena_soa;
pub mod autoskill_engine;
pub mod autoskill_self_area;
pub mod melee_move;
pub mod movement;
pub mod packets;
pub mod rules;
pub mod skill_engine;
pub mod skill_self_area;
pub mod workload;
pub mod workload_combat;
pub mod workload_inv;
pub mod workload_world;
