//! Per-second NPC combat tick processor (`MobAISystem.cpp::ProcessMobCombatTick`).

use crate::combat::get_speed;
use crate::dispatch::grid_multicast::grid_multicast_move;
use crate::entities::movement::{get_target_pos, get_target_pos_distance};
use crate::entities::processors::battle_processor;
use crate::entities::remove_enemy_list;
use crate::packets::builders::build_action;
use crate::systems::affect_tick::process_affect;
use crate::systems::mob_combat_damage::execute_combat_attack;
use crate::systems::sim_soa::{SimContext, SimTickSink};
use crate::tables::{
    MAX_MOB, MAX_USER, MOB_COMBAT, MSG_ACTION_OPCODE, RUNEQUEST_LV6_MOB_BOSS, RUNEQUEST_LV6_MOB_END2,
    RUNEQUEST_LV6_MOB_INITIAL2,
};

fn find_empty_combat_cell(ctx: &mut SimContext<'_, '_>, index: usize) -> bool {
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

fn emit_combat_move(ctx: &mut SimContext<'_, '_>, sink: &mut dyn SimTickSink, index: usize) {
    let nx = ctx.world.mobs[index].next_x;
    let ny = ctx.world.mobs[index].next_y;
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

fn prune_friendly_target(ctx: &mut SimContext<'_, '_>, index: usize) {
    let target = i32::from(ctx.world.mobs[index].current_target);
    if target <= 0 || (target as usize) >= MAX_MOB || (target as usize) >= ctx.world.mobs.len() {
        return;
    }
    let tu = target as usize;
    let leader = if ctx.world.mobs[index].leader == 0 {
        index as i32
    } else {
        ctx.world.mobs[index].leader
    };
    let t_leader = if ctx.world.mobs[tu].leader == 0 {
        target
    } else {
        ctx.world.mobs[tu].leader
    };
    let mut idx_guild = if ctx.world.mobs[index].guild_disable != 0 {
        0
    } else {
        i32::from(ctx.world.mobs[index].mob.guild)
    };
    let tgt_guild = if ctx.world.mobs[tu].guild_disable != 0 {
        0
    } else {
        i32::from(ctx.world.mobs[tu].mob.guild)
    };
    if idx_guild == 0 && tgt_guild == 0 {
        idx_guild = -1;
    }
    if leader == t_leader || idx_guild == tgt_guild {
        remove_enemy_list(&mut ctx.world.mobs[index], target as i16);
    }
}

fn step_mob_combat(ctx: &mut SimContext<'_, '_>, sink: &mut dyn SimTickSink, index: usize, sec16: usize) {
    if ctx.world.mobs[index].mode != MOB_COMBAT {
        return;
    }
    if ctx.world.mobs[index].mob.current_score.hp <= 0 {
        ctx.world.mobs[index].mob.current_score.hp = 0;
        ctx.sync_mob_slot(index);
        let msg = format!(
            "err, battleprocessor delete hp 0 idx:{} leader:{} fol0:{} fol1:{}",
            index,
            ctx.world.mobs[index].leader,
            ctx.world.mobs[index].party_list[0],
            ctx.world.mobs[index].party_list[1]
        );
        sink.on_log(&msg);
        sink.on_delete_mob(index, 1);
        return;
    }

    if index % 16 == sec16 {
        process_affect(ctx, sink, index);
    }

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

    prune_friendly_target(ctx, index);

    let battle_mode = battle_processor(
        ctx.world.mobs,
        index,
        ctx.world.mob_grid,
        ctx.world.heights,
        ctx.world.item_list,
        ctx.rng,
        ctx.mob_pos_soa.as_deref(),
    );
    ctx.sync_mob_slot(index);
    if ctx.world.mobs[index].mode != MOB_COMBAT
        && let Some(sim) = ctx.sim_soa.as_deref_mut()
    {
        sim.remove_from_combat(index);
    }

    if (battle_mode & 0x20) != 0 {
        sink.on_delete_mob(index, 3);
        return;
    }
    if (battle_mode & 0x1000) != 0 {
        let cur_t = i32::from(ctx.world.mobs[index].current_target);
        if cur_t <= 0 || (cur_t as usize) >= MAX_MOB || (cur_t as usize) >= ctx.world.mobs.len() {
            return;
        }
        let tu = cur_t as usize;
        if ctx.world.mobs[tu].mob.current_score.hp <= 0 || !execute_combat_attack(ctx, sink, index, tu) {
            return;
        }
    }

    let use_soa = ctx.sim_soa.is_some();
    if (battle_mode & 0x100) != 0 {
        let tid = i32::from(ctx.world.mobs[index].current_target) as usize;
        get_target_pos_distance(
            ctx.world.mobs,
            index,
            tid,
            ctx.world.mob_grid,
            ctx.world.heights,
            ctx.rng,
            use_soa,
        );
        if (ctx.world.mobs[index].next_x == ctx.world.mobs[index].target_x
            && ctx.world.mobs[index].next_y == ctx.world.mobs[index].target_y)
            || !find_empty_combat_cell(ctx, index)
        {
            return;
        }
        emit_combat_move(ctx, sink, index);
    }
    if (battle_mode & 1) != 0 {
        let tid = i32::from(ctx.world.mobs[index].current_target) as usize;
        get_target_pos(
            ctx.world.mobs,
            index,
            tid,
            ctx.world.mob_grid,
            ctx.world.heights,
            ctx.rng,
            use_soa,
        );
        if (ctx.world.mobs[index].next_x == ctx.world.mobs[index].target_x
            && ctx.world.mobs[index].next_y == ctx.world.mobs[index].target_y)
            || !find_empty_combat_cell(ctx, index)
        {
            return;
        }
        emit_combat_move(ctx, sink, index);
    }
    if (battle_mode & 2) != 0 {
        sink.on_do_teleport(index, ctx.world.mobs[index].next_x, ctx.world.mobs[index].next_y);
    }
    if (battle_mode & 0x10) != 0 {
        if !find_empty_combat_cell(ctx, index)
            || (ctx.world.mobs[index].next_x == ctx.world.mobs[index].target_x
                && ctx.world.mobs[index].next_y == ctx.world.mobs[index].target_y)
        {
            return;
        }
        emit_combat_move(ctx, sink, index);
    }
}

/// Processes combat AI for 1/4 of mobs (`sec4 + MAX_USER`, stride 4) (`ProcessMobCombatTick`).
pub fn process_mob_combat_tick(ctx: &mut SimContext<'_, '_>, sink: &mut dyn SimTickSink, sec4: usize, sec16: usize) {
    let limit = ctx.world.mobs.len().min(MAX_MOB);
    if ctx.sim_soa.is_some() {
        let lane = (sec4 + MAX_USER) % 4;
        let mut k = 0usize;
        while let Some(&raw) = ctx.sim_soa.as_deref().and_then(|s| s.combat_npcs_by_mod4[lane].get(k)) {
            let idx = usize::from(raw);
            if idx < limit {
                step_mob_combat(ctx, sink, idx, sec16);
            }
            if ctx.sim_soa.as_deref().and_then(|s| s.combat_npcs_by_mod4[lane].get(k)) == Some(&raw) {
                k += 1;
            }
        }
        return;
    }
    let start = sec4 + MAX_USER;
    for index in (start..limit).step_by(4) {
        step_mob_combat(ctx, sink, index, sec16);
    }
}
