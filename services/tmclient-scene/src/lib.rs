//! # `tmclient-scene` — Safe Rust WYD Client Scene, Packet & Entity State Engine
//!
//! Deterministic, zero-`unsafe` (`#![forbid(unsafe_code)]`) implementation of **Wave 5
//! (`Frente 1`)** of the `TMProject` client migration:
//!
//! - [`item_look_soa`]: Cache-aligned `SceneItemLookSoA` projection of `g_pItemList[6500]`
//!   (`910 KB` AoS -> `~84 KB` L1/L2-resident columns), plus bounds-checked `MOUNT_HP_TABLE`
//!   (`28` entries) and `AFFECT_SKILL_TYPE` (`122` entries) lookup tables.
//! - [`human_mount`], [`human_look`], [`human_look_wire`]: Pure equipment, mount, refinement
//!   (`SancInfo`), dye/ten-color (`ColorInfo`), mantle (`SetMantua`), and boss `m_cDamageRate`
//!   resolvers replacing `TMHuman::SetPacketMOBItem`, `SetPacketEquipItem`, `SetColorItem`,
//!   and `SetMountCostume`.
//! - [`human_affects`]: Status affect bitmask engine (`CheckAffect`, `OnPacketUpdateAffect`),
//!   `u128` active-skill bitmask for `O(1)` auto-buff queries, HUD timer formatter
//!   (`GetTimeString`), and expiring-icon blink cadence.
//! - [`human_route`] & [`human_move`]: Bounds-checked numpad waypoint expander
//!   (`GenerateRouteTable`), terrain line-of-sight shortcut (`StraightRouteTable`), remote
//!   prefix splicer (`ChangeRouteBuffer`), and `OnPacketMove` state reducer.
//! - [`pkt_wire`] & [`pkt_items`]: Validated Server-to-Client (`S->C`) wire decoders and
//!   reducers for `MSG_Attack*`, `MSG_CreateMob*`, `MSG_Action`, `MSG_SwapItem`,
//!   `MSG_CNFDropItem`, `MSG_CNFGetItem`, `MSG_SendItem`, `MSG_ShopList`, and `MSG_Sell`.
//! - [`attack_impact`]: Direct & AoE damage/heal HP/MP/`BigHp` transition reducers,
//!   post-attack `ReqHP`/`ReqMP` clamping, punch delay LUT, and `CNFMobKill` memo planner.
//! - [`auto_hunt_soa`] & [`mauto_attack`]: Cache-aligned `VisibleArenaSoA` driving
//!   `TMFieldScene::GameAuto` and `TMHuman::MAutoAttack` across all 3 Combat Control (`C.C`)
//!   position modes.
//!
//! ## Quick Example
//!
//! ```
//! use tmclient_scene::human_look::resolve_damage_rate;
//! use tmclient_scene::item_look_soa::{affect_skill_type_at, mount_max_hp_at};
//!
//! assert_eq!(resolve_damage_rate(786, 0, 0, 0, false), 2);
//! assert_eq!(mount_max_hp_at(20, false), 15_000);
//! assert_eq!(mount_max_hp_at(999, false), 0);
//! assert_eq!(affect_skill_type_at(16), 71);
//! assert_eq!(affect_skill_type_at(250), 0);
//! ```

#![forbid(unsafe_code)]

pub mod attack_impact;
pub mod auto_hunt_soa;
pub mod game_auto_loop;
pub mod human_affects;
pub mod human_get_route;
pub mod human_look;
pub mod human_look_wire;
pub mod human_mount;
pub mod human_move;
pub mod human_route;
pub mod item_look_soa;
pub mod mauto_attack;
pub mod pkt_items;
pub mod pkt_wire;
pub mod select_char_fsm;
pub mod select_server_fsm;
pub mod workload;
pub mod workload_combat;
pub mod workload_look;
pub mod workload_route_atk;
pub mod workload_wave11;
