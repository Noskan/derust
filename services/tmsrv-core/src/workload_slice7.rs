//! Deterministic `tmsrv-core` Slice 7 benchmark & C++ parity workload (`MobSpawnSystem`, `CWarTower`, `CCastleZakum`).

use dbsrv_core::prng::Fnv1a64;

use crate::dispatch::DispatchWorld;
use crate::packets::MsgAttack;
use crate::packets::send_packets::MsgUpdateItem;
use crate::systems::castle_zakum::{
    castle_check_move, castle_key_drop, castle_mob_killed, castle_open_gate, castle_process_min_timer,
    castle_process_sec_timer,
};
use crate::systems::spawn::{create_mob, delete_generate_mob, get_empty_npc_mob, rebuild_generator};
use crate::systems::spawn_combat::{mob_attack, set_battle};
use crate::systems::spawn_generate::generate_mob;
use crate::systems::spawn_soa::SpawnContext;
use crate::systems::spawn_summon::generate_summon;
use crate::systems::war_tower::{WarTowerTime, war_tower_guild_process, war_tower_mob_killed, war_tower_tower_attack};
use crate::tables::effects::{EF_KEYID, EF_MOUNTSANC};
use crate::tables::spawn_tables::GTORRE;
use crate::tables::{MAX_MOB, MAX_USER, MOB_COMBAT, MOB_EMPTY, MSG_ATTACK_OPCODE, STATE_OPEN};
use crate::workload_slice7_setup::{Slice7Workspace, mk_item, setup_seed_world};
use crate::workload_slice7_sink::BenchSink;

pub use crate::workload_slice7_setup::Slice7GameData;

const FIXED_CURRENT_TIME: u32 = 123_456;
const FIXED_NOW_SECS: i64 = 2_000_000_000;

fn find_gtorre_id(ctx: &SpawnContext<'_, '_>) -> Option<usize> {
    if let Some(sp) = ctx.spawn_soa.as_deref() {
        let mut best: Option<usize> = None;
        for &raw in &sp.active_npcs {
            let i = usize::from(raw);
            if sp.gen_index.get(i).copied() == Some(GTORRE as i32) && best.is_none_or(|b| i < b) {
                best = Some(i);
            }
        }
        best
    } else {
        (MAX_USER..MAX_MOB.min(ctx.world.mobs.len())).find(|&i| ctx.world.mobs[i].generate_index == GTORRE as i32)
    }
}

fn find_atk_npc(ctx: &SpawnContext<'_, '_>) -> Option<usize> {
    if let Some(sp) = ctx.spawn_soa.as_deref() {
        let mut best: Option<usize> = None;
        for &raw in &sp.active_npcs {
            let i = usize::from(raw);
            if sp.gen_index.get(i).copied() == Some(0)
                && ctx.world.mobs[i].mob.current_score.hp > 0
                && best.is_none_or(|b| i < b)
            {
                best = Some(i);
            }
        }
        best
    } else {
        (MAX_USER..MAX_MOB.min(ctx.world.mobs.len())).find(|&i| {
            ctx.world.mobs[i].mode != MOB_EMPTY
                && ctx.world.mobs[i].generate_index == 0
                && ctx.world.mobs[i].mob.current_score.hp > 0
        })
    }
}

fn step_rep(ctx: &mut SpawnContext<'_, '_>, sink: &mut BenchSink<'_>, player_slots: &[usize; 24], rep: usize) {
    generate_mob(ctx, sink, 0, 0, 0);
    generate_mob(ctx, sink, 1, 0, 0);
    generate_mob(ctx, sink, 10, 0, 0);
    generate_mob(ctx, sink, 11, 2610, 1720);

    let _ = create_mob(ctx, sink, b"Ciclope_Forte", 2220, 2060, b"npc", 0);

    let mut sum_item = mk_item(2305, 80, 0, EF_MOUNTSANC, 40, 0, 0);
    let _ = generate_summon(ctx, sink, player_slots[0], 0, Some(&mut sum_item), 1);
    let _ = generate_summon(ctx, sink, player_slots[2], 1, None, 1);

    let ghour = ctx.war_tower.gtorre_hour;
    war_tower_guild_process(
        ctx,
        sink,
        WarTowerTime {
            wday: 2,
            hour: ghour,
            min: 3,
        },
    );
    war_tower_guild_process(
        ctx,
        sink,
        WarTowerTime {
            wday: 2,
            hour: ghour,
            min: 7,
        },
    );
    if let Some(gid) = find_gtorre_id(ctx) {
        let b0 = i32::from(war_tower_tower_attack(ctx, player_slots[0], gid));
        sink.hash.write_i32(b0);
        let b1 = i32::from(war_tower_tower_attack(ctx, player_slots[5], gid));
        sink.hash.write_i32(b1);
        war_tower_mob_killed(ctx, sink, gid, player_slots[0], 2490, 1885);
    }
    war_tower_guild_process(
        ctx,
        sink,
        WarTowerTime {
            wday: 2,
            hour: ghour,
            min: 59,
        },
    );

    let up = MsgUpdateItem {
        state: STATE_OPEN as i16,
        ..MsgUpdateItem::default()
    };
    let _ = castle_open_gate(ctx, sink, player_slots[0], 1, &up);
    let _ = castle_open_gate(ctx, sink, player_slots[1], 2, &up);
    let c0 = i32::from(castle_check_move(ctx, sink, player_slots[6], 2225, 1220));
    sink.hash.write_i32(c0);
    let c1 = i32::from(castle_check_move(ctx, sink, player_slots[0], 2225, 1220));
    sink.hash.write_i32(c1);
    let mut kd = mk_item(773, EF_KEYID, 12, 0, 0, 0, 0);
    let kr = i32::from(castle_key_drop(
        ctx,
        sink,
        MAX_USER,
        player_slots[1],
        2225,
        1220,
        &mut kd,
    ));
    sink.hash.write_i32(kr);
    sink.hash.write_i32(i32::from(kd.effects[0].value));

    let boss_slot = get_empty_npc_mob(ctx);
    if boss_slot >= MAX_USER {
        ctx.world.mobs[boss_slot].mode = MOB_COMBAT;
        ctx.world.mobs[boss_slot].generate_index = 4;
        ctx.sync_mob_slot(boss_slot);
        castle_mob_killed(ctx, sink, boss_slot, player_slots[0], 2230, 1220);
        ctx.world.mobs[boss_slot].mode = MOB_EMPTY;
        ctx.sync_mob_slot(boss_slot);
    }
    castle_process_min_timer(ctx, sink);
    castle_process_min_timer(ctx, sink);
    ctx.sec_counter = 1002;
    ctx.castle_zakum.time = 1;
    castle_process_sec_timer(ctx, sink);
    castle_process_sec_timer(ctx, sink);

    if let Some(atk_npc) = find_atk_npc(ctx) {
        ctx.world.mobs[atk_npc].target_x = ctx.world.mobs[player_slots[0]].target_x + 1;
        ctx.world.mobs[atk_npc].target_y = ctx.world.mobs[player_slots[0]].target_y;
        ctx.world.mobs[atk_npc].mob.clan = 1;
        ctx.sync_mob_slot(atk_npc);
        set_battle(ctx, sink, atk_npc, player_slots[0]);
        let mut sm = MsgAttack {
            skill_index: [109, 33, 79][rep % 3],
            ..MsgAttack::default()
        };
        sm.dam[0].target_id = player_slots[0] as u16;
        sm.dam[1].target_id = player_slots[4] as u16;
        mob_attack(ctx, sink, atk_npc, &mut sm, MSG_ATTACK_OPCODE);

        let sum_npc = ctx.world.mobs[player_slots[0]].party_list[1] as usize;
        if sum_npc >= MAX_USER && ctx.world.mobs[sum_npc].mode != MOB_EMPTY {
            ctx.world.mobs[sum_npc].mob.current_score.level = ctx.world.mobs[player_slots[0]].mob.current_score.level;
            ctx.world.mobs[atk_npc].mob.exp = 10_000;
            ctx.world.mobs[atk_npc].mob.clan = 1;
            ctx.world.mobs[atk_npc].mob.current_score.max_hp = 5_000;
            ctx.world.mobs[atk_npc].mob.current_score.hp = 3_000;
            let mut sm2 = MsgAttack {
                skill_index: 22,
                ..MsgAttack::default()
            };
            sm2.dam[0].target_id = atk_npc as u16;
            mob_attack(ctx, sink, sum_npc, &mut sm2, MSG_ATTACK_OPCODE);
        }
    }

    rebuild_generator(ctx, sink);
    delete_generate_mob(ctx, sink, 0);
    delete_generate_mob(ctx, sink, 10);
    rebuild_generator(ctx, sink);
}

fn finalize_seed_hash(ws: &Slice7Workspace, sink: &mut BenchSink<'_>, use_soa: bool) -> u64 {
    sink.hash.write_i32(ws.war_tower.gtorre_state);
    sink.hash.write_i32(ws.war_tower.gtorre_guild);
    sink.hash.write_i32(ws.castle_zakum.clear);
    sink.hash.write_i32(ws.castle_zakum.time);
    sink.hash.write_i32(ws.castle_zakum.level);
    sink.hash.write_i32(ws.empty_mob_cursor as i32);
    sink.hash.write_i32(ws.guild_imposto_id[2] as i32);
    for g in 0..16 {
        sink.hash.write_i32(ws.npc_gen[g].entry.current_num_mob);
        sink.hash.write_i32(ws.npc_gen[g].entry.minute_generate);
        sink.hash.write_i32(i32::from(ws.guild_info[10 + g].fame));
    }
    if use_soa {
        let mut active: Vec<usize> = (0..MAX_USER).filter(|&i| ws.mobs[i].mode != MOB_EMPTY).collect();
        for &raw in &ws.spawn_soa.active_npcs {
            active.push(usize::from(raw));
        }
        active.sort_unstable();
        for i in active {
            let m = &ws.mobs[i];
            if m.mode != MOB_EMPTY {
                sink.hash.write_i32(i as i32);
                sink.hash.write_i32(m.mode);
                sink.hash.write_i32(m.mob.current_score.hp);
                sink.hash.write_i32(m.target_x);
                sink.hash.write_i32(m.target_y);
                sink.hash.write_i32(m.generate_index);
            }
        }
    } else {
        for (i, m) in ws.mobs.iter().enumerate() {
            if m.mode != MOB_EMPTY {
                sink.hash.write_i32(i as i32);
                sink.hash.write_i32(m.mode);
                sink.hash.write_i32(m.mob.current_score.hp);
                sink.hash.write_i32(m.target_x);
                sink.hash.write_i32(m.target_y);
                sink.hash.write_i32(m.generate_index);
            }
        }
    }
    sink.hash.finish()
}

/// Runs `seeds * reps` Slice 7 simulation iterations across Scalar or `SpawnSoA` execution lanes.
#[must_use]
pub fn run_workload_slice7(seeds: u32, reps: usize, data: &Slice7GameData, use_soa: bool) -> (Vec<u64>, u64) {
    let mut ws = Slice7Workspace::new(data);
    let mut digests = Vec::with_capacity(seeds as usize);
    let mut combined = Fnv1a64::OFFSET;

    for r in 0..reps.max(1) {
        combined = Fnv1a64::OFFSET;
        for seed in 0..seeds {
            let mut rng = setup_seed_world(&mut ws, data, seed, use_soa);
            let mut sink_ground = ws.ground_items.clone();
            let mut sink = BenchSink::new(ws.sock_active, FIXED_CURRENT_TIME, &data.npc_dir, &mut sink_ground);
            let player_slots = ws.player_slots;
            let mut world = DispatchWorld {
                mobs: &mut ws.mobs,
                users: &mut ws.users,
                ground_items: &mut ws.ground_items,
                mob_grid: &mut ws.mob_grid,
                item_grid: &mut ws.item_grid,
                heights: &ws.heights,
                soa: use_soa.then_some(&mut ws.soa),
                item_list: &data.items,
                lang: &data.lang,
                guild_names: &data.guild_names,
                rejects: &mut ws.rejects,
                guild_zones_tax_charge: &data.guild_zones_tax_charge,
                charged_guild_list: &data.charged_guild_list,
                guild_war: &data.guild_war,
                guild_ally: &data.guild_ally,
                pista4_leaders: [0; 3],
                summon_max_hp: &data.summon_max_hp,
                npc_gen_resists: &[],
                current_time: FIXED_CURRENT_TIME,
                now_secs: FIXED_NOW_SECS,
                server_index: 0,
                server_group: 0,
                br_state: 0,
                rvr_state: 0,
                castle_state: 0,
                g_torre_state: 0,
                current_weather: 0,
                newbie_event_server: 1,
            };
            {
                let mut ctx = SpawnContext {
                    world: &mut world,
                    attr: &data.attr,
                    spells: &data.spells,
                    summon_table: &data.summon_table,
                    npc_gen: &mut ws.npc_gen,
                    mob_merc: &data.mob_merc,
                    guild_info: &mut ws.guild_info,
                    guild_imposto_id: &mut ws.guild_imposto_id,
                    empty_mob_cursor: &mut ws.empty_mob_cursor,
                    war_tower: &mut ws.war_tower,
                    castle_zakum: &mut ws.castle_zakum,
                    sec_counter: 1000,
                    br_state: 0,
                    rvr_state: 0,
                    mob_pos_soa: use_soa.then_some(&mut ws.mob_pos_soa),
                    sim_soa: use_soa.then_some(&mut ws.sim_soa),
                    spawn_soa: use_soa.then_some(&mut ws.spawn_soa),
                    rng: &mut rng,
                };
                for rep_idx in 0..12 {
                    step_rep(&mut ctx, &mut sink, &player_slots, rep_idx);
                }
            }
            ws.ground_items[1..=4].copy_from_slice(&sink.ground_items[1..=4]);
            let d = finalize_seed_hash(&ws, &mut sink, use_soa);
            combined ^= d;
            combined = combined.wrapping_mul(Fnv1a64::PRIME);
            if r == 0 {
                digests.push(d);
            }
        }
    }
    (digests, combined)
}
