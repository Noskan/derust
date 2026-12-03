//! Mounts & scroll handlers part B (`WaterScroll N/M/A`, `Sephira`, `Contracts`, `Divina`, `Vigor`, `BauXP`, `Frango`).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::unicast::{send_client_signal_parm, send_etc, send_score};
use crate::entities::soa::get_empty_affect;
use crate::loaders::language::LangArg;
use crate::packets::quest_wire::NN_PARTY_LEADER_ONLY;
use crate::packets::use_item_wire::{
    AFFECT_1H, MsgUseItemWire, NN_ALREADY_LEARNED_IT, NN_CANT_EAT_MORE, NN_CANT_USE_THAT_HERE, NN_ONLY_SAME_KINGDOM,
    NN_ONLY_WHEN_CASTLE_WAR, NN_SOMEONE_IS_ON_QUEST, SN_LEARN_SEPHERA,
};
use crate::systems::item_handlers_state::{get_item_pointer, push_b, push_i};
use crate::systems::use_item_scrolls_a::{
    handle_amago, handle_guildboard_and_fireworks, handle_racao, handle_recall_gem_portal_dbrec,
};
use crate::systems::use_item_state::{
    UseItemContext, UseItemSink, consume_source_item, emit_item_log_player, recompute_use_score, send_use_fmt,
    send_use_item_at, send_use_lang,
};
use crate::systems::world_area::get_user_in_area;
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::mob_killed_tables::{WATER_A_INITIAL, WATER_M_INITIAL, WATER_N_INITIAL};
use crate::tables::sec_timer_tables::WATER_SCROLL_POS;
use crate::tables::spawn_tables::MSG_START_TIME_OPCODE;
use crate::tables::{ESCENE_FIELD, MAX_ITEMLIST, MAX_PARTY, MAX_USER, NAME_LENGTH, USER_PLAY};

fn handle_water_scroll(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    amount: i32,
    tier: usize,
    sala: usize,
) -> bool {
    let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let mut inside = false;
    for (i, &[wx, wy]) in WATER_SCROLL_POS[tier].iter().enumerate() {
        let r = if i >= 9 { 12 } else { 8 };
        if tx >= wx - r && ty >= wy - r && tx <= wx + r && ty <= wy + r {
            inside = true;
            break;
        }
    }
    if ((tx / 4) != 491 || (ty / 4) != 443 || sala == 8) && !inside {
        send_use_lang(ctx, sink, conn, NN_CANT_USE_THAT_HERE);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    if ctx.sess.world.mobs[conn].leader != -1 && ctx.sess.world.mobs[conn].leader != 0 {
        send_use_lang(ctx, sink, conn, NN_PARTY_LEADER_ONLY);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let [wx, wy] = WATER_SCROLL_POS[tier][sala];
    let rr = if sala <= 7 { 8 } else { 12 };
    let mut area_name = [0u8; NAME_LENGTH];
    let user_area = if ctx.sess.world.use_soa
        && let Some(es) = ctx.use_soa.as_deref()
    {
        es.get_user_in_area(ctx.sess.world.mobs, wx - rr, wy - rr, wx + rr, wy + rr, &mut area_name)
    } else {
        get_user_in_area(ctx.sess.world, wx - rr, wy - rr, wx + rr, wy + rr, &mut area_name)
    };
    if user_area >= 1 {
        send_use_fmt(
            ctx,
            sink,
            conn,
            NN_SOMEONE_IS_ON_QUEST,
            &[LangArg::Str(cstr_bytes(&area_name)), LangArg::Int(user_area - 1)],
        );
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }

    let sec_val = if sala <= 7 { 30 } else { 15 };
    ctx.sess.world.state.water_clear1[tier][sala] = sec_val;
    sink.on_do_teleport(conn, wx, wy);
    ctx.sess.world.with_dispatch(|w| {
        send_client_signal_parm(w, sink, conn, ESCENE_FIELD, MSG_START_TIME_OPCODE, sec_val * 2);
    });

    let party = ctx.sess.world.mobs[conn].party_list;
    for &raw_pc in party.iter().take(MAX_PARTY) {
        let pc = raw_pc as usize;
        if raw_pc > 0 && pc < MAX_USER && pc != conn && ctx.sess.world.users[pc].mode == USER_PLAY {
            sink.on_do_teleport(pc, wx, wy);
            ctx.sess.world.with_dispatch(|w| {
                send_client_signal_parm(w, sink, pc, ESCENE_FIELD, MSG_START_TIME_OPCODE, sec_val * 2);
            });
        }
    }

    let base_gen = match tier {
        0 => WATER_N_INITIAL,
        1 => WATER_M_INITIAL,
        _ => WATER_A_INITIAL,
    };
    if sala <= 7 {
        let gid = sala as i32 + base_gen;
        sink.on_generate_mob(gid, 0, 0);
        sink.on_generate_mob(gid, 0, 0);
        if tier == 1 {
            sink.on_rebuild_generator();
        }
    } else if sala == 9 {
        let r = ctx.sess.world.rng.next_u16() % 10;
        let off = if r < 4 {
            8
        } else if r < 5 {
            9
        } else if r < 6 {
            10
        } else {
            11
        };
        sink.on_generate_mob(base_gen + off, 0, 0);
    }

    let tag = match tier {
        0 => b"useitem,water scroll N ".as_slice(),
        1 => b"useitem,water scroll M ".as_slice(),
        _ => b"useitem,water scroll A ".as_slice(),
    };
    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, tag);
    push_i(lb, &mut lp, sala as i32);
    emit_item_log_player(ctx, sink, conn, lp);
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    true
}

fn handle_sephira_and_contract(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    sour: &Item,
    vol: i32,
    amount: i32,
) -> bool {
    if (31..=38).contains(&vol) {
        let iid = i32::from(sour.index);
        if iid <= 0 || (iid as usize) > MAX_ITEMLIST {
            let mut lp = 0usize;
            let lb = &mut *ctx.log_buf;
            push_b(lb, &mut lp, b"err, wrong skill book index");
            emit_item_log_player(ctx, sink, conn, lp);
            send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
            return true;
        }
        let bit = 1u32 << (vol - 7);
        if (ctx.sess.world.mobs[conn].mob.learned_skill[0] & bit) != 0 {
            send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
            send_use_lang(ctx, sink, conn, NN_ALREADY_LEARNED_IT);
            return true;
        }
        ctx.sess.world.mobs[conn].mob.learned_skill[0] |= bit;
        let iname = ctx.sess.world.item_list.get(iid).map_or([0u8; 64], |x| x.name);
        send_use_fmt(ctx, sink, conn, SN_LEARN_SEPHERA, &[LangArg::Str(cstr_bytes(&iname))]);
        ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
        let spells = ctx.sess.spells;
        let _ = ctx
            .sess
            .world
            .with_dispatch(|w| crate::systems::affect_tick::set_affect_world(w, spells, None, None, conn, 44, 20, 20));
        if ctx.sess.world.use_soa
            && let Some(es) = ctx.use_soa.as_deref_mut()
        {
            es.sync_affects(conn, &ctx.sess.world.mobs[conn].affect);
        }
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        let mut lp = 0usize;
        let lb = &mut *ctx.log_buf;
        push_b(lb, &mut lp, b"useitem,skillbook index:");
        push_i(lb, &mut lp, iid);
        emit_item_log_player(ctx, sink, conn, lp);
        return true;
    }

    let evock = vol - 41;
    let clan = ctx.sess.world.mobs[conn].mob.clan;
    if (clan != 7 && clan != 8) || (evock < 5 && clan == 8) || (evock >= 5 && clan == 7) {
        send_use_lang(ctx, sink, conn, NN_ONLY_SAME_KINGDOM);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    if ctx.cfg.castle_state == 0 {
        send_use_lang(ctx, sink, conn, NN_ONLY_WHEN_CASTLE_WAR);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    sink.on_generate_summon(conn, evock + 28, &Item::empty(), 1);
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"useitem,contrato_de_reino evock:");
    push_i(lb, &mut lp, evock + 28);
    emit_item_log_player(ctx, sink, conn, lp);
    true
}

fn find_scroll_affect(ctx: &UseItemContext<'_, '_, '_>, conn: usize, kind: u8) -> i32 {
    if ctx.sess.world.use_soa
        && let Some(es) = ctx.use_soa.as_deref()
    {
        es.find_empty_affect(conn, kind)
    } else {
        get_empty_affect(&ctx.sess.world.mobs[conn], kind)
    }
}

fn handle_timed_consumables(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    vol: i32,
    amount: i32,
) -> bool {
    match vol {
        64..=66 => {
            let sa = find_scroll_affect(ctx, conn, 34);
            if sa == -1 || ctx.sess.world.mobs[conn].affect[sa as usize].kind == 34 {
                send_use_lang(ctx, sink, conn, NN_CANT_EAT_MORE);
                send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
                return true;
            }
            let days = match vol {
                64 => 8i64,
                65 => 16,
                _ => 31,
            };
            let m = &mut ctx.sess.world.mobs[conn];
            m.extra.divine_end = ctx.cfg.wall_unix_secs + 86_400 * days;
            let a = &mut m.affect[sa as usize];
            a.kind = 34;
            a.value = 1;
            a.level = 0;
            a.time = 2_000_000_000;
            let _ = crate::scores::bonus_points::get_hp_mp(&mut m.mob, &m.extra);
            if ctx.sess.world.use_soa
                && let Some(es) = ctx.use_soa.as_deref_mut()
            {
                es.update_affect(conn, sa as usize, 34);
            }
            recompute_use_score(ctx, conn);
            ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
            let mut lp = 0usize;
            let lb = &mut *ctx.log_buf;
            push_b(lb, &mut lp, b"useitem,item divine type: ");
            push_i(lb, &mut lp, vol - 64);
            emit_item_log_player(ctx, sink, conn, lp);
        }
        58 => {
            let sa = find_scroll_affect(ctx, conn, 35);
            if sa == -1 {
                send_use_lang(ctx, sink, conn, NN_CANT_EAT_MORE);
                send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
                return true;
            }
            let m = &mut ctx.sess.world.mobs[conn];
            let a = &mut m.affect[sa as usize];
            a.kind = 35;
            a.value = 1;
            a.level = 0;
            a.time = AFFECT_1H as u32;
            let _ = crate::scores::bonus_points::get_hp_mp(&mut m.mob, &m.extra);
            if ctx.sess.world.use_soa
                && let Some(es) = ctx.use_soa.as_deref_mut()
            {
                es.update_affect(conn, sa as usize, 35);
            }
            recompute_use_score(ctx, conn);
            ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
            let mut lp = 0usize;
            let lb = &mut *ctx.log_buf;
            push_b(lb, &mut lp, b"useitem,item vigor");
            emit_item_log_player(ctx, sink, conn, lp);
        }
        198 => {
            let sa = find_scroll_affect(ctx, conn, 39);
            if sa == -1 {
                send_use_lang(ctx, sink, conn, NN_CANT_EAT_MORE);
                send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
                return true;
            }
            let a = &mut ctx.sess.world.mobs[conn].affect[sa as usize];
            a.kind = 39;
            a.value = 0;
            a.level = 0;
            a.time = a.time.saturating_add((AFFECT_1H * 2) as u32).min(324_000);
            let t = a.time as i32;
            if ctx.sess.world.use_soa
                && let Some(es) = ctx.use_soa.as_deref_mut()
            {
                es.update_affect(conn, sa as usize, 39);
            }
            recompute_use_score(ctx, conn);
            ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
            let mut lp = 0usize;
            let lb = &mut *ctx.log_buf;
            push_b(lb, &mut lp, b"useitem,item bauexp time ");
            push_i(lb, &mut lp, t);
            emit_item_log_player(ctx, sink, conn, lp);
        }
        63 => {
            let sa = find_scroll_affect(ctx, conn, 30);
            if sa == -1
                || (i32::from(ctx.sess.world.mobs[conn].affect[sa as usize].level) != 2000
                    && ctx.sess.world.mobs[conn].affect[sa as usize].time == 30)
            {
                send_use_lang(ctx, sink, conn, NN_CANT_EAT_MORE);
                send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
                return true;
            }
            let a = &mut ctx.sess.world.mobs[conn].affect[sa as usize];
            a.kind = 30;
            a.value = 1000;
            a.level = 0;
            a.time = (AFFECT_1H * 4).min(324_000) as u32;
            let t = a.time as i32;
            if ctx.sess.world.use_soa
                && let Some(es) = ctx.use_soa.as_deref_mut()
            {
                es.update_affect(conn, sa as usize, 30);
            }
            recompute_use_score(ctx, conn);
            ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
            let mut lp = 0usize;
            let lb = &mut *ctx.log_buf;
            push_b(lb, &mut lp, b"useitem,item frango time ");
            push_i(lb, &mut lp, t);
            emit_item_log_player(ctx, sink, conn, lp);
        }
        _ => return false,
    }
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    true
}

/// Dispatches `UseItem_MountsAndScrolls` (`UseItem_Scrolls.cpp`).
#[inline(never)]
pub fn handle_use_item_mounts_and_scrolls(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    vol: i32,
    amount: i32,
) -> bool {
    let Some(sour) = get_item_pointer(
        ctx.sess.world.mobs,
        ctx.sess.world.users,
        conn,
        pkt.sour_type,
        pkt.sour_pos,
    )
    .copied() else {
        return false;
    };
    match vol {
        11..=14 => handle_recall_gem_portal_dbrec(ctx, sink, conn, pkt, &sour, vol, amount),
        15 => handle_racao(ctx, sink, conn, pkt, &sour, amount),
        16 => handle_amago(ctx, sink, conn, pkt, &sour, amount),
        17 | 19 => handle_guildboard_and_fireworks(ctx, sink, conn, pkt, &sour, vol, amount),
        21..=30 => handle_water_scroll(ctx, sink, conn, pkt, amount, 1, (vol - 21) as usize),
        131..=140 => handle_water_scroll(ctx, sink, conn, pkt, amount, 0, (vol - 131) as usize),
        161..=170 => handle_water_scroll(ctx, sink, conn, pkt, amount, 2, (vol - 161) as usize),
        31..=38 | 41..=49 => handle_sephira_and_contract(ctx, sink, conn, pkt, &sour, vol, amount),
        64..=66 | 58 | 198 | 63 => handle_timed_consumables(ctx, sink, conn, pkt, vol, amount),
        _ => false,
    }
}
