//! Deterministic `tmsrv-core` Slice 22 workload matching `legacy_tmsrv_slice22_bench.cpp`.

use dbsrv_core::protocol::account_codec::{encode_item, encode_score};
use dbsrv_core::protocol::types::Item;
use dbsrv_core::protocol::{CLASS_MASTER_MORTAL, ITEM_SIZE, SCORE_SIZE};

use crate::packets::db_packets::encode_affects_wire;
use crate::packets::use_item_wire::MsgUseItemWire;
use crate::systems::use_item_state::exec_msg_use_item;
use crate::tables::effects::{EF_AMOUNT, EF_SANC};
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{ITEM_PLACE_EQUIP, MAX_AFFECT, MAX_GRIDX, REF_10, USER_PLAY};
use crate::workload_slice20_setup::xorshift32;
pub use crate::workload_slice22_data::Slice22GameData;
use crate::workload_slice22_setup::{PLAYER_COUNT, Slice22WorldBuffers, with_use_ctx};
use crate::workload_slice22_sink::Slice22BenchSink;

const VOL_IDS: [i16; 30] = [
    6000, 6001, 6002, 6003, 6004, 6005, 575, 6006, 6007, 6008, 6009, 6010, 2420, 2390, 6011, 6012, 6013, 6014, 6015,
    6016, 6017, 6018, 6019, 6020, 6021, 6022, 6023, 6024, 6025, 6026,
];

fn prep_round(w: &mut Slice22WorldBuffers, use_soa: bool, round: usize, c: usize) -> MsgUseItemWire {
    let mut msg = MsgUseItemWire {
        id: c as i16,
        sour_type: ITEM_PLACE_CARRY,
        sour_pos: 0,
        dest_type: ITEM_PLACE_EQUIP,
        dest_pos: 6,
        grid_x: w.mobs[c].target_x as u16,
        grid_y: w.mobs[c].target_y as u16,
        item_id: 0,
    };

    w.mobs[c].mob.carry[..4].fill(Item::empty());
    w.mobs[c].mob.current_score.hp = 1500;
    w.users[c].mode = USER_PLAY;
    w.session_state.ext[c].trade_opponent_id = 0;
    w.users[c].trade_mode = 0;
    w.mobs[c].extra.class_master = CLASS_MASTER_MORTAL;

    let kind = round % 32;
    if kind == 29 {
        w.mobs[c].mob.current_score.hp = 0;
        w.mobs[c].mob.carry[0].index = 6000;
    } else if kind == 30 {
        if round.is_multiple_of(2) {
            w.session_state.ext[c].trade_opponent_id = (c as i32 % 24) + 1;
        } else {
            w.users[c].trade_mode = 1;
        }
        w.mobs[c].mob.carry[0].index = 6000;
    } else if kind == 31 {
        msg.grid_x = MAX_GRIDX as u16;
        w.mobs[c].mob.carry[0].index = 6000;
    } else {
        let id = VOL_IDS[kind % 30];
        let m = &mut w.mobs[c];
        m.mob.carry[0].index = id;
        m.mob.carry[0].effects[0].effect = EF_AMOUNT;
        m.mob.carry[0].effects[0].value = 2;
        m.mob.equip[6].index = 801;
        m.mob.equip[6].effects[0].effect = EF_SANC;
        m.mob.equip[6].effects[0].value = 3;

        if id == 6001 && round % 4 == 1 {
            m.mob.equip[6].index = 1752 + (round % 8) as i16;
        } else if id == 6002 && round % 4 == 2 {
            msg.dest_type = ITEM_PLACE_CARRY;
            msg.dest_pos = 1;
            m.mob.carry[1].index = 1234;
        } else if id == 6002 && round % 4 == 3 {
            m.mob.equip[8].index = 6032;
            m.mob.equip[8].effects[0].effect = EF_SANC;
            m.mob.equip[8].effects[0].value = REF_10 as u8;
            msg.dest_pos = 8;
        } else if id == 6001 && round % 8 == 2 {
            msg.dest_pos = 14;
            m.mob.equip[14].index = 2300;
            m.mob.equip[14].effects[0].effect = EF_SANC;
            m.mob.equip[14].effects[0].value = 0;
        } else if id == 575 {
            m.mob.equip[2].index = 6030;
            msg.dest_pos = 2;
        } else if id == 2420 || id == 2390 {
            msg.dest_pos = 14;
            m.mob.equip[14].index = if round.is_multiple_of(2) { 2330 } else { 2360 };
            let hb = 5000i16.to_le_bytes();
            m.mob.equip[14].effects[0].effect = hb[0];
            m.mob.equip[14].effects[0].value = hb[1];
            m.mob.equip[14].effects[1].effect = 24;
        } else if id == 6013 || id == 6014 || id == 6015 {
            let (ox, oy) = (m.target_x, m.target_y);
            w.mob_grid.set(ox, oy, 0);
            w.mobs[c].target_x = 491 * 4;
            w.mobs[c].target_y = 443 * 4;
            w.mob_grid.set(491 * 4, 443 * 4, c as u16);
            if use_soa && let Some(usoa) = w.use_soa.as_mut() {
                usoa.update_user_pos(c, 491 * 4, 443 * 4, true);
            }
            if use_soa && let Some(bsoa) = w.broadcast_soa.as_mut() {
                bsoa.set_pos(c, 491 * 4, 443 * 4);
            }
        } else if id == 6009 {
            m.mob.home_town_x = 2105;
            m.mob.home_town_y = 2105;
        } else if id == 6011 {
            m.mob.carry[0].effects[1].effect = 3;
            m.mob.carry[0].effects[2].effect = 1;
        }
    }

    if use_soa && let Some(ssoa) = w.session_soa.as_mut() {
        ssoa.update_slot_from_world(c, &w.users, &w.mobs, &w.session_state.ext);
    }
    msg.item_id = w.mobs[c].mob.carry[0].index as u16;
    msg
}

fn run_one_seed(
    w: &mut Slice22WorldBuffers,
    sink: &mut Slice22BenchSink,
    data: &Slice22GameData,
    seed: u32,
    use_soa: bool,
) -> u64 {
    w.setup_seed_world(seed, use_soa);
    sink.reset(w.ws.current_time, PLAYER_COUNT);

    let base_unix = 1_700_000_000i64 + i64::from(seed) * 86_400;
    for round in 0..160usize {
        w.ws.current_time = w.ws.current_time.wrapping_add(300);
        w.use_cfg.current_tick_ms = w.ws.current_time;
        w.use_cfg.wall_unix_secs = base_unix + (((round as i64) + 1) * 300) / 1000;
        sink.current_time = w.ws.current_time;

        let r = xorshift32(&mut w.seed_rng);
        let c = 1 + (r as usize % PLAYER_COUNT);
        let msg = prep_round(w, use_soa, round, c);
        let raw = msg.encode(w.ws.current_time);
        with_use_ctx(w, data, use_soa, |ctx| exec_msg_use_item(ctx, sink, c, &raw));
    }

    let mut ibuf = [0u8; ITEM_SIZE];
    let mut sbuf = [0u8; SCORE_SIZE];
    let mut abuf = [0u8; MAX_AFFECT * 8];
    for c in 1..=PLAYER_COUNT {
        let m = &w.mobs[c];
        let u = &w.users[c];
        let ext = &w.session_state.ext[c];
        sink.hash_i32(m.mode);
        sink.hash_i32(u.mode);
        sink.hash_i32(u.req_hp);
        sink.hash_i32(u.req_mp);
        sink.hash_i32(u.unk_2688);
        sink.hash_i32(ext.potion_time);
        sink.hash_i32(m.target_x);
        sink.hash_i32(m.target_y);
        sink.hash_i32(i32::from(m.mob.home_town_x));
        sink.hash_i32(i32::from(m.mob.home_town_y));
        sink.hash_bytes(&m.mob.exp.to_le_bytes());
        sink.hash_i32(i32::from(m.mob.skill_bonus));
        sink.hash_i32(m.mob.learned_skill[0] as i32);
        sink.hash_bytes(&m.extra.divine_end.to_le_bytes());
        sink.hash_i32(i32::from(m.extra.mortal_quests[3]));
        encode_score(&m.mob.base_score, &mut sbuf);
        sink.hash_bytes(&sbuf);
        encode_score(&m.mob.current_score, &mut sbuf);
        sink.hash_bytes(&sbuf);
        encode_affects_wire(&m.affect, &mut abuf);
        sink.hash_bytes(&abuf);
        for it in &m.mob.equip {
            encode_item(it, &mut ibuf);
            sink.hash_bytes(&ibuf);
        }
        for it in &m.mob.carry {
            encode_item(it, &mut ibuf);
            sink.hash_bytes(&ibuf);
        }
    }
    for row in &w.ws.water_clear1 {
        for &v in row {
            sink.hash_i32(v);
        }
    }
    sink.hash
}

/// Runs `seeds * reps` deterministic Slice 22 rounds returning per-seed digests and combined FNV-1a hash.
#[must_use]
pub fn run_workload_slice22(data: &Slice22GameData, seeds: u32, reps: u32, use_soa: bool) -> (Vec<u64>, u64) {
    let mut w = Slice22WorldBuffers::new(use_soa);
    let mut sink = Slice22BenchSink::new();
    let mut digests = vec![0u64; seeds as usize];
    let mut combined: u64 = 0xcbf2_9ce4_8422_2325;
    for r in 0..reps {
        for s in 0..seeds {
            let h = run_one_seed(&mut w, &mut sink, data, s, use_soa);
            if r == 0 {
                digests[s as usize] = h;
            }
            combined ^= h;
            combined = combined.wrapping_mul(0x0100_0000_01b3);
        }
    }
    (digests, combined)
}
