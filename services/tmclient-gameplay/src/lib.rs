//! # `tmclient-gameplay` — Safe Rust WYD Client Crafting & QoL Engine
//!
//! Deterministic, zero-`unsafe` (`#![forbid(unsafe_code)]`) implementation of the
//! client item composition/crafting state machine (`CItemMix` from
//! `client/src/gameplay/MrItemMix.cpp`) and the Quality-of-Life domain, search,
//! teleport eligibility, loot-filter preset, and configuration engine (`QolHub`
//! from `client/src/ui/QolHub.cpp`).
//!
//! ## Architecture Overview
//!
//! - [`mix_types`] & [`mix_soa`]: POD types for `Mixlist.bin` plus `~6.4 KB` L1D-resident
//!   [`mix_soa::MixTableSoA`] (shrinking `532.8 KB` of legacy AoS padding by `83x`).
//! - [`mix_predicates`], [`mix_session`], [`mix_recipe`], [`mix_inventory`], [`mix_click`],
//!   [`mix_combine`]: Complete Humble-View [`mix_session::MixSession`] crafting state machine.
//! - [`qol_catalog`], [`qol_format`], [`qol_packets`], [`qol_engine`]: 28-destination catalog
//!   with 64-bit ASCII bloom search, cooldown/level/evolution validation, config codecs, and
//!   16-byte / 28-byte packet encoders.
//!
//! ## Quick Example
//!
//! ```
//! use tmclient_gameplay::qol_engine::{PlayerSnapshot, QolEngine};
//! use tmclient_gameplay::qol_format::format_uint_with_dots;
//!
//! assert_eq!(format_uint_with_dots(1_250_000), "1.250.000");
//!
//! let qol = QolEngine::new();
//! let player = PlayerSnapshot { char_id: 42, hp: 1500, raw_level: 199, equip0_index: 1 };
//! let check = qol.can_teleport_to_id(1, &player, 10_000);
//! assert!(check.allowed);
//! assert_eq!(check.reason, "Pronto para teleportar");
//! ```

#![forbid(unsafe_code)]

pub mod mission_combine;
pub mod mix_click;
pub mod mix_combine;
pub mod mix_inventory;
pub mod mix_predicates;
pub mod mix_raw;
pub mod mix_raw_combine;
pub mod mix_recipe;
pub mod mix_session;
pub mod mix_soa;
pub mod mix_types;
pub mod qol_catalog;
pub mod qol_destinations;
pub mod qol_engine;
pub mod qol_format;
pub mod qol_packets;
pub mod workload;
pub mod workload_assets;
pub mod workload_qol;
pub mod workload_wave11;
