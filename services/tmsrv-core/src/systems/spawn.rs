//! Core NPC slot allocation, `CreateMob`, `DeleteMob`, `RebuildGenerator`, and `DeleteGenerateMob`.

use dbsrv_core::protocol::types::Affect;

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::entities::ServerMob;
use crate::entities::progression::compute_mob_current_score;
use crate::packets::builders::build_create_mob;
use crate::packets::send_packets::encode_standard_parm;
use crate::systems::affect_tick::{set_affect_world, set_tick_world};
use crate::systems::spawn_soa::{SpawnContext, SpawnSink};
use crate::tables::{
    MAX_AFFECT, MAX_ENEMY, MAX_MOB, MAX_NPCGENERATOR, MAX_PARTY, MAX_USER, MOB_EMPTY, MOB_PEACE, MSG_CREATE_MOB_OPCODE,
    MSG_REMOVE_MOB_OPCODE, NAME_LENGTH,
};

pub(crate) fn sanitize_mob_name(name: &mut [u8; NAME_LENGTH], at_to_space: bool) {
    for b in name.iter_mut() {
        if *b == b'_' {
            *b = b' ';
        }
        if *b == b'@' {
            *b = if at_to_space { b' ' } else { 0 };
        }
    }
}

#[inline]
pub(crate) fn find_empty_grid(ctx: &SpawnContext<'_, '_>, mob_id: usize, x: &mut i32, y: &mut i32) -> bool {
    if ctx.spawn_soa.is_some() {
        ctx.world
            .mob_grid
            .find_empty_soa(mob_id as u16, x, y, ctx.world.heights)
    } else {
        ctx.world.mob_grid.find_empty(mob_id as u16, x, y, ctx.world.heights)
    }
}

/// Scans `mobs[MAX_USER..MAX_MOB]` linearly mirroring `Server.cpp::GetEmptyNPCMob` wraparound.
#[must_use]
pub fn get_empty_npc_mob_scalar(mobs: &[ServerMob], empty_mob_cursor: &mut usize) -> usize {
    let limit = MAX_MOB.min(mobs.len());
    if limit <= MAX_USER {
        return 0;
    }
    if *empty_mob_cursor >= limit {
        *empty_mob_cursor = MAX_USER;
    }
    let max_count = limit - MAX_USER;
    let mut empty_mob = *empty_mob_cursor;
    for _ in 0..max_count {
        if empty_mob >= limit {
            empty_mob = MAX_USER;
        } else if mobs[empty_mob].mode == MOB_EMPTY {
            *empty_mob_cursor = empty_mob;
            return empty_mob;
        }
        empty_mob += 1;
    }
    0
}

/// Allocates the next free NPC slot (`MAX_USER..MAX_MOB`) using `SpawnSoA` bitset or scalar scan.
pub fn get_empty_npc_mob(ctx: &mut SpawnContext<'_, '_>) -> usize {
    if let Some(sp) = ctx.spawn_soa.as_deref() {
        return sp.find_empty_npc(ctx.world.mobs.len(), ctx.empty_mob_cursor);
    }
    get_empty_npc_mob_scalar(ctx.world.mobs, ctx.empty_mob_cursor)
}

fn c_str_trimmed(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

/// Loads a mob template by name via [`SpawnSink::on_read_mob_template`] and spawns it (`CreateMob`).
pub fn create_mob(
    ctx: &mut SpawnContext<'_, '_>,
    sink: &mut dyn SpawnSink,
    mob_name: &[u8],
    pos_x: i32,
    pos_y: i32,
    folder: &[u8],
    mob_type: i32,
) -> i32 {
    let tmob = get_empty_npc_mob(ctx);
    if tmob == 0 {
        sink.on_log(&format!("err,no emptymob create {}", c_str_trimmed(mob_name)));
        return -1;
    }
    let Some(mut loaded) = sink.on_read_mob_template(mob_name, folder) else {
        return 0;
    };
    let nlen = mob_name.len().min(NAME_LENGTH - 1);
    loaded.mob_name.fill(0);
    loaded.mob_name[..nlen].copy_from_slice(&mob_name[..nlen]);
    sanitize_mob_name(&mut loaded.mob_name, false);
    loaded.base_score.merchant = 0;

    let mut seg_x_arr = [pos_x; 5];
    let mut seg_y_arr = [pos_y; 5];
    if loaded.equip[0].index != 220 && loaded.equip[0].index != 219 && loaded.equip[0].index != 358 {
        for i in 0..5 {
            seg_x_arr[i] = pos_x + (i32::from(ctx.rng.next_u16()) % 5) - 2;
            seg_y_arr[i] = pos_y + (i32::from(ctx.rng.next_u16()) % 5) - 2;
        }
    }
    if loaded.equip[0].index == 219 {
        loaded.guild = ctx.world.guild_zones_tax_charge[4].2 as u16;
        loaded.guild_level = 0;
    }

    let (mut px, mut py) = (seg_x_arr[0], seg_y_arr[0]);
    {
        let m = &mut ctx.world.mobs[tmob];
        m.party_list = [0; MAX_PARTY];
        m.mob = loaded;
        m.affect = [Affect::default(); MAX_AFFECT];
        m.segment_list_x = seg_x_arr;
        m.segment_list_y = seg_y_arr;
        m.generate_index = -1;
        m.formation = 0;
        m.route_type = mob_type;
        m.mode = MOB_PEACE;
        m.segment_direction = 0;
        m.leader = 0;
        m.wait_sec = if mob_type == 0 { 10 } else { 40 };
        m.last_time = ctx.world.current_time as i32;
        let use_soa = ctx.world.soa.is_some();
        compute_mob_current_score(
            m,
            MAX_USER,
            ctx.world.users,
            ctx.world.npc_gen_resists,
            ctx.world.item_list,
            use_soa,
        );
        m.mob.current_score.hp = m.mob.current_score.max_hp;
        if ctx.war_tower.newbie_event_server != 0 && m.mob.current_score.level < 120 {
            m.mob.current_score.hp = 3 * m.mob.current_score.hp / 4;
        }
        m.segment_progress = if mob_type == 0 { 0 } else { 4 };
        m.enemy_list = [0; MAX_ENEMY];
    }

    if !find_empty_grid(ctx, tmob, &mut px, &mut py) {
        sink.on_log(&format!(
            "err,No empty mobgrid:{} x:{} y:{}",
            c_str_trimmed(mob_name),
            px,
            py
        ));
        let m = &mut ctx.world.mobs[tmob];
        m.mode = MOB_EMPTY;
        m.mob.mob_name[0] = 0;
        m.generate_index = -1;
        return -2;
    }

    let skillnum = {
        let m = &mut ctx.world.mobs[tmob];
        m.segment_x = px;
        m.target_x = px;
        m.last_x = px;
        m.segment_y = py;
        m.target_y = py;
        m.last_y = py;
        m.mob.base_score.max_mp
    };
    if skillnum != 0 {
        set_affect_world(
            ctx.world,
            ctx.spells,
            ctx.mob_pos_soa.as_deref_mut(),
            ctx.sim_soa.as_deref_mut(),
            tmob,
            skillnum,
            30_000,
            200,
        );
        set_tick_world(
            ctx.world,
            ctx.spells,
            ctx.mob_pos_soa.as_deref_mut(),
            ctx.sim_soa.as_deref_mut(),
            tmob,
            skillnum,
            30_000,
            200,
        );
    }

    let (mut sm, _) = build_create_mob(ctx.world.mobs, tmob, ctx.world.current_time, ctx.br_state);
    sm.create_type |= 2;
    let mut raw = sm.encode(MSG_CREATE_MOB_OPCODE);
    ctx.world.mob_grid.set(px, py, tmob as u16);
    grid_multicast_pos(ctx.world, sink, px, py, &mut raw, 0);
    ctx.sync_mob_slot(tmob);
    1
}

/// Removes `conn` from the world, clearing occupancy and generator count (`DeleteMob`).
pub fn delete_mob(ctx: &mut SpawnContext<'_, '_>, sink: &mut dyn SpawnSink, conn: usize, remove_type: i32) {
    if conn >= ctx.world.mobs.len() {
        return;
    }
    let tx = ctx.world.mobs[conn].target_x;
    let ty = ctx.world.mobs[conn].target_y;
    let mut raw = encode_standard_parm(MSG_REMOVE_MOB_OPCODE, conn as i16, ctx.world.current_time, remove_type);
    grid_multicast_pos(ctx.world, sink, tx, ty, &mut raw, conn);

    if remove_type != 0 {
        if conn >= MAX_USER {
            let gene_idx = ctx.world.mobs[conn].generate_index;
            if gene_idx >= 0
                && (gene_idx as usize) < MAX_NPCGENERATOR
                && let Some(entry) = ctx.npc_gen.get(gene_idx as usize)
            {
                let next_cnt = (entry.entry.current_num_mob - 1).max(0);
                ctx.set_gen_count(gene_idx as usize, next_cnt);
            }
        }
        ctx.world.mobs[conn].mob.current_score.hp = 0;
        ctx.world.mobs[conn].mode = MOB_EMPTY;
        ctx.world.mob_grid.set(tx, ty, 0);
        sink.on_remove_party(conn);
        ctx.sync_mob_slot(conn);
    }
}

/// Recomputes live `current_num_mob` counts per generator index (`RebuildGenerator`).
pub fn rebuild_generator(ctx: &mut SpawnContext<'_, '_>, sink: &mut dyn SpawnSink) {
    let n = ctx.max_npc_gen();
    let mut counts = [0i32; MAX_NPCGENERATOR];
    let use_soa = if let Some(sp) = ctx.spawn_soa.as_deref() {
        for &raw_id in &sp.active_npcs {
            let i = usize::from(raw_id);
            let gi = sp.gen_index.get(i).copied().unwrap_or(-1);
            if gi >= 0 && (gi as usize) < n {
                counts[gi as usize] += 1;
            }
        }
        true
    } else {
        let limit = MAX_MOB.min(ctx.world.mobs.len());
        for m in &ctx.world.mobs[MAX_USER..limit] {
            if m.mode != MOB_EMPTY && m.generate_index >= 0 && (m.generate_index as usize) < n {
                counts[m.generate_index as usize] += 1;
            }
        }
        false
    };

    for (i, &new_cnt) in counts.iter().enumerate().take(n).skip(MAX_USER) {
        let old_cnt = if use_soa {
            ctx.spawn_soa
                .as_deref()
                .and_then(|sp| sp.gen_current_num.get(i).copied())
                .unwrap_or(0)
        } else {
            ctx.npc_gen[i].entry.current_num_mob
        };
        if old_cnt != new_cnt {
            let name = c_str_trimmed(&ctx.npc_gen[i].leader.mob_name);
            sink.on_log(&format!("Idx:{i} Name:{name} Old:{old_cnt} New:{new_cnt}"));
            ctx.set_gen_count(i, new_cnt);
        }
    }
}

/// Deletes every active NPC belonging to `generate` (`DeleteGenerateMob`).
pub fn delete_generate_mob(ctx: &mut SpawnContext<'_, '_>, sink: &mut dyn SpawnSink, generate: i32) {
    let mut to_delete: Vec<usize> = Vec::new();
    if let Some(sp) = ctx.spawn_soa.as_deref() {
        for &raw_id in &sp.active_npcs {
            let i = usize::from(raw_id);
            if sp.gen_index.get(i).copied() == Some(generate) {
                to_delete.push(i);
            }
        }
        to_delete.sort_unstable();
    } else {
        let limit = MAX_MOB.min(ctx.world.mobs.len());
        for (i, mob) in ctx.world.mobs.iter().enumerate().take(limit).skip(MAX_USER) {
            if mob.mode != MOB_EMPTY && mob.generate_index == generate {
                to_delete.push(i);
            }
        }
    }
    for id in to_delete {
        delete_mob(ctx, sink, id, 3);
    }
}
