//! Deterministic `tmsrv-core` Slice 20 workload matching `legacy_tmsrv_slice20_bench.cpp`.

use dbsrv_core::protocol::account_codec::{encode_item, encode_score};
use dbsrv_core::protocol::types::{Item, ItemEffect};
use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL, ITEM_SIZE, SCORE_SIZE};

use crate::packets::world_wire::{
    MSG_NO_VIEW_MOB_OPCODE, MSG_QUEST_OPCODE, MSG_REQ_RANKING_OPCODE, MsgWorldParm2Wire, MsgWorldParmWire,
};
use crate::systems::quest_router::exec_msg_quest;
use crate::systems::world_misc::{
    exec_msg_change_city, exec_msg_no_view_mob, exec_msg_req_ranking, exec_msg_req_teleport,
};
use crate::tables::MAX_USER;
use crate::tables::effects::EF_AMOUNT;
pub use crate::workload_slice20_data::Slice20GameData;
use crate::workload_slice20_setup::{PLAYER_COUNT, Slice20WorldBuffers, with_ctx, xorshift32};
use crate::workload_slice20_sink::Slice20BenchSink;

const CITY_XY: [(i32, i32); 6] = [
    (2100, 2100),
    (2480, 1710),
    (2460, 2000),
    (3650, 3120),
    (1050, 1720),
    (500, 500),
];
const PORTALS: [(i32, i32); 5] = [(2116, 2100), (2480, 1716), (1044, 1724), (1964, 1772), (2101, 2101)];

fn prep_quest_round(w: &mut Slice20WorldBuffers, use_soa: bool, round: usize, c: usize, peer: usize) {
    w.mobs[c].mob.carry[..8].fill(Item::empty());
    w.mobs[c].mob.coin = 50_000_000;
    w.mobs[c].leader = 0;
    w.mobs[c].party_list[0] = if round.is_multiple_of(2) { peer as i16 } else { 0 };
    w.mobs[c].extra.class_master = CLASS_MASTER_MORTAL;

    match round % 22 {
        0 => {
            w.mobs[c].mob.equip[14].index = 2360;
            w.mobs[c].mob.equip[14].effects[0] = ItemEffect::default();
            w.mobs[c].mob.equip[14].effects[1] = ItemEffect {
                effect: 79,
                value: (10 + (round % 5)) as u8,
            };
        }
        2 => w.mobs[c].extra.mortal_quests[1] = 0,
        q @ 3..=7 => {
            const LVLS: [i16; 5] = [80, 150, 210, 290, 330];
            const TKTS: [i16; 5] = [4038, 4039, 4040, 4041, 4042];
            let qi = q - 3;
            w.mobs[c].mob.current_score.level = LVLS[qi];
            w.mobs[c].mob.carry[0] = Item::new(
                TKTS[qi],
                [
                    ItemEffect {
                        effect: EF_AMOUNT,
                        value: 2,
                    },
                    ItemEffect::default(),
                    ItemEffect::default(),
                ],
            );
        }
        8 => {
            if round.is_multiple_of(2) {
                w.mobs[c].mob.equip[13].index = if round.is_multiple_of(4) { 447 } else { 692 };
            } else {
                w.mobs[c].mob.equip[13].index = 0;
                w.mobs[c].mob.carry[1] = Item::new(
                    419,
                    [
                        ItemEffect { effect: 61, value: 10 },
                        ItemEffect::default(),
                        ItemEffect::default(),
                    ],
                );
                w.mobs[c].mob.carry[2] = Item::new(
                    420,
                    [
                        ItemEffect { effect: 61, value: 10 },
                        ItemEffect::default(),
                        ItemEffect::default(),
                    ],
                );
            }
        }
        9 => {
            w.mobs[c].mob.equip[13].index = (448 + (round % 3)) as i16;
            w.mobs[c].extra.circle = 0;
        }
        q @ 10..=13 => {
            const IDS: [i16; 4] = [451, 452, 453, 524];
            let s = q - 10;
            w.mobs[c].mob.current_score.level = 20;
            w.mobs[c].extra.mortal_quests[0] = s as i8;
            w.mobs[c].mob.carry[0] = Item::new(IDS[s], [ItemEffect::default(); 3]);
        }
        14 => w.mobs[c].mob.current_score.level = 120,
        15 => {
            w.mobs[c].mob.current_score.level = 120;
            w.mobs[c].mob.equip[13].index = 4080;
            w.mobs[c].mob.equip[15].index = 0;
        }
        16 | 17 => w.mobs[c].mob.current_score.level = 220,
        18 => {
            w.mobs[c].extra.class_master = CLASS_MASTER_ARCH;
            w.mobs[c].mob.base_score.level = 120;
            w.mobs[c].mob.equip[15].index = 0;
        }
        _ => {}
    }
    if use_soa && let Some(ws) = w.wq_soa.as_mut() {
        for (slot, item) in w.mobs[c].mob.carry.iter().enumerate().take(8) {
            ws.update_carry_slot(c, slot, item.index);
        }
    }
}

fn dispatch_round(
    w: &mut Slice20WorldBuffers,
    sink: &mut Slice20BenchSink,
    data: &Slice20GameData,
    use_soa: bool,
    round: usize,
) {
    w.ws.current_time += 50;
    sink.current_time = w.ws.current_time;
    let r = xorshift32(&mut w.seed_rng);
    let c = 1 + (r as usize % 20);
    let mut peer = 1 + ((r >> 5) as usize % 20);
    if peer == c {
        peer = (c % 20) + 1;
    }

    // 1. ChangeCity
    {
        let (ox, oy) = (w.mobs[c].target_x, w.mobs[c].target_y);
        w.mob_grid.set(ox, oy, 0);
        let (nx, ny) = CITY_XY[round % 6];
        w.mobs[c].target_x = nx;
        w.mobs[c].target_y = ny;
        w.mob_grid.set(nx, ny, c as u16);
        if use_soa && let Some(ws) = w.wq_soa.as_mut() {
            ws.update_mob_pos(c, nx, ny, true);
        }
        with_ctx(w, data, use_soa, |ctx| exec_msg_change_city(ctx, sink, c));
        w.mob_grid.set(nx, ny, 0);
        w.mobs[c].target_x = ox;
        w.mobs[c].target_y = oy;
        w.mob_grid.set(ox, oy, c as u16);
        if use_soa && let Some(ws) = w.wq_soa.as_mut() {
            ws.update_mob_pos(c, ox, oy, true);
        }
    }

    // 2. NoViewMob
    let parm = match round % 5 {
        0 => 0,
        1 => 23,
        2 => (MAX_USER + 1) as i32,
        _ => peer as i32,
    };
    let nv = MsgWorldParmWire { id: c as i16, parm }.encode(MSG_NO_VIEW_MOB_OPCODE, w.ws.current_time);
    with_ctx(w, data, use_soa, |ctx| exec_msg_no_view_mob(ctx, sink, c, &nv));

    // 3. ReqRanking
    if round.is_multiple_of(4) {
        w.mobs[c].mob.guild_level = 9;
        w.mobs[peer].mob.guild_level = 9;
        let p2 = ((round / 4) % 4) as i32;
        let rk = MsgWorldParm2Wire {
            id: c as i16,
            parm1: peer as i32,
            parm2: p2,
        }
        .encode(MSG_REQ_RANKING_OPCODE, w.ws.current_time);
        with_ctx(w, data, use_soa, |ctx| exec_msg_req_ranking(ctx, sink, c, &rk));
        w.session_state.ext[peer].ranking_target = c as i32;
        w.session_state.ext[peer].ranking_type = p2;
        let ack = MsgWorldParm2Wire {
            id: c as i16,
            parm1: peer as i32,
            parm2: 4,
        }
        .encode(MSG_REQ_RANKING_OPCODE, w.ws.current_time);
        with_ctx(w, data, use_soa, |ctx| exec_msg_req_ranking(ctx, sink, c, &ack));
    } else {
        let rk = MsgWorldParm2Wire {
            id: c as i16,
            parm1: peer as i32,
            parm2: (round % 4) as i32,
        }
        .encode(MSG_REQ_RANKING_OPCODE, w.ws.current_time);
        with_ctx(w, data, use_soa, |ctx| exec_msg_req_ranking(ctx, sink, c, &rk));
    }

    // 4. ReqTeleport
    {
        let (ox, oy) = (w.mobs[c].target_x, w.mobs[c].target_y);
        w.mob_grid.set(ox, oy, 0);
        let (nx, ny) = PORTALS[round % 5];
        w.mobs[c].target_x = nx;
        w.mobs[c].target_y = ny;
        w.mob_grid.set(nx, ny, c as u16);
        w.mobs[c].mob.coin = if round.is_multiple_of(9) { 100 } else { 50_000_000 };
        with_ctx(w, data, use_soa, |ctx| exec_msg_req_teleport(ctx, sink, c));
        w.mob_grid.set(nx, ny, 0);
        w.mobs[c].target_x = ox;
        w.mobs[c].target_y = oy;
        w.mob_grid.set(ox, oy, c as u16);
    }

    // 5. MSG_Quest
    prep_quest_round(w, use_soa, round, c, peer);
    if round.is_multiple_of(19) {
        w.users[c].trade_mode = 1;
    }
    if round.is_multiple_of(23) {
        w.session_state.ext[c].trade_opponent_id = peer as i32;
    }
    let qm = MsgWorldParm2Wire {
        id: c as i16,
        parm1: (MAX_USER + (round % 22)) as i32,
        parm2: i32::from(!round.is_multiple_of(3)),
    }
    .encode(MSG_QUEST_OPCODE, w.ws.current_time);
    with_ctx(w, data, use_soa, |ctx| exec_msg_quest(ctx, sink, c, &qm));
    w.users[c].trade_mode = 0;
    w.session_state.ext[c].trade_opponent_id = 0;
}

pub(crate) fn run_one_seed(
    w: &mut Slice20WorldBuffers,
    sink: &mut Slice20BenchSink,
    data: &Slice20GameData,
    seed: u32,
    use_soa: bool,
) -> u64 {
    w.setup_seed(sink, seed, use_soa);
    sink.reset(w.ws.current_time, PLAYER_COUNT);
    for round in 0..128 {
        dispatch_round(w, sink, data, use_soa, round);
    }

    let mut ibuf = [0u8; ITEM_SIZE];
    let mut sbuf = [0u8; SCORE_SIZE];
    for c in 1..=PLAYER_COUNT {
        sink.hash_i32(i32::from(w.mobs[c].mob.merchant));
        sink.hash_i32(w.mobs[c].mob.coin);
        sink.hash_i32(w.mobs[c].quest_flag);
        sink.hash_i32(i32::from(w.mobs[c].extra.mortal_quests[0]));
        sink.hash_i32(i32::from(w.mobs[c].extra.mortal_quests[1]));
        sink.hash_i32(i32::from(w.mobs[c].extra.circle));
        sink.hash_i32(w.session_state.ext[c].ranking_target);
        sink.hash_i32(w.session_state.ext[c].ranking_type);
        sink.hash_i32(i32::from(w.mobs[c].mob.score_bonus));
        sink.hash_i32(i32::from(w.mobs[c].mob.special_bonus));
        sink.hash_i32(w.mobs[c].mob.learned_skill[0] as i32);
        encode_score(&w.mobs[c].mob.base_score, &mut sbuf);
        sink.hash_bytes(&sbuf);
        encode_score(&w.mobs[c].mob.current_score, &mut sbuf);
        sink.hash_bytes(&sbuf);
        for it in &w.mobs[c].mob.equip {
            encode_item(it, &mut ibuf);
            sink.hash_bytes(&ibuf);
        }
        for it in &w.mobs[c].mob.carry {
            encode_item(it, &mut ibuf);
            sink.hash_bytes(&ibuf);
        }
    }
    sink.hash_i32(w.mobs[MAX_USER + 22].mob.exp as i32);
    sink.hash
}

/// Runs `seeds * reps` deterministic Slice 20 rounds returning per-seed digests and combined FNV-1a hash.
#[must_use]
pub fn run_workload_slice20(data: &Slice20GameData, seeds: u32, reps: u32, use_soa: bool) -> (Vec<u64>, u64) {
    let mut w = Slice20WorldBuffers::new(use_soa);
    let mut sink = Slice20BenchSink::new();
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
