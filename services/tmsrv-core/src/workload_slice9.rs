//! Slice 9 (`ItemSpawnSystem`) A/B differential parity & benchmark harness.

pub use crate::workload_slice9_data::Slice9GameData;

use dbsrv_core::prng::Fnv1a64;

use crate::systems::item_bonus::{set_item_bonus, set_item_bonus2};
use crate::systems::item_combine::{combine_items, combine_treasure_map, do_item_level, set_circlet_sub_god};
use crate::systems::item_spawn::{create_item, create_treasure_box, process_decay_item, put_item};
use crate::tables::effects::{EF_DAMAGE, EF_SANC};
use crate::tables::item_spawn_tables::EF_GRADE0;
use crate::tables::{MAX_CARGO, MAX_CARRY, STATE_CLOSED, STATE_OPEN};
use crate::workload_slice9_data::{K_BONUS_POOL, K_BONUS2_POOL, item_to_c_bytes, mk_item};
use crate::workload_slice9_setup::Slice9Workspace;
use crate::workload_slice9_sink::Slice9BenchSink;

fn hash_final_state(ws: &Slice9Workspace, h: &mut Fnv1a64) {
    h.write_i32(ws.state.item_count);
    h.write_i32(ws.state.bonus_diag.d_level);
    h.write_i32(ws.state.bonus_diag.d_level1);
    h.write_i32(ws.state.bonus_diag.d_level2);
    for &i in &ws.player_slots {
        h.write_bytes(&item_to_c_bytes(&ws.mobs[i].mob.equip[1]));
        for slot in ws.mobs[i].mob.carry.iter().take(16) {
            h.write_bytes(&item_to_c_bytes(slot));
        }
        for slot in ws.users[i].cargo.iter().take(8) {
            h.write_bytes(&item_to_c_bytes(slot));
        }
        for &q in &ws.mobs[i].extra.celestial_quests {
            h.write_u8(q as u8);
        }
    }
    for g in ws.ground_items.iter().take(620).skip(500) {
        h.write_i32(g.mode);
        h.write_i32(g.pos_x);
        h.write_i32(g.pos_y);
        h.write_i32(g.delay);
        h.write_bytes(&item_to_c_bytes(&g.item));
    }
}

fn run_seed(ws: &mut Slice9Workspace, data: &Slice9GameData, seed: u32, use_soa: bool) -> u64 {
    ws.setup_seed_world(seed, use_soa);
    let mut sink = Slice9BenchSink::new(ws.sock_active, 123_456);

    for rep in 0..8usize {
        // S1: SetItemBonus x 250
        for n in 0..250usize {
            let id = K_BONUS_POOL[(n + rep + seed as usize) % K_BONUS_POOL.len()];
            let mut it = mk_item(id, 0, 0, 0, 0, 0, 0);
            if n.is_multiple_of(5) {
                it.effects[0].effect = EF_GRADE0 + (n % 6) as u8;
                it.effects[0].value = (n % 8) as u8;
            }
            let lvl = 10 + ((n as i32 * 17) % 340);
            let a3 = i32::from(n.is_multiple_of(4));
            let bonus = (n as i32 % 4) * 8;
            let diag = set_item_bonus(&mut it, lvl, a3, bonus, &data.items, &mut ws.rng, use_soa);
            ws.state.bonus_diag = diag;
            sink.hash.write_bytes(&item_to_c_bytes(&it));
            sink.hash.write_i32(diag.d_level);
            sink.hash.write_i32(diag.d_level1);
            sink.hash.write_i32(diag.d_level2);
        }

        // S2: SetItemBonus2 x 80
        for n in 0..80usize {
            let id = K_BONUS2_POOL[(n + rep) % K_BONUS2_POOL.len()];
            let mut it = if n.is_multiple_of(3) {
                mk_item(id, EF_SANC, (n % 8) as u8, 0, 0, 0, 0)
            } else {
                mk_item(id, 0, 0, 0, 0, 0, 0)
            };
            if id == 104 && n.is_multiple_of(2) {
                it.effects[0].effect = EF_DAMAGE;
                it.effects[0].value = 40;
            }
            set_item_bonus2(&mut it, &data.items, &mut ws.rng, use_soa);
            sink.hash.write_bytes(&item_to_c_bytes(&it));
        }

        // S3: PutItem x 40
        let c_put = ws.player_slots[0];
        ws.mobs[c_put].mob.carry.fill(mk_item(0, 0, 0, 0, 0, 0, 0));
        ws.with_ctx(data, use_soa, |ctx| {
            for n in 0..40usize {
                let it = if n.is_multiple_of(3) {
                    mk_item(412, 61, 5, 0, 0, 0, 0)
                } else {
                    mk_item(100, 0, 0, 0, 0, 0, 0)
                };
                let ok = put_item(ctx, &mut sink, c_put, &it, n.is_multiple_of(3));
                sink.hash.write_i32(i32::from(ok));
            }
        });

        // S4: CreateItem + CreateTreasureBox + ProcessDecayItem x 60 ticks
        ws.with_ctx(data, use_soa, |ctx| {
            for n in 0..24i32 {
                let it = if n == 23 {
                    mk_item(1727, 0, 0, 0, 0, 0, 0)
                } else {
                    mk_item(412, 0, 0, 0, 0, 0, 0)
                };
                let ok = create_item(
                    ctx,
                    &mut sink,
                    2210 + (n / 3),
                    1805 + (n % 3),
                    &it,
                    n % 4,
                    if n % 6 == 0 { 2 } else { 1 },
                );
                sink.hash.write_i32(i32::from(ok));
            }
            for slot in 501..530usize {
                if ctx.world.ground_items[slot].mode == 1 {
                    ctx.world.ground_items[slot].delay = slot as i32 % 3;
                    if slot == 515 {
                        ctx.world.ground_items[slot].decay = -1;
                    }
                }
            }
            for t in 0..4i32 {
                let box_item = mk_item(420, 0, 0, 0, 0, 0, 0);
                let ok = create_treasure_box(ctx, &mut sink, 2230 + t, 1810, &box_item, t % 4, STATE_CLOSED);
                sink.hash.write_i32(i32::from(ok));
            }
            for _tick in 0..60 {
                process_decay_item(ctx, &mut sink);
            }
            sink.hash.write_i32(ctx.state.item_count);
        });

        // S5: UpdateItem x 6
        for g in 1..=5usize {
            let next_st = if ws.ground_items[g].state == STATE_OPEN {
                STATE_CLOSED
            } else {
                STATE_OPEN
            };
            let (ok, h, st) = ws.call_update_world_item(data, &mut sink, g, next_st);
            sink.hash.write_i32(ok);
            sink.hash.write_i32(h);
            sink.hash.write_i32(st);
        }
        ws.ground_items[6].mode = 2;
        ws.ground_items[6].state = STATE_OPEN;
        ws.ground_items[6].grid_charge = 12;
        ws.ground_items[6].pos_x = 2120;
        ws.ground_items[6].pos_y = 1770;
        let (ok6, _, _) = ws.call_update_world_item(data, &mut sink, 6, STATE_CLOSED);
        sink.hash.write_i32(ok6);

        // S6..S9
        let p_slots = ws.player_slots;
        ws.with_ctx(data, use_soa, |ctx| {
            let c_map = p_slots[1];
            ctx.world.mobs[c_map].mob.carry.fill(mk_item(0, 0, 0, 0, 0, 0, 0));
            if rep.is_multiple_of(3) {
                let base = if rep == 0 { 0 } else { 9 };
                let ids = [(0, 788), (1, 789), (9, 790), (10, 791), (18, 792), (19, 793)];
                for (off, id) in ids {
                    ctx.world.mobs[c_map].mob.carry[base + off] = mk_item(id, 0, 0, 0, 0, 0, 0);
                }
            } else if rep % 3 == 1 {
                ctx.world.mobs[c_map].mob.carry[0] = mk_item(788, 0, 0, 0, 0, 0, 0);
                ctx.world.mobs[c_map].mob.carry[5] = mk_item(792, 0, 0, 0, 0, 0, 0);
            }
            let r_map = combine_treasure_map(ctx, &mut sink, c_map);
            sink.hash.write_i32(r_map);

            let c_comb = p_slots[2];
            ctx.world.mobs[c_comb].mob.carry.fill(mk_item(0, 0, 0, 0, 0, 0, 0));
            if rep.is_multiple_of(3) {
                ctx.world.mobs[c_comb].mob.carry[0] = mk_item(412, 61, 15, 0, 0, 0, 0);
            } else if rep % 3 == 1 {
                for s in 0..MAX_CARRY {
                    ctx.world.mobs[c_comb].mob.carry[s] = mk_item(if s < 10 { 412 } else { 400 }, 0, 0, 0, 0, 0, 0);
                }
            } else {
                ctx.world.mobs[c_comb].mob.carry[0] = mk_item(412, 61, 4, 0, 0, 0, 0);
            }
            combine_items(ctx, &mut sink, c_comb, 412, 413);

            for k in 0..8 {
                let ci = p_slots[(k + rep) % 16];
                if k == 7 {
                    ctx.world.users[ci].cargo[..MAX_CARGO].fill(mk_item(400, 0, 0, 0, 0, 0, 0));
                } else {
                    ctx.world.users[ci].cargo.fill(mk_item(0, 0, 0, 0, 0, 0, 0));
                }
                do_item_level(ctx, &mut sink, ci);
            }
            for &ci in &p_slots[8..12] {
                set_circlet_sub_god(ctx, &mut sink, ci);
            }
        });
    }

    hash_final_state(ws, &mut sink.hash);
    sink.hash.finish()
}

/// Runs Slice 9 differential parity / throughput benchmark and returns `(digests, combined)`.
#[must_use]
pub fn run_workload_slice9(data: &Slice9GameData, seeds: u32, reps: u32, use_soa: bool) -> (Vec<u64>, u64) {
    let mut ws = Slice9Workspace::new(use_soa);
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
