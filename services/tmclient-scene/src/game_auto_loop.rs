//! Target retention, 3-mode Combat Control (`C.C`) radius/leash filtering, physical/magical
//! engagement, and return-to-anchor planner (`TMFieldScene::GameAuto` lines `952-1154`).

use tmclient_common::raycast::get_hit_position;
use tmclient_common::world::get_distance;

use crate::auto_hunt_soa::{
    AutoHuntAction, AutoHuntContext, AutoHuntState, CC_CHASE_RADIUS, CC_SPOT_ACQUIRE_RADIUS, CC_SPOT_KEEP_RADIUS,
    FLAG_DIE, FLAG_HIDE, FLAG_SHADOW, VisibleArenaSoA, VisibleHumanEntity, step_game_auto_upkeep,
};
use crate::mauto_attack::{MAutoOutcome, evaluate_mauto_attack};

fn target_still_valid(state: &AutoHuntState, ctx: &AutoHuntContext<'_>, cand: &VisibleHumanEntity) -> bool {
    if (cand.flags & (FLAG_DIE | FLAG_HIDE)) != 0 {
        return false;
    }
    if (cand.flags & FLAG_SHADOW) != 0 && cand.class_id == 66 && !ctx.my_jewel_glasses {
        return false;
    }
    if get_distance(ctx.my_x, ctx.my_y, cand.x, cand.y) > 15 {
        return false;
    }
    if state.position_mode == 1 && get_distance(state.anchor.x, state.anchor.y, cand.x, cand.y) > CC_SPOT_KEEP_RADIUS {
        return false;
    }
    true
}

/// Complete physical/magical `GameAuto` tick (`TMFieldScene::GameAuto`, `TMFieldScene.cpp:749-1154`)
/// supporting both AoS (`arena_soa = None`) and cache-aligned SoA (`arena_soa = Some(&soa)`).
#[inline]
pub fn step_game_auto_full<F>(
    state: &mut AutoHuntState,
    ctx: &AutoHuntContext<'_>,
    arena_soa: Option<&VisibleArenaSoA>,
    arena_aos: &[VisibleHumanEntity],
    mut try_autoskill: F,
    legacy_compat: bool,
) -> AutoHuntAction
where
    F: FnMut(&mut AutoHuntState, &VisibleHumanEntity, bool) -> i32,
{
    step_game_auto_full_dyn(state, ctx, arena_soa, arena_aos, &mut try_autoskill, legacy_compat)
}

fn step_game_auto_full_dyn(
    state: &mut AutoHuntState,
    ctx: &AutoHuntContext<'_>,
    arena_soa: Option<&VisibleArenaSoA>,
    arena_aos: &[VisibleHumanEntity],
    try_autoskill: &mut dyn FnMut(&mut AutoHuntState, &VisibleHumanEntity, bool) -> i32,
    legacy_compat: bool,
) -> AutoHuntAction {
    if let Some(act) = step_game_auto_upkeep(state, ctx, arena_soa.is_some(), legacy_compat) {
        return act;
    }

    let count = arena_soa.map_or(arena_aos.len(), VisibleArenaSoA::len);
    let get_ent = |i: usize| arena_soa.map_or_else(|| arena_aos[i], |s| s.get_entity(i));

    let cur_target = if state.auto_target_id != 0 {
        (0..count)
            .map(get_ent)
            .find(|e| e.id == state.auto_target_id && target_still_valid(state, ctx, e))
    } else {
        None
    };
    if cur_target.is_none() {
        state.auto_target_id = 0;
    }

    let allow_move = state.position_mode != 2;

    if state.game_auto_mode == 1 {
        if let Some(tgt) = cur_target {
            match evaluate_mauto_attack(state, ctx, &tgt, arena_soa, arena_aos, allow_move, legacy_compat) {
                MAutoOutcome::Attacked {
                    wire_packet,
                    local_packet,
                } => {
                    return AutoHuntAction::PhysicalAttack {
                        target_id: tgt.id,
                        wire_packet,
                        local_packet,
                    };
                }
                MAutoOutcome::Approaching(next_pos) => {
                    return AutoHuntAction::MoveTowards {
                        target_id: tgt.id,
                        next_pos,
                    };
                }
                MAutoOutcome::Rejected => {
                    if ctx.server_time < state.old_attack_time.wrapping_add(1000) || state.human_attack_delay != 0 {
                        return AutoHuntAction::None;
                    }
                    state.auto_target_id = 0;
                }
            }
        }

        if let Some(soa) = arena_soa {
            let mut mask = if state.position_mode == 1 {
                soa.simd_monster_radius_mask(state.anchor.x, state.anchor.y, CC_SPOT_ACQUIRE_RADIUS)
            } else {
                soa.simd_attackable_monster_mask()
            };
            while mask != 0 {
                let i = mask.trailing_zeros() as usize;
                mask &= mask - 1;
                let cand = soa.get_entity(i);
                if state.position_mode == 1
                    && get_distance(state.anchor.x, state.anchor.y, cand.x, cand.y) > CC_SPOT_ACQUIRE_RADIUS
                {
                    continue;
                }
                if let MAutoOutcome::Attacked {
                    wire_packet,
                    local_packet,
                } = evaluate_mauto_attack(state, ctx, &cand, arena_soa, arena_aos, false, legacy_compat)
                {
                    state.auto_target_id = cand.id;
                    return AutoHuntAction::PhysicalAttack {
                        target_id: cand.id,
                        wire_packet,
                        local_packet,
                    };
                }
            }
        } else {
            for i in 0..count {
                let cand = get_ent(i);
                if cand.id == ctx.my_id {
                    continue;
                }
                if state.position_mode == 1
                    && get_distance(state.anchor.x, state.anchor.y, cand.x, cand.y) > CC_SPOT_ACQUIRE_RADIUS
                {
                    continue;
                }
                if let MAutoOutcome::Attacked {
                    wire_packet,
                    local_packet,
                } = evaluate_mauto_attack(state, ctx, &cand, arena_soa, arena_aos, false, legacy_compat)
                {
                    state.auto_target_id = cand.id;
                    return AutoHuntAction::PhysicalAttack {
                        target_id: cand.id,
                        wire_packet,
                        local_packet,
                    };
                }
            }
        }

        if allow_move {
            if let Some(soa) = arena_soa {
                let mut mask = soa.simd_monster_radius_mask(ctx.my_x, ctx.my_y, CC_CHASE_RADIUS);
                if state.position_mode == 1 {
                    mask &= soa.simd_monster_radius_mask(state.anchor.x, state.anchor.y, CC_SPOT_ACQUIRE_RADIUS);
                }
                while mask != 0 {
                    let i = mask.trailing_zeros() as usize;
                    mask &= mask - 1;
                    let cand = soa.get_entity(i);
                    if get_distance(ctx.my_x, ctx.my_y, cand.x, cand.y) > CC_CHASE_RADIUS {
                        continue;
                    }
                    if state.position_mode == 1
                        && get_distance(state.anchor.x, state.anchor.y, cand.x, cand.y) > CC_SPOT_ACQUIRE_RADIUS
                    {
                        continue;
                    }
                    let (mut htx, mut hty) = (cand.x, cand.y);
                    get_hit_position(
                        ctx.my_x,
                        ctx.my_y,
                        &mut htx,
                        &mut hty,
                        ctx.height_grid,
                        ctx.height_buf,
                        8,
                    );
                    if htx != cand.x || hty != cand.y {
                        continue;
                    }
                    match evaluate_mauto_attack(state, ctx, &cand, arena_soa, arena_aos, true, legacy_compat) {
                        MAutoOutcome::Attacked {
                            wire_packet,
                            local_packet,
                        } => {
                            state.auto_target_id = cand.id;
                            return AutoHuntAction::PhysicalAttack {
                                target_id: cand.id,
                                wire_packet,
                                local_packet,
                            };
                        }
                        MAutoOutcome::Approaching(next_pos) => {
                            state.auto_target_id = cand.id;
                            return AutoHuntAction::MoveTowards {
                                target_id: cand.id,
                                next_pos,
                            };
                        }
                        MAutoOutcome::Rejected => {}
                    }
                }
            } else {
                for i in 0..count {
                    let cand = get_ent(i);
                    if cand.id == ctx.my_id || get_distance(ctx.my_x, ctx.my_y, cand.x, cand.y) > CC_CHASE_RADIUS {
                        continue;
                    }
                    if state.position_mode == 1
                        && get_distance(state.anchor.x, state.anchor.y, cand.x, cand.y) > CC_SPOT_ACQUIRE_RADIUS
                    {
                        continue;
                    }
                    let (mut htx, mut hty) = (cand.x, cand.y);
                    get_hit_position(
                        ctx.my_x,
                        ctx.my_y,
                        &mut htx,
                        &mut hty,
                        ctx.height_grid,
                        ctx.height_buf,
                        8,
                    );
                    if htx != cand.x || hty != cand.y {
                        continue;
                    }
                    match evaluate_mauto_attack(state, ctx, &cand, arena_soa, arena_aos, true, legacy_compat) {
                        MAutoOutcome::Attacked {
                            wire_packet,
                            local_packet,
                        } => {
                            state.auto_target_id = cand.id;
                            return AutoHuntAction::PhysicalAttack {
                                target_id: cand.id,
                                wire_packet,
                                local_packet,
                            };
                        }
                        MAutoOutcome::Approaching(next_pos) => {
                            state.auto_target_id = cand.id;
                            return AutoHuntAction::MoveTowards {
                                target_id: cand.id,
                                next_pos,
                            };
                        }
                        MAutoOutcome::Rejected => {}
                    }
                }
            }
        }
    } else if state.game_auto_mode == 2 {
        if ctx.my_skill_black {
            return AutoHuntAction::None;
        }
        if let Some(tgt) = cur_target {
            let rnt = try_autoskill(state, &tgt, allow_move);
            if rnt == 1 || rnt == 2 {
                return AutoHuntAction::None;
            }
            if ctx.server_time < state.old_attack_time.wrapping_add(1000) {
                return AutoHuntAction::None;
            }
            state.auto_target_id = 0;
        }
        for i in 0..count {
            let cand = get_ent(i);
            if cand.id == ctx.my_id {
                continue;
            }
            if state.position_mode == 1
                && get_distance(state.anchor.x, state.anchor.y, cand.x, cand.y) > CC_SPOT_ACQUIRE_RADIUS
            {
                continue;
            }
            if try_autoskill(state, &cand, false) == 1 {
                state.auto_target_id = cand.id;
                return AutoHuntAction::None;
            }
        }
        if allow_move {
            for i in 0..count {
                let cand = get_ent(i);
                if cand.id == ctx.my_id || get_distance(ctx.my_x, ctx.my_y, cand.x, cand.y) > CC_CHASE_RADIUS {
                    continue;
                }
                if state.position_mode == 1
                    && get_distance(state.anchor.x, state.anchor.y, cand.x, cand.y) > CC_SPOT_ACQUIRE_RADIUS
                {
                    continue;
                }
                let (mut htx, mut hty) = (cand.x, cand.y);
                get_hit_position(
                    ctx.my_x,
                    ctx.my_y,
                    &mut htx,
                    &mut hty,
                    ctx.height_grid,
                    ctx.height_buf,
                    8,
                );
                if htx != cand.x || hty != cand.y {
                    continue;
                }
                let rnt = try_autoskill(state, &cand, true);
                if rnt == 1 || rnt == 2 {
                    state.auto_target_id = cand.id;
                    return AutoHuntAction::None;
                }
            }
        }
    }

    if state.position_mode == 1
        && state.auto_target_id == 0
        && !ctx.my_die
        && (ctx.my_x != state.anchor.x || ctx.my_y != state.anchor.y)
        && ctx.server_time >= state.old_attack_time.wrapping_add(1100)
    {
        state.vec_my_next = state.anchor;
        return AutoHuntAction::ReturnToAnchor(state.anchor);
    }

    AutoHuntAction::None
}
