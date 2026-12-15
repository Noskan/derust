//! Safe Rust ports of `_MSG_CombineItemAlquimia`, `_MSG_CombineItemExtracao`, `_MSG_CombineItemLindy`, `_MSG_CombineItemShany`.

use dbsrv_core::protocol::types::Item;

use crate::combine::{match_combine_alquimia, match_combine_shany};
use crate::dispatch::unicast::{send_emotion, send_item};
use crate::items::ability::{get_item_ability, get_static_item_ability};
use crate::items::inventory::{carry_usable, next_carry};
use crate::items::sanc::get_item_sanc;
use crate::items::stack::get_item_amount;
use crate::packets::item_shop_wire::MsgSellWire;
use crate::systems::combine_state::{
    CombineContext, CombineHandlerSink, NN_COMBINE_FAILED, NN_PROCESSING_COMPLETE, NN_WRONG_COMBINATION,
    NN_YOU_HAVE_NO_SPACE_TO_TRADE, consume_combine_slots, emit_combine_log, log_combine_inputs,
    log_combine_success_item, put_combine_reward, roll_combine_115, send_combine_complete, send_combine_lang,
    validate_combine_inputs, write_carry_and_send,
};
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::effects::{EF_DAMAGE, EF_ITEMLEVEL, EF_MOBTYPE};
use crate::tables::item_tables::{CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL};
use crate::tables::{ITEM_PLACE_EQUIP, MAX_CARRY, MAX_ITEMLIST, MAX_USER};

#[inline]
fn first_empty_usable_carry(ctx: &CombineContext<'_, '_, '_>, conn: usize) -> usize {
    let carry = &ctx.sess.world.mobs[conn].mob.carry;
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.combine_soa.as_deref()
    {
        return soa.first_free_carry_usable(conn, carry);
    }
    let mut pos = 0usize;
    while pos < MAX_CARRY - 4 {
        if carry[pos].index == 0 {
            break;
        }
        pos = next_carry(carry, pos);
    }
    pos
}

/// Executes `_MSG_CombineItemAlquimia` (`_MSG_CombineItemAlquimia.cpp`).
pub fn exec_msg_combine_alquimia(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    let Some(pkt) = validate_combine_inputs(
        ctx,
        sink,
        conn,
        raw,
        b"err,msg_CombineAlquimia - item remove or changed.",
    ) else {
        return;
    };
    let combine = match_combine_alquimia(&pkt.items);
    if combine == -1 || ctx.sess.world.mobs[conn].mob.class != 3 {
        send_combine_complete(ctx, sink, conn, 0);
        return;
    }
    if pkt.items[0].index == 4127 && get_item_amount(&pkt.items[0]) > 1 {
        let empty_pos = first_empty_usable_carry(ctx, conn);
        if !carry_usable(&ctx.sess.world.mobs[conn].mob.carry, empty_pos as i32) {
            send_combine_lang(ctx, sink, conn, NN_YOU_HAVE_NO_SPACE_TO_TRADE);
            send_combine_complete(ctx, sink, conn, 0);
            return;
        }
    }

    consume_combine_slots(ctx, sink, conn, &pkt, 0, false, true);
    let _ = log_combine_inputs(ctx, sink, conn, &pkt, b"*** Item combine ht_skill_alquimia. ***");
    let rnd = roll_combine_115(ctx);
    let chance = (i32::from(ctx.sess.world.mobs[conn].mob.current_score.special[2]) + 1) / 6;
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;

    if rnd <= chance || ctx.state.cfg.local_server {
        let ipos0 = i32::from(pkt.inven_pos[0]) as usize;
        let reward = Item {
            index: (3200 + combine) as i16,
            ..Item::empty()
        };
        if ctx.sess.world.mobs[conn].mob.carry[ipos0].index == 0 {
            write_carry_and_send(ctx, sink, conn, ipos0, reward);
        } else {
            put_combine_reward(ctx, sink, conn, &reward);
        }
        send_combine_lang(ctx, sink, conn, NN_PROCESSING_COMPLETE);
        send_combine_complete(ctx, sink, conn, 1);

        let mut p = 0usize;
        push_b(&mut *ctx.state.msg_buf, &mut p, cstr_bytes(&acc));
        push_b(&mut *ctx.state.msg_buf, &mut p, b" ");
        emit_combine_log(
            &ctx.state.msg_buf[..p],
            b"*** Combine ht_skill_alquimia sucess ***",
            ip,
            true,
            sink,
        );
    } else {
        send_combine_lang(ctx, sink, conn, NN_COMBINE_FAILED);
        send_combine_complete(ctx, sink, conn, 2);
        emit_combine_log(
            b"*** Combine ht_skill_alquimia fail ***",
            cstr_bytes(&acc),
            ip,
            false,
            sink,
        );
    }
}

/// Executes `_MSG_CombineItemExtracao` (`_MSG_CombineItemExtracao.cpp`, reads `MSG_Sell.MyPos`).
pub fn exec_msg_combine_extracao(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = MsgSellWire::decode(raw) else {
        return;
    };
    let item_slot = i32::from(pkt.my_pos);
    if !carry_usable(&ctx.sess.world.mobs[conn].mob.carry, item_slot) {
        send_combine_lang(ctx, sink, conn, NN_WRONG_COMBINATION);
        send_combine_complete(ctx, sink, conn, 0);
        return;
    }
    let slot = item_slot as usize;
    let src_item = ctx.sess.world.mobs[conn].mob.carry[slot];
    let item_id = i32::from(src_item.index);
    if !(1..MAX_ITEMLIST as i32).contains(&item_id) {
        send_combine_lang(ctx, sink, conn, NN_WRONG_COMBINATION);
        send_combine_complete(ctx, sink, conn, 0);
        return;
    }

    let list = ctx.sess.world.item_list;
    let itemlevel = get_item_ability(&src_item, EF_ITEMLEVEL, list);
    if itemlevel >= 5 || get_item_sanc(&src_item) < 9 {
        send_combine_lang(ctx, sink, conn, NN_WRONG_COMBINATION);
        send_combine_complete(ctx, sink, conn, 0);
        return;
    }
    let pos_flag = list.get(item_id).map_or(0, |e| e.pos);
    if !matches!(pos_flag, 2 | 4 | 8 | 16 | 32) || get_item_ability(&src_item, EF_MOBTYPE, list) != 0 {
        send_combine_lang(ctx, sink, conn, NN_WRONG_COMBINATION);
        send_combine_complete(ctx, sink, conn, 0);
        return;
    }

    let cat_pos = if ctx.sess.world.use_soa
        && let Some(soa) = ctx.combine_soa.as_deref()
    {
        soa.first_catalyst_usable(conn, &ctx.sess.world.mobs[conn].mob.carry)
    } else {
        let carry = &ctx.sess.world.mobs[conn].mob.carry;
        let mut i = 0usize;
        while i < MAX_CARRY - 4 {
            if carry[i].index == 1774 {
                break;
            }
            i = next_carry(carry, i);
        }
        i
    };
    if cat_pos >= MAX_CARRY - 4 {
        send_combine_lang(ctx, sink, conn, NN_WRONG_COMBINATION);
        send_combine_complete(ctx, sink, conn, 0);
        return;
    }
    write_carry_and_send(ctx, sink, conn, cat_pos, Item::empty());

    // Preserves `_MSG_CombineItemExtracao.cpp:65` strict `> 100` & `< rate` checks.
    let mut rnd = ctx.sess.world.rng.next_i32() % 115;
    if rnd > 100 {
        rnd -= 15;
    }
    let rate = (i32::from(ctx.sess.world.mobs[conn].mob.current_score.special[2]) + 1) / 6;

    if rnd < rate {
        let mut out = ctx.sess.world.mobs[conn].mob.carry[slot];
        out.effects[0].effect = EF_ITEMLEVEL;
        out.effects[0].value = itemlevel as u8;
        let static_dmg = if ctx.sess.world.use_soa
            && let Some(soa) = ctx.combine_soa.as_deref()
        {
            soa.get_static_damage_fast(&out, list)
        } else {
            get_static_item_ability(&out, EF_DAMAGE, list)
        };
        if out.effects[1].effect == EF_DAMAGE {
            out.effects[1].value = out.effects[1].value.wrapping_add(static_dmg as u8);
        }
        if out.effects[2].effect == EF_DAMAGE {
            out.effects[2].value = out.effects[2].value.wrapping_add(static_dmg as u8);
        }
        out.index = 3021
            + match pos_flag {
                4 => 1,
                8 => 2,
                16 => 3,
                32 => 4,
                _ => 0,
            };
        write_carry_and_send(ctx, sink, conn, slot, out);
        send_combine_lang(ctx, sink, conn, NN_PROCESSING_COMPLETE);
        send_combine_complete(ctx, sink, conn, 1);
        log_combine_success_item(
            ctx,
            sink,
            conn,
            slot,
            "*** Combine ht_skill_extração sucess ***".as_bytes(),
        );
    } else {
        write_carry_and_send(ctx, sink, conn, slot, Item::empty());
        send_combine_lang(ctx, sink, conn, NN_COMBINE_FAILED);
        send_combine_complete(ctx, sink, conn, 2);
        let mob_name = ctx.sess.world.mobs[conn].mob.mob_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_combine_log(
            "*** Combine ht_skill_extração fail ***".as_bytes(),
            cstr_bytes(&mob_name),
            ip,
            true,
            sink,
        );
    }
}

/// Executes `_MSG_CombineItemLindy` (`_MSG_CombineItemLindy.cpp`, Arch Lv355/Lv370 unlock).
pub fn exec_msg_combine_lindy(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    let Some(pkt) = validate_combine_inputs(ctx, sink, conn, raw, b"err,msg_CombineLindy - item remove or changed.")
    else {
        return;
    };
    let refuse = |ctx: &mut CombineContext<'_, '_, '_>, sink: &mut dyn CombineHandlerSink| {
        send_combine_lang(ctx, sink, conn, NN_WRONG_COMBINATION);
        send_combine_complete(ctx, sink, conn, 0);
    };

    let mob = &ctx.sess.world.mobs[conn];
    let lv = mob.mob.current_score.level;
    if mob.extra.class_master != CLASS_MASTER_ARCH
        || (lv != 369 && lv != 354)
        || (mob.extra.arch_quests[2] == 1 && lv == 354)
        || (mob.extra.arch_quests[3] == 0 && lv == 369 && mob.extra.fame <= 0)
        || (mob.extra.arch_quests[3] == 1 && lv == 369)
    {
        refuse(ctx, sink);
        return;
    }

    let _ = log_combine_inputs(ctx, sink, conn, &pkt, b"*** Item combine lindy. ***");
    let valid_recipe = pkt.items[0].index == 413
        && get_item_amount(&pkt.items[0]) == 10
        && pkt.items[1].index == 413
        && get_item_amount(&pkt.items[1]) == 10
        && pkt.items[2].index == 4127
        && pkt.items[3..7].iter().all(|it| it.index == 413);
    if !valid_recipe {
        refuse(ctx, sink);
        return;
    }

    consume_combine_slots(ctx, sink, conn, &pkt, 0, false, true);
    let lv = ctx.sess.world.mobs[conn].mob.current_score.level;
    if lv == 354 {
        let clan = ctx.sess.world.mobs[conn].mob.clan;
        ctx.sess.world.mobs[conn].extra.arch_quests[2] = 1;
        let eq15 = Item {
            index: match clan {
                7 => 3191,
                8 => 3192,
                _ => 3193,
            },
            ..Item::empty()
        };
        ctx.sess.world.mobs[conn].mob.equip[15] = eq15;
        ctx.sess
            .world
            .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_EQUIP, 15, &eq15));
    }
    if lv == 369 {
        ctx.sess.world.mobs[conn].extra.arch_quests[3] = 1;
        ctx.sess.world.mobs[conn].extra.fame -= 1;
    }

    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let mut p = 0usize;
    push_b(&mut *ctx.state.msg_buf, &mut p, b"lindy,unlock lv");
    push_i(&mut *ctx.state.msg_buf, &mut p, i32::from(lv));
    emit_combine_log(&ctx.state.msg_buf[..p], cstr_bytes(&acc), ip, false, sink);

    send_combine_complete(ctx, sink, conn, 1);
    ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, 14, 3));
    send_combine_lang(ctx, sink, conn, NN_PROCESSING_COMPLETE);
}

/// Executes `_MSG_CombineItemShany` (`_MSG_CombineItemShany.cpp`).
pub fn exec_msg_combine_shany(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    let Some(pkt) = validate_combine_inputs(ctx, sink, conn, raw, b"err,msg_Combineshany - item remove or changed.")
    else {
        return;
    };
    let cm = ctx.sess.world.mobs[conn].extra.class_master;
    let lv = ctx.sess.world.mobs[conn].mob.current_score.level;
    if cm == CLASS_MASTER_MORTAL || (cm == CLASS_MASTER_ARCH && lv < 355) || match_combine_shany(&pkt.items) == 0 {
        send_combine_lang(ctx, sink, conn, NN_WRONG_COMBINATION);
        send_combine_complete(ctx, sink, conn, 0);
        return;
    }

    consume_combine_slots(ctx, sink, conn, &pkt, 0, false, false);
    let in_len = log_combine_inputs(ctx, sink, conn, &pkt, b"*** Item combine shany. ***");
    let rnd = roll_combine_115(ctx);
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;

    if rnd <= ctx.state.cfg.comp_rates.shany_base || ctx.state.cfg.local_server {
        let reward = Item {
            index: 633,
            ..Item::empty()
        };
        put_combine_reward(ctx, sink, conn, &reward);
        send_combine_lang(ctx, sink, conn, NN_PROCESSING_COMPLETE);
        send_combine_complete(ctx, sink, conn, 1);
        emit_combine_log(
            &ctx.state.log_buf[..in_len],
            b"*** Combine shany sucess ***",
            ip,
            true,
            sink,
        );
    } else {
        send_combine_lang(ctx, sink, conn, NN_COMBINE_FAILED);
        send_combine_complete(ctx, sink, conn, 2);
        emit_combine_log(b"*** Combine shany fail ***", cstr_bytes(&acc), ip, true, sink);
    }
}
