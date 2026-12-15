//! Slice 24 Nightmares (`Vol 173..=175`), Carta de Duelo (`Vol 20`), and Hunting Scrolls (`Vol 195`).

use crate::dispatch::unicast::send_client_signal_parm;
use crate::packets::use_item_wire::{
    MSG_START_TIME_OPCODE, MsgUseItemWire, NN_CANT_USE_THAT_HERE, NN_NIGHT_LIMITED, NN_ONLY_AT_TOR_ALTER,
    NN_PARTY_LEADER_ONLY, NN_SOMEONE_IS_ON_QUEST,
};
use crate::systems::item_handlers_state::{get_item_pointer, push_b, push_i};
use crate::systems::use_item_quests_a::{HUNTING_SCROLLS, PESA_A_POS, PESA_M_POS, PESA_N_POS, is_any_celestial};
use crate::systems::use_item_state::{
    UseItemContext, UseItemSink, consume_source_item, emit_item_log_player, send_use_item_at, send_use_lang,
};
use crate::systems::whisper_state::WhisperLocalTime;
use crate::tables::mob_killed_tables::{
    CARTA_POS, SECRET_ROOM_A_SALA1_MOB_1, SECRET_ROOM_M_SALA1_MOB_1, SECRET_ROOM_N_SALA1_MOB_1,
};
use crate::tables::{ESCENE_FIELD, MAX_PARTY, MAX_USER, NAME_LENGTH, USER_PLAY};

#[inline]
fn teleport_pesa_target(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    target: usize,
    tier: usize,
    p_slot: usize,
    night_time: i32,
) {
    let (hx, hy) = (
        i32::from(ctx.sess.world.mobs[target].mob.home_town_x),
        i32::from(ctx.sess.world.mobs[target].mob.home_town_y),
    );
    let (dx, dy) = match tier {
        0 => (PESA_N_POS[p_slot][0], PESA_N_POS[p_slot][1]),
        1 => {
            if hx / 128 == 8 && hy / 128 == 2 {
                (hx, hy)
            } else {
                (PESA_M_POS[p_slot][0], PESA_M_POS[p_slot][1])
            }
        }
        _ => {
            // Preserve exact C++ W2Rand()%1 PRNG stream calls without modulo_one clippy warning.
            let _ = ctx.sess.world.rng.next_u16();
            let _ = ctx.sess.world.rng.next_u16();
            if hx / 128 == 9 && hy / 128 == 1 {
                (hx, hy)
            } else {
                (PESA_A_POS[p_slot][0], PESA_A_POS[p_slot][1])
            }
        }
    };
    sink.on_do_teleport(target, dx, dy);
    ctx.sess
        .world
        .with_dispatch(|w| send_client_signal_parm(w, sink, target, ESCENE_FIELD, MSG_START_TIME_OPCODE, night_time));
}

/// Handles `Vol == 173 / 174 / 175` (Pesadelo N / M / A) with `W2Rand()%1` lock in `Vol 175`.
pub fn handle_pesadelo(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    vol: i32,
    item_idx: i16,
    amount: i32,
) -> bool {
    let tier = (vol - 173) as usize;
    let (zx, zy, p_idx, win_base, tag) = match tier {
        0 => (19, 15, 3324i16, 20, b"N" as &[u8]),
        1 => (16, 16, 3325i16, 5, b"M" as &[u8]),
        _ => (19, 13, 3326i16, 10, b"A" as &[u8]),
    };
    let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    if (tx / 128) != zx || (ty / 128) != zy {
        send_use_lang(ctx, sink, conn, NN_CANT_USE_THAT_HERE);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let leader = ctx.sess.world.mobs[conn].leader;
    if leader != -1 && leader != 0 {
        send_use_lang(ctx, sink, conn, NN_PARTY_LEADER_ONLY);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let tm = WhisperLocalTime::from_unix_local(ctx.sess.world.state.now_secs, ctx.cfg.tz_offset_secs);
    let is_party = i32::from(item_idx == p_idx);

    if tier != 2 || is_party == 1 {
        let m = &ctx.sess.world.mobs[conn];
        if is_any_celestial(m.extra.class_master) && m.mob.current_score.level >= 180 {
            send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
            return true;
        }
        let open = match tier {
            0 => matches!(tm.min, 0..=3 | 20..=23 | 40..=43),
            1 => matches!(tm.min, 5..=8 | 25..=28 | 45..=48),
            _ => matches!(tm.min, 10..=13 | 30..=33 | 50..=53),
        };
        if !open {
            send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
            return true;
        }
        if tier == 2 && is_any_celestial(m.extra.class_master) && m.extra.nt <= 0 {
            send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
            return true;
        }
        if is_party == 1 {
            if ctx.sess.world.state.party_pesa[tier] >= ctx.cfg.max_nightmare {
                send_use_lang(ctx, sink, conn, NN_NIGHT_LIMITED);
                send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
                return true;
            }
            ctx.sess.world.state.party_pesa[tier] += 1;
        }
    }

    let mut night_time = 240;
    for k in 0..3 {
        let base = (win_base + k * 20) % 60;
        if tm.min >= base && tm.min <= base + 3 {
            night_time -= ((tm.min - base) * 60) + tm.sec;
            break;
        }
    }

    if tier == 2 && is_any_celestial(ctx.sess.world.mobs[conn].extra.class_master) {
        ctx.sess.world.mobs[conn].extra.nt -= 1;
    }

    teleport_pesa_target(ctx, sink, conn, tier, 0, night_time);
    if is_party == 1 {
        for i in 0..MAX_PARTY {
            let pc = i32::from(ctx.sess.world.mobs[conn].party_list[i]);
            if pc <= 0 || pc >= MAX_USER as i32 {
                continue;
            }
            let pu = pc as usize;
            let cm = ctx.sess.world.mobs[pu].extra.class_master;
            let plv = ctx.sess.world.mobs[pu].mob.current_score.level;
            if (is_any_celestial(cm) && plv >= 180) || pu == conn || ctx.sess.world.users[pu].mode != USER_PLAY {
                continue;
            }
            if tier == 2 && is_any_celestial(cm) {
                if ctx.sess.world.mobs[pu].extra.nt <= 0 {
                    continue;
                }
                ctx.sess.world.mobs[pu].extra.nt -= 1;
            }
            teleport_pesa_target(ctx, sink, pu, tier, i, night_time);
        }
    }

    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"useitem,nightmare ");
    push_b(lb, &mut lp, tag);
    push_b(lb, &mut lp, b" ticket used party:");
    push_i(lb, &mut lp, is_party);
    emit_item_log_player(ctx, sink, conn, lp);
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    true
}

/// Handles `Vol == 20` (Carta de Duelo N / M / A) with SoA 130x130 NPC clear & area check.
pub fn handle_carta_duelo_20(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    item_idx: i16,
    amount: i32,
) -> bool {
    if (ctx.sess.world.mobs[conn].target_x / 4) != 261 || (ctx.sess.world.mobs[conn].target_y / 4) != 422 {
        send_use_lang(ctx, sink, conn, NN_ONLY_AT_TOR_ALTER);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let leader = ctx.sess.world.mobs[conn].leader;
    if leader != -1 && leader != 0 {
        send_use_lang(ctx, sink, conn, NN_PARTY_LEADER_ONLY);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let mut uname = [0u8; NAME_LENGTH];
    let user_area = if let Some(soa) = ctx.use_soa.as_deref() {
        soa.get_user_in_area(ctx.sess.world.mobs, 774, 3593, 892, 3702, &mut uname)
    } else {
        let mut cnt = 0;
        let lim = MAX_USER.min(ctx.sess.world.users.len()).min(ctx.sess.world.mobs.len());
        for i in 0..lim {
            if ctx.sess.world.users[i].mode == USER_PLAY && ctx.sess.world.mobs[i].mode != 0 {
                let (mx, my) = (ctx.sess.world.mobs[i].target_x, ctx.sess.world.mobs[i].target_y);
                if (774..=892).contains(&mx) && (3593..=3702).contains(&my) {
                    uname.copy_from_slice(&ctx.sess.world.mobs[i].mob.mob_name[..NAME_LENGTH]);
                    cnt += 1;
                }
            }
        }
        cnt
    };
    if user_area >= 1 {
        send_use_lang(ctx, sink, conn, NN_SOMEONE_IS_ON_QUEST);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }

    ctx.sess.world.state.carta_time = 60;
    ctx.sess.world.state.carta_sala = 1;
    sink.on_do_teleport(conn, CARTA_POS[0][0], CARTA_POS[0][1]);
    ctx.sess
        .world
        .with_dispatch(|w| send_client_signal_parm(w, sink, conn, ESCENE_FIELD, MSG_START_TIME_OPCODE, 120));

    for i in 0..MAX_PARTY {
        let pc = i32::from(ctx.sess.world.mobs[conn].party_list[i]);
        if pc > 0 && pc < MAX_USER as i32 && pc as usize != conn && ctx.sess.world.users[pc as usize].mode == USER_PLAY
        {
            sink.on_do_teleport(pc as usize, CARTA_POS[0][0], CARTA_POS[0][1]);
            ctx.sess.world.with_dispatch(|w| {
                send_client_signal_parm(w, sink, pc as usize, ESCENE_FIELD, MSG_START_TIME_OPCODE, 120);
            });
        }
    }

    if let Some(soa) = ctx.use_soa.as_deref_mut() {
        let grid = &ctx.sess.world.mob_grid;
        for &(nx, ny, id) in soa.collect_npcs_in_rect_sorted(767, 3582, 897, 3712) {
            if grid.get(nx, ny) == id && usize::from(id) >= MAX_USER {
                sink.on_delete_mob(usize::from(id), 3);
            }
        }
    } else {
        for xx in 767..897 {
            for yy in 3582..3712 {
                let tmob = usize::from(ctx.sess.world.mob_grid.get(xx, yy));
                if tmob >= MAX_USER {
                    sink.on_delete_mob(tmob, 3);
                }
            }
        }
    }

    let init_id = match i32::from(item_idx) - 3171 {
        1 => SECRET_ROOM_N_SALA1_MOB_1,
        0 => SECRET_ROOM_M_SALA1_MOB_1,
        _ => SECRET_ROOM_A_SALA1_MOB_1,
    };
    let end_id = init_id + 7;
    let boss_id = init_id + 8;
    for idx in init_id..=end_id {
        sink.on_generate_mob(idx, 0, 0);
        sink.on_generate_mob(idx, 0, 0);
    }
    let _ = ctx.sess.world.rng.next_u16();
    sink.on_generate_mob(boss_id, 0, 0);

    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    let post_idx = get_item_pointer(
        ctx.sess.world.mobs,
        ctx.sess.world.users,
        conn,
        pkt.sour_type,
        pkt.sour_pos,
    )
    .map_or(0, |it| i32::from(it.index));

    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"useitem,secretroom ticket used itemindex:");
    push_i(lb, &mut lp, post_idx);
    emit_item_log_player(ctx, sink, conn, lp);
    true
}

/// Handles `Vol == 195` (Pedidos de caça `3432..=3437`), capturing coords before consumption (fixes C++ OOB).
pub fn handle_hunting_scroll_195(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    item_idx: i16,
    amount: i32,
) -> bool {
    if !(3432..=3437).contains(&item_idx) || pkt.item_id == 0 || pkt.item_id > 10 {
        return true;
    }
    let map = (item_idx - 3432) as usize;
    let slot = usize::from(pkt.item_id - 1);
    let (tx, ty) = (HUNTING_SCROLLS[map][slot][0], HUNTING_SCROLLS[map][slot][1]);
    sink.on_do_teleport(conn, tx, ty);
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    let post_idx = get_item_pointer(
        ctx.sess.world.mobs,
        ctx.sess.world.users,
        conn,
        pkt.sour_type,
        pkt.sour_pos,
    )
    .map_or(0, |it| i32::from(it.index));

    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"useitem,huntingscrolls itemindex:");
    push_i(lb, &mut lp, post_idx);
    push_b(lb, &mut lp, b" warpid:");
    push_i(lb, &mut lp, i32::from(pkt.item_id));
    push_b(lb, &mut lp, b" tx:");
    push_i(lb, &mut lp, tx);
    push_b(lb, &mut lp, b" ty:");
    push_i(lb, &mut lp, ty);
    emit_item_log_player(ctx, sink, conn, lp);
    true
}
