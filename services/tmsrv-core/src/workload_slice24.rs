//! Deterministic `tmsrv-core` Slice 24 workload matching `legacy_tmsrv_slice24_bench.cpp`.

use dbsrv_core::protocol::MOBEXTRA_SIZE;
use dbsrv_core::protocol::account_codec::{encode_item, encode_score};
use dbsrv_core::protocol::mob_codec::encode_mob_extra;
use dbsrv_core::protocol::types::{Item, ItemEffect};
use dbsrv_core::protocol::{
    CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL,
    ITEM_SIZE, SCORE_SIZE,
};

use crate::packets::db_packets::encode_affects_wire;
use crate::packets::use_item_wire::MsgUseItemWire;
use crate::systems::use_item_state::exec_msg_use_item;
use crate::tables::effects::{EF_AMOUNT, EF_SANC};
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::world_tables::{NEXT_LEVEL, NEXT_LEVEL_CELESTIAL};
use crate::tables::{ITEM_PLACE_EQUIP, MAX_AFFECT, USER_PLAY};
use crate::workload_slice20_setup::xorshift32;
pub use crate::workload_slice24_data::Slice24GameData;
use crate::workload_slice24_setup::{PLAYER_COUNT, Slice24WorldBuffers, with_use_ctx};
use crate::workload_slice24_sink::Slice24BenchSink;

fn set_sanc(it: &mut Item, sanc: u8) {
    it.effects[0] = ItemEffect {
        effect: EF_SANC,
        value: sanc,
    };
}

fn prep_round(w: &mut Slice24WorldBuffers, use_soa: bool, round: usize, c: usize) -> MsgUseItemWire {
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

    w.mobs[c].mob.carry[..8].fill(Item::empty());
    w.mobs[c].mob.current_score.hp = 1500;
    w.users[c].mode = USER_PLAY;
    w.users[c].only_trade = 0;

    let kind = round % 32;
    w.mobs[c].mob.carry[0].effects[0] = ItemEffect {
        effect: EF_AMOUNT,
        value: if round.is_multiple_of(3) { 1 } else { 3 },
    };

    match kind {
        0 | 1 => {
            let q = round % 5;
            w.mobs[c].mob.carry[0].index = 4117 + q as i16;
            w.mobs[c].extra.class_master = if round % 4 == 3 {
                CLASS_MASTER_CELESTIAL
            } else if round.is_multiple_of(2) {
                CLASS_MASTER_MORTAL
            } else {
                CLASS_MASTER_ARCH
            };
            let lv = if round.is_multiple_of(7) {
                10
            } else {
                w.use_cfg.quest_tables.quest_level[q][0] as usize + 10
            };
            w.mobs[c].mob.base_score.level = lv as i16;
            w.mobs[c].mob.current_score.level = lv as i16;
            w.mobs[c].mob.exp = if round.is_multiple_of(5) {
                NEXT_LEVEL[lv + 1] + 50
            } else {
                NEXT_LEVEL[lv]
            };
        }
        2 | 3 => {
            w.mobs[c].mob.carry[0].index = 4122;
            w.mobs[c].extra.class_master = if round.is_multiple_of(6) {
                CLASS_MASTER_ARCH
            } else {
                CLASS_MASTER_MORTAL
            };
            let lv = if round.is_multiple_of(5) { 150 } else { 200 };
            w.mobs[c].mob.base_score.level = lv;
            w.mobs[c].mob.current_score.level = lv;
            w.mobs[c].extra.mortal_quests[2] = i8::from(round.is_multiple_of(4));
            for (eq, slot) in w.mobs[c].mob.equip.iter_mut().enumerate().take(6).skip(1) {
                slot.index = 1200 + eq as i16;
                set_sanc(slot, ((round + eq) % 8) as u8);
            }
        }
        4..=6 => {
            let sub = kind - 4;
            if sub == 0 {
                w.mobs[c].target_x = 19 * 128 + 10;
                w.mobs[c].target_y = 15 * 128 + 10;
                w.mobs[c].mob.carry[0].index = if round.is_multiple_of(2) { 3324 } else { 3390 };
            } else if sub == 1 {
                w.mobs[c].target_x = 16 * 128 + 10;
                w.mobs[c].target_y = 16 * 128 + 10;
                w.mobs[c].mob.carry[0].index = if round.is_multiple_of(2) { 3325 } else { 3391 };
            } else {
                w.mobs[c].target_x = 19 * 128 + 10;
                w.mobs[c].target_y = 13 * 128 + 10;
                w.mobs[c].mob.carry[0].index = if round.is_multiple_of(2) { 3326 } else { 3392 };
            }
            if round.is_multiple_of(9) {
                w.mobs[c].target_x = 2100;
            }
            w.mobs[c].extra.class_master = if round.is_multiple_of(3) {
                CLASS_MASTER_CELESTIAL
            } else {
                CLASS_MASTER_MORTAL
            };
            let lv = if round.is_multiple_of(4) { 185 } else { 140 };
            w.mobs[c].mob.base_score.level = lv;
            w.mobs[c].mob.current_score.level = lv;
            w.mobs[c].extra.nt = if round.is_multiple_of(6) { 0 } else { 12 };
            w.ws.party_pesa[sub] = if round.is_multiple_of(8) { 3 } else { 0 };
            w.mobs[c].mob.home_town_x = if sub == 1 { 8 * 128 + 10 } else { 9 * 128 + 10 };
            w.mobs[c].mob.home_town_y = if sub == 1 { 2 * 128 + 10 } else { 128 + 10 };
        }
        7..=10 => {
            const CARTAS: [i16; 3] = [3171, 3172, 1731];
            w.mobs[c].mob.carry[0].index = CARTAS[round % 3];
            if round.is_multiple_of(6) {
                w.mobs[c].target_x = 2100;
                w.mobs[c].target_y = 2100;
            } else {
                w.mobs[c].target_x = 261 * 4 + 1;
                w.mobs[c].target_y = 422 * 4 + 1;
            }
            if round.is_multiple_of(4) {
                w.mobs[24].target_x = 800;
                w.mobs[24].target_y = 3650;
            } else {
                w.mobs[24].target_x = 2105;
                w.mobs[24].target_y = 2105;
            }
            if use_soa {
                if let Some(usoa) = w.use_soa.as_mut() {
                    usoa.update_user_pos(24, w.mobs[24].target_x, w.mobs[24].target_y, true);
                }
                if let Some(bsoa) = w.broadcast_soa.as_mut() {
                    bsoa.update_slot(24, &w.users[24], &w.mobs[24]);
                }
            }
        }
        11 | 12 => {
            w.mobs[c].mob.carry[0].index = if round.is_multiple_of(8) {
                3508
            } else {
                3432 + (round % 6) as i16
            };
            w.mobs[c].mob.carry[0].effects[0].value = 4;
            msg.item_id = if round.is_multiple_of(11) {
                12
            } else {
                1 + (round % 10) as u16
            };
        }
        13..=15 => {
            w.mobs[c].mob.carry[0].index = 5338;
            if round.is_multiple_of(2) {
                w.mobs[c].extra.class_master = CLASS_MASTER_ARCH;
                const LVS: [i16; 5] = [360, 375, 390, 398, 399];
                let lv = LVS[round % 5];
                w.mobs[c].mob.base_score.level = lv;
                w.mobs[c].mob.current_score.level = lv;
                w.mobs[c].mob.equip[1].index = if round.is_multiple_of(7) { 1200 } else { 0 };
                w.mobs[c].extra.arch_quests[1] = 99;
            } else {
                w.mobs[c].extra.class_master = CLASS_MASTER_CELESTIAL;
                let lv = if round.is_multiple_of(5) { 100 } else { 140 };
                w.mobs[c].mob.base_score.level = lv;
                w.mobs[c].mob.current_score.level = lv;
                w.mobs[c].mob.equip[11].index = 1760 + (round % 4) as i16;
            }
        }
        16 | 17 => {
            w.mobs[c].mob.carry[0].index = 4148;
            w.mobs[c].target_x = if round.is_multiple_of(5) { 1500 } else { 2100 };
            w.mobs[c].target_y = 2100;
            w.mobs[c].extra.class_master = if round.is_multiple_of(4) {
                CLASS_MASTER_MORTAL
            } else if round.is_multiple_of(2) {
                CLASS_MASTER_CELESTIAL_CS
            } else {
                CLASS_MASTER_SCELESTIAL
            };
            const AK: [u8; 10] = [4, 8, 29, 30, 34, 35, 39, 2, 12, 19];
            for a in 0..MAX_AFFECT {
                w.mobs[c].affect[a].kind = if a < 16 { AK[(round + a) % 10] } else { 0 };
                w.mobs[c].affect[a].value = (10 + a) as u16;
                w.mobs[c].affect[a].time = 200;
            }
            if use_soa && let Some(usoa) = w.use_soa.as_mut() {
                usoa.sync_affects(c, &w.mobs[c].affect);
            }
        }
        18 => {
            w.mobs[c].mob.carry[0].index = 5137;
            w.mobs[c].extra.last_nt = w.use_cfg.wall_unix_secs - if round.is_multiple_of(3) { 1000 } else { 90_000 };
        }
        19 => {
            w.mobs[c].mob.carry[0].index = 4146;
            w.mobs[c].extra.class_master = CLASS_MASTER_MORTAL;
            let lv = if round.is_multiple_of(2) { 355 } else { 200 };
            w.mobs[c].mob.base_score.level = lv;
            w.mobs[c].mob.current_score.level = lv;
            w.mobs[c].extra.fame = if round.is_multiple_of(4) { 2_000_000_500 } else { 1000 };
            w.mobs[c].mob.equip[15].index = if round.is_multiple_of(3) { 3191 } else { 0 };
        }
        20 | 21 => {
            w.mobs[c].mob.carry[0].index = 4106 + (round % 4) as i16;
            w.mobs[c].extra.class_master = CLASS_MASTER_ARCH;
            let lv = if round.is_multiple_of(5) { 340 } else { 365 };
            w.mobs[c].mob.base_score.level = lv;
            w.mobs[c].mob.current_score.level = lv;
            w.mobs[c].mob.exp = NEXT_LEVEL[365] + 50_000_000;
            w.mobs[c].extra.arch_quests[4] = (round % 4) as i8;
        }
        22..=24 => {
            w.mobs[c].mob.carry[0].index = 3020;
            w.mobs[c].extra.fame = if round.is_multiple_of(6) { 100 } else { 2000 };
            if kind == 22 {
                w.mobs[c].extra.class_master = CLASS_MASTER_CELESTIAL;
                w.mobs[c].mob.base_score.level = 200;
                w.mobs[c].mob.current_score.level = 200;
                w.mobs[c].extra.circle = 0;
                w.mobs[c].mob.equip[1].index = 0;
                w.mobs[c].mob.carry[2].index = 5334;
                w.mobs[c].mob.carry[3].index = 5335;
                w.mobs[c].mob.carry[4].index = 5336;
                if round.is_multiple_of(2) {
                    w.mobs[c].mob.carry[5].index = 5337;
                }
            } else if kind == 23 {
                w.mobs[c].extra.class_master = CLASS_MASTER_SCELESTIAL;
                w.mobs[c].mob.base_score.level = 205;
                w.mobs[c].mob.current_score.level = 205;
                w.mobs[c].extra.circle = 1;
                w.mobs[c].extra.celestial_quests[7] = (round % 4) as i8;
                w.mobs[c].mob.exp = NEXT_LEVEL_CELESTIAL[205];
            } else {
                w.mobs[c].extra.class_master = CLASS_MASTER_CELESTIAL;
                let lv = if round.is_multiple_of(3) { 80 } else { 95 };
                w.mobs[c].mob.base_score.level = lv;
                w.mobs[c].mob.current_score.level = lv;
                w.mobs[c].extra.celestial_quests[1] = i8::from(round.is_multiple_of(5));
            }
        }
        25..=27 => {
            const CRG: [i16; 4] = [4046, 646, 647, 3378];
            w.mobs[c].mob.carry[0].index = CRG[round % 4];
            if round.is_multiple_of(3) {
                w.mobs[c].affect.fill(Default::default());
            } else if round % 3 == 1 {
                w.mobs[c].affect[2].kind = 30;
                w.mobs[c].affect[2].value = if round.is_multiple_of(2) { 500 } else { 2000 };
            } else {
                for a in &mut w.mobs[c].affect {
                    a.kind = 4;
                }
            }
            if use_soa && let Some(usoa) = w.use_soa.as_mut() {
                usoa.sync_affects(c, &w.mobs[c].affect);
            }
        }
        _ => {
            w.mobs[c].mob.carry[0].index = 801;
        }
    }

    if use_soa {
        if let Some(usoa) = w.use_soa.as_mut() {
            usoa.update_user_pos(c, w.mobs[c].target_x, w.mobs[c].target_y, true);
        }
        if let Some(bsoa) = w.broadcast_soa.as_mut() {
            bsoa.update_slot(c, &w.users[c], &w.mobs[c]);
        }
        if let Some(ssoa) = w.session_soa.as_mut() {
            ssoa.update_slot_from_world(c, &w.users, &w.mobs, &w.session_state.ext);
        }
    }
    if kind != 11 && kind != 12 {
        msg.item_id = w.mobs[c].mob.carry[0].index as u16;
    }
    msg
}

fn run_one_seed(
    w: &mut Slice24WorldBuffers,
    sink: &mut Slice24BenchSink,
    data: &Slice24GameData,
    seed: u32,
    use_soa: bool,
) -> u64 {
    w.setup_seed_world(seed, use_soa);
    sink.reset(w.ws.current_time, PLAYER_COUNT);

    let base_unix = 1_700_002_800i64 + i64::from(seed) * 86_400;
    for round in 0..640usize {
        w.ws.current_time = w.ws.current_time.wrapping_add(60);
        w.use_cfg.current_tick_ms = w.ws.current_time;
        w.use_cfg.wall_unix_secs = base_unix + (((round as i64) + 1) * 60) / 1000;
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
    let mut exbuf = [0u8; MOBEXTRA_SIZE];
    for c in 1..=PLAYER_COUNT {
        let m = &w.mobs[c];
        sink.hash_i32(m.mode);
        sink.hash_i32(w.users[c].mode);
        sink.hash_i32(m.mob.coin);
        sink.hash_bytes(&m.mob.exp.to_le_bytes());
        sink.hash_i32(m.extra.fame);
        sink.hash_i32(m.extra.nt);
        sink.hash_i32(m.extra.last_nt as i32);
        sink.hash_i32(i32::from(m.extra.class_master));
        sink.hash_i32(m.extra.day_log_year_day);
        sink.hash_bytes(&m.extra.day_log_exp.to_le_bytes());
        sink.hash_i32(m.target_x);
        sink.hash_i32(m.target_y);
        encode_score(&m.mob.base_score, &mut sbuf);
        sink.hash_bytes(&sbuf);
        encode_score(&m.mob.current_score, &mut sbuf);
        sink.hash_bytes(&sbuf);
        sink.hash_bytes(&m.mob.short_skill);
        sink.hash_bytes(&w.session_state.ext[c].short_skill);
        sink.hash_i32(m.mob.learned_skill[0] as i32);
        sink.hash_i32(i32::from(m.mob.score_bonus));
        sink.hash_i32(i32::from(m.mob.special_bonus));
        sink.hash_i32(i32::from(m.mob.skill_bonus));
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
        encode_mob_extra(&m.extra, &mut exbuf);
        sink.hash_bytes(&exbuf[160..432]);
        sink.hash_bytes(&exbuf[12..158]);
    }
    sink.hash_i32(w.ws.carta_time);
    sink.hash_i32(w.ws.carta_sala);
    for &p in &w.ws.party_pesa {
        sink.hash_i32(p);
    }
    sink.hash
}

/// Runs `seeds * reps` deterministic Slice 24 rounds returning per-seed digests and combined FNV-1a hash.
#[must_use]
pub fn run_workload_slice24(data: &Slice24GameData, seeds: u32, reps: u32, use_soa: bool) -> (Vec<u64>, u64) {
    let mut w = Slice24WorldBuffers::new(use_soa);
    let mut sink = Slice24BenchSink::new();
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
