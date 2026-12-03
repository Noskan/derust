//! Deterministic `tmsrv-core` Slice 17 crafting & combine workload matching `legacy_tmsrv_slice17_bench.cpp`.

use dbsrv_core::protocol::ITEM_SIZE;
use dbsrv_core::protocol::types::Item;

use crate::items::sanc::set_item_sanc;
use crate::packets::combine_wire::{
    MSG_COMBINE_ITEM_AGATHA_OPCODE, MSG_COMBINE_ITEM_AILYN_OPCODE, MSG_COMBINE_ITEM_ALQUIMIA_OPCODE,
    MSG_COMBINE_ITEM_EHRE_OPCODE, MSG_COMBINE_ITEM_EXTRACAO_OPCODE, MSG_COMBINE_ITEM_LINDY_OPCODE,
    MSG_COMBINE_ITEM_ODIN_OPCODE, MSG_COMBINE_ITEM_OPCODE, MSG_COMBINE_ITEM_SHANY_OPCODE, MSG_COMBINE_ITEM_TINY_OPCODE,
};
use crate::packets::item_shop_wire::MsgSellWire;
use crate::systems::combine_basic::{
    exec_msg_combine_agatha, exec_msg_combine_ailyn, exec_msg_combine_item, exec_msg_combine_tiny,
};
use crate::systems::combine_craft::{
    exec_msg_combine_alquimia, exec_msg_combine_extracao, exec_msg_combine_lindy, exec_msg_combine_shany,
};
use crate::systems::combine_ehre::exec_msg_combine_ehre;
use crate::systems::combine_odin::exec_msg_combine_odin;
use crate::tables::MAX_CARRY;
use crate::tables::effects::{EF_AMOUNT, EF_SANC};
use crate::tables::item_tables::{CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL};
use crate::tables::world_tables::NEXT_LEVEL_CELESTIAL;
pub use crate::workload_slice17_data::Slice17GameData;
use crate::workload_slice17_setup::{
    PLAYER_COUNT, Slice17WorldBuffers, fill_combine, mk_item, set_carry_slot, with_ctx, xorshift32,
};
use crate::workload_slice17_sink::Slice17BenchSink;

#[inline]
fn hash_item(sink: &mut Slice17BenchSink, it: &Item, buf: &mut [u8; ITEM_SIZE]) {
    dbsrv_core::protocol::account_codec::encode_item(it, buf);
    sink.hash_bytes(buf);
}

fn dispatch_round_basic(
    w: &mut Slice17WorldBuffers,
    sink: &mut Slice17BenchSink,
    data: &Slice17GameData,
    use_soa: bool,
    c: usize,
    round: usize,
) {
    // 1. Anct
    let raw = fill_combine(
        w,
        c,
        0,
        &[
            mk_item(811, EF_SANC, 7),
            mk_item((2441 + (round % 4)) as i16, 0, 0),
            mk_item(801, EF_SANC, 7),
            mk_item(801, EF_SANC, 7),
            mk_item(801, EF_SANC, 7),
            mk_item(801, EF_SANC, 7),
        ],
    )
    .encode(MSG_COMBINE_ITEM_OPCODE, c as i16, 0);
    with_ctx(w, data, use_soa, |ctx| exec_msg_combine_item(ctx, sink, c, &raw));

    // 2. Agatha
    let raw = fill_combine(
        w,
        c,
        6,
        &[
            mk_item(2551, EF_SANC, 9),
            mk_item(998, EF_SANC, 9),
            mk_item(3140, 0, 0),
            mk_item(3140, 0, 0),
            mk_item(3140, 0, 0),
            mk_item(3140, 0, 0),
        ],
    )
    .encode(MSG_COMBINE_ITEM_AGATHA_OPCODE, c as i16, 0);
    with_ctx(w, data, use_soa, |ctx| exec_msg_combine_agatha(ctx, sink, c, &raw));

    // 3. Ailyn
    let raw = fill_combine(
        w,
        c,
        12,
        &[
            mk_item(801, EF_SANC, 9),
            mk_item(801, EF_SANC, 9),
            mk_item(1774, 0, 0),
            mk_item(2441, 0, 0),
            mk_item(2441, 0, 0),
            mk_item(2441, 0, 0),
            mk_item(2441, 0, 0),
        ],
    )
    .encode(MSG_COMBINE_ITEM_AILYN_OPCODE, c as i16, 0);
    with_ctx(w, data, use_soa, |ctx| exec_msg_combine_ailyn(ctx, sink, c, &raw));

    // 4. Tiny
    let raw = fill_combine(
        w,
        c,
        19,
        &[
            mk_item(2551, EF_SANC, 9),
            mk_item(998, EF_SANC, 9),
            mk_item(1774, EF_SANC, 9),
        ],
    )
    .encode(MSG_COMBINE_ITEM_TINY_OPCODE, c as i16, 0);
    with_ctx(w, data, use_soa, |ctx| exec_msg_combine_tiny(ctx, sink, c, &raw));
}

#[allow(clippy::too_many_arguments)]
fn dispatch_round_craft(
    w: &mut Slice17WorldBuffers,
    sink: &mut Slice17BenchSink,
    data: &Slice17GameData,
    use_soa: bool,
    c: usize,
    arch_c: usize,
    cel_c: usize,
    round: usize,
) {
    // 5. Alquimia (HT)
    let ht = 3usize;
    w.mobs[ht].mob.class = 3;
    let alq_items = if round.is_multiple_of(2) {
        [
            mk_item(4127, EF_AMOUNT, 2),
            mk_item(4127, EF_AMOUNT, 1),
            mk_item(697, 0, 0),
        ]
    } else {
        [mk_item(413, EF_AMOUNT, 1), mk_item(2441, 0, 0), mk_item(2442, 0, 0)]
    };
    let raw = fill_combine(w, ht, 22, &alq_items).encode(MSG_COMBINE_ITEM_ALQUIMIA_OPCODE, ht as i16, 0);
    with_ctx(w, data, use_soa, |ctx| exec_msg_combine_alquimia(ctx, sink, ht, &raw));

    // 6. Extracao (MSG_Sell.MyPos)
    set_carry_slot(w, c, 25, mk_item(158, EF_SANC, 9));
    set_carry_slot(w, c, 56, mk_item(1774, 0, 0));
    let mut sm_raw = MsgSellWire {
        id: c as i16,
        client_tick: 0,
        target_id: 0,
        my_type: 0,
        my_pos: 25,
    }
    .encode();
    let op = MSG_COMBINE_ITEM_EXTRACAO_OPCODE.to_le_bytes();
    sm_raw[4] = op[0];
    sm_raw[5] = op[1];
    with_ctx(w, data, use_soa, |ctx| exec_msg_combine_extracao(ctx, sink, c, &sm_raw));

    // 7. Lindy
    w.mobs[arch_c].extra.class_master = CLASS_MASTER_ARCH;
    w.mobs[arch_c].mob.current_score.level = if round.is_multiple_of(2) { 354 } else { 369 };
    w.mobs[arch_c].extra.arch_quests[2] = 0;
    w.mobs[arch_c].extra.arch_quests[3] = 0;
    w.mobs[arch_c].extra.fame = 10;
    let raw = fill_combine(
        w,
        arch_c,
        26,
        &[
            mk_item(413, EF_AMOUNT, 10),
            mk_item(413, EF_AMOUNT, 10),
            mk_item(4127, EF_AMOUNT, 1),
            mk_item(413, EF_AMOUNT, 1),
            mk_item(413, EF_AMOUNT, 1),
            mk_item(413, EF_AMOUNT, 1),
            mk_item(413, EF_AMOUNT, 1),
        ],
    )
    .encode(MSG_COMBINE_ITEM_LINDY_OPCODE, arch_c as i16, 0);
    with_ctx(w, data, use_soa, |ctx| exec_msg_combine_lindy(ctx, sink, arch_c, &raw));

    // 8. Shany
    let raw = fill_combine(
        w,
        cel_c,
        33,
        &[
            mk_item(540, EF_SANC, 9),
            mk_item(541, EF_SANC, 9),
            mk_item(540, 0, 0),
            mk_item(413, 0, 0),
            mk_item(413, 0, 0),
            mk_item(413, 0, 0),
            mk_item(413, 0, 0),
        ],
    )
    .encode(MSG_COMBINE_ITEM_SHANY_OPCODE, cel_c as i16, 0);
    with_ctx(w, data, use_soa, |ctx| exec_msg_combine_shany(ctx, sink, cel_c, &raw));
}

fn dispatch_round_ehre_odin(
    w: &mut Slice17WorldBuffers,
    sink: &mut Slice17BenchSink,
    data: &Slice17GameData,
    use_soa: bool,
    cel_c: usize,
    round: usize,
) {
    // 9. Ehre
    w.mobs[cel_c].extra.class_master = CLASS_MASTER_CELESTIAL;
    w.mobs[cel_c].mob.exp = NEXT_LEVEL_CELESTIAL[175] + 6_000_000;
    w.mobs[cel_c].mob.current_score.level = 175;
    w.mobs[cel_c].mob.coin = 1_000_000_000;
    let ehre_buf: [Item; 3];
    let ehre_list: &[Item] = match 1 + (round % 8) {
        1 => {
            ehre_buf = [mk_item(697, 0, 0), mk_item(697, 0, 0), mk_item(801, EF_SANC, 9)];
            &ehre_buf
        }
        2 => {
            ehre_buf = [mk_item(5110, 0, 0), mk_item(5111, 0, 0), mk_item(413, EF_AMOUNT, 10)];
            &ehre_buf
        }
        rec @ (3 | 4) => {
            ehre_buf = [
                mk_item(661, 0, 0),
                mk_item(662, 0, 0),
                mk_item(if rec == 3 { 633 } else { 3464 }, EF_SANC, 9),
            ];
            &ehre_buf
        }
        5 => {
            ehre_buf = [mk_item(697, 0, 0), mk_item(697, 0, 0), mk_item(3338, EF_SANC, 7)];
            &ehre_buf
        }
        rec @ (6 | 7) => {
            ehre_buf = [
                mk_item(2360, 0, 0),
                mk_item(if rec == 6 { 4190 } else { 4899 }, 0, 0),
                Item::empty(),
            ];
            &ehre_buf[..2]
        }
        _ => {
            ehre_buf = [
                mk_item((2441 + (round % 4)) as i16, 0, 0),
                mk_item((2441 + ((round + 1) % 4)) as i16, 0, 0),
                mk_item((2441 + ((round + 2) % 4)) as i16, 0, 0),
            ];
            &ehre_buf
        }
    };
    let raw = fill_combine(w, cel_c, 40, ehre_list).encode(MSG_COMBINE_ITEM_EHRE_OPCODE, cel_c as i16, 0);
    with_ctx(w, data, use_soa, |ctx| exec_msg_combine_ehre(ctx, sink, cel_c, &raw));

    // 10. Odin
    w.mobs[cel_c].extra.class_master = CLASS_MASTER_CELESTIAL;
    w.mobs[cel_c].mob.current_score.level = 39;
    w.mobs[cel_c].extra.celestial_quests[0] = 0;
    w.mobs[cel_c].mob.equip[15] = mk_item(3191, EF_SANC, 1);
    let mut s15 = mk_item(811, 0, 0);
    let _ = set_item_sanc(&mut s15, 15, 0);
    let mut s11 = mk_item(801, 0, 0);
    let _ = set_item_sanc(&mut s11, (11 + (round % 4)) as i32, 1);
    let mut odin_buf = [Item::empty(); 7];
    let odin_len: usize = match round % 12 {
        1 => {
            odin_buf = [
                mk_item(2491, EF_SANC, 9),
                s15,
                mk_item(542, 0, 0),
                mk_item(5334, 0, 0),
                mk_item(5335, 0, 0),
                mk_item(5336, 0, 0),
                mk_item(5337, 0, 0),
            ];
            7
        }
        2 => {
            odin_buf = [
                mk_item(4043, 0, 0),
                mk_item(4043, 0, 0),
                s11,
                mk_item(5334, 0, 0),
                mk_item(5335, 0, 0),
                mk_item(5336, 0, 0),
                mk_item(5337, 0, 0),
            ];
            7
        }
        0 => {
            odin_buf[0] = mk_item(412, 0, 0);
            1
        }
        rec => {
            let ids: [i16; 7] = match rec {
                3 => [413; 7],
                4 => [4127, 4127, 5135, 5113, 5129, 5112, 5110],
                5 => [5125, 5115, 5111, 5112, 5120, 5128, 5119],
                10 => [421, 422, 423, 424, 425, 426, 427],
                11 => [4127, 4127, 5135, 413, 413, 413, 413],
                _ => [5126, 5127, 5121, 5114, 5125, 5111, 5118],
            };
            for k in 0..7 {
                odin_buf[k] = mk_item(ids[k], 0, 0);
            }
            7
        }
    };
    let raw = fill_combine(w, cel_c, 43, &odin_buf[..odin_len]).encode(MSG_COMBINE_ITEM_ODIN_OPCODE, cel_c as i16, 0);
    with_ctx(w, data, use_soa, |ctx| exec_msg_combine_odin(ctx, sink, cel_c, &raw));
}

fn run_one_seed(
    w: &mut Slice17WorldBuffers,
    sink: &mut Slice17BenchSink,
    data: &Slice17GameData,
    seed: u32,
    use_soa: bool,
) -> u64 {
    w.setup_seed(seed);
    sink.reset(100_000, PLAYER_COUNT);

    for round in 0..128usize {
        w.ws.current_time += 50;
        sink.current_time = w.ws.current_time;
        let c = 1 + (xorshift32(&mut w.seed_rng) % 24) as usize;
        let arch_c = 1 + (c % 8) * 3;
        let cel_c = 3 + (c % 8) * 3;
        w.mobs[c].mob.coin = 1_000_000_000;
        w.mobs[arch_c].mob.coin = 1_000_000_000;
        w.mobs[cel_c].mob.coin = 1_000_000_000;

        dispatch_round_basic(w, sink, data, use_soa, c, round);
        dispatch_round_craft(w, sink, data, use_soa, c, arch_c, cel_c, round);
        dispatch_round_ehre_odin(w, sink, data, use_soa, cel_c, round);
    }

    let mut ibuf = [0u8; ITEM_SIZE];
    for c in 1..=PLAYER_COUNT {
        let m = &w.mobs[c];
        sink.hash_i32(m.mob.coin);
        sink.hash_bytes(&m.mob.exp.to_le_bytes());
        sink.hash_i32(i32::from(m.mob.base_score.level));
        sink.hash_i32(i32::from(m.extra.soul));
        sink.hash_i32(m.extra.fame);
        sink.hash_i32(i32::from(m.extra.arch_quests[2]));
        sink.hash_i32(i32::from(m.extra.arch_quests[3]));
        sink.hash_i32(i32::from(m.extra.celestial_quests[0]));
        hash_item(sink, &m.mob.equip[15], &mut ibuf);
        for slot in 0..MAX_CARRY {
            hash_item(sink, &m.mob.carry[slot], &mut ibuf);
        }
    }
    sink.hash
}

/// Runs the deterministic Slice 17 crafting & combine workload over `seeds x reps`.
#[must_use]
pub fn run_workload_slice17(data: &Slice17GameData, seeds: u32, reps: u32, use_soa: bool) -> (Vec<u64>, u64) {
    let mut w = Slice17WorldBuffers::new(data, use_soa);
    let mut sink = Slice17BenchSink::new();
    let mut digests = vec![0u64; seeds as usize];
    let mut combined = 0xcbf2_9ce4_8422_2325u64;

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
