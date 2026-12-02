//! High-level TMSrv simulation systems ported cleanly in Safe Rust.

pub mod affect;
mod affect_aura;
pub mod affect_tick;
pub mod castle_zakum;
pub mod item_bonus;
pub mod item_combine;
pub mod item_spawn;
pub mod item_spawn_soa;
pub mod mob_ai;
pub mod mob_combat;
mod mob_combat_damage;
pub mod mob_killed;
pub mod mob_killed_drops;
mod mob_killed_events;
pub mod mob_killed_exp;
mod mob_killed_pista;
pub mod mob_killed_pvp;
pub mod mob_killed_state;
pub mod mount;
pub mod sim_soa;
pub mod spawn;
pub mod spawn_combat;
pub mod spawn_context;
pub mod spawn_generate;
pub mod spawn_soa;
pub mod spawn_summon;
pub mod war_tower;
