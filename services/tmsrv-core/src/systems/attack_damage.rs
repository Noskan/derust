//! Post-formula damage mitigation, PK/Parry, mount split, Mana Shield, and aggro propagation (`_MSG_Attack.cpp`).

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::send_say;
use crate::entities::progression::get_parry_rate;
use crate::entities::{get_guilty, get_pk_point, set_guilty};
use crate::loaders::language::LangArg;
use crate::packets::attack_wire::MsgAttackWire;
use crate::packets::builders::build_create_mob;
use crate::systems::attack_state::{
    AttackContext, AttackSink, DN_CANT_KILL_USER, MAX_DAMAGE, apply_affect_ctx, apply_tick_ctx,
    clear_dead_party_summon, emit_attack_log, format_local_say, send_attack_lang_fmt,
};
use crate::systems::mount::{link_mount_hp, process_adult_mount};
use crate::systems::session_core::set_req_hp;
use crate::tables::item_tables::{RSV_DRAIN, RSV_FROST};
use crate::tables::{
    MAX_AFFECT, MAX_GUILDZONE, MAX_LEVEL, MAX_MOB, MAX_PARTY, MAX_USER, MOB_EMPTY, MSG_CREATE_MOB_OPCODE, USER_PLAY,
};
use crate::world::grid::get_attribute;
use crate::world::{get_arena, get_village};

#[inline(never)]
fn resolve_pvp_and_parry(
    ctx: &mut AttackContext<'_, '_, '_>,
    sink: &mut dyn AttackSink,
    conn: usize,
    idx: usize,
    skill_num: i32,
    mut dam: i64,
) -> i64 {
    let mut summoner = idx;
    if idx >= MAX_USER && ctx.sess.world.mobs[idx].mob.clan == 4 {
        let sm = ctx.sess.world.mobs[idx].summoner;
        if sm > 0 && (sm as usize) < MAX_USER && ctx.sess.world.users[sm as usize].mode == USER_PLAY {
            summoner = sm as usize;
        }
    }
    if summoner >= MAX_USER {
        return dam;
    }

    let point_pk = get_pk_point(ctx.sess.world.mobs, conn);
    let sum_pk = get_pk_point(ctx.sess.world.mobs, summoner);
    let (cx, cy) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let arena = get_arena(cx, cy);
    let village = get_village(cx, cy);
    let (mx, my) = (cx >> 7, cy >> 7);
    let mut is_war = false;
    let cg = ctx.sess.world.mobs[conn].mob.guild;
    let sg = ctx.sess.world.mobs[summoner].mob.guild;
    if cg > 0
        && sg > 0
        && ctx.sess.world.guild_war.get(cg as usize).copied() == Some(sg)
        && ctx.sess.world.guild_war.get(sg as usize).copied() == Some(cg)
    {
        is_war = true;
    }
    if ctx.sess.world.state.castle_state != 0 && mx == 8 && my == 13 {
        is_war = true;
    }
    let map_pk = mx == 1 && my == 31;
    if arena == MAX_GUILDZONE as i32 && village == MAX_GUILDZONE as i32 && !map_pk && !is_war {
        if point_pk <= 10 && sum_pk > 10 {
            send_attack_lang_fmt(ctx, sink, conn, DN_CANT_KILL_USER, &[LangArg::Int(point_pk)]);
            dam = 0;
        } else if sum_pk > 10 && dam > 0 {
            let g_c = get_guilty(ctx.sess.world.mobs, conn);
            set_guilty(ctx.sess.world.mobs, conn, 8);
            let g_i = get_guilty(ctx.sess.world.mobs, idx);
            set_guilty(ctx.sess.world.mobs, idx, 8);
            let br_state = ctx.sess.world.state.br_state;
            if g_c == 0 {
                ctx.sess.world.with_dispatch(|w| {
                    let mut raw = build_create_mob(w.mobs, conn, w.current_time, br_state)
                        .0
                        .encode(MSG_CREATE_MOB_OPCODE);
                    grid_multicast_pos(w, sink, cx, cy, &mut raw, 0);
                });
            }
            if g_i == 0 {
                ctx.sess.world.with_dispatch(|w| {
                    let mut raw = build_create_mob(w.mobs, idx, w.current_time, br_state)
                        .0
                        .encode(MSG_CREATE_MOB_OPCODE);
                    let (ix, iy) = (w.mobs[idx].target_x, w.mobs[idx].target_y);
                    grid_multicast_pos(w, sink, ix, iy, &mut raw, 0);
                });
            }
        }
    }
    if idx != conn {
        let mut att_dex = i32::from(ctx.sess.world.mobs[conn].mob.current_score.dex_stat) / 5;
        if (ctx.sess.world.mobs[conn].mob.learned_skill[0] & 0x0100_0000) != 0 {
            att_dex += 100;
        }
        if (ctx.sess.world.mobs[conn].mob.rsv & 0x40) != 0 {
            att_dex += 500;
        }
        let mut parry = get_parry_rate(
            &ctx.sess.world.mobs[idx].mob,
            ctx.sess.world.mobs[idx].parry,
            att_dex,
            i32::from(ctx.sess.world.mobs[conn].mob.rsv),
        );
        if skill_num == 79 || skill_num == 22 {
            parry = 30 * parry / 100;
        }
        let rd = ctx.sess.world.rng.next_i32() % 1000 + 1;
        if rd < parry {
            dam = if (i16::from(ctx.sess.world.mobs[idx].mob.rsv) & 0x200) != 0 && rd < 100 {
                -4
            } else {
                -3
            };
        }
    }
    dam
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_final_damage_and_aggro(
    ctx: &mut AttackContext<'_, '_, '_>,
    sink: &mut dyn AttackSink,
    conn: usize,
    idx: usize,
    skill_num: i32,
    level: i32,
    my_level: i32,
    leader: usize,
    mob_leader: usize,
    guild: i32,
    mob_guild: i32,
    is_frag: bool,
    pkt: &mut MsgAttackWire,
    slot_i: usize,
    mut dam: i64,
    target_killed: &mut [usize; crate::tables::MAX_TARGET],
) {
    if idx < MAX_USER || ctx.sess.world.mobs[idx].mob.clan == 4 {
        dam = if (pkt.double_critical & 4) != 0 {
            i64::from(pkt.dam[1].damage) + (dam >> 2)
        } else {
            dam >> 2
        };
    }
    let fd = ctx.sess.world.mobs[conn].force_damage;
    if fd != 0 {
        dam = if dam <= 1 { i64::from(fd) } else { dam + i64::from(fd) };
        pkt.dam[slot_i].damage = dam as i32;
    }
    let pvp_d = ctx.sess.world.mobs[conn].pvp_damage;
    if pvp_d != 0 && idx < MAX_USER {
        dam = if dam <= 1 {
            dam + (dam * i64::from(pvp_d) / 100)
        } else {
            dam + (dam / 100 * i64::from(pvp_d))
        };
        pkt.dam[slot_i].damage = dam as i32;
    }
    if leader == mob_leader || guild == mob_guild || (idx >= MAX_USER && is_frag) {
        dam = 0;
    }
    dam = resolve_pvp_and_parry(ctx, sink, conn, idx, skill_num, dam);

    if my_level <= MAX_LEVEL && idx < MAX_USER {
        let ta = get_attribute(
            ctx.sess.attr,
            ctx.sess.world.mobs[idx].target_x,
            ctx.sess.world.mobs[idx].target_y,
        );
        let ma = get_attribute(
            ctx.sess.attr,
            ctx.sess.world.mobs[conn].target_x,
            ctx.sess.world.mobs[conn].target_y,
        );
        if (ta & 0x1) == 0 || (ta & 0x40) == 0 || (ma & 0x1) == 0 || (ma & 0x40) == 0 {
            dam = 0;
        }
    }
    if ctx.sess.world.mobs[idx].mob.clan == 6 && level < MAX_LEVEL {
        dam = 0;
    }
    if idx > MAX_USER && dam >= 1 {
        dam += i64::from(ctx.sess.world.mobs[conn].force_mob_damage);
    }
    if dam >= i64::from(MAX_DAMAGE) {
        dam = i64::from(MAX_DAMAGE);
    }
    pkt.dam[slot_i].damage = dam as i32;
    if dam <= 0 {
        return;
    }

    if (ctx.sess.world.mobs[conn].mob.rsv & RSV_FROST) != 0 && (ctx.sess.world.rng.next_i32() % 2) == 0 {
        let s2 = i32::from(ctx.sess.world.mobs[conn].mob.current_score.special[1]);
        if apply_affect_ctx(ctx, idx, 36, s2 + 150, s2) {
            ctx.sess
                .world
                .with_dispatch(|w| crate::dispatch::unicast::send_score(w, sink, idx));
        }
        if apply_tick_ctx(ctx, idx, 36, s2 + 150, s2) {
            ctx.sess
                .world
                .with_dispatch(|w| crate::dispatch::unicast::send_score(w, sink, idx));
        }
    }
    if (ctx.sess.world.mobs[conn].mob.rsv & RSV_DRAIN) != 0 && (ctx.sess.world.rng.next_i32() % 2) == 0 {
        let s2 = i32::from(ctx.sess.world.mobs[conn].mob.current_score.special[1]);
        if apply_affect_ctx(ctx, idx, 40, s2 + 150, s2) {
            ctx.sess
                .world
                .with_dispatch(|w| crate::dispatch::unicast::send_score(w, sink, idx));
        }
        if apply_tick_ctx(ctx, idx, 40, s2 + 150, s2) {
            ctx.sess
                .world
                .with_dispatch(|w| crate::dispatch::unicast::send_score(w, sink, idx));
        }
    }

    if idx > 0 && idx < MAX_USER {
        let ref_d = ctx.sess.world.mobs[idx].reflect_damage;
        if ref_d > 0 {
            dam = (dam - i64::from(ref_d)).max(1);
        }
        let ref_pvp = ctx.sess.world.mobs[idx].reflect_pvp;
        if ref_pvp > 0 {
            dam = (dam - (dam / 100 * i64::from(ref_pvp))).max(1);
        }
        pkt.dam[slot_i].damage = dam as i32;
    }

    let (cx, cy) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    if (1017..=1290).contains(&cx)
        && (1911..=2183).contains(&cy)
        && ctx.sess.world.mobs[conn].mob.clan == ctx.sess.world.mobs[idx].mob.clan
    {
        pkt.dam[slot_i].damage = 0;
        pkt.dam[slot_i].target_id = 0;
        return;
    }

    let mut p_dam = dam as i32;
    let mut calc_dam = 0i32;
    let m_idx = ctx.sess.world.mobs[idx].mob.equip[14].index;
    let m_hp = i16::from_le_bytes([
        ctx.sess.world.mobs[idx].mob.equip[14].effects[0].effect,
        ctx.sess.world.mobs[idx].mob.equip[14].effects[0].value,
    ]);
    if idx < MAX_USER && (2360..2390).contains(&m_idx) && m_hp > 0 {
        p_dam = ((dam * 3) >> 2) as i32;
        calc_dam = (dam as i32) - p_dam;
        if p_dam <= 0 {
            p_dam = 1;
        }
        pkt.dam[slot_i].damage = p_dam;
    }

    let mut t_dam = p_dam;
    for c in 0..MAX_AFFECT {
        if ctx.sess.world.mobs[idx].affect[c].kind == 18 {
            let min_mp = (ctx.sess.world.mobs[idx].mob.current_score.max_mp / 100) * 10;
            if ctx.sess.world.mobs[idx].mob.current_score.mp > min_mp {
                let mut mana = ctx.sess.world.mobs[idx].mob.current_score.mp - t_dam;
                if mana < 0 {
                    t_dam -= mana;
                    mana = 0;
                }
                ctx.sess.world.mobs[idx].mob.current_score.mp = mana;
                if idx < MAX_USER {
                    ctx.sess.world.users[idx].req_mp -= t_dam;
                    crate::systems::session_core::set_req_mp(ctx.sess, idx);
                }
                let abs = if (ctx.sess.world.mobs[conn].mob.learned_skill[0] & (1 << 23)) != 0 {
                    50
                } else {
                    55
                };
                t_dam = ((t_dam >> 1) + (t_dam << 4)) / abs;
                pkt.dam[slot_i].damage = t_dam;
                if (pkt.double_critical & 4) != 0 {
                    pkt.dam[1].damage = t_dam;
                }
            }
        }
    }

    let eq13 = ctx.sess.world.mobs[idx].mob.equip[13];
    if eq13.index == 786 || eq13.index == 1936 || eq13.index == 1937 {
        let mut sanc = i32::from(eq13.effects[0].value).max(2);
        sanc *= match eq13.index {
            786 => 1,
            1936 => 10,
            _ => 1000,
        };
        t_dam = (p_dam / sanc).min(ctx.sess.world.mobs[idx].mob.current_score.hp);
    } else {
        t_dam = t_dam.min(ctx.sess.world.mobs[idx].mob.current_score.hp);
    }
    ctx.sess.world.mobs[idx].mob.current_score.hp -= t_dam;

    if calc_dam > 0 {
        ctx.sess
            .world
            .with_dispatch(|w| process_adult_mount(w, sink, idx, calc_dam / 2));
    }
    if ctx.state.cfg.local_server != 0 {
        let say_buf = &mut ctx.state.say_buf[..];
        let cur_hp = ctx.sess.world.mobs[idx].mob.current_score.hp;
        let n = format_local_say(say_buf, &ctx.sess.world.mobs[idx].mob.mob_name, p_dam, t_dam, cur_hp);
        ctx.sess.world.with_dispatch(|w| send_say(w, sink, idx, &say_buf[..n]));
    }
    if idx > 0 && idx < MAX_USER {
        ctx.sess.world.users[idx].req_hp -= t_dam;
        set_req_hp(ctx.sess, idx);
        ctx.sync_player_slot(idx);
    } else {
        ctx.sync_npc_slot(idx);
    }

    let (ix, iy) = (ctx.sess.world.mobs[idx].target_x, ctx.sess.world.mobs[idx].target_y);
    emit_attack_log(
        &mut ctx.state.log_buf[..],
        sink,
        [
            &ctx.sess.world.mobs[conn].mob.mob_name,
            &ctx.sess.world.mobs[idx].mob.mob_name,
            &ctx.sess.world.users[conn].account_name,
        ],
        [conn as i32, idx as i32, pkt.dam[slot_i].damage, ix, iy],
        ctx.sess.world.users[conn].ip,
    );

    if idx > MAX_USER && ctx.sess.world.mobs[idx].mob.clan == 4 {
        ctx.sess.world.with_dispatch(|w| link_mount_hp(w, sink, idx));
    }
    let hp_abs = ctx.sess.world.mobs[conn].hp_abs;
    if hp_abs != 0 && (ctx.sess.world.rng.next_i32() % 2) == 0 && dam >= 1 {
        let rec_hp = (((dam * i64::from(hp_abs) + 1) / 100) as i32).min(350);
        let reqhp = ctx.sess.world.users[conn].req_hp + rec_hp;
        let max_hp = ctx.sess.world.mobs[conn].mob.current_score.max_hp;
        ctx.sess.world.users[conn].req_hp = if reqhp > max_hp { max_hp } else { rec_hp };
    }
    if ctx.sess.world.mobs[idx].mob.current_score.hp <= 0 {
        ctx.sess.world.mobs[idx].mob.current_score.hp = 0;
        target_killed[slot_i] = idx;
        return;
    }
    if ctx.sess.world.mobs[idx].mode != MOB_EMPTY && ctx.sess.world.mobs[idx].mob.current_score.hp > 0 {
        sink.on_set_battle(idx, conn);
        ctx.sess.world.mobs[conn].current_target = idx as i16;
        propagate_party_battle(ctx, sink, conn, idx);
        propagate_party_battle(ctx, sink, idx, conn);
    }
}

#[inline(never)]
fn propagate_party_battle(
    ctx: &mut AttackContext<'_, '_, '_>,
    sink: &mut dyn AttackSink,
    leader_of: usize,
    enemy: usize,
) {
    let mut ml = ctx.sess.world.mobs[leader_of].leader;
    if ml <= 0 {
        ml = leader_of as i32;
    }
    let mlu = ml as usize;
    if mlu >= ctx.sess.world.mobs.len() {
        return;
    }
    for r in 0..MAX_PARTY {
        let pid = ctx.sess.world.mobs[mlu].party_list[r];
        let pm = pid as usize;
        if pid <= MAX_USER as i16 || pm >= MAX_MOB || pm >= ctx.sess.world.mobs.len() {
            continue;
        }
        if ctx.sess.world.mobs[pm].mode == MOB_EMPTY || ctx.sess.world.mobs[pm].mob.current_score.hp <= 0 {
            clear_dead_party_summon(ctx, sink, pm);
            ctx.sess.world.mobs[mlu].party_list[r] = 0;
        } else {
            sink.on_set_battle(pm, enemy);
        }
    }
}
