//! Per-second regeneration, castle capture, mount vitality decay, and affect assignment (`AffectSystem.cpp`).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::broadcast::send_notice;
use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_client_message, send_equip, send_item, send_score};
use crate::entities::progression::compute_mob_current_score;
use crate::entities::{
    ServerMob, UserSessionView, get_empty_affect, get_guilty, get_pk_point, set_guilty, set_pk_point,
};
use crate::items::ability::get_bonus_item_ability;
use crate::loaders::language::LangArg;
use crate::packets::builders::build_create_mob;
use crate::packets::send_packets::encode_standard_parm;
use crate::systems::mount::{mount_process, process_adult_mount};
use crate::tables::effects::EF_INCUDELAY;
use crate::tables::item_tables::RSV_BLOCK;
use crate::tables::{
    DD_PK_POINT_PLUS, ITEM_PLACE_EQUIP, MAX_ENEMY, MAX_MOB, MAX_SPELL_LIST, MAX_USER, MOB_COMBAT, MOB_PEACE,
    MSG_CREATE_MOB_OPCODE, MSG_SEND_CASTLE_STATE2_OPCODE, NN_INCU_PROCEED, NN_MOUNT_DIED, SN_S_CHARGE_CASTLE,
    SN_S_IS_CHARGING_CASTLE,
};

use super::sim_soa::{SimContext, SimTickSink};

/// Clamps player `ReqHp` to `0..` and at least `CurrentScore.Hp` (`Server.cpp::SetReqHp`).
#[inline]
pub fn set_req_hp(users: &mut [UserSessionView], mobs: &mut [ServerMob], conn: usize) {
    if conn == 0 || conn >= MAX_USER || conn >= users.len() || conn >= mobs.len() {
        return;
    }
    if users[conn].req_hp < 0 {
        users[conn].req_hp = 0;
    }
    let max_hp = mobs[conn].mob.current_score.max_hp;
    if mobs[conn].mob.current_score.hp > max_hp {
        mobs[conn].mob.current_score.hp = max_hp;
    }
    let hp = mobs[conn].mob.current_score.hp;
    if users[conn].req_hp < hp {
        users[conn].req_hp = hp;
    }
}

/// Clamps player `ReqMp` to `0..` and at least `CurrentScore.Mp` (`Server.cpp::SetReqMp`).
#[inline]
pub fn set_req_mp(users: &mut [UserSessionView], mobs: &mut [ServerMob], conn: usize) {
    if conn == 0 || conn >= MAX_USER || conn >= users.len() || conn >= mobs.len() {
        return;
    }
    if users[conn].req_mp < 0 {
        users[conn].req_mp = 0;
    }
    let max_mp = mobs[conn].mob.current_score.max_mp;
    if mobs[conn].mob.current_score.mp > max_mp {
        mobs[conn].mob.current_score.mp = max_mp;
    }
    let mp = mobs[conn].mob.current_score.mp;
    if users[conn].req_mp < mp {
        users[conn].req_mp = mp;
    }
}

pub(crate) fn cstr_slice(buf: &[u8]) -> &[u8] {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    &buf[..end]
}

fn tick_castle_capture(ctx: &mut SimContext<'_, '_>, sink: &mut dyn SimTickSink, conn: usize) {
    let guild = i32::from(ctx.world.mobs[conn].mob.guild);
    let at_throne = ctx.world.castle_state > 1
        && ctx.world.mobs[conn].target_x == 1046
        && ctx.world.mobs[conn].target_y == 1690
        && guild > 0
        && ctx.world.mobs[conn].mob.guild_level == 9
        && guild != *ctx.guild_zone4_charge_guild;
    if !at_throne {
        ctx.world.users[conn].castle_status = 0;
        return;
    }

    let valid_end = (ctx.valid_guild.max(0) as usize).min(ctx.world.guild_zones_tax_charge.len());
    let mut city_count = 0i32;
    for (i, z) in ctx.world.guild_zones_tax_charge[..valid_end].iter().enumerate() {
        if i != 4 && z.2 == guild {
            city_count += 1;
        }
    }
    if city_count == 0 {
        return;
    }

    if ctx.world.users[conn].castle_status == 0 {
        let name = ctx.world.mobs[conn].mob.mob_name;
        let msg = ctx
            .world
            .lang
            .format(SN_S_IS_CHARGING_CASTLE, &[LangArg::Str(cstr_slice(&name))]);
        send_notice(ctx.world, sink, &msg);
    }
    let mut pkt = encode_standard_parm(MSG_SEND_CASTLE_STATE2_OPCODE, conn as i16, ctx.world.current_time, 1);
    let tx = ctx.world.mobs[conn].target_x;
    let ty = ctx.world.mobs[conn].target_y;
    grid_multicast_pos(ctx.world, sink, tx, ty, &mut pkt, 0);

    ctx.world.users[conn].castle_status += 1;
    if ctx.world.users[conn].castle_status > 22 {
        let name = ctx.world.mobs[conn].mob.mob_name;
        let msg = ctx
            .world
            .lang
            .format(SN_S_CHARGE_CASTLE, &[LangArg::Str(cstr_slice(&name))]);
        send_notice(ctx.world, sink, &msg);
        *ctx.guild_zone4_charge_guild = guild;
        *ctx.guild_zone4_charge_clan = i32::from(ctx.world.mobs[conn].mob.clan);
        sink.on_finish_castle_war();
        for u in 0..MAX_USER {
            sink.on_clear_crown(u);
        }
    }
}

fn tick_periodic_pk_and_mount(ctx: &mut SimContext<'_, '_>, sink: &mut dyn SimTickSink, conn: usize) {
    let mut pkp = get_pk_point(ctx.world.mobs, conn);
    if pkp < 75 {
        pkp += 1;
        set_pk_point(ctx.world.mobs, conn, pkp);
        let msg = ctx
            .world
            .lang
            .format(DD_PK_POINT_PLUS, &[LangArg::Int(pkp - 75), LangArg::Int(1)]);
        send_client_message(ctx.world, sink, conn, &msg);
    }

    let mount = ctx.world.mobs[conn].mob.equip[14];
    if (2300..2330).contains(&mount.index) {
        let mut incu = get_bonus_item_ability(&mount, EF_INCUDELAY, ctx.world.item_list);
        if incu > 0 {
            incu -= 1;
            ctx.world.mobs[conn].mob.equip[14].effects[2].value = incu as u8;
            let copy = ctx.world.mobs[conn].mob.equip[14];
            send_item(ctx.world, sink, conn, ITEM_PLACE_EQUIP, 14, &copy);
            let txt = ctx.world.lang.get_raw(NN_INCU_PROCEED).unwrap_or(&[]).to_vec();
            send_client_message(ctx.world, sink, conn, &txt);
        }
    }

    let mount_cur = ctx.world.mobs[conn].mob.equip[14];
    let mount_hp = i16::from_le_bytes([mount_cur.effects[0].effect, mount_cur.effects[0].value]);
    if (2330..2390).contains(&mount_cur.index) && mount_hp > 0 {
        let mut feed = i32::from(mount_cur.effects[2].effect);
        // Preserves C++ precedence `Mount->sIndex - (2330 % 30)` == `index - 20`.
        let mount_div = i32::from(mount_cur.index) - (2330 % 30);
        feed -= if mount_div > 15 { 4 } else { 2 };
        if feed > 1 {
            ctx.world.mobs[conn].mob.equip[14].effects[2].effect = feed as u8;
        } else {
            ctx.world.mobs[conn].mob.equip[14].effects[0].effect = 0;
            ctx.world.mobs[conn].mob.equip[14].effects[0].value = 0;
            ctx.world.mobs[conn].mob.equip[14].effects[2].effect = 0;
            let txt = ctx.world.lang.get_raw(NN_MOUNT_DIED).unwrap_or(&[]).to_vec();
            send_client_message(ctx.world, sink, conn, &txt);

            if (2360..2390).contains(&mount_cur.index) {
                process_adult_mount(ctx.world, sink, conn, 0);
            }
            if mount_cur.index >= 2360 {
                let use_soa = ctx.world.soa.is_some();
                compute_mob_current_score(
                    &mut ctx.world.mobs[conn],
                    conn,
                    ctx.world.users,
                    ctx.world.npc_gen_resists,
                    ctx.world.item_list,
                    use_soa,
                );
                ctx.sync_mob_slot(conn);
            } else {
                let mount_arg: Item = ctx.world.mobs[conn].mob.equip[14];
                mount_process(ctx.world, ctx.world.item_list, sink, conn, Some(&mount_arg));
            }
        }
        let item_copy = ctx.world.mobs[conn].mob.equip[14];
        send_item(ctx.world, sink, conn, ITEM_PLACE_EQUIP, 14, &item_copy);
    }
}

fn clear_clan4_aggro_for_player(ctx: &mut SimContext<'_, '_>, conn: usize) {
    let conn_i16 = conn as i16;
    if ctx.sim_soa.is_some() {
        let mut k = 0usize;
        while let Some(&raw) = ctx.sim_soa.as_deref().and_then(|s| s.combat_clan4_npcs.get(k)) {
            let j = usize::from(raw);
            if ctx.world.mobs[j].mode != MOB_COMBAT || ctx.world.mobs[j].mob.clan != 4 {
                k += 1;
                continue;
            }
            let m = &mut ctx.world.mobs[j];
            if i32::from(m.current_target) == conn as i32 {
                m.current_target = 0;
                m.mode = MOB_PEACE;
            }
            for e in &mut m.enemy_list[..MAX_ENEMY] {
                if *e == conn_i16 {
                    *e = 0;
                    m.mode = MOB_PEACE;
                }
            }
            if ctx.world.mobs[j].mode == MOB_PEACE {
                if let Some(ref mut sim_soa) = ctx.sim_soa {
                    sim_soa.remove_from_combat(j);
                }
                if let Some(ps) = ctx.mob_pos_soa.as_deref_mut() {
                    ps.sync_slot(j, &ctx.world.mobs[j]);
                }
            } else {
                k += 1;
            }
        }
        return;
    }

    let limit = ctx.world.mobs.len().min(MAX_MOB);
    for j in MAX_USER..limit {
        let m = &mut ctx.world.mobs[j];
        if m.mode == MOB_COMBAT && m.mob.clan == 4 {
            if i32::from(m.current_target) == conn as i32 {
                m.current_target = 0;
                m.mode = MOB_PEACE;
            }
            for e in &mut m.enemy_list[..MAX_ENEMY] {
                if *e == conn_i16 {
                    *e = 0;
                    m.mode = MOB_PEACE;
                }
            }
        }
    }
}

/// Processes player castle crown charging, PK regen, mount decay, and guilty expiry (`RegenMob`).
pub fn regen_mob(ctx: &mut SimContext<'_, '_>, sink: &mut dyn SimTickSink, conn: usize) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.world.mobs.len() || conn >= ctx.world.users.len() {
        return;
    }
    tick_castle_capture(ctx, sink, conn);

    ctx.world.users[conn].unk_2736 = ctx.world.users[conn].unk_2736.wrapping_add(1);
    if ctx.world.users[conn].unk_2736 % 450 == 0 {
        tick_periodic_pk_and_mount(ctx, sink, conn);
    }

    let mut guilty = get_guilty(ctx.world.mobs, conn);
    if guilty > 0 {
        guilty -= 1;
        set_guilty(ctx.world.mobs, conn, guilty);
        if guilty == 0 {
            let (cm, _) = build_create_mob(ctx.world.mobs, conn, ctx.world.current_time, ctx.world.br_state);
            let mut raw = cm.encode(MSG_CREATE_MOB_OPCODE);
            let tx = ctx.world.mobs[conn].target_x;
            let ty = ctx.world.mobs[conn].target_y;
            grid_multicast_pos(ctx.world, sink, tx, ty, &mut raw, 0);
            clear_clan4_aggro_for_player(ctx, conn);
        }
    }
}

/// Applies or updates a buff/debuff affect slot from `g_pSpell[skill_num]` (`SetAffect`).
pub fn set_affect(ctx: &mut SimContext<'_, '_>, conn: usize, skill_num: i32, time: i32, level: i32) -> bool {
    if conn == 0
        || conn >= MAX_MOB
        || conn >= ctx.world.mobs.len()
        || skill_num < 0
        || skill_num >= MAX_SPELL_LIST as i32
    {
        return false;
    }
    if ctx.world.mobs[conn].mob.merchant == 1 || conn > MAX_USER {
        return false;
    }
    let Some(sp) = ctx.spells.get(skill_num) else {
        return false;
    };
    let s_affect_type = sp.affect_type;
    if (ctx.world.mobs[conn].mob.rsv & RSV_BLOCK) != 0 && sp.aggressive != 0 {
        return false;
    }
    let slot = get_empty_affect(&ctx.world.mobs[conn], s_affect_type as u8);
    if s_affect_type <= 0 || slot < 0 || slot as usize >= crate::tables::MAX_AFFECT {
        return false;
    }
    let su = slot as usize;
    let s_type = i32::from(ctx.world.mobs[conn].affect[su].kind);
    let mut s_time = (sp.affect_time + 1).wrapping_mul(time) / 100;
    if s_type == 1 || s_type == 3 || s_type == 10 {
        s_time = 4;
    }
    let stored_time = if time >= 2_139_062_143 {
        2_139_062_143
    } else {
        s_time as u32
    };

    ctx.world.mobs[conn].affect[su].kind = s_affect_type as u8;
    ctx.world.mobs[conn].affect[su].level = sp.affect_value as u8;
    ctx.world.mobs[conn].affect[su].time = stored_time;
    ctx.world.mobs[conn].affect[su].value = level as u16;
    if let Some(sim) = ctx.sim_soa.as_deref_mut() {
        sim.set_affect_bit(conn, su);
    }

    let use_soa = ctx.world.soa.is_some();
    compute_mob_current_score(
        &mut ctx.world.mobs[conn],
        conn,
        ctx.world.users,
        ctx.world.npc_gen_resists,
        ctx.world.item_list,
        use_soa,
    );
    ctx.sync_mob_slot(conn);
    true
}

/// Applies or updates a periodic tick affect slot from `g_pSpell[skill_num]` (`SetTick`).
pub fn set_tick(ctx: &mut SimContext<'_, '_>, mob: usize, skill_num: i32, delay: i32, level: i32) -> bool {
    if mob == 0 || mob >= MAX_MOB || mob >= ctx.world.mobs.len() || skill_num < 0 || skill_num >= MAX_SPELL_LIST as i32
    {
        return false;
    }
    if ctx.world.mobs[mob].mob.merchant == 1 && mob >= MAX_USER {
        return false;
    }
    let Some(sp) = ctx.spells.get(skill_num) else {
        return false;
    };
    let s_tick_type = sp.tick_type;
    if (ctx.world.mobs[mob].mob.rsv & RSV_BLOCK) != 0 && sp.aggressive != 0 {
        return false;
    }
    let slot = get_empty_affect(&ctx.world.mobs[mob], s_tick_type as u8);
    if s_tick_type <= 0 || slot < 0 || slot as usize >= crate::tables::MAX_AFFECT {
        return false;
    }
    let su = slot as usize;
    let mut t = (delay.wrapping_mul(sp.affect_time + 1)) / 100;
    if delay >= 500_000_000 {
        t = 500_000_000;
    }
    let mut tu = t as u32;
    if tu >= 3 && (s_tick_type == 1 || s_tick_type == 3 || s_tick_type == 10) {
        tu = 2;
    }

    ctx.world.mobs[mob].affect[su].kind = s_tick_type as u8;
    ctx.world.mobs[mob].affect[su].level = sp.tick_value as u8;
    ctx.world.mobs[mob].affect[su].time = tu;
    ctx.world.mobs[mob].affect[su].value = level as u16;
    if let Some(sim) = ctx.sim_soa.as_deref_mut() {
        sim.set_affect_bit(mob, su);
    }

    let use_soa = ctx.world.soa.is_some();
    compute_mob_current_score(
        &mut ctx.world.mobs[mob],
        mob,
        ctx.world.users,
        ctx.world.npc_gen_resists,
        ctx.world.item_list,
        use_soa,
    );
    ctx.sync_mob_slot(mob);
    true
}

pub(crate) fn send_score_and_equip_if_face(
    ctx: &mut SimContext<'_, '_>,
    sink: &mut dyn SimTickSink,
    idx: usize,
    face_change: bool,
) {
    let use_soa = ctx.world.soa.is_some();
    compute_mob_current_score(
        &mut ctx.world.mobs[idx],
        idx,
        ctx.world.users,
        ctx.world.npc_gen_resists,
        ctx.world.item_list,
        use_soa,
    );
    ctx.sync_mob_slot(idx);
    send_score(ctx.world, sink, idx);
    if face_change {
        send_equip(ctx.world, sink, idx, 0);
    }
}
