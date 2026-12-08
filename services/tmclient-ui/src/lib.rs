//! `#![forbid(unsafe_code)]` Safe Rust UI, HUD, Chat, Coin/AutoTrade, MsgBox, and unified
//! Combat Control (`C.C`) + Visual Options engine for the WYD 7662 client (**Wave 6 / Frente 2**).
//!
//! # Architecture Overview
//!
//! Decomposes the 8,163-line legacy C++17 UI monolith (`SControl_Text.cpp`, `SControl_List.cpp`,
//! `TMFieldScene_HUD.cpp`, `TMFieldScene_Controls.cpp`, `TMFieldScene_MsgBox.cpp`, and
//! `TMFieldScene_UI.cpp`) into 100% memory-safe, deterministic modules (`<= 400` LOC per file):
//!
//! - [`text_format`] & [`listbox_model`]: Zero-allocation stack text/comma/color formatting and
//!   bounded FIFO scrollable list model.
//! - [`exp_tables`], [`camera_preset`], [`hud_score`], & [`hud_batch_soa`]: Safe 64-bit EXP
//!   progress, camera presets, character score/mastery caps, and 64-byte-aligned `HudAffectSoA`.
//! - [`wire_packets`]: Compiler-verified little-endian encoders for all UI/Chat/Trade packets.
//! - [`chat_router`] & [`chat_slash`]: 4-slot flood guard, 5-entry history/whisper rings, and
//!   slash/channel command parser.
//! - [`input_coin`]: Modal coin/cargo/trade/AutoTrade/split validation (`0..=i32::MAX`).
//! - [`cc_macro`]: Unified `C.C` Combat Control & Visual Options state machine shared 1:1 between
//!   classic HUD buttons and the Dear ImGui `[F5]` QoL Hub.
//! - [`controls_dispatch`], [`player_menu`], & [`msgbox_dispatch`]: Field control, player context
//!   menu, and modal confirmation reducers.
//!
//! # Examples
//!
//! ```
//! use tmclient_ui::cc_macro::CcMacroState;
//! use tmclient_ui::text_format::{CommaMode, STextState};
//!
//! let mut gold = STextState { comma_mode: CommaMode::Plain, ..STextState::default() };
//! gold.set_text(Some(b"   987654321"), 0);
//! assert_eq!(gold.text(), b"   987,654,321");
//!
//! let mut cc = CcMacroState::default();
//! cc.set_position_mode(1, Some((2100, 2100)), false);
//! assert_eq!((cc.position_mode, cc.anchor_x, cc.anchor_y), (1, 2100, 2100));
//! ```

#![forbid(unsafe_code)]

pub mod camera_batch_soa;
pub mod camera_preset;
pub mod cc_macro;
pub mod chat_router;
pub mod chat_slash;
pub mod controls_dispatch;
pub mod exp_tables;
pub mod field_input_router;
pub mod hud_batch_soa;
pub mod hud_score;
pub mod input_coin;
pub mod key_tracker;
pub mod listbox_model;
pub mod msgbox_dispatch;
pub mod panel_coordinator;
pub mod player_menu;
pub mod text_format;
pub mod ui_types;
pub mod wire_packets;
pub mod workload;
pub mod workload_chat;
pub mod workload_coin;
pub mod workload_ctrl_msg;
pub mod workload_hud;
pub mod workload_text_list;
pub mod workload_wave11;
