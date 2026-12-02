//! Slice 8 (`MobKilled*`) A/B differential parity & benchmark harness.

pub use crate::workload_slice8_data::Slice8GameData;

use dbsrv_core::prng::Fnv1a64;

use crate::entities::{ServerMob, get_cur_kill, get_pk_point, get_tot_kill};
use crate::tables::effects::EF_SANC;
use crate::tables::mob_killed_tables::{
    KEFRA_MOB_INITIAL, NIGHTMARE_A_INITIAL, NIGHTMARE_M_INITIAL, NIGHTMARE_N_INITIAL, ORC_GUERREIRO, REI_GLANTUAR,
    REI_HARABARD, RUNEQUEST_LV0_LICH1, RUNEQUEST_LV1_MOB_INITIAL, RUNEQUEST_LV1_TORRE1, RUNEQUEST_LV2_MOB_BOSS,
    RUNEQUEST_LV3_MOB_SULRANG_INITIAL, RUNEQUEST_LV4_MOB_BOSS, RUNEQUEST_LV4_MOB_INITIAL, RUNEQUEST_LV5_MOB_BOSS,
    RVRTORRE_1, RVRTORRE_2, SECRET_ROOM_A_SALA4_MOB_1, SECRET_ROOM_M_SALA1_MOB_1, SECRET_ROOM_N_SALA1_MOB_1,
    SECRET_ROOM_N_SALA2_MOB_1, SECRET_ROOM_N_SALA3_MOB_1, SECRET_ROOM_N_SALA4_MOB_1, TORRE_NOATUM1, WATER_A_INITIAL,
    WATER_M_INITIAL, WATER_N_INITIAL,
};
use crate::tables::{
    KEFRA_BOSS, KILL_MARK, MOB_COMBAT, MOB_EMPTY, RUNEQUEST_LV6_MOB_BOSS, RUNEQUEST_LV6_MOB_INITIAL, STATE_CLOSED,
    USER_PLAY,
};
use crate::workload_slice8_data::mk_item;
use crate::workload_slice8_setup::{Slice8Workspace, call_mob_killed, place_mob_with_carry};
use crate::workload_slice8_sink::BenchSink;

fn hash_final_state(ws: &Slice8Workspace, sink: &mut BenchSink<'_>) {
    let h = &mut sink.hash;
    h.write_i32(ws.state.kefra_live);
    h.write_i32(ws.state.carta_time);
    h.write_i32(ws.state.carta_sala);
    h.write_i32(ws.state.rvr_bonus);
    h.write_i32(ws.state.rvr_blue_point);
    h.write_i32(ws.state.rvr_red_point);
    h.write_i32(ws.rvr_state);
    h.write_i32(ws.state.kingdom1_clear);
    h.write_i32(ws.state.kingdom2_clear);
    h.write_i32(ws.state.ev.current_index);
    for t in ws.state.live_tower {
        h.write_i32(t);
    }
    for row in ws.state.water_clear1 {
        for v in row {
            h.write_i32(v);
        }
    }
    for p in ws.state.pista {
        for s in p.party {
            h.write_i32(i32::from(s.leader_id));
            h.write_i32(s.mob_count);
        }
    }
    for g in 0..16 {
        h.write_i32(i32::from(ws.guild_info[10 + g].fame));
    }
    for &i in &ws.player_slots {
        let m = &ws.mobs[i];
        h.write_i32(i as i32);
        h.write_bytes(&m.mob.exp.to_le_bytes());
        h.write_i32(m.mob.coin);
        h.write_i32(m.mob.current_score.hp);
        h.write_i32(m.extra.hold);
        h.write_bytes(&m.extra.day_log_exp.to_le_bytes());
        h.write_i32(m.extra.day_log_year_day);
        h.write_i32(i32::from(m.extra.mortal_quests[1]));
        h.write_i32(i32::from(m.mob.equip[13].index));
        h.write_i32(i32::from(m.mob.equip[14].effects[1].effect));
        h.write_i32(i32::from(m.mob.equip[14].effects[2].value));
        h.write_i32(get_cur_kill(&ws.mobs, i));
        h.write_i32(get_tot_kill(&ws.mobs, i));
        h.write_i32(get_pk_point(&ws.mobs, i));
    }
}

fn set_player_pos(ws: &mut Slice8Workspace, id: usize, x: i32, y: i32) {
    ws.mobs[id].target_x = x;
    ws.mobs[id].target_y = y;
    if let Some(ps) = ws.mob_pos_soa.as_mut() {
        ps.sync_slot(id, &ws.mobs[id]);
    }
    if let Some(b) = ws.broadcast_soa.as_mut() {
        b.set_pos(id, x, y);
    }
}

fn set_gen_count(ws: &mut Slice8Workspace, gen_idx: usize, val: i32) {
    ws.npc_gen[gen_idx].entry.current_num_mob = val;
    if let Some(sp) = ws.spawn_soa.as_mut() {
        sp.set_gen_count(gen_idx, val);
    }
}

fn run_seed(ws: &mut Slice8Workspace, data: &Slice8GameData, seed: u32, use_soa: bool) -> u64 {
    ws.setup_seed_world(seed, use_soa);
    let mut sink_ground = Vec::new();
    let mut sink = BenchSink::new(ws.sock_active, 123_456, &data.npc_dir, &mut sink_ground);

    let (killer, ally1, enemy1) = (ws.player_slots[0], ws.player_slots[1], ws.player_slots[6]);
    for _rep in 0..12 {
        let tgt_god = ws.player_slots[7];
        ws.mobs[tgt_god].mob.current_score.level = 1000;
        call_mob_killed(ws, data, &mut sink, tgt_god, killer, 2220, 1800);
        ws.mobs[tgt_god].mob.current_score.level = 180;

        let tgt_ny = ws.player_slots[8];
        ws.mobs[tgt_ny].mob.equip[13] = mk_item(769, EF_SANC, 1, 0, 0, 0, 0);
        ws.rvr_state = 0;
        ws.war_tower.gtorre_state = 0;
        ws.castle_state = 0;
        call_mob_killed(ws, data, &mut sink, tgt_ny, killer, 2220, 1800);
        call_mob_killed(ws, data, &mut sink, tgt_ny, killer, 2220, 1800);
        ws.castle_state = 2;
        set_player_pos(ws, tgt_ny, 1046, 1690);
        call_mob_killed(ws, data, &mut sink, tgt_ny, killer, 1046, 1690);
        set_player_pos(ws, tgt_ny, 2226, 1800);

        let sum_slot = ws.npc_slots[0];
        ws.mobs[sum_slot] = ServerMob::default();
        ws.mobs[sum_slot].mode = MOB_COMBAT;
        ws.mobs[sum_slot].mob.clan = 4;
        ws.mobs[sum_slot].mob.equip[0] = mk_item(320, 0, 0, 0, 0, 0, 0);
        ws.mobs[sum_slot].summoner = killer as i32;
        ws.mobs[sum_slot].leader = killer as i32;
        if let Some(ps) = ws.mob_pos_soa.as_mut() {
            ps.sync_slot(sum_slot, &ws.mobs[sum_slot]);
        }
        if let Some(sp) = ws.spawn_soa.as_mut() {
            sp.mark_spawned(sum_slot, 0);
        }
        ws.mobs[killer].mob.equip[14] = mk_item(2331, 0, 0, 1, 0, 0, 35);
        let mob_crias = ws.npc_slots[1];
        place_mob_with_carry(ws, mob_crias, 1, 2212, 1800, 239, 5000, 120, 8000, 300);
        call_mob_killed(ws, data, &mut sink, mob_crias, sum_slot, 2212, 1800);

        let s_off = ws.player_slots[14];
        ws.mobs[sum_slot].summoner = s_off as i32;
        ws.users[s_off].mode = MOB_EMPTY;
        place_mob_with_carry(ws, mob_crias, 2, 2212, 1800, 241, 5000, 120, 8000, 300);
        call_mob_killed(ws, data, &mut sink, mob_crias, sum_slot, 2212, 1800);
        ws.users[s_off].mode = USER_PLAY;

        for &(px, py, gen_id) in &[
            (9 * 128 + 10, 128 + 10, NIGHTMARE_A_INITIAL),
            (8 * 128 + 10, 2 * 128 + 10, NIGHTMARE_M_INITIAL),
            (10 * 128 + 10, 2 * 128 + 10, NIGHTMARE_N_INITIAL),
        ] {
            set_player_pos(ws, killer, px, py);
            set_player_pos(ws, ally1, px + 2, py);
            set_player_pos(ws, ws.player_slots[2], px + 3, py);
            let n2 = ws.npc_slots[2];
            place_mob_with_carry(ws, n2, gen_id, px + 1, py, 200, 4000, 150, 12_000, 400);
            call_mob_killed(ws, data, &mut sink, n2, killer, px + 1, py);
        }
        set_player_pos(ws, killer, 2210, 1800);
        set_player_pos(ws, ally1, 2212, 1800);
        set_player_pos(ws, ws.player_slots[2], 2214, 1800);

        for n in 0..8 {
            let ks = ws.npc_slots[10 + n];
            place_mob_with_carry(
                ws,
                ks,
                KEFRA_MOB_INITIAL,
                2340 + (n as i32) * 5,
                3900 + (n as i32) * 5,
                250,
                1000,
                200,
                1000,
                0,
            );
        }
        let kefra_slot = ws.npc_slots[3];
        place_mob_with_carry(ws, kefra_slot, KEFRA_BOSS, 2215, 1800, 350, 50_000, 300, 25_000, 2000);
        call_mob_killed(ws, data, &mut sink, kefra_slot, killer, 2215, 1800);

        ws.ground_items[50].mode = 1;
        ws.ground_items[50].pos_x = 2216;
        ws.ground_items[50].pos_y = 1800;
        ws.ground_items[50].state = STATE_CLOSED;
        ws.item_grid.set(2216, 1800, 50);
        let gate_slot = ws.npc_slots[4];
        place_mob_with_carry(ws, gate_slot, 0, 2216, 1800, 220, 5000, 150, 5000, 0);
        call_mob_killed(ws, data, &mut sink, gate_slot, killer, 2216, 1800);

        for g in [
            0,
            5,
            ORC_GUERREIRO,
            REI_HARABARD,
            REI_GLANTUAR,
            TORRE_NOATUM1,
            WATER_M_INITIAL,
            WATER_M_INITIAL + 8,
            WATER_N_INITIAL,
            WATER_A_INITIAL,
        ] {
            let s = ws.npc_slots[5];
            place_mob_with_carry(ws, s, g, 2218, 1800, 239, 4000, 120, 6000, 500);
            set_gen_count(ws, g as usize, 1);
            call_mob_killed(ws, data, &mut sink, s, killer, 2218, 1800);
        }

        for cg in [
            SECRET_ROOM_N_SALA1_MOB_1,
            SECRET_ROOM_N_SALA2_MOB_1,
            SECRET_ROOM_N_SALA3_MOB_1,
            SECRET_ROOM_N_SALA4_MOB_1,
            SECRET_ROOM_M_SALA1_MOB_1,
            SECRET_ROOM_A_SALA4_MOB_1,
        ] {
            let s = ws.npc_slots[6];
            place_mob_with_carry(ws, s, cg, 2219, 1800, 200, 3000, 140, 4000, 200);
            set_gen_count(ws, cg as usize, 1);
            call_mob_killed(ws, data, &mut sink, s, killer, 2219, 1800);
        }

        for _scan_rep in 0..4 {
            for l in 0..3 {
                let ls = ws.npc_slots[20 + l];
                place_mob_with_carry(
                    ws,
                    ls,
                    RUNEQUEST_LV0_LICH1,
                    2230 + l as i32,
                    1800,
                    200,
                    3000,
                    120,
                    4000,
                    100,
                );
            }
            let l0 = ws.npc_slots[20];
            call_mob_killed(ws, data, &mut sink, l0, killer, 2230, 1800);

            let r1 = ws.npc_slots[25];
            let r2 = ws.npc_slots[26];
            place_mob_with_carry(ws, r1, RVRTORRE_1, 2235, 1800, 219, 8000, 200, 5000, 0);
            place_mob_with_carry(ws, r2, RVRTORRE_2, 2236, 1800, 219, 8000, 200, 5000, 0);
            call_mob_killed(ws, data, &mut sink, r1, killer, 2235, 1800);
        }

        ws.state.pista[1].party[0].leader_id = killer as i16;
        set_gen_count(ws, RUNEQUEST_LV1_TORRE1 as usize, 1);
        let n30 = ws.npc_slots[30];
        place_mob_with_carry(ws, n30, RUNEQUEST_LV1_MOB_INITIAL, 2221, 1800, 200, 2000, 120, 3000, 0);
        call_mob_killed(ws, data, &mut sink, n30, killer, 2221, 1800);

        ws.state.pista[3].party[0].leader_id = killer as i16;
        ws.state.pista[3].party[0].mob_count = 0;
        let n31 = ws.npc_slots[31];
        place_mob_with_carry(
            ws,
            n31,
            RUNEQUEST_LV3_MOB_SULRANG_INITIAL,
            2221,
            1800,
            200,
            2000,
            120,
            3000,
            0,
        );
        call_mob_killed(ws, data, &mut sink, n31, killer, 2221, 1800);

        ws.state.pista[4].party[0].leader_id = killer as i16;
        ws.state.pista[4].party[0].mob_count = 1;
        ws.state.pista[4].party[1].mob_count = 1;
        ws.state.pista[4].party[2].mob_count = 1;
        let n32 = ws.npc_slots[32];
        place_mob_with_carry(ws, n32, RUNEQUEST_LV4_MOB_INITIAL, 2222, 1800, 200, 2000, 120, 3000, 0);
        set_gen_count(ws, RUNEQUEST_LV4_MOB_INITIAL as usize, 1);
        call_mob_killed(ws, data, &mut sink, n32, killer, 2222, 1800);

        ws.state.pista[6].party[0].mob_count = 1;
        for pb in [
            RUNEQUEST_LV2_MOB_BOSS,
            RUNEQUEST_LV4_MOB_BOSS,
            RUNEQUEST_LV5_MOB_BOSS,
            RUNEQUEST_LV6_MOB_INITIAL,
            RUNEQUEST_LV6_MOB_BOSS,
        ] {
            let n33 = ws.npc_slots[33];
            place_mob_with_carry(ws, n33, pb, 2223, 1800, 200, 2000, 120, 3000, 0);
            call_mob_killed(ws, data, &mut sink, n33, killer, 2223, 1800);
        }

        set_player_pos(ws, enemy1, 1100, 2000);
        ws.mobs[enemy1].mob.current_score.hp = 1000;
        ws.mobs[enemy1].mob.equip[13] = mk_item(753, EF_SANC, 3, 0, 0, 0, 0);
        ws.mobs[enemy1].mob.carry[KILL_MARK].effects[0].effect = 70;
        call_mob_killed(ws, data, &mut sink, enemy1, killer, 1100, 2000);

        let arena_tgt = ws.player_slots[9];
        set_player_pos(ws, arena_tgt, 210, 220);
        ws.mobs[arena_tgt].mob.equip[13] = mk_item(1726, EF_SANC, 1, 0, 0, 0, 0);
        call_mob_killed(ws, data, &mut sink, arena_tgt, killer, 210, 220);
        set_player_pos(ws, arena_tgt, 2228, 1802);

        let non_war_tgt = ws.player_slots[2];
        ws.mobs[non_war_tgt].mob.equip[15] = mk_item(548, 0, 0, 0, 0, 0, 0);
        ws.mobs[non_war_tgt].mob.carry[KILL_MARK].effects[0].effect = 60;
        ws.rvr_state = 0;
        ws.war_tower.gtorre_state = 0;
        ws.castle_state = 0;
        ws.mobs[killer].mob.guild = 12;
        ws.mobs[non_war_tgt].mob.guild = 13;
        let (nx, ny) = (ws.mobs[non_war_tgt].target_x, ws.mobs[non_war_tgt].target_y);
        call_mob_killed(ws, data, &mut sink, non_war_tgt, killer, nx, ny);
        ws.mobs[killer].mob.guild = 10;
    }

    hash_final_state(ws, &mut sink);
    sink.hash.finish()
}

/// Runs Slice 8 (`MobKilled*`) differential parity / benchmark workload across `seeds x reps`.
#[must_use]
pub fn run_workload_slice8(seeds: u32, reps: usize, data: &Slice8GameData, use_soa: bool) -> (Vec<u64>, u64) {
    let mut ws = Slice8Workspace::new(data, use_soa);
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
