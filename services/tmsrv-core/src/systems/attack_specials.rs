//! Special named skills (`6`, `22`, `30`, `31`, `41/44`, `47`, `98`, `99`, `102`, transforms) (`_MSG_Attack.cpp`).

use crate::dispatch::grid_multicast::{grid_multicast_move, grid_multicast_pos};
use crate::dispatch::unicast::{send_equip, send_etc, send_score, send_set_hp_mp};
use crate::entities::progression::compute_mob_current_score;
use crate::packets::MSG_ACTION_SIZE;
use crate::packets::attack_wire::MsgAttackWire;
use crate::packets::builders::{build_action, build_create_mob};
use crate::systems::attack_guards::apply_self_resurrection;
use crate::systems::attack_skills::SkillControl;
use crate::systems::attack_state::{
    AttackContext, AttackSink, apply_affect_ctx, apply_tick_ctx, log_grid_move_overlap,
};
use crate::tables::{
    MAX_AFFECT, MAX_GRIDX, MAX_GRIDY, MAX_LEVEL, MAX_TARGET, MAX_USER, MSG_ACTION_OPCODE, MSG_CREATE_MOB_OPCODE,
    USER_PLAY,
};
use crate::world::grid::get_attribute;

#[inline(never)]
fn apply_furia_divina(ctx: &mut AttackContext<'_, '_, '_>, sink: &mut dyn AttackSink, conn: usize, idx: usize) {
    if idx >= MAX_USER && ctx.sess.world.mobs[idx].mob.merchant != 0 {
        return;
    }
    let eq0 = ctx.sess.world.mobs[idx].mob.equip[0].index;
    let gi = ctx.sess.world.mobs[idx].generate_index;
    if eq0 == 219 || eq0 == 220 || eq0 == 362 || gi == 8 || gi == 9 || ctx.sess.world.mobs[idx].mob.clan == 6 {
        return;
    }
    ctx.sess.world.mobs[idx].route[0] = 0;
    let mut px = ctx.sess.world.mobs[conn].target_x;
    let mut py = ctx.sess.world.mobs[conn].target_y;
    let (tx, ty) = (ctx.sess.world.mobs[idx].target_x, ctx.sess.world.mobs[idx].target_y);
    if px < tx {
        px += 1;
    } else if px > tx {
        px -= 1;
    }
    if py < ty {
        py += 1;
    } else if py > ty {
        py -= 1;
    }
    let ok = if ctx.sess.world.use_soa {
        ctx.sess
            .world
            .mob_grid
            .find_empty_soa(idx as u16, &mut px, &mut py, ctx.sess.world.heights)
    } else {
        ctx.sess
            .world
            .mob_grid
            .find_empty(idx as u16, &mut px, &mut py, ctx.sess.world.heights)
    };
    if !ok {
        return;
    }
    let kind2 = i32::from(ctx.sess.world.mobs[conn].mob.current_score.special[1]);
    let kind_val = if idx > MAX_USER {
        kind2 / 5 + 40
    } else {
        kind2 / 10 + 20
    };
    let cm_c = ctx.sess.world.mobs[conn].extra.class_master;
    let lv_c = i32::from(ctx.sess.world.mobs[conn].mob.current_score.level);
    let cm_i = ctx.sess.world.mobs[idx].extra.class_master;
    let lv_i = i32::from(ctx.sess.world.mobs[idx].mob.current_score.level);
    let level_dif = if cm_c != 2 && cm_c != 1 {
        lv_c
    } else {
        let r_lv = if cm_i != 2 && cm_i != 1 { lv_i + MAX_LEVEL } else { lv_i };
        lv_c + MAX_LEVEL - r_lv
    } >> 2;
    let chance = (kind_val + level_dif).min(50);
    if (ctx.sess.world.rng.next_i32() % 100) >= chance {
        return;
    }
    let mut act1 = build_action(
        &ctx.sess.world.mobs[idx],
        idx,
        px as i16,
        py as i16,
        ctx.sess.world.state.current_time,
    );
    act1.effect = 2;
    act1.speed = 6;
    let buf1 = act1.encode(MSG_ACTION_OPCODE);
    log_grid_move_overlap(ctx, sink, idx, px, py);
    ctx.sess
        .world
        .with_dispatch(|w| grid_multicast_move(w, sink, idx, px, py, Some(&buf1)));
    if idx < MAX_USER {
        let mut act2 = build_action(
            &ctx.sess.world.mobs[idx],
            idx,
            px as i16,
            py as i16,
            ctx.sess.world.state.current_time,
        );
        act2.effect = 2;
        act2.speed = 6;
        let buf2 = act2.encode(MSG_ACTION_OPCODE);
        let _ = sink.send_message(idx, &buf2, false);
        ctx.sync_player_slot(idx);
    } else {
        sink.on_set_battle(idx, conn);
    }
}

#[inline(never)]
fn apply_exterminar(
    ctx: &mut AttackContext<'_, '_, '_>,
    sink: &mut dyn AttackSink,
    conn: usize,
    idx: usize,
    pkt: &mut MsgAttackWire,
    dam: &mut i64,
) {
    let cur_mp = i64::from(ctx.sess.world.mobs[conn].mob.current_score.mp);
    ctx.sess.world.mobs[conn].mob.current_score.mp = 0;
    ctx.sess.world.users[conn].req_mp = 0;
    pkt.current_mp = 0;
    let c_int = i64::from(ctx.sess.world.mobs[conn].mob.current_score.int_stat);
    *dam = (*dam + cur_mp) + (c_int / 2);

    let mut px = ctx.sess.world.mobs[idx].target_x;
    let mut py = ctx.sess.world.mobs[idx].target_y;
    let ok = if ctx.sess.world.use_soa {
        ctx.sess
            .world
            .mob_grid
            .find_empty_soa(conn as u16, &mut px, &mut py, ctx.sess.world.heights)
    } else {
        ctx.sess
            .world
            .mob_grid
            .find_empty(conn as u16, &mut px, &mut py, ctx.sess.world.heights)
    };
    let eq0 = ctx.sess.world.mobs[idx].mob.equip[0].index;
    if ok && eq0 != 219 && eq0 != 220 {
        let mut a1 = build_action(
            &ctx.sess.world.mobs[idx],
            idx,
            px as i16,
            py as i16,
            ctx.sess.world.state.current_time,
        );
        a1.speed = 2;
        let b1: [u8; MSG_ACTION_SIZE] = a1.encode(2);
        log_grid_move_overlap(ctx, sink, idx, px, py);
        ctx.sess
            .world
            .with_dispatch(|w| grid_multicast_move(w, sink, idx, px, py, Some(&b1)));
        if idx < MAX_USER {
            let _ = sink.send_message(idx, &b1, false);
            ctx.sync_player_slot(idx);
        }
        let mut a2 = build_action(
            &ctx.sess.world.mobs[conn],
            conn,
            px as i16,
            py as i16,
            ctx.sess.world.state.current_time,
        );
        a2.speed = 2;
        let b2: [u8; MSG_ACTION_SIZE] = a2.encode(2);
        log_grid_move_overlap(ctx, sink, conn, px, py);
        ctx.sess
            .world
            .with_dispatch(|w| grid_multicast_move(w, sink, conn, px, py, Some(&b2)));
        let _ = sink.send_message(conn, &b2, false);
        ctx.sync_player_slot(conn);
    }
}

#[inline(never)]
fn apply_multi_target_buff(
    ctx: &mut AttackContext<'_, '_, '_>,
    sink: &mut dyn AttackSink,
    skill_num: i32,
    delay: i32,
    level: i32,
    special: i32,
    pkt: &MsgAttackWire,
) {
    let skill_target = ((special / 25) + 2).clamp(2, MAX_TARGET as i32) as usize;
    let limit = skill_target.min(pkt.max_iter_slots());
    for dam in &pkt.dam[..limit] {
        let tid = usize::from(dam.target_id);
        if tid == 0 || tid >= MAX_USER || ctx.sess.world.users[tid].mode != USER_PLAY {
            continue;
        }
        if apply_affect_ctx(ctx, tid, skill_num, delay, level) {
            ctx.sess.world.with_dispatch(|w| send_score(w, sink, tid));
        }
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_special_skills_and_buffs(
    ctx: &mut AttackContext<'_, '_, '_>,
    sink: &mut dyn AttackSink,
    conn: usize,
    idx: usize,
    skill_num: i32,
    level: i32,
    mut delay: i32,
    special: i32,
    map_att: u8,
    hp_before: i32,
    leader: usize,
    mob_leader: usize,
    guild: i32,
    mob_guild: i32,
    pkt: &mut MsgAttackWire,
    dam: &mut i64,
    unk2: &mut i32,
) -> SkillControl {
    match skill_num {
        6 => {
            apply_furia_divina(ctx, sink, conn, idx);
            return SkillControl::BreakLoop;
        }
        22 => apply_exterminar(ctx, sink, conn, idx, pkt, dam),
        30 => {
            *dam += i64::from(hp_before);
            let new_hp = ctx.sess.world.mobs[conn].mob.current_score.hp / 6 + 1;
            ctx.sess.world.mobs[conn].mob.current_score.hp = new_hp;
            ctx.sess.world.users[conn].req_hp = new_hp;
        }
        31 => {
            let max_hp = ctx.sess.world.mobs[conn].mob.current_score.max_hp;
            let rev_hp = ((ctx.sess.world.rng.next_i32() % 10) + 10) * ((max_hp + 1) / 100);
            ctx.sess.world.mobs[conn].mob.current_score.mp = 0;
            ctx.sess.world.users[conn].req_mp = 0;
            pkt.current_mp = 0;
            ctx.sess.world.with_dispatch(|w| send_set_hp_mp(w, sink, conn));
            if (ctx.sess.world.rng.next_i32() % 100) < 70 {
                ctx.sess.world.mobs[idx].mob.current_score.hp = rev_hp;
                if idx < MAX_USER {
                    ctx.sess.world.users[idx].num_error = 0;
                }
                let br_state = ctx.sess.world.state.br_state;
                ctx.sess.world.with_dispatch(|w| {
                    send_score(w, sink, idx);
                    send_set_hp_mp(w, sink, idx);
                    send_etc(w, sink, idx);
                    let mut raw = build_create_mob(w.mobs, idx, w.current_time, br_state)
                        .0
                        .encode(MSG_CREATE_MOB_OPCODE);
                    let (mx, my) = (w.mobs[idx].target_x, w.mobs[idx].target_y);
                    grid_multicast_pos(w, sink, mx, my, &mut raw, 0);
                });
                if idx < MAX_USER {
                    ctx.sync_player_slot(idx);
                }
            }
        }
        41 | 44 => {
            apply_multi_target_buff(ctx, sink, skill_num, delay, level, special, pkt);
            return SkillControl::BreakLoop;
        }
        47 => {
            for k in 0..MAX_AFFECT {
                if ctx.sess.world.mobs[idx].affect[k].kind == 19 {
                    ctx.sess.world.mobs[idx].affect[k] = Default::default();
                    let use_soa = ctx.sess.world.use_soa;
                    compute_mob_current_score(
                        &mut ctx.sess.world.mobs[idx],
                        idx,
                        ctx.sess.world.users,
                        &[],
                        ctx.sess.world.item_list,
                        use_soa,
                    );
                    ctx.sess.world.with_dispatch(|w| send_score(w, sink, idx));
                    if idx < MAX_USER {
                        ctx.sync_player_slot(idx);
                    }
                    return SkillControl::BreakLoop;
                }
            }
        }
        98 => {
            let (tx, ty) = (i32::from(pkt.target_x), i32::from(pkt.target_y));
            if tx < 0 || tx >= MAX_GRIDX as i32 || ty < 0 || ty >= MAX_GRIDY as i32 {
                return SkillControl::BreakLoop;
            }
            let att = get_attribute(ctx.sess.attr, tx, ty) & 0x40;
            if map_att == 0 && att == 1 {
                return SkillControl::ContinueTarget;
            }
            sink.on_create_mob(b"Vinha", tx, ty, b"Boss", 3);
            return SkillControl::BreakLoop;
        }
        _ => {}
    }

    let aggressive = ctx.sess.spells.get(skill_num).map_or(0, |s| s.aggressive);
    let mut same_lg = 1;
    if aggressive != 0 {
        if leader == mob_leader || guild == mob_guild {
            same_lg = 0;
        }
        let affect_resist = ctx.sess.spells.get(skill_num).map_or(0, |s| s.affect_resist);
        let cm_idx = ctx.sess.world.mobs[idx].extra.class_master;
        let lv_idx = i32::from(ctx.sess.world.mobs[idx].mob.current_score.level);
        let idx_lv = if cm_idx == 2 || cm_idx == 1 {
            lv_idx
        } else {
            lv_idx + MAX_LEVEL
        };
        let cm_conn = ctx.sess.world.mobs[conn].extra.class_master;
        let lv_conn = i32::from(ctx.sess.world.mobs[conn].mob.current_score.level);
        let conn_lv = if cm_conn == 2 || cm_idx == 1 {
            lv_conn
        } else {
            lv_conn + MAX_LEVEL
        };
        let dif_lv = -((idx_lv - conn_lv) / 2);
        if (1..=4).contains(&affect_resist) {
            let r = ctx.sess.world.rng.next_i32() % 100;
            if r > i32::from(ctx.sess.world.mobs[idx].mob.regen_mp) + affect_resist + dif_lv {
                same_lg = 0;
            }
        }
        if (ctx.sess.world.mobs[idx].mob.rsv & 0x80) != 0 || (conn < MAX_USER && ctx.sess.world.mobs[idx].mob.clan == 6)
        {
            same_lg = 0;
        }
    }
    if same_lg != 0 {
        if skill_num == 102 {
            let cm = ctx.sess.world.mobs[conn].extra.class_master;
            let lv = i32::from(ctx.sess.world.mobs[conn].mob.current_score.level);
            if cm == 2 {
                delay = 200;
            } else if cm != 2 && cm != 1 {
                delay = if lv < 39 {
                    200 - (39 - lv) * 4
                } else if lv >= 199 {
                    400
                } else {
                    200
                };
            }
        }
        if apply_affect_ctx(ctx, idx, skill_num, delay, special) {
            *unk2 = 1;
        }
        if apply_tick_ctx(ctx, idx, skill_num, delay, special) {
            *unk2 = 1;
        }
        if *unk2 != 0 {
            let use_soa = ctx.sess.world.use_soa;
            compute_mob_current_score(
                &mut ctx.sess.world.mobs[idx],
                idx,
                ctx.sess.world.users,
                &[],
                ctx.sess.world.item_list,
                use_soa,
            );
            ctx.sess.world.with_dispatch(|w| send_score(w, sink, idx));
            if idx < MAX_USER {
                ctx.sync_player_slot(idx);
            }
        }
    }
    if matches!(skill_num, 64 | 66 | 68 | 70 | 71) {
        let use_soa = ctx.sess.world.use_soa;
        compute_mob_current_score(
            &mut ctx.sess.world.mobs[conn],
            conn,
            ctx.sess.world.users,
            &[],
            ctx.sess.world.item_list,
            use_soa,
        );
        ctx.sess.world.with_dispatch(|w| {
            send_score(w, sink, conn);
            send_equip(w, sink, conn, 0);
        });
    }
    if ctx.sess.world.mobs[conn].mob.current_score.hp == 0 && skill_num == 99 {
        apply_self_resurrection(ctx, sink, conn);
    }
    SkillControl::Proceed
}
