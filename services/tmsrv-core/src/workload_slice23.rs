//! Deterministic `tmsrv-core` Slice 23 workload matching `legacy_tmsrv_slice23_bench.cpp`.

use dbsrv_core::protocol::account_codec::{encode_item, encode_score};
use dbsrv_core::protocol::types::{Item, ItemEffect};
use dbsrv_core::protocol::{
    CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL, ITEM_SIZE, SCORE_SIZE,
};

use crate::packets::db_packets::encode_affects_wire;
use crate::packets::use_item_wire::MsgUseItemWire;
use crate::systems::use_item_state::exec_msg_use_item;
use crate::tables::effects::{
    EF_AC, EF_ACADD2, EF_AMOUNT, EF_CRITICAL, EF_DAMAGE, EF_HP, EF_ITEMLEVEL, EF_MAGIC, EF_SANC,
};
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{ITEM_PLACE_EQUIP, MAX_AFFECT, REF_10, REF_11, USER_PLAY};
use crate::workload_slice20_setup::xorshift32;
pub use crate::workload_slice23_data::Slice23GameData;
use crate::workload_slice23_setup::{PLAYER_COUNT, Slice23WorldBuffers, with_use_ctx};
use crate::workload_slice23_sink::Slice23BenchSink;

fn set_sanc(it: &mut Item, sanc: i32) {
    it.effects[0] = ItemEffect {
        effect: EF_SANC,
        value: sanc as u8,
    };
}

fn prep_round(w: &mut Slice23WorldBuffers, use_soa: bool, round: usize, c: usize) -> MsgUseItemWire {
    let mut msg = MsgUseItemWire {
        id: c as i16,
        sour_type: ITEM_PLACE_CARRY,
        sour_pos: 0,
        dest_type: ITEM_PLACE_EQUIP,
        dest_pos: 2,
        grid_x: w.mobs[c].target_x as u16,
        grid_y: w.mobs[c].target_y as u16,
        item_id: 0,
    };

    w.mobs[c].mob.carry[..4].fill(Item::empty());
    w.mobs[c].mob.current_score.hp = 1500;
    w.users[c].mode = USER_PLAY;
    w.mobs[c].extra.class_master = CLASS_MASTER_MORTAL;

    let kind = round % 36;
    let src = &mut w.mobs[c].mob.carry[0];
    src.effects[0] = ItemEffect {
        effect: EF_AMOUNT,
        value: if round.is_multiple_of(3) { 1 } else { 2 },
    };

    match kind {
        0 => {
            w.mobs[c].mob.carry[0].index = 3407 + (round % 10) as i16;
            w.mobs[c].mob.equip[2].index = 6065;
            set_sanc(&mut w.mobs[c].mob.equip[2], 5);
            w.mobs[c].mob.equip[2].effects[1] = ItemEffect::default();
            w.mobs[c].mob.equip[2].effects[2] = ItemEffect::default();
        }
        1 => {
            w.mobs[c].mob.carry[0].index = 3417;
            if round.is_multiple_of(2) {
                msg.dest_pos = 6;
            } else {
                w.mobs[c].mob.equip[3].index = 6066;
                w.mobs[c].mob.equip[3].effects[0] = ItemEffect { effect: 118, value: 5 };
                msg.dest_pos = 3;
            }
        }
        2 => {
            w.mobs[c].mob.carry[0].index = 3343;
        }
        3..=6 => {
            w.mobs[c].mob.carry[0].index = 3386 + (kind - 3) as i16;
            w.mobs[c].mob.equip[2].index = 6060 + (round % 4) as i16;
            set_sanc(&mut w.mobs[c].mob.equip[2], REF_10 + (round % 6) as i32);
            if round.is_multiple_of(7) {
                w.mobs[c].mob.equip[2].index = 6070;
                w.mobs[c].mob.equip[2].effects[0].value = 3;
            }
        }
        7 | 8 => {
            w.mobs[c].mob.carry[0].index = 4111 + (round % 3) as i16;
            if (round % 4) >= 2 {
                w.mobs[c].extra.class_master = CLASS_MASTER_CELESTIAL;
            }
        }
        9 => {
            const BARS: [i16; 6] = [4010, 4011, 4026, 4027, 4028, 4029];
            w.mobs[c].mob.carry[0].index = BARS[round % 6];
            w.mobs[c].mob.coin = if round % 3 == 1 { 1_950_000_000 } else { 10_000 };
        }
        10..=12 => {
            const PVS: [i16; 8] = [3200, 3201, 3202, 3204, 3205, 3206, 3208, 3209];
            w.mobs[c].mob.carry[0].index = PVS[round % 8];
            if kind == 12 {
                for a in &mut w.mobs[c].affect {
                    a.kind = 2;
                }
                if use_soa && let Some(es) = w.use_soa.as_mut() {
                    es.sync_affects(c, &w.mobs[c].affect);
                }
            }
        }
        13 | 14 => {
            w.mobs[c].mob.carry[0].index = if kind == 13 { 3203 } else { 3207 };
            if kind == 13 {
                const DEBUFFS: [u8; 8] = [1, 3, 5, 7, 10, 12, 20, 32];
                w.mobs[c].affect[0].kind = DEBUFFS[round % 8];
                w.mobs[c].affect[1].kind = 4;
                w.mobs[c].affect[2].kind = DEBUFFS[(round + 3) % 8];
                if use_soa && let Some(es) = w.use_soa.as_mut() {
                    es.sync_affects(c, &w.mobs[c].affect);
                }
            }
        }
        15 | 16 => {
            w.mobs[c].mob.carry[0].index = 6050;
            msg.dest_pos = if kind == 15 { 2 } else { 6 };
            let dp = msg.dest_pos as usize;
            w.mobs[c].mob.equip[dp].index = if kind == 15 { 6065 } else { 6069 };
            set_sanc(&mut w.mobs[c].mob.equip[dp], REF_10);
            w.mobs[c].mob.equip[dp].effects[1] = ItemEffect {
                effect: EF_DAMAGE,
                value: if kind == 15 { 18 } else { 54 },
            };
        }
        17 | 18 => {
            w.mobs[c].mob.carry[0].index = 6051;
            msg.dest_pos = if kind == 17 { 3 } else { 6 };
            let dp = msg.dest_pos as usize;
            w.mobs[c].mob.equip[dp].index = if kind == 17 { 6066 } else { 6069 };
            set_sanc(&mut w.mobs[c].mob.equip[dp], REF_10);
            w.mobs[c].mob.equip[dp].effects[1] = ItemEffect {
                effect: EF_MAGIC,
                value: if kind == 17 { 8 } else { 28 },
            };
        }
        19 | 20 => {
            w.mobs[c].mob.carry[0].index = 6052;
            msg.dest_pos = if round.is_multiple_of(5) { 1 } else { 2 };
            let dp = msg.dest_pos as usize;
            w.mobs[c].mob.equip[dp].index = if kind == 20 && round.is_multiple_of(2) {
                3500
            } else {
                6065
            };
            set_sanc(&mut w.mobs[c].mob.equip[dp], REF_10);
            w.mobs[c].mob.equip[dp].effects[1] = ItemEffect {
                effect: if kind == 19 { EF_AC } else { EF_ACADD2 },
                value: 25,
            };
        }
        21 | 22 => {
            w.mobs[c].mob.carry[0].index = 6053;
            msg.dest_pos = if kind == 21 { 2 } else { 4 };
            let dp = msg.dest_pos as usize;
            w.mobs[c].mob.equip[dp].index = if kind == 21 { 6065 } else { 6067 };
            set_sanc(&mut w.mobs[c].mob.equip[dp], REF_10);
            w.mobs[c].mob.equip[dp].effects[1] = ItemEffect {
                effect: EF_CRITICAL,
                value: 60,
            };
        }
        23 | 24 => {
            w.mobs[c].mob.carry[0].index = if kind == 23 { 4017 } else { 4022 };
            msg.dest_type = ITEM_PLACE_CARRY;
            msg.dest_pos = 1;
            w.mobs[c].mob.carry[1].index = 6070 + (round % 5) as i16;
            set_sanc(&mut w.mobs[c].mob.carry[1], 3);
        }
        25 | 26 => {
            w.mobs[c].mob.carry[0].index = 3344 + (round % 7) as i16;
            msg.dest_pos = 14;
            w.mobs[c].mob.equip[14].index = 2333 + (round % 26) as i16;
            w.mobs[c].mob.equip[14].effects[1].effect = 5;
        }
        27 | 28 => {
            w.mobs[c].mob.carry[0].index = 3351 + (round % 7) as i16;
            msg.dest_pos = 14;
            w.mobs[c].mob.equip[14].index = 2363 + (round % 26) as i16;
            let hb = 500i16.to_le_bytes();
            w.mobs[c].mob.equip[14].effects[0].effect = hb[0];
            w.mobs[c].mob.equip[14].effects[0].value = hb[1];
            w.mobs[c].mob.equip[14].effects[1].value = if round.is_multiple_of(3) { 5 } else { 25 };
        }
        29..=31 => {
            let slot = 1 + (round % 6);
            w.mobs[c].mob.carry[0].index = 3020 + slot as i16;
            w.mobs[c].mob.carry[0].effects[0] = ItemEffect {
                effect: EF_ITEMLEVEL,
                value: if round.is_multiple_of(2) { 6 } else { 2 },
            };
            if slot == 5 {
                w.mobs[c].mob.carry[0].effects[1] = ItemEffect {
                    effect: EF_DAMAGE,
                    value: 35,
                };
                w.mobs[c].mob.carry[0].effects[2] = ItemEffect {
                    effect: EF_AC,
                    value: 2,
                };
            } else {
                w.mobs[c].mob.carry[0].effects[1] = ItemEffect {
                    effect: EF_AC,
                    value: 20,
                };
                w.mobs[c].mob.carry[0].effects[2] = ItemEffect {
                    effect: EF_HP,
                    value: 50,
                };
            }
            w.mobs[c].mob.equip[slot].index = if round.is_multiple_of(2) {
                if slot == 1 && round.is_multiple_of(4) {
                    3500
                } else {
                    6063 + slot as i16
                }
            } else if slot == 6 {
                6069
            } else {
                6069 + slot as i16
            };
            set_sanc(
                &mut w.mobs[c].mob.equip[slot],
                if round.is_multiple_of(5) { REF_10 } else { REF_11 },
            );
        }
        32 => {
            w.mobs[c].mob.carry[0].index = 6054;
            w.mobs[c].mob.carry[0].effects[0].effect = if round % 3 == 2 { 1 } else { 0 };
            w.mobs[c].extra.class_master = if round.is_multiple_of(3) {
                CLASS_MASTER_SCELESTIAL
            } else {
                CLASS_MASTER_MORTAL
            };
        }
        33 => {
            w.mobs[c].mob.carry[0].index = 3467;
        }
        34 => {
            w.mobs[c].mob.carry[0].index = 6055;
        }
        _ => {
            w.mobs[c].mob.carry[0].index = 801;
        }
    }

    if use_soa && let Some(ssoa) = w.session_soa.as_mut() {
        ssoa.update_slot_from_world(c, &w.users, &w.mobs, &w.session_state.ext);
    }
    msg.item_id = w.mobs[c].mob.carry[0].index as u16;
    msg
}

fn run_one_seed(
    w: &mut Slice23WorldBuffers,
    sink: &mut Slice23BenchSink,
    data: &Slice23GameData,
    seed: u32,
    use_soa: bool,
) -> u64 {
    w.setup_seed_world(seed, use_soa);
    sink.reset(w.ws.current_time, PLAYER_COUNT);

    let base_unix = 1_700_000_000i64 + i64::from(seed) * 86_400;
    for round in 0..720usize {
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
        sink.hash_i32(m.mode);
        sink.hash_i32(w.users[c].mode);
        sink.hash_i32(m.mob.coin);
        sink.hash_i32(w.session_state.ext[c].donate);
        sink.hash_i32(m.target_x);
        sink.hash_i32(m.target_y);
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
    sink.hash
}

/// Runs `seeds * reps` deterministic Slice 23 rounds returning per-seed digests and combined FNV-1a hash.
#[must_use]
pub fn run_workload_slice23(data: &Slice23GameData, seeds: u32, reps: u32, use_soa: bool) -> (Vec<u64>, u64) {
    let mut w = Slice23WorldBuffers::new(use_soa);
    let mut sink = Slice23BenchSink::new();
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
