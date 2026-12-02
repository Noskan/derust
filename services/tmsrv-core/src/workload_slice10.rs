//! Slice 10 (`WorldEventSystem.cpp`) A/B differential parity & benchmark harness.

pub use crate::workload_slice10_data::Slice10GameData;

use dbsrv_core::prng::Fnv1a64;

use crate::systems::world_area::{
    do_recall, get_user_in_area, send_damage, send_damage_kingdom, send_damage_leader, summon_guild, summon_guild2,
    summon_server,
};
use crate::systems::world_clear::{
    clear_area, clear_area_guild, clear_area_level, clear_area_quest, clear_area_teleport, clear_guild_pk_zone,
    clear_mapa, delete_mob_mapa,
};
use crate::systems::world_doors::{
    delete_coloseum, finish_castle_war, generate_coloseum, set_arena_door, set_castle_door, set_coloseum_door,
    set_coloseum_door2,
};
use crate::systems::world_event_state::WorldEventTime;
use crate::systems::world_guild::{challange, clear_challanger, decide_winner, guild_zone_report};
use crate::systems::world_guild_process::guild_process;
use crate::systems::world_ranking::{do_ranking, process_ranking};
use crate::systems::world_social::{do_ally, do_deprivate, do_war, remove_party};
use crate::tables::world_event_tables::STATE_LOCKED;
use crate::tables::{MAX_GUILDZONE, NAME_LENGTH, STATE_OPEN};
use crate::workload_slice10_setup::Slice10Workspace;
use crate::workload_slice10_sink::Slice10BenchSink;

const K_TIMES: [(i32, i32, i32, i32); 12] = [
    (1, 3, 4, 0),
    (1, 3, 21, 2),
    (1, 3, 21, 7),
    (1, 3, 21, 52),
    (1, 3, 21, 57),
    (1, 3, 19, 0),
    (1, 3, 19, 5),
    (1, 3, 19, 13),
    (1, 3, 19, 14),
    (1, 3, 20, 3),
    (1, 3, 20, 15),
    (1, 3, 3, 0),
];

fn hash_final_state(ws: &Slice10Workspace, h: &mut Fnv1a64) {
    for &v in &[
        ws.state.castle_state,
        ws.state.br_state,
        ws.state.colo_state,
        ws.state.week_mode,
        ws.state.guild_name_initialized,
        ws.state.potion_ready,
        ws.state.ranking_progress,
        ws.state.ranking_time,
    ] {
        h.write_i32(v);
    }
    for z in 0..MAX_GUILDZONE {
        h.write_i32(ws.state.guild_zones[z].charge_guild);
        h.write_i32(ws.state.guild_zones[z].challange_guild);
        h.write_i32(ws.state.guild_zones[z].charge_count);
        h.write_i32(ws.state.challanger_money[z]);
    }
    for g in 1..=10usize {
        h.write_i32(i32::from(ws.guild_war[g]));
        h.write_i32(i32::from(ws.guild_ally[g]));
        h.write_i32(i32::from(ws.guild_info[g].fame));
    }
    for &i in &ws.player_slots {
        h.write_i32(ws.mobs[i].mob.current_score.hp);
        h.write_i32(i32::from(ws.mobs[i].mob.guild));
        h.write_i32(i32::from(ws.mobs[i].mob.guild_level));
        h.write_i32(ws.mobs[i].leader);
        h.write_i32(ws.mobs[i].quest_flag);
        h.write_i32(ws.users[i].num_error);
    }
    for g in 1..=39usize {
        h.write_i32(ws.ground_items[g].state);
    }
}

fn run_seed(ws: &mut Slice10Workspace, data: &Slice10GameData, seed: u32, use_soa: bool) -> u64 {
    ws.setup_seed_world(seed, use_soa);
    let mut sink = Slice10BenchSink::new(ws.sock_active, 123_456);
    let (ps, ns) = (ws.player_slots, ws.npc_slots);

    for rep in 0..12usize {
        ws.with_ctx(data, use_soa, |ctx| {
            // S1
            guild_zone_report(ctx, &mut sink);
            let npc_ch = ns[25];
            ctx.mobs[npc_ch].mob.base_score.level = (rep % 5) as i16;
            let r1 = challange(ctx, &mut sink, ps[1], npc_ch, 100);
            sink.hash.write_i32(r1);
            let r2 = challange(ctx, &mut sink, ps[0], ns[26], 100);
            sink.hash.write_i32(r2);
            if rep % 4 == 3 {
                clear_challanger(ctx);
            }

            // S2
            let mut found = [0u8; NAME_LENGTH];
            let cnt = get_user_in_area(ctx, 2050, 2050, 2170, 2165, &mut found);
            sink.hash.write_i32(cnt);
            sink.hash.write_bytes(&found);
            send_damage(ctx, &mut sink, 135, 4000, 196, 4085);
            send_damage_kingdom(ctx, &mut sink, 1036, 1672, 1144, 1764, 7);
            ctx.pista[4].party[0].leader_id = if rep.is_multiple_of(2) { ps[16] as i16 } else { 0 };
            ctx.pista[4].party[1].leader_id = 0;
            send_damage_leader(ctx, &mut sink, 150, 4020, 185, 4065);

            // S3
            summon_guild2(ctx, &mut sink, 1, 2100, 2100, 5, (rep % 4) as i32);
            summon_guild(ctx, &mut sink, 2, 2500, 1700, 5, 2);
            summon_server(ctx, &mut sink, 2110, 2110);
            do_recall(ctx, &mut sink, ps[rep % 24]);

            // S4
            clear_area_quest(ctx, &mut sink, 2090, 2090, 2120, 2120);
            clear_area(ctx, &mut sink, 2565, 1690, 2580, 1715);
            clear_area_level(ctx, &mut sink, (2604, 1708, 2648, 1744), (10, 250));
            clear_area_guild(ctx, &mut sink, 1036, 1672, 1144, 1764, 1);
            clear_area_teleport(ctx, &mut sink, (140, 4010, 190, 4070), (2572, 1752));
            clear_guild_pk_zone(ctx, &mut sink);
            clear_mapa(ctx, &mut sink, 16, 16);
            delete_mob_mapa(ctx, &mut sink, 16, 16);

            // S5
            let door_st = if rep.is_multiple_of(2) {
                STATE_OPEN
            } else {
                STATE_LOCKED
            };
            set_coloseum_door(ctx, &mut sink, door_st);
            set_coloseum_door2(ctx, &mut sink, door_st);
            generate_coloseum(ctx, &mut sink, 1);
            delete_coloseum(ctx, &mut sink);
            set_arena_door(ctx, &mut sink, door_st);
            set_castle_door(ctx, &mut sink, door_st);
            finish_castle_war(ctx, &mut sink);

            // S6
            ctx.state.guild_zones[0].challange_guild = 3;
            ctx.state.guild_zones[1].challange_guild = 4;
            decide_winner(ctx, &mut sink);
            let (mday, wday, hour, min) = K_TIMES[rep % 12];
            guild_process(ctx, &mut sink, WorldEventTime { mday, wday, hour, min });

            // S7
            remove_party(ctx, &mut sink, ps[2]);
            do_war(ctx, &mut sink, 1, 2);
            do_war(ctx, &mut sink, 2, 1);
            do_war(ctx, &mut sink, 1, 0);
            do_ally(ctx, &mut sink, 1, 3);
            do_ally(ctx, &mut sink, 1, 0);
            do_deprivate(ctx, &mut sink, ps[0], ps[6]);
            do_deprivate(ctx, &mut sink, ps[8], ps[1]);

            // S8
            do_ranking(ctx, &mut sink, (rep % 4) as i32, ps[16], ps[17]);
            for t in 0..3 {
                ctx.state.ranking_time = match t {
                    0 => 180,
                    1 => 119,
                    _ => 1,
                };
                process_ranking(ctx, &mut sink);
            }
        });
    }

    hash_final_state(ws, &mut sink.hash);
    sink.hash.finish()
}

/// Runs Slice 10 differential parity / throughput benchmark and returns `(digests, combined)`.
#[must_use]
pub fn run_workload_slice10(data: &Slice10GameData, seeds: u32, reps: u32, use_soa: bool) -> (Vec<u64>, u64) {
    let mut ws = Slice10Workspace::new(use_soa);
    let mut digests = Vec::with_capacity(seeds as usize);
    let mut combined = Fnv1a64::OFFSET;
    for r in 0..reps.max(1) {
        combined = Fnv1a64::OFFSET;
        for s in 0..seeds {
            let d = run_seed(&mut ws, data, s, use_soa);
            if r == 0 {
                digests.push(d);
            }
            combined ^= d;
            combined = combined.wrapping_mul(Fnv1a64::PRIME);
        }
    }
    (digests, combined)
}
