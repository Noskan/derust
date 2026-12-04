//! Simulation, spawn, AI, combat, and castle deferred action handlers.

use tmsrv_core::dispatch::DispatchWorld;
use tmsrv_core::systems::affect::regen_mob;
use tmsrv_core::systems::affect_tick::process_affect;
use tmsrv_core::systems::castle_zakum::{castle_process_min_timer, castle_process_sec_timer};
use tmsrv_core::systems::mob_ai::process_npc_movement_tick;
use tmsrv_core::systems::mob_combat::process_mob_combat_tick;
use tmsrv_core::systems::mob_killed::mob_killed;
use tmsrv_core::systems::sim_soa::SimContext;
use tmsrv_core::systems::spawn::{create_mob, delete_mob};
use tmsrv_core::systems::spawn_combat::{mob_attack, set_battle};
use tmsrv_core::systems::spawn_generate::generate_mob;
use tmsrv_core::systems::spawn_summon::generate_summon;
use tmsrv_core::systems::war_tower::{WarTowerTime, war_tower_guild_process};
use tmsrv_core::tables::{MAX_USER, MSG_ATTACK_OPCODE};

use super::TmWorld;
use crate::sink::{DeferredAction, LiveSink};

macro_rules! with_sim_ctx {
    ($world:ident, |$sim:ident| $body:expr) => {{
        let empty_tax = [(0, 0, 0); 5];
        let pista4_leaders = [
            $world.pista[4].party[0].leader_id as i32,
            $world.pista[4].party[1].leader_id as i32,
            $world.pista[4].party[2].leader_id as i32,
        ];
        let mut g4_guild = $world.world_state.guild_zones[4].charge_guild;
        let mut g4_clan = $world.world_state.guild_zones[4].charge_clan;
        let mut pista6_cnt = $world.pista6_mob_count;
        let res = {
            let mut dw = DispatchWorld {
                mobs: &mut $world.mobs,
                users: &mut $world.users,
                ground_items: &mut $world.ground_items,
                mob_grid: &mut $world.mob_grid,
                item_grid: &mut $world.item_grid,
                heights: &$world.heights,
                soa: None,
                item_list: &$world.item_list,
                lang: &$world.lang,
                guild_names: &mut $world.guild_names,
                rejects: &mut $world.rejects,
                guild_zones_tax_charge: &empty_tax,
                charged_guild_list: &$world.session.charged_guild_list,
                guild_war: &$world.guild_war,
                guild_ally: &$world.guild_ally,
                pista4_leaders,
                summon_max_hp: &$world.summon_max_hp,
                npc_gen_resists: &$world.npc_gen_resists,
                current_time: $world.world_state.current_time,
                now_secs: $world.world_state.now_secs,
                server_index: $world.world_state.server_index,
                server_group: $world.world_state.server_group,
                br_state: $world.world_state.br_state,
                rvr_state: $world.world_state.rvr_state,
                castle_state: $world.world_state.castle_state,
                g_torre_state: $world.war_tower.gtorre_state,
                current_weather: $world.session.current_weather,
                newbie_event_server: $world.world_state.newbie_event_server,
            };
            let mut sim = SimContext {
                world: &mut dw,
                spells: &$world.spells,
                attr: &$world.attr,
                npc_gen: &$world.sec_timer.npc_gen,
                valid_guild: $world.world_state.valid_guild,
                guild_zone4_charge_guild: &mut g4_guild,
                guild_zone4_charge_clan: &mut g4_clan,
                pista6_mob_count: &mut pista6_cnt,
                mob_pos_soa: None,
                sim_soa: None,
                rng: &mut $world.rng,
            };
            let $sim = &mut sim;
            $body
        };
        $world.world_state.guild_zones[4].charge_guild = g4_guild;
        $world.world_state.guild_zones[4].charge_clan = g4_clan;
        $world.pista6_mob_count = pista6_cnt;
        res
    }};
}

/// Executes simulation-focused [`DeferredAction`] entries emitted by timers, AI, and combat.
pub fn handle_sim_action(world: &mut TmWorld, sink: &mut LiveSink, act: DeferredAction) {
    match act {
        DeferredAction::DeleteMob { mob, reason } => {
            if mob > 0
                && mob < MAX_USER
                && reason == 2
                && world.users[mob].mode == tmsrv_core::tables::db_message_tables::USER_SELCHAR
                && world.last_play_pos[mob] != (0, 0)
            {
                let (home_x, home_y) = (world.mobs[mob].target_x, world.mobs[mob].target_y);
                world.mobs[mob].target_x = world.last_play_pos[mob].0;
                world.mobs[mob].target_y = world.last_play_pos[mob].1;
                world.with_spawn_ctx(|c| delete_mob(c, sink, mob, reason));
                world.mobs[mob].target_x = home_x;
                world.mobs[mob].target_y = home_y;
                world.last_play_pos[mob] = (0, 0);
            } else {
                world.with_spawn_ctx(|c| delete_mob(c, sink, mob, reason));
            }
        }
        DeferredAction::GenerateMob { gen_idx, x, y } => {
            if gen_idx >= 0 {
                world.with_spawn_ctx(|c| generate_mob(c, sink, gen_idx as usize, x, y));
            }
        }
        DeferredAction::CreateMob { name, x, y, dir, kind } => {
            let _ = world.with_spawn_ctx(|c| create_mob(c, sink, &name, x, y, &dir, kind));
        }
        DeferredAction::GenerateSummon {
            conn,
            summon_id,
            mut item,
            num,
        } => {
            world.with_spawn_ctx(|c| {
                let _ = generate_summon(c, sink, conn, summon_id, item.as_mut(), num);
            });
        }
        DeferredAction::AttackGenerateSummon { conn, face, max_num } => {
            let _ = (max_num,);
            world.with_spawn_ctx(|c| {
                let _ = generate_summon(c, sink, conn, face, None, 1);
            });
        }
        DeferredAction::MobKilled {
            target,
            killer,
            pos_x,
            pos_y,
        } => {
            world.with_mob_killed_ctx(|c| mob_killed(c, sink, target, killer, pos_x, pos_y));
        }
        DeferredAction::SetBattle { mob, target } => world.with_spawn_ctx(|c| set_battle(c, sink, mob, target)),
        DeferredAction::MobAttack { attacker, mut msg } => {
            world.with_spawn_ctx(|c| mob_attack(c, sink, attacker, &mut msg, MSG_ATTACK_OPCODE));
        }
        DeferredAction::NpcMovementTick { initial } => {
            with_sim_ctx!(world, |s| process_npc_movement_tick(s, sink, initial.max(0) as usize));
        }
        DeferredAction::MobCombatTick { sec4, sec16 } => {
            with_sim_ctx!(world, |s| {
                process_mob_combat_tick(s, sink, sec4.max(0) as usize, sec16.max(0) as usize);
            });
        }
        DeferredAction::RegenMob { conn } => with_sim_ctx!(world, |s| regen_mob(s, sink, conn)),
        DeferredAction::ProcessAffect { conn } => with_sim_ctx!(world, |s| {
            let _ = process_affect(s, sink, conn);
        }),
        DeferredAction::CastleZakumSecTimer => world.with_spawn_ctx(|c| castle_process_sec_timer(c, sink)),
        DeferredAction::CastleZakumMinTimer => world.with_spawn_ctx(|c| castle_process_min_timer(c, sink)),
        DeferredAction::WarTowerGuildProcess { time } => {
            let wt_time = WarTowerTime {
                wday: time.wday,
                hour: time.hour,
                min: time.min,
            };
            world.with_spawn_ctx(|c| war_tower_guild_process(c, sink, wt_time));
        }
        _ => {}
    }
}
