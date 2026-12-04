//! Per-second NPC idle and patrol tick processor (`MobAISystem.cpp::ProcessNpcMovementTick`).

use crate::combat::get_speed;
use crate::dispatch::grid_multicast::grid_multicast_move;
use crate::dispatch::unicast::send_say;
use crate::entities::movement::get_random_pos;
use crate::entities::processors::standing_by_processor;
use crate::packets::builders::build_action;
use crate::systems::affect::cstr_slice;
use crate::systems::affect_tick::process_affect;
use crate::systems::sim_soa::{SimContext, SimTickSink};
use crate::tables::{
    MAX_MOB, MAX_NPCGENERATOR, MAX_PARTY, MAX_SEGMENT, MAX_USER, MOB_IDLE, MOB_PEACE, MSG_ACTION_OPCODE,
    RUNEQUEST_LV2_MOB_END, RUNEQUEST_LV2_MOB_INITIAL, RUNEQUEST_LV6_MOB_BOSS, RUNEQUEST_LV6_MOB_END,
    RUNEQUEST_LV6_MOB_END2, RUNEQUEST_LV6_MOB_INITIAL, RUNEQUEST_LV6_MOB_INITIAL2,
};

fn emit_npc_move(ctx: &mut SimContext<'_, '_>, sink: &mut dyn SimTickSink, index: usize) {
    let nx = ctx.world.mobs[index].next_x;
    let ny = ctx.world.mobs[index].next_y;
    if nx == ctx.world.mobs[index].target_x && ny == ctx.world.mobs[index].target_y {
        return;
    }
    let mut act = build_action(
        &ctx.world.mobs[index],
        index,
        nx as i16,
        ny as i16,
        ctx.world.current_time,
    );
    act.speed = get_speed(&ctx.world.mobs[index].mob.current_score);
    act.effect = 0;
    let raw = act.encode(MSG_ACTION_OPCODE);
    grid_multicast_move(ctx.world, sink, index, nx, ny, Some(&raw));
    ctx.sync_mob_slot(index);
}

fn wake_party_on_aggro(ctx: &mut SimContext<'_, '_>, sink: &mut dyn SimTickSink, index: usize, target: usize) {
    let leader_raw = ctx.world.mobs[index].leader;
    let leader = if leader_raw <= 0 { index } else { leader_raw as usize };
    if leader < ctx.world.mobs.len() {
        for l in 0..MAX_PARTY {
            let p_raw = ctx.world.mobs[leader].party_list[l];
            let p = p_raw as usize;
            if p_raw > MAX_USER as i16 && p < ctx.world.mobs.len() {
                if ctx.world.mobs[p].mode != 0 && ctx.world.mobs[p].mob.current_score.hp > 0 {
                    sink.on_set_battle(p, target);
                } else {
                    if ctx.world.mobs[p].mode != 0 {
                        sink.on_delete_mob(p, 1);
                    }
                    ctx.world.mobs[leader].party_list[l] = 0;
                }
            }
        }
    }
    if target < MAX_USER && target < ctx.world.mobs.len() {
        let t_lead_raw = ctx.world.mobs[target].leader;
        let t_lead = if t_lead_raw <= 0 { target } else { t_lead_raw as usize };
        if t_lead < ctx.world.mobs.len() {
            for n in 0..MAX_PARTY {
                let p_raw = ctx.world.mobs[t_lead].party_list[n];
                let p = p_raw as usize;
                if p_raw > MAX_USER as i16 && p < ctx.world.mobs.len() {
                    if ctx.world.mobs[p].mode != 0 && ctx.world.mobs[p].mob.current_score.hp > 0 {
                        sink.on_set_battle(p, index);
                    } else {
                        if ctx.world.mobs[p].mode != 0 {
                            sink.on_delete_mob(p, 1);
                        }
                        ctx.world.mobs[t_lead].party_list[n] = 0;
                    }
                }
            }
        }
    }
}

fn find_empty_npc_cell(ctx: &mut SimContext<'_, '_>, index: usize) -> bool {
    let mut nx = ctx.world.mobs[index].next_x;
    let mut ny = ctx.world.mobs[index].next_y;
    let found = if ctx.sim_soa.is_some() {
        ctx.world
            .mob_grid
            .find_empty_soa(index as u16, &mut nx, &mut ny, ctx.world.heights)
    } else {
        ctx.world
            .mob_grid
            .find_empty(index as u16, &mut nx, &mut ny, ctx.world.heights)
    };
    ctx.world.mobs[index].next_x = nx;
    ctx.world.mobs[index].next_y = ny;
    found
}

fn step_npc_movement(ctx: &mut SimContext<'_, '_>, sink: &mut dyn SimTickSink, index: usize) {
    let mode = ctx.world.mobs[index].mode;
    if mode == 0 {
        return;
    }
    if mode == MOB_IDLE {
        if ctx.world.mobs[index].mob.current_score.hp <= 0 {
            sink.on_log("err,standingby processer delete hp zero mob");
            sink.on_delete_mob(index, 1);
            return;
        }
        process_affect(ctx, sink, index);
        let tx = ctx.world.mobs[index].target_x;
        let ty = ctx.world.mobs[index].target_y;
        ctx.world.mob_grid.set(tx, ty, index as u16);
    }
    if mode != MOB_PEACE {
        return;
    }
    if ctx.world.mobs[index].mob.current_score.hp <= 0 {
        sink.on_log("err,standingby processer delete hp zero mob");
        sink.on_delete_mob(index, 1);
        return;
    }
    process_affect(ctx, sink, index);

    let gen_idx = ctx.world.mobs[index].generate_index;
    let tx = ctx.world.mobs[index].target_x;
    let ty = ctx.world.mobs[index].target_y;
    if gen_idx != RUNEQUEST_LV6_MOB_BOSS && (3423..=3442).contains(&tx) && (1492..=1511).contains(&ty) {
        if (RUNEQUEST_LV6_MOB_INITIAL2..=RUNEQUEST_LV6_MOB_END2).contains(&gen_idx)
            && *ctx.pista6_mob_count < 100
            && *ctx.pista6_mob_count != 0
        {
            *ctx.pista6_mob_count += 1;
        }
        sink.on_delete_mob(index, 3);
        return;
    }

    let mut progress = ctx.world.mobs[index].segment_progress;
    if progress < 0 || progress >= MAX_SEGMENT as i32 {
        ctx.world.mobs[index].segment_progress = 0;
        progress = 0;
    }
    let processor = standing_by_processor(
        ctx.world.mobs,
        ctx.world.users,
        index,
        ctx.world.mob_grid,
        ctx.world.heights,
        ctx.rng,
        ctx.mob_pos_soa.as_deref(),
    );
    ctx.sync_mob_slot(index);

    if (processor & 0x1000_0000) != 0 {
        let target = (processor & 0x0FFF_FFFF) as usize;
        sink.on_set_battle(index, target);
        wake_party_on_aggro(ctx, sink, index, target);
        return;
    }

    if (processor & 1) != 0 {
        if !find_empty_npc_cell(ctx, index) {
            return;
        }
        if ctx.world.mobs[index].next_x == ctx.world.mobs[index].target_x
            && ctx.world.mobs[index].next_y == ctx.world.mobs[index].target_y
        {
            return;
        }
        emit_npc_move(ctx, sink, index);

        let progres = ctx.world.mobs[index].segment_progress;
        let gen_id = ctx.world.mobs[index].generate_index;
        if progress != progres
            && (0..MAX_SEGMENT as i32).contains(&progres)
            && gen_id >= 0
            && gen_id < MAX_NPCGENERATOR as i32
            && let Some(entry) = ctx.npc_gen.get(gen_id as usize)
            && let Some(say_buf) = entry.segment_action.get(progress as usize)
            && say_buf[0] != 0
        {
            let msg = cstr_slice(say_buf);
            send_say(ctx.world, sink, index, msg);
        }

        let cur_x = ctx.world.mobs[index].target_x;
        let cur_y = ctx.world.mobs[index].target_y;
        if (RUNEQUEST_LV2_MOB_INITIAL..=RUNEQUEST_LV2_MOB_END).contains(&gen_id)
            && (3373..=3407).contains(&cur_x)
            && (1420..=1453).contains(&cur_y)
        {
            sink.on_delete_mob(index, 3);
        }
    }

    if (processor & 0x10) != 0 {
        let progres = ctx.world.mobs[index].segment_progress;
        let gen_id = ctx.world.mobs[index].generate_index;
        if progress != progres
            && (0..MAX_SEGMENT as i32).contains(&progres)
            && gen_id >= 0
            && gen_id < MAX_NPCGENERATOR as i32
            && let Some(entry) = ctx.npc_gen.get(gen_id as usize)
            && let Some(flee_buf) = entry.flee_action.get(progress as usize)
            && flee_buf[0] != 0
        {
            let msg = cstr_slice(flee_buf);
            send_say(ctx.world, sink, index, msg);
        }
        return;
    }

    if (processor & 0x100) != 0 {
        sink.on_delete_mob(index, 3);
        return;
    }
    if (processor & 0x1000) != 0 {
        let use_soa = ctx.sim_soa.is_some();
        get_random_pos(
            &mut ctx.world.mobs[index],
            ctx.world.mob_grid,
            ctx.world.heights,
            ctx.rng,
            use_soa,
        );
        if ctx.world.mobs[index].next_x == ctx.world.mobs[index].target_x
            && ctx.world.mobs[index].next_y == ctx.world.mobs[index].target_y
        {
            return;
        }
        if !find_empty_npc_cell(ctx, index) {
            return;
        }
        emit_npc_move(ctx, sink, index);
    }
    if (processor & 2) != 0 {
        sink.on_do_teleport(index, ctx.world.mobs[index].next_x, ctx.world.mobs[index].next_y);
    }
    if (processor & 0x1_0000) != 0 {
        let gen_id = ctx.world.mobs[index].generate_index;
        if (RUNEQUEST_LV6_MOB_INITIAL..=RUNEQUEST_LV6_MOB_END).contains(&gen_id)
            && *ctx.pista6_mob_count < 100
            && *ctx.pista6_mob_count != 0
        {
            *ctx.pista6_mob_count += 1;
        }
        sink.on_delete_mob(index, 3);
    }
}

/// Processes movement/idle AI for 1/6 of NPC slots starting at `initial` (`ProcessNpcMovementTick`).
pub fn process_npc_movement_tick(ctx: &mut SimContext<'_, '_>, sink: &mut dyn SimTickSink, initial: usize) {
    let limit = ctx.world.mobs.len().min(MAX_MOB);
    if initial >= limit {
        return;
    }
    if ctx.sim_soa.is_some() && initial >= MAX_USER {
        let lane = initial % 6;
        let mut k = 0usize;
        while let Some(&raw) = ctx.sim_soa.as_deref().and_then(|s| s.active_npcs_by_mod6[lane].get(k)) {
            let idx = usize::from(raw);
            if idx >= initial && idx < limit {
                step_npc_movement(ctx, sink, idx);
            }
            if ctx.sim_soa.as_deref().and_then(|s| s.active_npcs_by_mod6[lane].get(k)) == Some(&raw) {
                k += 1;
            }
        }
        return;
    }
    for index in (initial..limit).step_by(6) {
        step_npc_movement(ctx, sink, index);
    }
}
