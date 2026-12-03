//! Deterministic `tmsrv-core` Slice 25 workload matching `legacy_tmsrv_slice25_bench.cpp`.

use std::fmt::Write as _;

use dbsrv_core::protocol::ITEM_SIZE;
use dbsrv_core::protocol::account_codec::{encode_item, encode_score};

use crate::packets::db_packets::encode_affects_wire;
use crate::systems::imple_admin_lo::process_imple;
use crate::tables::{MAX_AFFECT, MAX_GRIDX, MAX_GRIDY, MAX_MOB, MAX_USER, MOB_COMBAT, MOB_USER, USER_PLAY};
use crate::workload_slice20_setup::xorshift32;
pub use crate::workload_slice25_data::Slice25GameData;
use crate::workload_slice25_setup::{Slice25WorldBuffers, with_imple_ctx};
use crate::workload_slice25_sink::Slice25BenchSink;

fn format_round_cmd(round: usize, cmd: &mut String) -> i32 {
    cmd.clear();
    match round % 40 {
        0 | 1 => {
            cmd.push_str("+kill Armia_Guard");
            1
        }
        2 | 3 => {
            cmd.push_str("+killkefra");
            1
        }
        4 | 5 => {
            cmd.push_str("+gift Shop_Keeper 747 43 9 2 45 3 20");
            2
        }
        6 => {
            cmd.push_str("+gift GMPlayer08 5110 1 2 3 4 5 6");
            2
        }
        7 => {
            cmd.push_str("+set closearmia");
            8
        }
        8 => {
            cmd.push_str("+set openarmia");
            8
        }
        9 => {
            cmd.push_str("+saveall");
            3
        }
        10 => {
            let _ = write!(cmd, "+mute GMPlayer0{}", 5 + (round % 4));
            1
        }
        11 => {
            cmd.push_str("+muteall");
            1
        }
        12 => {
            cmd.push_str("+desmuteall");
            1
        }
        13 => {
            let _ = write!(cmd, "+set sanc {}", (round % 12) + 1);
            8
        }
        14 => {
            let _ = write!(cmd, "+set level {}", 200 + (round % 50));
            8
        }
        15 => {
            let _ = write!(cmd, "+set hp {}", 3000 + round);
            8
        }
        16 => {
            let _ = write!(cmd, "+set exp {}", 500_000 + round * 100);
            8
        }
        17 => {
            cmd.push_str("+set 2 747 43 9 2 45 3 20");
            8
        }
        18 => {
            cmd.push_str("+set item 412 1 10 0 0 0 0");
            8
        }
        19 => {
            cmd.push_str("+set gate 786 2102 2103 2");
            8
        }
        20 => {
            cmd.push_str("+set cgate 45");
            8
        }
        21 => {
            cmd.push_str("+set ogate 45");
            8
        }
        22 => {
            cmd.push_str("+set ngate 45");
            8
        }
        23 => {
            cmd.push_str("+set mgate 2106 2107");
            8
        }
        24 => {
            let _ = write!(cmd, "+set billfree {}", 35 + (round % 5));
            8
        }
        25 => {
            let _ = write!(cmd, "+set evon {}", round % 2);
            8
        }
        26 => {
            let _ = write!(cmd, "+set drop {} {}", 1 + (round % 16), 120 + (round % 80));
            2
        }
        27 => {
            let _ = write!(cmd, "+set champ {} {}", round % 4, 10 + (round % 3));
            2
        }
        28 => {
            cmd.push_str("+trtarget 1 1 747 43 9 2 45");
            2
        }
        29 => {
            let _ = write!(cmd, "+cp {}", 20 + (round % 40));
            2
        }
        30 => {
            let _ = write!(cmd, "+frag {}", 10 + (round % 40));
            2
        }
        31 => {
            let _ = write!(cmd, "+weekmode {}", round % 7);
            2
        }
        32 => {
            let _ = write!(cmd, "+weather {}", round % 3);
            1
        }
        33 => {
            cmd.push_str("+attmap");
            1
        }
        34 => {
            let _ = write!(cmd, "+notice Hello_World_{round}");
            1
        }
        35 => {
            let _ = write!(cmd, "+chiefnotice Guild_Alert_{round}");
            1
        }
        36 => {
            cmd.push_str("+snoop");
            1
        }
        37 => {
            let _ = write!(cmd, "+fame {} 5", 10 * ((round % 3) + 1));
            1
        }
        38 => {
            cmd.push_str("+npko");
            1
        }
        _ => {
            cmd.push_str("+gsummon 10");
            1
        }
    }
}

fn hash_final_world(w: &Slice25WorldBuffers, sink: &mut Slice25BenchSink) {
    let mut score_buf = [0u8; 48];
    let mut aff_buf = [0u8; MAX_AFFECT * 8];
    let mut item_buf = [0u8; ITEM_SIZE];

    for c in 1..=12usize {
        sink.hash_i32(w.mobs[c].mode);
        sink.hash_i32(w.users[c].mode);
        sink.hash_i32(w.imple_state.mute_chat[c]);
        sink.hash_i32(w.mobs[c].mob.coin);
        sink.hash_i32(i32::from(w.mobs[c].mob.merchant));
        sink.hash_bytes(&w.mobs[c].mob.exp.to_le_bytes());
        encode_score(&w.mobs[c].mob.base_score, &mut score_buf);
        sink.hash_bytes(&score_buf);
        encode_score(&w.mobs[c].mob.current_score, &mut score_buf);
        sink.hash_bytes(&score_buf);
        encode_affects_wire(&w.mobs[c].affect, &mut aff_buf);
        sink.hash_bytes(&aff_buf);
        for eq in &w.mobs[c].mob.equip {
            encode_item(eq, &mut item_buf);
            sink.hash_bytes(&item_buf);
        }
        for ca in &w.mobs[c].mob.carry {
            encode_item(ca, &mut item_buf);
            sink.hash_bytes(&item_buf);
        }
    }
    sink.hash_i32(w.imple_state.server_down);
    sink.hash_i32(w.imple_state.config.billing);
    sink.hash_i32(w.imple_state.config.free_exp);
    sink.hash_i32(w.imple_state.config.ev_on);
    sink.hash_i32(w.imple_state.config.double_mode);
    sink.hash_i32(w.imple_state.config.dead_point);
    sink.hash_i32(w.imple_state.config.dungeon_event);
    sink.hash_i32(w.imple_state.force_weather);
    sink.hash_i32(w.session_state.current_weather);
    sink.hash_i32(w.ws.week_mode);
    sink.hash_i32(w.ws.force_week_mode);
    sink.hash_i32(w.ground_items[45].state);
    sink.hash_i32(w.ground_items[45].pos_x);
    sink.hash_i32(w.ground_items[3712].state);
    for &db in &w.imple_state.config.drop_bonus {
        sink.hash_i32(db);
    }
    for tr in &w.imple_state.config.treasures {
        sink.hash_bytes(&tr.source.to_le_bytes());
        for tg in &tr.targets {
            encode_item(tg, &mut item_buf);
            sink.hash_bytes(&item_buf);
        }
        for &rt in &tr.rates {
            sink.hash_bytes(&rt.to_le_bytes());
        }
    }
    for &ip in &w.imple_state.admin_ip {
        sink.hash_i32(ip as i32);
    }
}

fn run_one_seed(
    w: &mut Slice25WorldBuffers,
    data: &Slice25GameData,
    sink: &mut Slice25BenchSink,
    cmd_buf: &mut String,
    seed: u32,
    use_soa: bool,
) -> u64 {
    w.setup_seed_world(seed, use_soa);
    sink.reset(w.ws.current_time, 24);

    for round in 0..320usize {
        w.ws.current_time += 5;
        sink.current_time = w.ws.current_time;
        let r = xorshift32(&mut w.seed_rng);
        let op = round % 40;
        let mut conn = 1 + (r % 4) as usize;
        if op == 9 || op == 34 {
            conn = 0;
        }
        let level = format_round_cmd(round, cmd_buf);
        with_imple_ctx(w, data, use_soa, |ctx| {
            process_imple(ctx, sink, conn, level, cmd_buf.as_bytes());
        });

        if (round & 15) == 15 {
            for k in 0..128usize {
                let id = MAX_USER + 20 + k * 90;
                if id >= MAX_MOB {
                    break;
                }
                w.mobs[id].mode = MOB_COMBAT;
                w.mobs[id].mob.current_score.hp = 5000;
            }
            for c in 5..=8usize {
                w.users[c].mode = USER_PLAY;
                w.mobs[c].mode = MOB_USER;
            }
        }
    }

    const EXTRAS: &[&[u8]] = &[
        b"+kick GMPlayer09",
        b"+allsummon",
        b"+chiefsummon",
        b"+buff 29",
        b"+nobuff",
        b"+teleport 2108 2109",
    ];
    for &cmd in EXTRAS {
        with_imple_ctx(w, data, use_soa, |ctx| {
            process_imple(ctx, sink, 1, 1, cmd);
        });
    }
    if seed.is_multiple_of(10) {
        with_imple_ctx(w, data, use_soa, |ctx| {
            process_imple(ctx, sink, 1, 1, b"+testegrid");
        });
        let mut cnt = 0i32;
        for y in 2100..2200 {
            for x in 2100..2200 {
                if w.mob_grid.get(x, y) == 1 {
                    cnt += 1;
                }
            }
        }
        sink.hash_i32(cnt);
        w.mob_grid.clear_rect(2100, 2100, MAX_GRIDX as i32, MAX_GRIDY as i32);
    }

    hash_final_world(w, sink);
    sink.hash
}

/// Runs Slice 25 C++-calibrated parity/benchmark loop and returns per-seed + combined FNV-1a digests.
#[must_use]
pub fn run_workload_slice25(data: &Slice25GameData, seeds: u32, reps: u32, use_soa: bool) -> (Vec<u64>, u64) {
    let mut w = Slice25WorldBuffers::new(use_soa);
    let mut sink = Slice25BenchSink::new();
    let mut cmd_buf = String::with_capacity(64);
    let mut digests = vec![0u64; seeds as usize];
    let mut combined = 0xcbf2_9ce4_8422_2325u64;
    for r in 0..reps {
        for s in 0..seeds {
            let h = run_one_seed(&mut w, data, &mut sink, &mut cmd_buf, s, use_soa);
            if r == 0 {
                digests[s as usize] = h;
            }
            combined ^= h;
            combined = combined.wrapping_mul(0x0100_0000_01b3);
        }
    }
    (digests, combined)
}
