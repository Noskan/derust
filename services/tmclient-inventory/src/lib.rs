//! # `tmclient-inventory` — Safe Rust Inventory Grid, Tooltip & Trade Engine
//!
//! Replaces legacy C++17 `client/src/ui/SGrid.cpp`, `SGrid_Tooltip.cpp`, `SGrid_Trade.cpp`,
//! and `SGrid_Input.cpp` (`5,383` LOC) with a `100%` Safe Rust (`#![forbid(unsafe_code)]`),
//! zero-heap-allocation hot-path architecture while leaving Direct3D 9 UI draw submission
//! (`SGridControl::FrameMove2`) in the C++ Humble View layer.
//!
//! ## Modules & Latent Bug Fixes
//! - **[`grid_bits`]**: Both Stage 2 scalar (`[u8; 64]`) and Stage 3/4 `u64` bitboard 2D cell
//!   occupancy (`GridBitboard64`, `InventoryGrid`), `check_type`, `check_pos`, and safe
//!   `ITEM_GRID_XY` clamping (fixing `AddItemInEmpty` ignoring `m_pbFilled` and unclamped
//!   `g_pItemGridXY[nGridIndex]` reads).
//! - **[`item_visual`]**: Safe `SGridControlItem` visual metadata resolver (`resolve_grid_item_visual`),
//!   eliminating out-of-bounds `g_pItemList[6500..11600]` reads on virtual `MixHelp`/mission items.
//! - **[`cp1252_fmt`]**: Stack-inline CP1252 text buffers (`InlineText`) and zero-UB `c_snprintf`
//!   formatter over `strdef.bin` (`MessageTableView`), avoiding `char[128]` `sprintf` overflows.
//! - **[`tooltip_special`]** & **[`tooltip`]**: Stateful 14-line `TooltipPanel` engine covering
//!   equipment stats, SoA option color grading, `+9`/`+10+` bonuses, `MixHelp`, `ItemHelp`,
//!   capsules (`3443`), sealed items (`3444`), skills (fixing UB `&Dex + l` pointer arithmetic),
//!   mounts, Nightmare timers, and shop/sell/autosell pricing (fixing `g_pSuccessRate[10]` OOB).
//! - **[`volatile_rules`]**: Drag-over volatile highlight state machine (`evaluate_pickup_hover`),
//!   volatile `MSG_UseItem` drop eligibility, `check_item_right_click`, quickslot/split checks,
//!   and 3-slot `CombineItem4` validator (fixing the `FindControl(6436)` slot-indexing bug).
//! - **[`trade_packets`]**: Wire-exact packet encoders and trade/input planners (`BuyItem`,
//!   `SellItem`, `SwapItem`, `automove`, `SetShortSkill`, and Ctrl+Right-Click equip/unequip
//!   fixing the `if (j == 3)` page-3 unequip abort and negative `-6` slot bug).

#![forbid(unsafe_code)]

pub mod cp1252_fmt;
pub mod grid_bits;
pub mod grid_types;
pub mod item_visual;
pub mod tooltip;
pub mod tooltip_equip;
pub mod tooltip_skill;
pub mod tooltip_special;
pub mod tooltip_tail;
pub mod trade_packets;
pub mod volatile_rules;
pub mod wire_packets;
