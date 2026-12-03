//! Skill `InstanceType` `1..=12` resolution, healing, detox, summon, and NPC aggro transfer (`_MSG_Attack.cpp`).

use crate::combat::skill_damage::get_skill_damage;
use crate::dispatch::grid_multicast::grid_multicast_move;
use crate::dispatch::unicast::{send_equip, send_score, send_set_hp_mp};
use crate::entities::progression::compute_mob_current_score;
use crate::loaders::language::LangArg;
use crate::packets::MSG_ACTION_SIZE;
use crate::packets::attack_wire::MsgAttackWire;
use crate::packets::builders::build_action;
use crate::systems::attack_guards::resolve_elemental;
use crate::systems::attack_state::{
    AttackContext, AttackSink, NN_CANT_SUMMON_DEAD_PERSON, NN_CANT_USE_THAT_HERE, NN_SUMMON_NOT_ALLOWED_HERE,
    NN_TOO_HIGH_LEVEL_TO_SUMMON, SN_SUMMONED_BY_S, log_grid_move_overlap, send_attack_lang, send_attack_lang_fmt,
};
use crate::systems::session_core::set_req_hp;
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::{MAX_AFFECT, MAX_ENEMY, MAX_MOB, MAX_USER, MOB_PEACE, MSG_ACTION_OPCODE};
use crate::world::get_village;
use crate::world::grid::get_attribute;

pub(crate) enum SkillControl {
    ContinueTarget,
    BreakLoop,
    ReturnEarly,
    Proceed,
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn resolve_healing(
    ctx: &mut AttackContext<'_, '_, '_>,
    conn: usize,
    idx: usize,
    skill_num: i32,
    special: i32,
    map_att: u8,
    pkt: &mut MsgAttackWire,
    slot_i: usize,
    unk2: &mut i32,
) -> (SkillControl, i64) {
    if ctx.sess.world.mobs[idx].mob.clan == 4 {
        return (SkillControl::ContinueTarget, 0);
    }
    let t_att = get_attribute(
        ctx.sess.attr,
        ctx.sess.world.mobs[idx].target_x,
        ctx.sess.world.mobs[idx].target_y,
    ) & 0x40;
    if map_att == 0 && t_att != 0 {
        pkt.dam[slot_i].target_id = 0;
        pkt.dam[slot_i].damage = 0;
        return (SkillControl::ContinueTarget, 0);
    }
    let inst_val = ctx.sess.spells.get(skill_num).map_or(0, |s| s.instance_value);
    let mut dam = if skill_num == 27 {
        i64::from(special * 2 + inst_val)
    } else {
        i64::from((special * 3) / 2 + inst_val)
    };
    let cm = ctx.sess.world.mobs[conn].extra.class_master;
    if cm != 2 && cm != 1 {
        dam *= 2;
        if dam >= 1090 {
            dam = 1100;
        }
    } else if dam >= 510 {
        dam = 510;
    }
    dam = -dam;
    if dam < 0 && dam > -6 {
        dam = -6;
    }
    let mob_hp = ctx.sess.world.mobs[idx].mob.current_score.hp;
    let eq13 = ctx.sess.world.mobs[idx].mob.equip[13];
    let delta = if eq13.index == 786 || eq13.index == 1936 || eq13.index == 1937 {
        let mut sanc = i32::from(eq13.effects[0].value).max(2);
        let mult = match eq13.index {
            786 => 1,
            1936 => {
                sanc *= 10;
                10
            }
            _ => {
                sanc *= 1000;
                20
            }
        };
        (dam as i32) / (sanc * mult)
    } else {
        dam as i32
    };
    let new_hp = (mob_hp - delta).min(ctx.sess.world.mobs[idx].mob.current_score.max_hp);
    ctx.sess.world.mobs[idx].mob.current_score.hp = new_hp;
    if idx > 0 && idx < MAX_USER {
        set_req_hp(ctx.sess, idx);
        ctx.sync_player_slot(idx);
    } else {
        ctx.sync_npc_slot(idx);
    }
    let calc_exp = ((new_hp - mob_hp) >> 3).clamp(0, 120);
    if calc_exp > 0 && conn != idx && conn > 0 && conn < MAX_USER {
        let v = get_village(ctx.sess.world.mobs[idx].target_x, ctx.sess.world.mobs[idx].target_y);
        if !(0..5).contains(&v) && *unk2 < calc_exp {
            *unk2 = calc_exp;
        }
    }
    (SkillControl::Proceed, dam)
}

#[inline(never)]
fn resolve_summon_party(
    ctx: &mut AttackContext<'_, '_, '_>,
    sink: &mut dyn AttackSink,
    conn: usize,
    idx: usize,
    special: i32,
) -> SkillControl {
    if ctx.sess.world.mobs[idx].mob.current_score.hp <= 0 {
        send_attack_lang(ctx, sink, conn, NN_CANT_SUMMON_DEAD_PERSON);
        return SkillControl::BreakLoop;
    }
    let att = get_attribute(
        ctx.sess.attr,
        ctx.sess.world.mobs[conn].target_x,
        ctx.sess.world.mobs[conn].target_y,
    );
    if (att & 0x4) != 0 && ctx.sess.world.mobs[conn].mob.current_score.level < 1000 {
        send_attack_lang(ctx, sink, conn, NN_SUMMON_NOT_ALLOWED_HERE);
        return SkillControl::ContinueTarget;
    }
    if ctx.sess.world.mobs[idx].mob.current_score.hp > ctx.sess.world.mobs[conn].mob.current_score.hp + special + 30 {
        send_attack_lang(ctx, sink, conn, NN_TOO_HIGH_LEVEL_TO_SUMMON);
        return SkillControl::ContinueTarget;
    }
    if (ctx.sess.world.mobs[idx].target_x & 0xFF00) == 0 && (ctx.sess.world.mobs[idx].target_y & 0xFF00) == 0 {
        send_attack_lang(ctx, sink, conn, NN_CANT_USE_THAT_HERE);
        return SkillControl::ReturnEarly;
    }
    if idx < MAX_USER && ctx.sess.world.users[idx].mode == crate::tables::USER_PLAY {
        let (mut tx, mut ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
        let _ = if ctx.sess.world.use_soa {
            ctx.sess
                .world
                .mob_grid
                .find_empty_soa(idx as u16, &mut tx, &mut ty, ctx.sess.world.heights)
        } else {
            ctx.sess
                .world
                .mob_grid
                .find_empty(idx as u16, &mut tx, &mut ty, ctx.sess.world.heights)
        };
        let mut act = build_action(
            &ctx.sess.world.mobs[idx],
            idx,
            tx as i16,
            ty as i16,
            ctx.sess.world.state.current_time,
        );
        act.effect = 1;
        let act_raw: [u8; MSG_ACTION_SIZE] = act.encode(MSG_ACTION_OPCODE);
        let _ = sink.send_one_message(idx, &act_raw);
        log_grid_move_overlap(ctx, sink, idx, tx, ty);
        ctx.sess
            .world
            .with_dispatch(|w| grid_multicast_move(w, sink, idx, tx, ty, Some(&act_raw)));
        ctx.sync_player_slot(idx);
        let mn = ctx.sess.world.mobs[conn].mob.mob_name;
        send_attack_lang_fmt(ctx, sink, idx, SN_SUMMONED_BY_S, &[LangArg::Str(cstr_bytes(&mn))]);
    }
    SkillControl::Proceed
}

#[inline(never)]
fn resolve_invisibility_scan(ctx: &mut AttackContext<'_, '_, '_>, conn: usize, idx: usize) {
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.npc_soa.as_deref()
    {
        let mut hits = core::mem::take(&mut ctx.state.hits_scratch);
        soa.scan_combat_target_soa(idx, &mut hits);
        for &l in &hits {
            for m in 0..MAX_ENEMY {
                if i32::from(ctx.sess.world.mobs[l].enemy_list[m]) == idx as i32 {
                    ctx.sess.world.mobs[l].enemy_list[m] = conn as i16;
                }
            }
            ctx.sess.world.mobs[l].current_target = conn as i16;
            ctx.sync_npc_slot(l);
        }
        ctx.state.hits_scratch = hits;
        return;
    }
    let limit = ctx.sess.world.mobs.len().min(MAX_MOB);
    let idx_i16 = idx as i16;
    let conn_i16 = conn as i16;
    for mob in &mut ctx.sess.world.mobs[MAX_USER..limit] {
        if mob.mode == crate::tables::MOB_COMBAT && mob.current_target == idx_i16 {
            for slot in &mut mob.enemy_list {
                if *slot == idx_i16 {
                    *slot = conn_i16;
                }
            }
            mob.current_target = conn_i16;
        }
    }
}

#[inline(never)]
fn resolve_ethereal_flames(ctx: &mut AttackContext<'_, '_, '_>, sink: &mut dyn AttackSink, conn: usize, idx: usize) {
    let rd = ctx.sess.world.rng.next_i32() % 100;
    if idx >= MAX_USER {
        return;
    }
    let chance = (i32::from(ctx.sess.world.mobs[conn].mob.base_score.special[1]) + 1) / 7;
    if rd > chance {
        let burn_mp =
            ((ctx.sess.world.mobs[idx].mob.current_score.mp + 1) / 100) * (10 + (ctx.sess.world.rng.next_i32() % 10));
        let cur_mp = ctx.sess.world.mobs[idx].mob.current_score.mp;
        ctx.sess.world.mobs[idx].mob.current_score.mp = if burn_mp > cur_mp { 0 } else { cur_mp - burn_mp };
        ctx.sess.world.users[idx].req_mp = ctx.sess.world.mobs[idx].mob.current_score.mp;
        ctx.sess.world.with_dispatch(|w| {
            send_set_hp_mp(w, sink, idx);
            send_score(w, sink, idx);
        });
        ctx.sync_player_slot(idx);
        return;
    }
    for k in 0..MAX_AFFECT {
        let t = ctx.sess.world.mobs[idx].affect[k].kind;
        if t == 18 || t == 16 || t == 14 || t == 19 {
            ctx.sess.world.mobs[idx].affect[k].kind = 0;
        }
    }
    ctx.sess.world.with_dispatch(|w| send_equip(w, sink, idx, 0));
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
    ctx.sync_player_slot(idx);
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_skill_instance_type(
    ctx: &mut AttackContext<'_, '_, '_>,
    sink: &mut dyn AttackSink,
    conn: usize,
    idx: usize,
    skill_num: i32,
    inst_type: i32,
    special: i32,
    master: i32,
    map_att: u8,
    save_mp: (i32, i32),
    client_tick: u32,
    skip_tick: u32,
    pkt: &mut MsgAttackWire,
    slot_i: usize,
    unk2: &mut i32,
) -> (SkillControl, i64) {
    let mut dam = 0i64;
    if (1..=5).contains(&inst_type) {
        dam = resolve_elemental(
            ctx,
            conn,
            idx,
            skill_num,
            inst_type,
            master,
            pkt,
            client_tick,
            skip_tick,
        );
    }
    if skill_num == 79 {
        let face = i32::from(ctx.sess.world.mobs[conn].mob.equip[0].index);
        let wd = ctx.sess.world.mobs[conn].weapon_damage;
        let base_d = get_skill_damage(
            ctx.sess.spells,
            skill_num,
            &ctx.sess.world.mobs[conn].mob,
            ctx.state.cfg.current_weather,
            wd,
            face,
        );
        let mut ac = ctx.sess.world.mobs[idx].mob.current_score.ac;
        if idx < MAX_USER {
            ac *= 3;
        }
        dam = i64::from(crate::combat::get_damage(base_d, ac, master, ctx.sess.world.rng) / 2);
        return (SkillControl::Proceed, dam);
    }
    match inst_type {
        6 => return resolve_healing(ctx, conn, idx, skill_num, special, map_att, pkt, slot_i, unk2),
        7 => {
            ctx.sess.world.mobs[idx].mode = MOB_PEACE;
            ctx.sess.world.mobs[idx].current_target = 0;
            ctx.sess.world.mobs[idx].enemy_list.fill(0);
            ctx.sync_npc_slot(idx);
        }
        8 => {
            let mut need_update = false;
            let has_b7 = (ctx.sess.world.mobs[conn].mob.learned_skill[0] & (1 << 7)) != 0;
            for k in 0..MAX_AFFECT {
                let t = ctx.sess.world.mobs[idx].affect[k].kind;
                if matches!(t, 1 | 3 | 5 | 7 | 10 | 12 | 20) || (t == 32 && has_b7) {
                    ctx.sess.world.mobs[idx].affect[k].kind = 0;
                    need_update = true;
                }
            }
            if need_update {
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
        9 => return (resolve_summon_party(ctx, sink, conn, idx, special), 0),
        10 if idx < MAX_USER => resolve_invisibility_scan(ctx, conn, idx),
        11 => {
            let inst_val = ctx.sess.spells.get(skill_num).map_or(0, |s| s.instance_value);
            if (1..=50).contains(&inst_val) {
                let s2 = i32::from(ctx.sess.world.mobs[conn].mob.current_score.special[2]);
                let summons = match inst_val {
                    1 | 2 => s2 / 30,
                    3..=5 => s2 / 40,
                    6 | 7 => s2 / 80,
                    8 => 1,
                    _ => 0,
                };
                if sink.on_attack_generate_summon(conn, inst_val - 1, summons) == 0 {
                    ctx.sess.world.mobs[conn].mob.current_score.mp = save_mp.0;
                    ctx.sess.world.users[conn].req_mp = save_mp.1;
                }
            }
            dam = 0;
        }
        12 => {
            resolve_ethereal_flames(ctx, sink, conn, idx);
            if idx < MAX_USER {
                return (SkillControl::ContinueTarget, 0);
            }
        }
        _ => {}
    }
    (SkillControl::Proceed, dam)
}
