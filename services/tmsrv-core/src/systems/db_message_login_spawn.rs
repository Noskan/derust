//! World entry spawn, aura/mantle setup, crown sync, and login log helper (`ProcessDBMessage.cpp`).

use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::{
    CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL,
};

use crate::dispatch::grid_multicast::{grid_multicast_pos, send_grid_mob};
use crate::dispatch::unicast::{
    send_client_message, send_client_signal_parm, send_etc, send_pk_info, send_score, send_war_info,
};
use crate::entities::progression::compute_mob_current_score;
use crate::loaders::language::LangArg;
use crate::packets::builders::build_create_mob;
use crate::packets::db_login_packets::encode_cnf_client_character_login;
use crate::systems::mount::mount_process;
use crate::systems::session_core::clear_crown;
use crate::systems::session_state::{SessionContext, SessionSink};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::db_message_tables::{NN_KINGDOM_BLUE, NN_KINGDOM_RED, SN_END_KHEPRA, SN_KINGDOMWAR_DROP};
use crate::tables::world_event_tables::MSG_SEND_CASTLE_STATE_OPCODE;
use crate::tables::world_tables::{NEXT_LEVEL, NEXT_LEVEL_CELESTIAL};
use crate::tables::{ESCENE_FIELD, MAX_CLEVEL, MAX_GUILD, MAX_LEVEL, MSG_CREATE_MOB_OPCODE, USER_PLAY};

#[allow(clippy::too_many_arguments)]
pub(crate) fn complete_character_world_entry(
    ctx: &mut SessionContext<'_, '_>,
    sink: &mut dyn SessionSink,
    conn: usize,
    slot: u16,
    short_skill: &[u8; 16],
    sm_mob: &mut Mob,
    tx: i32,
    ty: i32,
    mob_guild: u16,
    cm: i16,
) {
    ctx.world.mobs[conn].target_x = tx;
    ctx.world.mobs[conn].last_x = tx;
    ctx.world.mobs[conn].target_y = ty;
    ctx.world.mobs[conn].last_y = ty;
    ctx.world.users[conn].mode = USER_PLAY;
    ctx.world.users[conn].castle_status = 0;

    compute_mob_current_score(
        &mut ctx.world.mobs[conn],
        conn,
        ctx.world.users,
        &[],
        ctx.world.item_list,
        ctx.world.use_soa,
    );
    ctx.world.mobs[conn].guild_disable = 0;

    let us_guild = usize::from(mob_guild) & (MAX_GUILD - 1);
    if mob_guild > 0
        && let Some(g) = ctx.world.guild_info.get(us_guild)
    {
        let target_clan = g.clan;
        if ctx.world.mobs[conn].mob.clan != target_clan {
            let mantle = ctx.world.mobs[conn].mob.equip[15].index;
            let celestial = matches!(
                cm,
                CLASS_MASTER_CELESTIAL | CLASS_MASTER_SCELESTIAL | CLASS_MASTER_CELESTIAL_CS
            );
            let new_m = match target_clan {
                7 => match mantle {
                    _ if celestial => Some(3197),
                    543..=544 | 548 => Some(543),
                    545..=546 | 549 => Some(545),
                    3191..=3193 => Some(3191),
                    3194..=3196 => Some(3194),
                    _ => None,
                },
                8 => match mantle {
                    _ if celestial => Some(3198),
                    543..=544 | 548 => Some(544),
                    545..=546 | 549 => Some(546),
                    3191..=3193 => Some(3192),
                    3194..=3196 => Some(3195),
                    _ => None,
                },
                _ => None,
            };
            if let Some(m_idx) = new_m {
                ctx.world.mobs[conn].mob.equip[15].index = m_idx;
            }
            sm_mob.equip[15] = ctx.world.mobs[conn].mob.equip[15];
        }
    }

    ctx.session.ext[conn].c_progress = 0;
    ctx.world.users[conn].req_hp = ctx.world.mobs[conn].mob.current_score.hp;
    ctx.world.users[conn].req_mp = ctx.world.mobs[conn].mob.current_score.mp;
    ctx.world.users[conn].unk_2688 = 0;

    let field_id = if ctx.world.state.newbie_event_server == 1 {
        ESCENE_FIELD + 1
    } else {
        ESCENE_FIELD
    };
    let client_pkt = encode_cnf_client_character_login(
        field_id,
        ctx.world.state.current_time,
        tx as i16,
        ty as i16,
        sm_mob,
        slot,
        conn as u16,
        ctx.session.current_weather as u16,
        short_skill,
    );
    let _ = sink.send_one_message(conn, &client_pkt);

    ctx.world.mob_grid.set(tx, ty, conn as u16);
    let (mut cm_pkt, _) = build_create_mob(
        ctx.world.mobs,
        conn,
        ctx.world.state.current_time,
        ctx.world.state.br_state,
    );
    cm_pkt.create_type = 2;
    let mut cm_raw = cm_pkt.encode(MSG_CREATE_MOB_OPCODE);
    ctx.world.with_dispatch(|w| {
        grid_multicast_pos(w, sink, tx, ty, &mut cm_raw, 0);
        send_pk_info(w, sink, conn, conn);
        send_grid_mob(w, sink, conn);
    });

    if i32::from(ctx.world.mobs[conn].mob.current_score.level) >= 999 {
        ctx.session.ext[conn].admin = 1;
    }
    let items = ctx.world.item_list;
    ctx.world.with_dispatch(|w| {
        mount_process(w, items, sink, conn, None);
        send_war_info(w, sink, conn, w.guild_zones_tax_charge[4].2);
        if w.castle_state != 0 {
            send_client_signal_parm(
                w,
                sink,
                conn,
                ESCENE_FIELD,
                MSG_SEND_CASTLE_STATE_OPCODE,
                w.castle_state,
            );
        }
    });
    clear_crown(ctx, sink, conn);

    let curlvl = usize::from(ctx.world.mobs[conn].mob.base_score.level.max(0) as u16);
    let max_level = match cm {
        CLASS_MASTER_MORTAL | CLASS_MASTER_ARCH => MAX_LEVEL as usize,
        CLASS_MASTER_CELESTIAL | CLASS_MASTER_SCELESTIAL | CLASS_MASTER_CELESTIAL_CS => MAX_CLEVEL as usize,
        _ => 0,
    };
    if max_level > 0 && curlvl + 1 < max_level {
        let exp = ctx.world.mobs[conn].mob.exp;
        let tbl: &[i64] = if max_level == MAX_LEVEL as usize {
            &NEXT_LEVEL
        } else {
            &NEXT_LEVEL_CELESTIAL
        };
        if curlvl + 1 < tbl.len() {
            let (cur_e, next_e) = (tbl[curlvl], tbl[curlvl + 1]);
            let delta = (next_e.saturating_sub(cur_e)) / 4;
            ctx.world.mobs[conn].segment = if exp > cur_e + delta * 3 {
                3
            } else if exp > cur_e + delta * 2 {
                2
            } else if exp > cur_e + delta {
                1
            } else {
                0
            };
        }
        ctx.world.users[conn].unk_2736 = 0;
        if i32::from(ctx.world.mobs[conn].mob.base_score.level) >= ctx.world.state.free_exp
            && ctx.session.charsel_bill == 0
        {
            let acc_raw = ctx.world.users[conn].account_name;
            let _ = sink.on_send_billing(conn, &acc_raw, 1, 1);
        }
    }

    if ctx.session.kefra_live != 0 {
        ctx.world.guild_names.get_guild_name_into(
            ctx.world.state.server_group,
            ctx.session.kefra_live as u16,
            &mut ctx.session.kefra_killer,
        );
        let txt = ctx
            .world
            .lang
            .format(SN_END_KHEPRA, &[LangArg::Str(cstr_bytes(&ctx.session.kefra_killer))]);
        ctx.world.with_dispatch(|w| send_client_message(w, sink, conn, &txt));
    }
    if ctx.session.rvr_bonus != 0 && i32::from(ctx.world.mobs[conn].mob.clan) == ctx.session.rvr_bonus {
        let lid = if ctx.world.mobs[conn].mob.clan == 8 {
            NN_KINGDOM_RED
        } else {
            NN_KINGDOM_BLUE
        };
        let label = ctx.world.lang.get_raw(lid).unwrap_or(b"").to_vec();
        let txt = ctx.world.lang.format(SN_KINGDOMWAR_DROP, &[LangArg::Str(&label)]);
        ctx.world.with_dispatch(|w| send_client_message(w, sink, conn, &txt));
    }

    ctx.world.with_dispatch(|w| {
        send_etc(w, sink, conn);
        send_score(w, sink, conn);
    });
    if let Some(soa) = ctx.soa.as_deref_mut() {
        soa.update_slot_from_world(conn, ctx.world.users, ctx.world.mobs, &ctx.session.ext);
    }
    let mname = String::from_utf8_lossy(cstr_bytes(&ctx.world.mobs[conn].mob.mob_name)).into_owned();
    let acc = String::from_utf8_lossy(cstr_bytes(&ctx.world.users[conn].account_name)).into_owned();
    sink.on_user_log(
        &format!(
            "sta,Login char:{mname} exp:{} level:{} conn:{conn} money:{}, store:{}",
            ctx.world.mobs[conn].mob.exp,
            ctx.world.mobs[conn].mob.base_score.level,
            ctx.world.mobs[conn].mob.coin,
            ctx.session.ext[conn].donate
        ),
        &acc,
        ctx.world.users[conn].ip,
    );
}
