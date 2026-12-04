//! Mounts & scroll handlers part A (`Vol 11..17, 19`: Recall, Gema Estelar, Portal, DBRecord, Rações, Âmagos, GuildBoard, Fireworks).

use dbsrv_core::protocol::types::{Item, ItemEffect};

use crate::dispatch::unicast::{send_client_signal_parm, send_emotion};
use crate::items::get_item_guild;
use crate::items::sanc::get_growth_rate_with;
use crate::packets::send_packets::encode_message_db_record;
use crate::packets::use_item_wire::{
    MSG_GUILD_BOARD_OPCODE, MSG_SOUND_EFFECT_OPCODE, MsgUseItemWire, NN_CANT_UPGRADE_MORE, NN_CANT_USE_THAT_HERE,
    NN_FAIL_TO_REFINE, NN_MOUNT_GROWTH, NN_MOUNT_NOT_MATCH, NN_SET_WARP,
};
use crate::packets::world_wire::MsgWorldParm2Wire;
use crate::systems::item_handlers_state::{get_item_pointer_mut, push_b, push_i};
use crate::systems::mount::mount_process;
use crate::systems::use_item_refine_a::fail_emotion;
use crate::systems::use_item_state::{
    UseItemContext, UseItemSink, call_adult_mount, consume_source_item, emit_item_log_player, send_use_item_at,
    send_use_lang,
};
use crate::systems::world_area::do_recall;
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::item_spawn_tables::MSG_MESSAGE_DB_RECORD_OPCODE;
use crate::tables::{ESCENE_FIELD, MAX_GUILDZONE};
use crate::world::{get_arena, get_village};

#[inline]
fn map_mount_racao(raw: i32) -> i32 {
    match raw {
        6..=15 | 27 => 6,
        19 => 7,
        20 => 8,
        21..=23 | 28 => 9,
        24..=26 => 10,
        29 => 19,
        other => other,
    }
}

pub(crate) fn handle_recall_gem_portal_dbrec(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    sour: &Item,
    vol: i32,
    amount: i32,
) -> bool {
    match vol {
        11 => {
            do_recall(ctx.sess.world, sink, conn);
            consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
            let mut lp = 0usize;
            let lb = &mut *ctx.log_buf;
            push_b(lb, &mut lp, b"useitem,recall");
            emit_item_log_player(ctx, sink, conn, lp);
        }
        12 => {
            let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
            let special_zone = (tx / 128 == 9 && ty / 128 == 1) || (tx / 128 == 8 && ty / 128 == 2);
            if !special_zone {
                let att = ctx.sess.attr.get_world(tx, ty);
                if (att & 4) != 0 && ctx.sess.world.mobs[conn].mob.current_score.level < 1000 {
                    send_use_lang(ctx, sink, conn, NN_CANT_USE_THAT_HERE);
                    send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
                    return true;
                }
                if (get_arena(tx, ty) as usize) < MAX_GUILDZONE || (get_village(tx, ty) as usize) < MAX_GUILDZONE {
                    send_use_lang(ctx, sink, conn, NN_CANT_USE_THAT_HERE);
                    send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
                    return true;
                }
            }
            let emo = if (ctx.sess.world.mobs[conn].mob.equip[0].index / 10) == 0 {
                23
            } else {
                15
            };
            ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, emo, 0));
            ctx.sess.world.mobs[conn].mob.home_town_x = tx as i16;
            ctx.sess.world.mobs[conn].mob.home_town_y = ty as i16;
            let mut lp = 0usize;
            let lb = &mut *ctx.log_buf;
            push_b(lb, &mut lp, b"useitem,gema salva ");
            push_i(lb, &mut lp, tx);
            push_b(lb, &mut lp, b" ");
            push_i(lb, &mut lp, ty);
            emit_item_log_player(ctx, sink, conn, lp);
            consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
            send_use_lang(ctx, sink, conn, NN_SET_WARP);
        }
        13 => {
            let (hx, hy) = (
                ctx.sess.world.mobs[conn].mob.home_town_x,
                ctx.sess.world.mobs[conn].mob.home_town_y,
            );
            let bad_home = (hx / 128 == 9 && hy / 128 == 1) || (hx / 128 == 8 && hy / 128 == 2);
            let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
            let att = ctx.sess.attr.get_world(tx, ty);
            if bad_home || ((att & 4) != 0 && ctx.sess.world.mobs[conn].mob.current_score.level < 1000) {
                send_use_lang(ctx, sink, conn, NN_CANT_USE_THAT_HERE);
                send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
                return true;
            }
            sink.on_do_teleport(conn, i32::from(hx), i32::from(hy));
            let mut lp = 0usize;
            let lb = &mut *ctx.log_buf;
            push_b(lb, &mut lp, b"useitem,teleport portal scrool ");
            push_i(lb, &mut lp, tx);
            push_b(lb, &mut lp, b" ");
            push_i(lb, &mut lp, ty);
            emit_item_log_player(ctx, sink, conn, lp);
            consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        }
        14 => {
            let si = ctx.sess.world.state.server_index;
            let acc = ctx.sess.world.users[conn].account_name;
            let mut lp = 0usize;
            let lb = &mut *ctx.log_buf;
            push_b(lb, &mut lp, b"TCK ");
            push_i(lb, &mut lp, si);
            push_b(lb, &mut lp, b" ");
            push_b(lb, &mut lp, cstr_bytes(&acc));
            push_b(lb, &mut lp, b" ");
            push_i(lb, &mut lp, i32::from(sour.effects[0].effect));
            push_b(lb, &mut lp, b" ");
            push_i(lb, &mut lp, i32::from(sour.effects[1].effect));
            push_b(lb, &mut lp, b" ");
            push_i(lb, &mut lp, i32::from(sour.effects[2].effect));
            push_b(lb, &mut lp, b" ");
            push_i(lb, &mut lp, i32::from(sour.index));
            let pkt_db = encode_message_db_record(
                MSG_MESSAGE_DB_RECORD_OPCODE,
                0,
                ctx.sess.world.state.current_time,
                &lb[..lp],
            );
            sink.on_db_send_packet(&pkt_db);
            consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        }
        _ => return false,
    }
    true
}

pub(crate) fn handle_racao(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    sour: &Item,
    amount: i32,
) -> bool {
    if pkt.dest_type != 0 || pkt.dest_pos != 14 {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let dest = ctx.sess.world.mobs[conn].mob.equip[14];
    if !(2330..2390).contains(&dest.index) {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let mount = map_mount_racao((i32::from(dest.index) - 2330) % 30);
    let racid = if sour.index >= 3367 {
        i32::from(sour.index) - 3367
    } else {
        i32::from(sour.index) - 2420
    };
    let racao = racid % 30;
    if mount == racao {
        let hp = i16::from_le_bytes([dest.effects[0].effect, dest.effects[0].value]);
        if hp > 0 {
            let next_hp = i32::from(hp).saturating_add(5000).min(30_000) as i16;
            let hb = next_hp.to_le_bytes();
            let feed = (i32::from(dest.effects[2].effect) + 2).min(100) as u8;
            if let Some(d) = get_item_pointer_mut(ctx.sess.world.mobs, ctx.sess.world.users, conn, 0, 14) {
                d.effects[0] = ItemEffect {
                    effect: hb[0],
                    value: hb[1],
                };
                d.effects[2].effect = feed;
            }
            if (2330..2360).contains(&dest.index) {
                let items = ctx.sess.world.item_list;
                ctx.sess
                    .world
                    .with_dispatch(|w| mount_process(w, items, sink, conn, None));
            } else if (2360..2390).contains(&dest.index) {
                call_adult_mount(ctx, sink, conn);
            }
            consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
            ctx.sess
                .world
                .with_dispatch(|w| send_client_signal_parm(w, sink, conn, ESCENE_FIELD, MSG_SOUND_EFFECT_OPCODE, 270));
            send_use_item_at(ctx, sink, conn, pkt.dest_type, pkt.dest_pos);
        } else {
            send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        }
    } else {
        send_use_lang(ctx, sink, conn, NN_MOUNT_NOT_MATCH);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
    }
    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"useitem,ra\xc3\xa7\xc3\xa3o mount:");
    push_i(lb, &mut lp, mount);
    emit_item_log_player(ctx, sink, conn, lp);
    true
}

pub(crate) fn handle_amago(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    sour: &Item,
    amount: i32,
) -> bool {
    if pkt.dest_type != 0 || pkt.dest_pos != 14 {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let dest = ctx.sess.world.mobs[conn].mob.equip[14];
    let hp = i16::from_le_bytes([dest.effects[0].effect, dest.effects[0].value]);
    if !(2330..2390).contains(&dest.index) || hp <= 0 {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let mount_idx = match (i32::from(dest.index) - 2330) % 30 {
        28 => 21,
        27 => 10,
        other => other,
    };
    let amg_idx = (i32::from(sour.index) - 2390) % 30;
    if mount_idx != amg_idx {
        send_use_lang(ctx, sink, conn, NN_MOUNT_NOT_MATCH);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let hb = 20_000i16.to_le_bytes();
    let mut level = i32::from(dest.effects[1].effect);
    if let Some(d) = get_item_pointer_mut(ctx.sess.world.mobs, ctx.sess.world.users, conn, 0, 14) {
        d.effects[0] = ItemEffect {
            effect: hb[0],
            value: hb[1],
        };
        d.effects[2].effect = 100;
    }
    if level >= 120 && (2360..2390).contains(&dest.index) {
        send_use_lang(ctx, sink, conn, NN_CANT_UPGRADE_MORE);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        call_adult_mount(ctx, sink, conn);
        return true;
    }
    if (2360..2390).contains(&dest.index) {
        let rate = get_growth_rate_with(&dest, &ctx.cfg.sanc_rate);
        let rnd = i32::from(ctx.sess.world.rng.next_u16() % 101);
        if rnd > rate {
            fail_emotion(ctx, sink, conn);
            send_use_lang(ctx, sink, conn, NN_FAIL_TO_REFINE);
            let mut lp = 0usize;
            let lb = &mut *ctx.log_buf;
            push_b(lb, &mut lp, b"useitem,mount refine fail ");
            push_i(lb, &mut lp, i32::from(dest.index));
            push_b(lb, &mut lp, b"+");
            push_i(lb, &mut lp, i32::from(dest.effects[1].effect));
            push_b(lb, &mut lp, b" (");
            push_i(lb, &mut lp, i32::from(sour.effects[0].effect));
            push_b(lb, &mut lp, b",");
            push_i(lb, &mut lp, i32::from(sour.effects[1].effect));
            push_b(lb, &mut lp, b",");
            push_i(lb, &mut lp, i32::from(sour.effects[2].effect));
            push_b(lb, &mut lp, b")");
            emit_item_log_player(ctx, sink, conn, lp);
            consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
            if ctx.sess.world.rng.next_u16().is_multiple_of(5) && dest.effects[1].effect > 0 {
                ctx.sess.world.mobs[conn].mob.equip[14].effects[1].effect -= 1;
            }
            call_adult_mount(ctx, sink, conn);
            return true;
        }
        let mut lp = 0usize;
        let lb = &mut *ctx.log_buf;
        push_b(lb, &mut lp, b"useitem,mount refine success ");
        push_i(lb, &mut lp, i32::from(dest.index));
        push_b(lb, &mut lp, b"+");
        push_i(lb, &mut lp, i32::from(dest.effects[1].value));
        push_b(lb, &mut lp, b" (");
        push_i(lb, &mut lp, i32::from(sour.effects[0].effect));
        push_b(lb, &mut lp, b",");
        push_i(lb, &mut lp, i32::from(sour.effects[1].effect));
        push_b(lb, &mut lp, b",");
        push_i(lb, &mut lp, i32::from(sour.effects[2].effect));
        push_b(lb, &mut lp, b")");
        emit_item_log_player(ctx, sink, conn, lp);
    }

    level += if ctx.cfg.local_server { 10 } else { 1 };
    let mut new_idx = dest.index;
    ctx.sess.world.mobs[conn].mob.equip[14].effects[1].effect = level as u8;
    ctx.sess.world.mobs[conn].mob.equip[14].effects[2].value = 1;
    let grown = (level >= 25 && new_idx == 2330)
        || (level >= 50 && new_idx == 2331)
        || (level >= 100 && (2332..2360).contains(&new_idx));
    if grown {
        new_idx += 30;
        let bonus_rnd = (ctx.sess.world.rng.next_u16() % 20) as u8;
        let d = &mut ctx.sess.world.mobs[conn].mob.equip[14];
        d.index = new_idx;
        d.effects[1].value = bonus_rnd.wrapping_add(d.effects[1].effect);
        d.effects[1].effect = 0;
        d.effects[2].value = 0;
        send_use_lang(ctx, sink, conn, NN_MOUNT_GROWTH);
        let items = ctx.sess.world.item_list;
        ctx.sess
            .world
            .with_dispatch(|w| mount_process(w, items, sink, conn, None));
    }
    ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, 14, 3));
    if (2330..2360).contains(&new_idx) {
        let items = ctx.sess.world.item_list;
        ctx.sess
            .world
            .with_dispatch(|w| mount_process(w, items, sink, conn, None));
    } else if (2360..2390).contains(&new_idx) {
        call_adult_mount(ctx, sink, conn);
    }
    send_use_item_at(ctx, sink, conn, pkt.dest_type, pkt.dest_pos);
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    true
}

pub(crate) fn handle_guildboard_and_fireworks(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    sour: &Item,
    vol: i32,
    amount: i32,
) -> bool {
    if vol == 17 {
        let guild = get_item_guild(sour);
        if guild > 0 {
            let msg = MsgWorldParm2Wire {
                id: ESCENE_FIELD,
                parm1: guild,
                parm2: ctx.cfg.guild_board,
            }
            .encode(MSG_GUILD_BOARD_OPCODE, ctx.sess.world.state.current_time);
            sink.send_message(conn, &msg, false);
        }
        return true;
    }
    let emo_p = (ctx.sess.world.rng.next_u16() % 5) as i16;
    ctx.sess
        .world
        .with_dispatch(|w| send_emotion(w, sink, conn, 100, emo_p));
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"useitem,fogos_de_artificio");
    emit_item_log_player(ctx, sink, conn, lp);
    true
}
