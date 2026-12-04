//! Deterministic `tmsrv-core` Slice 4 benchmark & C++ parity workload (`CMob`, `CItem`, `GetFunc`).

use dbsrv_core::prng::Fnv1a64;
use dbsrv_core::protocol::types::Item;

use crate::combine::{
    match_combine, match_combine_agatha, match_combine_ailyn, match_combine_alquimia, match_combine_ehre,
    match_combine_odin, match_combine_shany, match_combine_tiny,
};
use crate::entities::ai::{get_enemy_from_view_scalar, get_enemy_from_view_soa, set_segment};
use crate::entities::movement::{get_next_pos, get_random_pos, get_target_pos, get_target_pos_distance};
use crate::entities::processors::{battle_processor, standing_by_processor};
use crate::entities::progression::{check_get_level, compute_mob_current_score, get_exp_apply, get_parry_rate};
use crate::entities::{
    add_enemy_list, get_cur_kill, get_empty_affect, get_guilty, get_hide, get_pk_point, get_tot_kill,
    remove_enemy_list, set_cur_kill, set_guilty, set_pk_point, set_tot_kill,
};
use crate::items::get_item_guild;
use crate::packets::attack::{build_attack_area, build_attack_one};
use crate::packets::builders::{build_action, build_create_item, build_create_mob, build_create_mob_trade};
use crate::tables::effects::EF_SANC;
use crate::tables::{
    MAX_COMBINE, MSG_ACTION_OPCODE, MSG_ATTACK_ONE_OPCODE, MSG_ATTACK_OPCODE, MSG_CREATE_ITEM_OPCODE,
    MSG_CREATE_MOB_OPCODE, MSG_CREATE_MOB_TRADE_OPCODE,
};
use crate::workload_slice4_setup::{Workspace, hash_mob_summary, mk_item, setup_seed_world};
use crate::world::grid::{get_attribute, in_half, in_view};
use crate::world::teleport::{TeleportContext, get_teleport_position};

pub use crate::workload_slice4_setup::Slice4GameData;

fn run_seed(ws: &mut Workspace, data: &Slice4GameData, seed: u32, use_soa: bool) -> u64 {
    let (mut rng, br_state, rvr_state, kefra_live, server_index) = setup_seed_world(ws, seed, use_soa);
    let mut h = Fnv1a64::new();
    let mut msg_hash = 0u64;

    for c in 0..12 {
        let mut arr = [Item::empty(); MAX_COMBINE];
        arr[0] = mk_item(810 + (c % 5), EF_SANC, 9, 0, 0, 0, 0);
        arr[1] = mk_item(697, 0, 0, 0, 0, 0, 0);
        arr[2] = mk_item(413, 61, 10, 0, 0, 0, 0);
        arr[3] = mk_item(5334, 0, 0, 0, 0, 0, 0);
        arr[4] = mk_item(5335, 0, 0, 0, 0, 0, 0);
        arr[5] = mk_item(5336, 0, 0, 0, 0, 0, 0);
        arr[6] = mk_item(5337, 0, 0, 0, 0, 0, 0);
        match c {
            1 => {
                arr[0] = mk_item(697, 0, 0, 0, 0, 0, 0);
                arr[2] = mk_item(810, EF_SANC, 9, 0, 0, 0, 0);
            }
            2 => {
                arr[0] = mk_item(540, EF_SANC, 9, 0, 0, 0, 0);
                arr[1] = mk_item(541, EF_SANC, 9, 0, 0, 0, 0);
                arr[2] = mk_item(633, 0, 0, 0, 0, 0, 0);
                arr[3..7].fill(mk_item(413, 0, 0, 0, 0, 0, 0));
            }
            3 => {
                arr[2] = mk_item(1774, 0, 0, 0, 0, 0, 0);
                arr[0] = mk_item(1200, 0, 0, 0, 0, 0, 0);
                arr[1] = mk_item(1200, 0, 0, 0, 0, 0, 0);
                arr[3] = mk_item(2441, 0, 0, 0, 0, 0, 0);
                arr[4..7].fill(Item::empty());
            }
            4 => arr[2..6].fill(mk_item(3140, 0, 0, 0, 0, 0, 0)),
            5 => {
                for (slot, id) in arr[..7].iter_mut().zip([4127, 4127, 5135, 5113, 5129, 5112, 5110]) {
                    *slot = mk_item(id, 0, 0, 0, 0, 0, 0);
                }
            }
            6 => {
                arr[0] = mk_item(412, 0, 0, 0, 0, 0, 0);
                arr[1] = mk_item(2441, 0, 0, 0, 0, 0, 0);
                arr[2] = mk_item(2444, 0, 0, 0, 0, 0, 0);
            }
            7 => arr[4] = mk_item(747, 0, 0, 0, 0, 0, 0),
            _ => {}
        }
        h.write_i32(match_combine(&arr, &data.items, &data.comp));
        h.write_i32(match_combine_ehre(&arr));
        h.write_i32(match_combine_tiny(&arr, &data.items, &data.comp));
        h.write_i32(match_combine_shany(&arr));
        h.write_i32(match_combine_ailyn(&arr, &data.items, &data.comp));
        h.write_i32(match_combine_agatha(&arr, &data.items, &data.comp));
        h.write_i32(match_combine_odin(&arr, &data.items));
        h.write_i32(match_combine_alquimia(&arr));
    }

    for i in 1..=16usize {
        h.write_i32(get_parry_rate(
            &ws.mobs[i].mob,
            i as i32 * 3,
            200 + i as i32 * 5,
            i32::from(ws.mobs[i].mob.rsv),
        ));
        h.write_i32(get_exp_apply(
            &ws.mobs[i].extra,
            50_000,
            i32::from(ws.mobs[i].mob.base_score.level),
            150 + i as i32 * 10,
        ));
        h.write_i32(get_empty_affect(&ws.mobs[i], if i % 2 != 0 { 2 } else { 99 }));
        h.write_i32(i32::from(get_hide(&ws.mobs, i)));
        h.write_i32(i32::from(in_view(
            ws.mobs[i].target_x,
            ws.mobs[i].target_y,
            ws.mobs[i + 1].target_x,
            ws.mobs[i + 1].target_y,
        )));
        h.write_i32(i32::from(in_half(
            ws.mobs[i].target_x,
            ws.mobs[i].target_y,
            ws.mobs[1000 + i].target_x,
            ws.mobs[1000 + i].target_y,
        )));
        h.write_u8(get_attribute(&data.attr, ws.mobs[i].target_x, ws.mobs[i].target_y));
        h.write_i32(get_item_guild(&ws.mobs[i].mob.equip[12]));
        let ck = get_cur_kill(&ws.mobs, i) + 3;
        set_cur_kill(&mut ws.mobs, i, ck);
        let tk = get_tot_kill(&ws.mobs, i) + 17;
        set_tot_kill(&mut ws.mobs, i, tk);
        let pk = get_pk_point(&ws.mobs, i) + 5;
        set_pk_point(&mut ws.mobs, i, pk);
        let gv = get_guilty(&mut ws.mobs, i) + 2;
        set_guilty(&mut ws.mobs, i, gv);
        h.write_i32(get_cur_kill(&ws.mobs, i));
        h.write_i32(get_tot_kill(&ws.mobs, i));
        h.write_i32(get_pk_point(&ws.mobs, i));
        h.write_i32(get_guilty(&mut ws.mobs, i));
    }

    const PORTAL_COORDS: [(i32, i32); 33] = [
        (2116, 2100),
        (2480, 1716),
        (2456, 2016),
        (1044, 1724),
        (1044, 1716),
        (1044, 1708),
        (1048, 1764),
        (1052, 1708),
        (2140, 2068),
        (2468, 1716),
        (2364, 2284),
        (144, 3788),
        (2668, 2156),
        (144, 3772),
        (148, 3780),
        (1004, 4028),
        (408, 4072),
        (1004, 4064),
        (744, 3820),
        (1004, 3992),
        (680, 4076),
        (916, 3820),
        (876, 3872),
        (932, 3820),
        (188, 188),
        (2548, 1740),
        (1824, 1772),
        (1516, 3996),
        (1056, 1724),
        (2364, 3892),
        (2364, 3924),
        (1312, 1900),
        (2364, 4072),
    ];
    for (k, &(bx, by)) in PORTAL_COORDS.iter().enumerate() {
        let px = bx + 1;
        let py = by + 2;
        let conn = (k % 20) + 1;
        if px == 2549 {
            ws.mobs[conn].mob.equip[13].index = 3916;
        }
        let res = get_teleport_position(
            px,
            py,
            TeleportContext {
                rvr_state,
                clan: ws.mobs[conn].mob.clan as u8,
                equip13_index: ws.mobs[conn].mob.equip[13].index,
                kefra_live,
                kefra_ticket: ws.mobs[conn].extra.kefra_ticket as i16,
            },
            &mut rng,
        );
        if res.consumed_kefra_ticket {
            ws.mobs[conn].extra.kefra_ticket = i32::from(res.new_kefra_ticket);
            let text = format!("Tickets: {}", res.new_kefra_ticket);
            msg_hash ^= (conn as u64).wrapping_mul(1_315_423_911);
            for b in text.as_bytes() {
                msg_hash ^= u64::from(*b);
                msg_hash = msg_hash.wrapping_mul(1_099_511_628_211);
            }
        }
        h.write_i32(res.charge);
        h.write_i32(res.x);
        h.write_i32(res.y);
    }

    for it in 0..2500 {
        let mut gx = 2065 + (it % 7);
        let mut gy = 2065 + ((it / 7) % 7);
        let ok = if use_soa {
            ws.mob_grid.find_empty_great_soa(1001, &mut gx, &mut gy, &ws.heights)
        } else {
            ws.mob_grid.find_empty_great_scalar(1001, &mut gx, &mut gy, &ws.heights)
        };
        h.write_i32(i32::from(ok));
        h.write_i32(gx);
        h.write_i32(gy);
    }
    for it in 0..2000 {
        let mut gx = 2096 + (it % 12);
        let mut gy = 2096 + ((it / 12) % 12);
        let id = ((it % 10) + 1) as u16;
        let ok = if use_soa {
            ws.mob_grid.find_empty_soa(id, &mut gx, &mut gy, &ws.heights)
        } else {
            ws.mob_grid.find_empty(id, &mut gx, &mut gy, &ws.heights)
        };
        h.write_i32(i32::from(ok));
        h.write_i32(gx);
        h.write_i32(gy);
    }
    for it in 0..500 {
        let mut gx = 2104 + (it % 6);
        let mut gy = 2104 + ((it / 6) % 6);
        let ok = ws.item_grid.find_empty(&mut gx, &mut gy, &ws.heights);
        h.write_i32(i32::from(ok));
        h.write_i32(gx);
        h.write_i32(gy);
    }

    for it in 0..5000usize {
        let idx = 1000 + (it % 80);
        let enemy = if use_soa {
            get_enemy_from_view_soa(idx, &ws.mobs, &ws.soa, &ws.mob_grid)
        } else {
            get_enemy_from_view_scalar(idx, &ws.mobs, &ws.mob_grid)
        };
        h.write_i32(enemy);
    }

    for i in 1..=20usize {
        compute_mob_current_score(
            &mut ws.mobs[i],
            i,
            &mut ws.users,
            &data.npc_gen_resists,
            &data.items,
            use_soa,
        );
        check_get_level(
            &mut ws.mobs[i],
            i,
            &mut ws.users,
            &data.npc_gen_resists,
            &data.items,
            use_soa,
        );
        hash_mob_summary(&mut h, &ws.mobs[i]);
    }
    if use_soa {
        ws.soa.sync_range(&ws.mobs, 1..=20);
    }

    for i in 1000..=1060usize {
        compute_mob_current_score(
            &mut ws.mobs[i],
            i,
            &mut ws.users,
            &data.npc_gen_resists,
            &data.items,
            use_soa,
        );
        add_enemy_list(&mut ws.mobs, &ws.users, i, ((i % 15) + 1) as i16);
        remove_enemy_list(&mut ws.mobs[i], ((i % 15) + 1) as i16);
        add_enemy_list(&mut ws.mobs, &ws.users, i, ((i % 10) + 2) as i16);
        let sb = standing_by_processor(
            &mut ws.mobs,
            &ws.users,
            i,
            &ws.mob_grid,
            &ws.heights,
            &mut rng,
            use_soa.then_some(&ws.soa),
        );
        h.write_i32(sb);
        let bp = battle_processor(
            &mut ws.mobs,
            i,
            &ws.mob_grid,
            &ws.heights,
            &data.items,
            &mut rng,
            use_soa.then_some(&ws.soa),
        );
        h.write_i32(bp);
        let ss = if ws.mobs[i].route_type != 5 {
            set_segment(&mut ws.mobs, i)
        } else {
            0
        };
        h.write_i32(ss);
        get_target_pos_distance(
            &mut ws.mobs,
            i,
            (i % 10) + 1,
            &ws.mob_grid,
            &ws.heights,
            &mut rng,
            use_soa,
        );
        get_random_pos(&mut ws.mobs[i], &ws.mob_grid, &ws.heights, &mut rng, use_soa);
        get_target_pos(
            &mut ws.mobs,
            i,
            (i % 10) + 1,
            &ws.mob_grid,
            &ws.heights,
            &mut rng,
            use_soa,
        );
        get_next_pos(
            &mut ws.mobs,
            i,
            (i & 1) != 0,
            &ws.mob_grid,
            &ws.heights,
            &mut rng,
            use_soa,
        );
        hash_mob_summary(&mut h, &ws.mobs[i]);
    }

    let current_time = 123_456u32;
    for i in 1..=20usize {
        let (cm, sd1) = build_create_mob(&mut ws.mobs, i, current_time, br_state);
        h.write_i32(sd1);
        h.write_bytes(&cm.encode(MSG_CREATE_MOB_OPCODE));

        let (cmt, sd2) = build_create_mob_trade(&ws.mobs, &ws.users, i, current_time);
        h.write_i32(sd2);
        h.write_bytes(&cmt.encode(MSG_CREATE_MOB_TRADE_OPCODE));

        let ci = build_create_item(&ws.ground_items, i % 16, &data.guild_zones_charge, server_index);
        h.write_bytes(&ci.encode(MSG_CREATE_ITEM_OPCODE));

        let act = build_action(&ws.mobs[i], i, 2110 + i as i16, 2115 + i as i16, current_time);
        h.write_bytes(&act.encode(MSG_ACTION_OPCODE));

        let ao = build_attack_one(
            &mut ws.mobs,
            1000 + i,
            i,
            current_time,
            &data.spells,
            &data.attr,
            &mut rng,
        );
        h.write_bytes(&ao.encode_one(MSG_ATTACK_ONE_OPCODE));

        let atk = build_attack_area(&mut ws.mobs, 1000 + i, current_time, &data.spells, &data.attr, &mut rng);
        h.write_bytes(&atk.encode_area(MSG_ATTACK_OPCODE));
    }

    h.write_u64(msg_hash);
    h.finish()
}

/// Runs deterministic Slice 4 workload over `seeds` × `reps`.
#[must_use]
pub fn run_workload_slice4(seeds: u32, reps: usize, data: &Slice4GameData, use_soa: bool) -> (Vec<u64>, u64) {
    let mut ws = Workspace::new();
    let mut first_digests = Vec::with_capacity(seeds as usize);
    let mut combined = Fnv1a64::OFFSET;
    for r in 0..reps {
        combined = Fnv1a64::OFFSET;
        for s in 0..seeds {
            let d = run_seed(&mut ws, data, s, use_soa);
            combined ^= d;
            combined = combined.wrapping_mul(Fnv1a64::PRIME);
            if r == 0 {
                first_digests.push(d);
            }
        }
    }
    (first_digests, combined)
}
