//! Deterministic `tmsrv-core` Slice 21 workload matching `legacy_tmsrv_slice21_bench.cpp`.

use dbsrv_core::protocol::account_codec::{encode_item, encode_score};
use dbsrv_core::protocol::types::Item;
use dbsrv_core::protocol::{ITEM_SIZE, SCORE_SIZE};

use crate::packets::world_wire::{MSG_QUEST_OPCODE, MsgWorldParm2Wire};
use crate::systems::quest_ext_state::exec_msg_quest_ext;
use crate::tables::effects::EF_SANC;
use crate::tables::item_tables::{CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_MORTAL};
use crate::tables::{MAX_USER, MOB_USER};
use crate::workload_slice20_setup::xorshift32;
pub use crate::workload_slice21_data::Slice21GameData;
use crate::workload_slice21_setup::{PLAYER_COUNT, Slice21WorldBuffers, with_ext_ctx};
use crate::workload_slice21_sink::Slice21BenchSink;

fn prep_round(w: &mut Slice21WorldBuffers, use_soa: bool, round: usize, c: usize) {
    let m = &mut w.mobs[c];
    m.mob.carry.fill(Item::empty());
    m.mob.equip.fill(Item::empty());
    m.mob.equip[0].index = if round.is_multiple_of(2) { 1 } else { 21 };
    m.mob.coin = 100_000_000;
    m.leader = 0;
    m.mode = MOB_USER;
    m.extra.class_master = CLASS_MASTER_MORTAL;
    m.mob.current_score.level = 320;
    m.mob.base_score.level = 320;
    m.extra.citizen = 0;
    m.mob.learned_skill[0] = 0;

    let npc_slot = round % 17;
    match npc_slot {
        0 | 1 => {
            m.mob.clan = if npc_slot == 0 { 7 } else { 8 };
            if round % 4 < 2 {
                m.mob.equip[10].index = 1742;
                m.mob.equip[11].index = 1760 + (round % 4) as i16;
                if round.is_multiple_of(4) {
                    for (k, slot) in m.mob.carry.iter_mut().enumerate().take(4) {
                        slot.index = 5334 + k as i16;
                    }
                }
            } else {
                let cel = round % 8 == 2;
                m.extra.class_master = if cel {
                    CLASS_MASTER_CELESTIAL
                } else {
                    CLASS_MASTER_MORTAL
                };
                m.mob.equip[15].index = if cel { 3199 } else { 548 };
                m.mob.carry[0].index = 4131;
                m.mob.carry[1].index = 4131;
                m.mob.carry[2].index = 4131;
                m.mob.carry[3].index = 697;
                m.mob.carry[4].index = 697;
            }
        }
        2 => {
            m.mob.equip[15].index = if round.is_multiple_of(2) { 543 } else { 3197 };
            m.mob.carry[0].index = 4131;
            m.mob.carry[1].index = 4131;
        }
        3 => {
            m.extra.class_master = CLASS_MASTER_CELESTIAL_CS;
            m.mob.equip[11].index = 1760 + (round % 4) as i16;
            m.extra.fame = if round.is_multiple_of(2) { 2500 } else { 500 };
            m.extra.save_celestial[1].base_score.special[0] = 80;
        }
        4 => {
            m.mob.carry[0].index = 5134;
            m.mob.carry[0].effects[0].effect = EF_SANC;
            m.mob.carry[0].effects[0].value = (round % 6) as u8;
        }
        5 => {
            for slot in m.mob.carry.iter_mut().take(10) {
                slot.index = 1721;
            }
            m.mob.carry[10].index = 1722;
            m.mob.carry[11].index = 1722;
            for k in 0..4usize {
                m.mob.carry[12 + k].index = 1723;
            }
            m.mob.carry[16].index = 1724;
            m.mob.carry[17].index = 1725;
        }
        6 => {
            if round.is_multiple_of(3) {
                for (slot, id) in [(0, 788), (1, 789), (9, 790), (10, 791), (18, 792), (19, 793)] {
                    m.mob.carry[slot].index = id;
                }
            } else if round % 3 == 1 {
                m.mob.carry[0].index = 485;
            } else {
                for (k, slot) in m.mob.carry.iter_mut().enumerate().take(7) {
                    slot.index = 421 + k as i16;
                }
                m.mob.equip[6].index = 801;
            }
        }
        7 => {
            m.extra.mortal_quests[1] = if round.is_multiple_of(3) { 0 } else { 2 };
            m.mob.current_score.level = if round.is_multiple_of(2) { 85 } else { 55 };
        }
        8 => {
            m.mob.carry[58].effects[2].value = 175;
            m.mob.carry[59].effects[1].value = 80;
        }
        9 => {
            m.mob.carry[0].index = if round.is_multiple_of(2) { 3336 } else { 4131 };
            m.mob.carry[1].index = 4131;
            m.mob.carry[2].index = 4131;
        }
        10 => {
            for (k, slot) in m.mob.carry.iter_mut().enumerate().take(8) {
                slot.index = 1744 + k as i16;
            }
        }
        11 => {
            m.mob.carry[2].index = 1740;
            m.mob.carry[3].index = 1741;
            m.mob.carry[4].index = 4131;
        }
        12 => m.mob.current_score.level = 60,
        13 => m.mob.carry[0].index = 4110,
        14 => {
            if round.is_multiple_of(2) {
                m.extra.citizen = 1;
                m.mob.current_score.level = 370;
                const STONES: [i16; 4] = [5334, 5336, 5335, 5337];
                m.mob.carry[0].index = STONES[usize::from(m.mob.class)];
            }
        }
        15 => m.mob.carry[0].index = 4127,
        16 => m.mob.carry[0].index = 4055,
        _ => {}
    }

    if use_soa {
        let carry = &w.mobs[c].mob.carry;
        if let Some(ws) = w.wq_soa.as_mut() {
            ws.sync_carry(c, carry);
        }
        if let Some(es) = w.ext_soa.as_mut() {
            es.sync_carry(c, carry);
        }
    }
}

pub(crate) fn run_one_seed(
    w: &mut Slice21WorldBuffers,
    sink: &mut Slice21BenchSink,
    data: &Slice21GameData,
    seed: u32,
    use_soa: bool,
) -> u64 {
    w.setup_seed(sink, data, seed, use_soa);
    sink.reset(w.ws.current_time, PLAYER_COUNT);
    for round in 0..128usize {
        w.ws.current_time += 50;
        sink.current_time = w.ws.current_time;
        w.ext_cfg.wall_unix_secs = 1_700_000_000 + i64::from(seed) * 86_400 + (round as i64) * 180;
        let r = xorshift32(&mut w.seed_rng);
        let c = 1 + (r as usize % PLAYER_COUNT);
        let npc_slot = MAX_USER + (round % 17);
        let confirm = i32::from(!round.is_multiple_of(5));

        prep_round(w, use_soa, round, c);
        let qm = MsgWorldParm2Wire {
            id: c as i16,
            parm1: npc_slot as i32,
            parm2: confirm,
        }
        .encode(MSG_QUEST_OPCODE, w.ws.current_time);
        with_ext_ctx(w, data, use_soa, |ctx| exec_msg_quest_ext(ctx, sink, c, &qm));
    }

    let mut ibuf = [0u8; ITEM_SIZE];
    let mut sbuf = [0u8; SCORE_SIZE];
    for m in &w.mobs[1..=PLAYER_COUNT] {
        sink.hash_i32(m.mode);
        sink.hash_i32(m.mob.coin);
        sink.hash_i32(i32::from(m.mob.clan));
        sink.hash_i32(m.mob.learned_skill[0] as i32);
        sink.hash_i32(i32::from(m.mob.score_bonus));
        sink.hash_i32(i32::from(m.extra.citizen));
        sink.hash_i32(m.extra.fame);
        sink.hash_i32(m.extra.kefra_ticket);
        sink.hash_i32(i32::from(m.extra.mortal_quests[1]));
        sink.hash_i32(m.extra.save_celestial[1].class);
        sink.hash_i32(i32::from(m.extra.save_celestial[1].special_bonus));
        sink.hash_i32(m.extra.save_celestial[1].learned_skill as i32);
        encode_score(&m.mob.base_score, &mut sbuf);
        sink.hash_bytes(&sbuf);
        encode_score(&m.mob.current_score, &mut sbuf);
        sink.hash_bytes(&sbuf);
        for it in &m.mob.equip {
            encode_item(it, &mut ibuf);
            sink.hash_bytes(&ibuf);
        }
        for it in &m.mob.carry {
            encode_item(it, &mut ibuf);
            sink.hash_bytes(&ibuf);
        }
    }
    for info in &w.guild_info[1..=10] {
        sink.hash_i32(i32::from(info.clan));
        sink.hash_i32(i32::from(info.fame));
        sink.hash_i32(i32::from(info.citizen));
    }
    for room in &w.pista {
        for p in &room.party[..3] {
            sink.hash_i32(i32::from(p.leader_id));
        }
    }
    sink.hash
}

/// Runs `seeds * reps` deterministic Slice 21 rounds returning per-seed digests and combined FNV-1a hash.
#[must_use]
pub fn run_workload_slice21(data: &Slice21GameData, seeds: u32, reps: u32, use_soa: bool) -> (Vec<u64>, u64) {
    let mut w = Slice21WorldBuffers::new(use_soa);
    let mut sink = Slice21BenchSink::new();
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
