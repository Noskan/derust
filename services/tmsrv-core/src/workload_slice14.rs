//! Deterministic `tmsrv-core` Slice 14 combat workload matching `legacy_tmsrv_slice14_bench.cpp`.

use crate::packets::attack_wire::{MSG_ATTACK_TWO_OPCODE, MSG_ATTACK_TWO_SIZE};
use crate::packets::{MSG_ATTACK_ONE_SIZE, MSG_ATTACK_SIZE, wr_i16, wr_i32, wr_u16};
use crate::systems::attack::exec_msg_attack;
use crate::systems::attack_state::AttackContext;
use crate::systems::session_state::SessionContext;
use crate::systems::world_event_state::WorldEventContext;
use crate::tables::db_message_tables::SKIPCHECKTICK;
use crate::tables::{HitRateTable, MAX_GUILDZONE, MAX_TARGET, MSG_ATTACK_ONE_OPCODE, MSG_ATTACK_OPCODE};
pub use crate::workload_slice14_data::Slice14GameData;
use crate::workload_slice14_setup::{NPC_COUNT, PLAYER_COUNT, Slice14WorldBuffers};
use crate::workload_slice14_sink::Slice14BenchSink;

#[allow(clippy::too_many_arguments)]
#[inline]
fn mk_attack(
    w: &Slice14WorldBuffers,
    conn: usize,
    skill: i16,
    dam0: i32,
    targets: usize,
    size: usize,
    motion: u8,
    tick: u32,
) -> [u8; MSG_ATTACK_SIZE] {
    let mut out = [0u8; MSG_ATTACK_SIZE];
    let msg_type = if size == MSG_ATTACK_ONE_SIZE {
        MSG_ATTACK_ONE_OPCODE
    } else if size == MSG_ATTACK_TWO_SIZE {
        MSG_ATTACK_TWO_OPCODE
    } else {
        MSG_ATTACK_OPCODE
    };
    let px = w.mobs[conn].target_x as u16;
    let py = w.mobs[conn].target_y as u16;
    wr_u16(&mut out, 0, size as u16);
    wr_i16(&mut out, 4, msg_type);
    wr_i16(&mut out, 6, conn as i16);
    out[8..12].copy_from_slice(&tick.to_le_bytes());
    wr_u16(&mut out, 34, px);
    wr_u16(&mut out, 36, py);
    wr_u16(&mut out, 38, px);
    wr_u16(&mut out, 40, py);
    wr_u16(&mut out, 42, conn as u16);
    out[46] = motion;
    wr_i16(&mut out, 56, skill);
    for t in 0..targets.min(MAX_TARGET) {
        let tid = if t % 2 == 0 {
            w.npcs[t]
        } else {
            w.players[(t + 1) % PLAYER_COUNT]
        };
        let base = 60 + t * 8;
        wr_u16(&mut out, base, tid as u16);
        wr_i32(&mut out, base + 4, dam0);
    }
    out
}

#[inline(never)]
fn dispatch_attack(
    w: &mut Slice14WorldBuffers,
    data: &Slice14GameData,
    hit_rates: &HitRateTable,
    sink: &mut Slice14BenchSink,
    conn: usize,
    raw: &[u8],
    use_soa: bool,
) {
    let mut wctx = WorldEventContext {
        mobs: &mut w.mobs,
        users: &mut w.users,
        ground_items: &mut w.ground_items,
        mob_grid: &mut w.mob_grid,
        item_grid: &mut w.item_grid,
        heights: &w.heights,
        item_list: &data.items,
        lang: &data.lang,
        guild_names: &mut w.guild_names,
        rejects: &mut w.rejects,
        guild_info: &mut w.guild_info,
        guild_war: &mut w.guild_war,
        guild_ally: &mut w.guild_ally,
        pista: &mut w.pista,
        charged_guild_list: &w.charged_guild_list,
        tax_charge_scratch: [(0i32, 0i32, 0i32); MAX_GUILDZONE],
        state: &mut w.ws,
        broadcast_soa: w.broadcast_soa.as_mut(),
        event_soa: None,
        rng: &mut w.rng,
        use_soa,
    };
    let mut sctx = SessionContext {
        world: &mut wctx,
        attr: &data.attr,
        spells: &data.spells,
        session: &mut w.session_state,
        soa: None,
    };
    let mut actx = AttackContext {
        sess: &mut sctx,
        state: &mut w.attack_state,
        npc_soa: w.npc_soa.as_mut(),
    };
    exec_msg_attack(&mut actx, sink, hit_rates, conn, raw);
}

/// Executes `seeds * reps` iterations matching `legacy_tmsrv_slice14_bench.cpp` bit-for-bit.
pub fn run_workload_slice14(data: &Slice14GameData, seeds: u32, reps: u32, use_soa: bool) -> (Vec<u64>, u64) {
    let mut w = Slice14WorldBuffers::new(use_soa);
    let mut sink = Slice14BenchSink::new();
    let hit_rates = HitRateTable::new();
    let mut digests = Vec::with_capacity(seeds as usize);
    let mut combined = 0xcbf2_9ce4_8422_2325u64;
    let skip = SKIPCHECKTICK as u32;
    let elem_skills: [i16; 12] = [2, 4, 7, 17, 23, 32, 34, 36, 49, 55, 79, 86];

    for r in 0..reps {
        combined = 0xcbf2_9ce4_8422_2325u64;
        for s in 0..seeds {
            w.setup_seed(data, s, use_soa);
            sink.reset(w.ws.current_time, &w.players);

            for _round in 0..10 {
                for p in 0..PLAYER_COUNT {
                    let c = w.players[p];
                    let a1 = mk_attack(&w, c, -1, -2, 1, MSG_ATTACK_ONE_SIZE, 0, skip);
                    dispatch_attack(
                        &mut w,
                        data,
                        &hit_rates,
                        &mut sink,
                        c,
                        &a1[..MSG_ATTACK_ONE_SIZE],
                        use_soa,
                    );

                    let a2 = mk_attack(&w, c, -1, -2, 2, MSG_ATTACK_TWO_SIZE, 0, skip);
                    dispatch_attack(
                        &mut w,
                        data,
                        &hit_rates,
                        &mut sink,
                        c,
                        &a2[..MSG_ATTACK_TWO_SIZE],
                        use_soa,
                    );

                    let aa = mk_attack(&w, c, -1, -2, 6, MSG_ATTACK_SIZE, 0, skip);
                    dispatch_attack(&mut w, data, &hit_rates, &mut sink, c, &aa, use_soa);
                }

                for (idx_s, &sk) in elem_skills.iter().enumerate() {
                    let c = w.players[idx_s % PLAYER_COUNT];
                    w.mobs[c].mob.class = if sk / 24 <= 3 { (sk / 24) as u8 } else { 0 };
                    let motion = if sk == 32 || sk == 34 || sk == 36 { 254 } else { 0 };
                    let pkt = mk_attack(&w, c, sk, -1, 6, MSG_ATTACK_SIZE, motion, skip);
                    dispatch_attack(&mut w, data, &hit_rates, &mut sink, c, &pkt, use_soa);
                }

                let fm = w.players[1];
                w.mobs[fm].mob.class = 1;
                for sk in [25i16, 27, 29, 31, 41, 42, 44, 47] {
                    let pkt = mk_attack(&w, fm, sk, -1, 4, MSG_ATTACK_SIZE, 0, skip);
                    dispatch_attack(&mut w, data, &hit_rates, &mut sink, fm, &pkt, use_soa);
                }
                let bm = w.players[2];
                w.mobs[bm].mob.class = 2;
                for sk in [56i16, 64] {
                    let pkt = mk_attack(&w, bm, sk, -1, 2, MSG_ATTACK_SIZE, 0, skip);
                    dispatch_attack(&mut w, data, &hit_rates, &mut sink, bm, &pkt, use_soa);
                }
                let ht = w.players[3];
                w.mobs[ht].mob.class = 3;
                for _rep in 0..5 {
                    let inv = mk_attack(&w, ht, 75, -1, 1, MSG_ATTACK_SIZE, 0, skip);
                    dispatch_attack(&mut w, data, &hit_rates, &mut sink, ht, &inv, use_soa);
                }
                let fl = mk_attack(&w, ht, 76, -1, 2, MSG_ATTACK_SIZE, 0, skip);
                dispatch_attack(&mut w, data, &hit_rates, &mut sink, ht, &fl, use_soa);
                let gd = mk_attack(&w, ht, 85, -1, 1, MSG_ATTACK_SIZE, 0, skip);
                dispatch_attack(&mut w, data, &hit_rates, &mut sink, ht, &gd, use_soa);

                let tk = w.players[0];
                w.mobs[tk].mob.class = 0;
                for sk in [6i16, 22, 30, 98, 102] {
                    let pkt = mk_attack(&w, tk, sk, -1, 2, MSG_ATTACK_SIZE, 0, skip);
                    dispatch_attack(&mut w, data, &hit_rates, &mut sink, tk, &pkt, use_soa);
                }
                let dead = w.players[5];
                w.mobs[dead].mob.current_score.hp = 0;
                let res = mk_attack(&w, dead, 99, -1, 1, MSG_ATTACK_SIZE, 0, skip);
                dispatch_attack(&mut w, data, &hit_rates, &mut sink, dead, &res, use_soa);

                let g = w.players[6];
                w.session_state.ext[g].last_attack_tick = (w.ws.current_time as i32) - 200;
                let tchk = mk_attack(&w, g, -1, -2, 1, MSG_ATTACK_ONE_SIZE, 0, w.ws.current_time);
                dispatch_attack(
                    &mut w,
                    data,
                    &hit_rates,
                    &mut sink,
                    g,
                    &tchk[..MSG_ATTACK_ONE_SIZE],
                    use_soa,
                );
                w.session_state.ext[g].last_attack_tick = SKIPCHECKTICK;

                w.users[g].trade_mode = 1;
                dispatch_attack(
                    &mut w,
                    data,
                    &hit_rates,
                    &mut sink,
                    g,
                    &tchk[..MSG_ATTACK_ONE_SIZE],
                    use_soa,
                );
                w.users[g].trade_mode = 0;
            }

            for i in 0..PLAYER_COUNT {
                let c = w.players[i];
                sink.hash_i32(w.mobs[c].mob.current_score.hp);
                sink.hash_i32(w.mobs[c].mob.current_score.mp);
                sink.hash_i32(w.users[c].req_hp);
                sink.hash_i32(w.users[c].req_mp);
                sink.hash_i32(w.mobs[c].mob.coin);
                sink.hash_i32(w.users[c].num_error);
                sink.hash_i32(i32::from(w.mobs[c].affect[0].kind));
                sink.hash_i32(i32::from(w.mobs[c].affect[1].kind));
            }
            for n in 0..32.min(NPC_COUNT) {
                let npc = w.npcs[n];
                sink.hash_i32(w.mobs[npc].mob.current_score.hp);
                sink.hash_i32(w.mobs[npc].mode);
                sink.hash_i32(i32::from(w.mobs[npc].current_target));
            }

            if r == 0 {
                digests.push(sink.hash);
            }
            combined ^= sink.hash;
            combined = combined.wrapping_mul(0x0100_0000_01b3);
        }
    }
    (digests, combined)
}
