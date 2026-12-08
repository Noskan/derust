//! # `tmclient-common` — Safe Rust WYD Client Game Rules & Asset Engine
//!
//! Deterministic, zero-`unsafe` (`#![forbid(unsafe_code)]`) implementation of the
//! shared game mechanics, binary/text codecs, combat formulas, pathfinding, raycasting,
//! and Struct-of-Arrays (SoA) item evaluation engine previously implemented in C++
//! across `client/src/common/{Basedef,BaseCombat,BaseWorld,BaseItem}.cpp`.
//!
//! ## Architecture Overview
//!
//! - [`effects`] & [`types`]: Strongly typed POD representations of WYD items, scores,
//!   mobs, spells, equipment requirements, and heightmap windows.
//! - [`tables`]: Compile-time constant tables for distance metrics, mount bonuses,
//!   tooltip parameter ordering, `4x2` item grids, `6x6` ground masks, and guild zones.
//! - [`checksum`] & [`codecs`]: Asset checksum kernels (`BASE_GetSum`, `BASE_GetSum2`)
//!   accelerated with `7x256` and `9x256` compile-time LUTs, plus binary/text decoders.
//! - [`strings`]: Identifier validation, CP1252-safe chat line wrapping, and curse filtering.
//! - [`item_sanc`], [`item_ability`], [`item_soa`], [`item_color`], [`item_grid`], [`item_equip`]:
//!   Refinement (`sanc`) decoding, AoS and `u128`-bitmask SoA item ability engines,
//!   tooltip rarity colors, `14x9` cargo grid placement, and equipment validation.
//! - [`combat`]: Movement speed, skill validation, mana cost, PvP/PvE skill damage,
//!   dual-wield mob ability aggregation, and deterministic `g_pHitRate` double-criticals.
//! - [`world`], [`route`], [`raycast`]: Terrain attribute masks, 8-way height-checked
//!   routing, and Bresenham/DDA heightmap raycasting.
//!
//! ## Quick Example
//!
//! ```
//! use tmclient_common::checksum::{get_sum, get_sum2};
//! use tmclient_common::effects::EF_SANC;
//! use tmclient_common::item_sanc::get_item_sanc;
//! use tmclient_common::types::{BonusEffect, Item};
//!
//! let data = b"abc";
//! assert_eq!(get_sum(data), 599);
//! assert_eq!(get_sum2(data), 441);
//!
//! let mut blade = Item::empty();
//! blade.index = 1001;
//! blade.effects[0] = BonusEffect { effect: EF_SANC as u8, value: 234 };
//! assert_eq!(get_item_sanc(&blade), 11);
//! ```

#![forbid(unsafe_code)]

pub mod app_config;
pub mod assets;
pub mod basedef_help;
pub mod basedef_loaders;
pub mod checksum;
pub mod codecs;
pub mod combat;
pub mod combat_mob;
pub mod effects;
pub mod item_ability;
pub mod item_color;
pub mod item_equip;
pub mod item_grid;
pub mod item_rules;
pub mod item_sanc;
pub mod item_soa;
pub mod raw_view;
pub mod raycast;
pub mod route;
pub mod strings;
pub mod tables;
pub mod types;
pub mod workload;
pub mod world;
