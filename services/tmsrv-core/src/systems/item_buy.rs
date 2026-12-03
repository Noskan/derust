//! Safe Rust port of `_MSG_Buy` using `MobMercSoA` and checked tax/coin math.

use crate::dispatch::DispatchSink;
use crate::dispatch::unicast::{send_client_signal, send_etc, send_hp_mode, send_item, send_say};
use crate::items::ability::get_item_ability;
use crate::loaders::language::LangArg;
use crate::packets::item_shop_wire::{MSG_BUY_SIZE, MsgBuyWire};
use crate::packets::item_wire::MSG_CLOSE_SHOP_OPCODE;
use crate::systems::item_handlers_state::{
    DN_NEED_DONATE, EF_DONATE, EXP_IMPOSTO_CAP_ZONE, ItemHandlerContext, ItemHandlerSink, NN_NEED_GUILD_LEVEL,
    NN_NOSTOCK, NN_NOT_ENOUGH_MONEY, NN_ONLY_MERCHANT_SELLS, emit_buf_log, format_item_code_len, push_b, push_i,
    send_lang_fmt, send_lang_msg,
};
use crate::systems::session_core::add_crack_error;
use crate::systems::session_lifecycle::remove_trade;
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::effects::{EF_HWORDGUILD, EF_LWORDGUILD, EF_SUBGUILD, EF_UNIQUE};
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{ESCENE_FIELD, MAX_CARRY, MAX_GUILDZONE, MAX_ITEMLIST, MAX_MOB, MAX_USER, MOB_EMPTY, USER_PLAY};
use crate::world::get_sub_guild;
use crate::world::get_village;
use crate::world::item_grid::in_view;

#[inline]
fn delete_shop_npc(ctx: &mut ItemHandlerContext<'_, '_, '_>, sink: &mut dyn ItemHandlerSink, target_id: usize) {
    sink.on_item_delete_mob(target_id, 3);
    let (tx, ty) = (
        ctx.sess.world.mobs[target_id].target_x,
        ctx.sess.world.mobs[target_id].target_y,
    );
    if ctx.sess.world.mob_grid.get(tx, ty) == target_id as u16 {
        ctx.sess.world.mob_grid.set(tx, ty, 0);
    }
    ctx.sess.world.mobs[target_id].mode = MOB_EMPTY;
}

#[allow(clippy::too_many_arguments)]
fn apply_guild_medal_effects(
    ctx: &mut ItemHandlerContext<'_, '_, '_>,
    sink: &mut dyn ItemHandlerSink,
    conn: usize,
    target_id: usize,
    target_pos: usize,
    item_index: i16,
    guild: u16,
) -> bool {
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    if ctx.sess.world.state.server_index == -1 {
        emit_buf_log(
            b"err,Buy Guild item, but, Server index undefined",
            47,
            &acc,
            ip,
            false,
            sink,
        );
        return false;
    }
    if ctx.state.cfg.guild_counter == 0 {
        emit_buf_log(
            b"err,Buy Guild item, but, Guild counter zero",
            42,
            &acc,
            ip,
            false,
            sink,
        );
        return false;
    }
    if item_index == 508 || item_index == 446 || (526..=531).contains(&item_index) {
        let glv = ctx.sess.world.mobs[conn].mob.guild_level;
        if glv == 0 || (glv < 2 && (526..=531).contains(&item_index)) {
            send_lang_msg(ctx, sink, conn, NN_NEED_GUILD_LEVEL);
            return false;
        }
        let npc_it = &mut ctx.sess.world.mobs[target_id].mob.carry[target_pos];
        npc_it.effects[0].effect = EF_HWORDGUILD;
        npc_it.effects[0].value = guild as u8;
        npc_it.effects[1].effect = EF_LWORDGUILD;
        npc_it.effects[1].value = guild as u8;
        if item_index == 508 {
            let sub = get_sub_guild(i32::from(glv));
            npc_it.effects[2].effect = EF_SUBGUILD;
            npc_it.effects[2].value = sub as u8;
            if (1..=3).contains(&sub) {
                npc_it.index = (sub + 531) as i16;
            }
        }
    } else {
        let gc = ctx.state.cfg.guild_counter;
        let gcount = gc + (ctx.sess.world.state.server_index << 12);
        let rd = ctx.sess.world.rng.next_i32() as u8;
        let npc_it = &mut ctx.sess.world.mobs[target_id].mob.carry[target_pos];
        npc_it.effects[0].effect = EF_HWORDGUILD;
        npc_it.effects[0].value = (gcount >> 8) as u8;
        npc_it.effects[1].effect = EF_LWORDGUILD;
        npc_it.effects[1].value = gc as u8;
        npc_it.effects[2].effect = EF_UNIQUE;
        npc_it.effects[2].value = rd;

        let mut pos = 0usize;
        push_b(&mut *ctx.state.log_buf, &mut pos, b"sys,guild medal value:");
        push_i(&mut *ctx.state.log_buf, &mut pos, gcount);
        push_b(&mut *ctx.state.log_buf, &mut pos, b" count:");
        push_i(&mut *ctx.state.log_buf, &mut pos, gc);
        emit_buf_log(&*ctx.state.log_buf, pos, &acc, ip, false, sink);

        ctx.state.cfg.guild_counter += 1;
        if ctx.state.cfg.guild_counter >= 4096 {
            ctx.state.cfg.guild_counter = 2048;
            emit_buf_log(b"err,GuildCounter Restarted.", 27, &acc, ip, false, sink);
        }
        sink.on_write_guild();
    }
    true
}

#[inline(never)]
pub fn exec_msg_buy(ctx: &mut ItemHandlerContext<'_, '_, '_>, sink: &mut dyn ItemHandlerSink, conn: usize, raw: &[u8]) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(mut pkt) = MsgBuyWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.mobs[conn].mob.current_score.hp == 0 || ctx.sess.world.users[conn].mode != USER_PLAY {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        let _ = add_crack_error(ctx.sess, sink, conn, 10, 21);
        return;
    }
    if ctx.sess.world.users[conn].trade_mode != 0 {
        let opp = ctx.sess.session.ext[conn].trade_opponent_id as usize;
        remove_trade(ctx.sess, sink, opp);
        remove_trade(ctx.sess, sink, conn);
        return;
    }
    if ctx.sess.session.ext[conn].trade_opponent_id != 0 {
        remove_trade(ctx.sess, sink, conn);
        return;
    }

    let target_id = usize::from(pkt.target_id);
    let target_pos = i32::from(pkt.target_carry_pos);
    let my_pos = i32::from(pkt.my_carry_pos);
    if !(MAX_USER..MAX_MOB).contains(&target_id)
        || target_id >= ctx.sess.world.mobs.len()
        || !(0..MAX_CARRY as i32).contains(&target_pos)
        || !(0..MAX_CARRY as i32).contains(&my_pos)
    {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_buf_log(
            b"err,MSG_BUY, target of carrypos outof range",
            42,
            &acc,
            ip,
            false,
            sink,
        );
        return;
    }
    if ctx.sess.world.mobs[target_id].mob.merchant != 1 {
        send_lang_msg(ctx, sink, conn, NN_ONLY_MERCHANT_SELLS);
        return;
    }
    let (cx, cy) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let (nx, ny) = (
        ctx.sess.world.mobs[target_id].target_x,
        ctx.sess.world.mobs[target_id].target_y,
    );
    if !in_view(cx, cy, nx, ny) {
        ctx.sess
            .world
            .with_dispatch(|w| send_client_signal(w, sink, conn, ESCENE_FIELD, MSG_CLOSE_SHOP_OPCODE));
        return;
    }

    let item_mob = ctx.sess.world.mobs[target_id].mob.carry[target_pos as usize];
    let item_index = item_mob.index;
    if item_index <= 0 || item_index >= MAX_ITEMLIST as i32 as i16 {
        return;
    }

    let mut price: i64 = 0;
    let mut price2: i64 = 0;
    let mut city_tax: i64 = 0;
    let mut guild_tax: i64 = 0;
    let mut b_price: i64 = 0;
    let mut desconto: i64 = 0;
    let target_village = get_village(nx, ny);

    let donate = get_item_ability(&item_mob, EF_DONATE, ctx.sess.world.item_list);
    if donate != 0 {
        if donate > ctx.sess.session.ext[conn].donate {
            send_lang_fmt(ctx, sink, conn, DN_NEED_DONATE, &[LangArg::Int(donate)]);
            return;
        }
        if ctx.sess.world.mobs[conn].mob.carry[my_pos as usize].index != 0 {
            let copy = ctx.sess.world.mobs[conn].mob.carry[my_pos as usize];
            ctx.sess
                .world
                .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, my_pos, &copy));
            return;
        }
        ctx.sess.session.ext[conn].donate -= donate;
        let rem_don = ctx.sess.session.ext[conn].donate;
        let mname = ctx.sess.world.mobs[conn].mob.mob_name;
        let iname = ctx
            .sess
            .world
            .item_list
            .get(i32::from(item_index))
            .map_or(&[][..], |e| cstr_bytes(&e.name));
        let mut pos = 0usize;
        push_b(&mut *ctx.state.log_buf, &mut pos, cstr_bytes(&mname));
        push_b(&mut *ctx.state.log_buf, &mut pos, b" comprou o item ");
        push_b(&mut *ctx.state.log_buf, &mut pos, iname);
        push_b(&mut *ctx.state.log_buf, &mut pos, b" por ");
        push_i(&mut *ctx.state.log_buf, &mut pos, donate);
        push_b(&mut *ctx.state.log_buf, &mut pos, b" donate e restou ");
        push_i(&mut *ctx.state.log_buf, &mut pos, rem_don);
        push_b(&mut *ctx.state.log_buf, &mut pos, b" de donate..");
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_buf_log(&*ctx.state.log_buf, pos, &acc, ip, true, sink);
    } else {
        price = ctx
            .sess
            .world
            .item_list
            .get(i32::from(item_index))
            .map_or(0i64, |e| i64::from(e.price));
        price2 = price;
        if (0..MAX_GUILDZONE as i32).contains(&target_village) {
            city_tax = i64::from(ctx.sess.world.state.guild_zones[target_village as usize].tax);
        }
        if (0..5).contains(&target_village) && (1..30).contains(&city_tax) {
            price += price * city_tax / 100;
            if price < 0 {
                return;
            }
            guild_tax = (price - price2) / 2;
        }
        b_price = price;
        let guild = ctx.sess.world.mobs[conn].mob.guild;
        if price <= 1_999_999_999
            && (0..5).contains(&target_village)
            && guild > 0
            && ctx.sess.world.state.guild_zones[target_village as usize].charge_guild == i32::from(guild)
        {
            desconto = 30;
            price = 7 * price / 10;
        }
        if price <= 1_999_999_999
            && desconto == 0
            && ctx.sess.world.mobs[conn].mob.class == 3
            && (ctx.sess.world.mobs[conn].mob.learned_skill[0] & 0x800) != 0
        {
            let special = ((i64::from(ctx.sess.world.mobs[conn].mob.current_score.special[2]) / 10) + 6).min(26);
            desconto = special;
        }
        if price > i64::from(ctx.sess.world.mobs[conn].mob.coin) {
            send_lang_msg(ctx, sink, conn, NN_NOT_ENOUGH_MONEY);
            return;
        }
        if ctx.sess.world.mobs[conn].mob.carry[my_pos as usize].index != 0 {
            let copy = ctx.sess.world.mobs[conn].mob.carry[my_pos as usize];
            ctx.sess
                .world
                .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, my_pos, &copy));
            return;
        }
        if (item_index == 508 || item_index == 509 || item_index == 446 || (526..=531).contains(&item_index))
            && !apply_guild_medal_effects(ctx, sink, conn, target_id, target_pos as usize, item_index, guild)
        {
            return;
        }
        if price < 0 {
            let acc = ctx.sess.world.users[conn].account_name;
            let ip = ctx.sess.world.users[conn].ip;
            emit_buf_log(
                b"err,MSG_ReqBuy  <><><><><><> MINUS <><><><><><>",
                47,
                &acc,
                ip,
                false,
                sink,
            );
            return;
        }
        let target_gen = ctx.sess.world.mobs[target_id].generate_index;
        let merc_idx = if ctx.sess.world.use_soa
            && let Some(soa) = ctx.merc_soa
        {
            soa.find_by_generate_index_soa(target_gen, ctx.mob_merc.len())
        } else {
            ctx.mob_merc.iter().position(|m| m.generate_index == target_gen)
        };
        if let Some(mx) = merc_idx {
            let stock = &mut ctx.mob_merc[mx].stock[target_pos as usize];
            if *stock == 0 {
                send_lang_msg(ctx, sink, conn, NN_NOSTOCK);
                return;
            }
            *stock -= 1;
        }
        if (0..5).contains(&target_village) && (1..30).contains(&city_tax) {
            let zv = target_village as usize;
            let cg_v = ctx.sess.world.state.guild_zones[zv].charge_guild;
            let imp_v = ctx.guild_imposto_id[zv];
            if (MAX_USER..MAX_MOB).contains(&imp_v)
                && imp_v < ctx.sess.world.mobs.len()
                && ctx.sess.world.mobs[imp_v].mode != MOB_EMPTY
                && i32::from(ctx.sess.world.mobs[imp_v].mob.guild) == cg_v
                && ctx.sess.world.mobs[imp_v].mob.exp < EXP_IMPOSTO_CAP_ZONE
            {
                ctx.sess.world.mobs[imp_v].mob.exp += guild_tax / 2;
            }
            let cg_4 = ctx.sess.world.state.guild_zones[4].charge_guild;
            let imp_4 = ctx.guild_imposto_id[4];
            if (MAX_USER..MAX_MOB).contains(&imp_4)
                && imp_4 < ctx.sess.world.mobs.len()
                && guild_tax > 0
                && ctx.sess.world.mobs[imp_4].mode != MOB_EMPTY
                && i32::from(ctx.sess.world.mobs[imp_4].mob.guild) == cg_4
                && ctx.sess.world.mobs[imp_4].mob.exp < EXP_IMPOSTO_CAP_ZONE
            {
                ctx.sess.world.mobs[imp_4].mob.exp += guild_tax;
            }
        }
        ctx.sess.world.mobs[conn].mob.coin -= price as i32;
        pkt.coin = ctx.sess.world.mobs[conn].mob.coin;
        if usize::from(pkt.raw_size) >= MSG_BUY_SIZE && usize::from(pkt.raw_size) <= raw.len().min(64) {
            let echo = pkt.encode(ESCENE_FIELD);
            let _ = DispatchSink::send_message(sink, conn, &echo, false);
        }
        ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
    }

    let bought = ctx.sess.world.mobs[target_id].mob.carry[target_pos as usize];
    ctx.sess.world.mobs[conn].mob.carry[my_pos as usize] = bought;
    let code_len = format_item_code_len(ctx, &bought);
    let npc_name = ctx.sess.world.mobs[target_id].mob.mob_name;
    let mut pos = 0usize;
    push_b(&mut *ctx.state.log_buf, &mut pos, b"buy_npc,npc:");
    push_b(&mut *ctx.state.log_buf, &mut pos, cstr_bytes(&npc_name));
    push_b(&mut *ctx.state.log_buf, &mut pos, b" price:");
    push_i(&mut *ctx.state.log_buf, &mut pos, price as i32);
    push_b(&mut *ctx.state.log_buf, &mut pos, b" item:");
    let n = code_len.min(ctx.state.log_buf.len().saturating_sub(pos));
    ctx.state.log_buf[pos..pos + n].copy_from_slice(&ctx.state.item_code_buf[..n]);
    pos += n;
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    emit_buf_log(&*ctx.state.log_buf, pos, &acc, ip, true, sink);

    ctx.sess
        .world
        .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, my_pos, &bought));
    if ctx.state.cfg.free_exp == -2 {
        let iname = ctx
            .sess
            .world
            .item_list
            .get(i32::from(item_index))
            .map_or(&[][..], |e| cstr_bytes(&e.name));
        let mut p2 = 0usize;
        push_b(&mut *ctx.state.log_buf, &mut p2, iname);
        push_b(&mut *ctx.state.log_buf, &mut p2, b" base:");
        push_i(&mut *ctx.state.log_buf, &mut p2, price2 as i32);
        push_b(&mut *ctx.state.log_buf, &mut p2, b" tax:");
        push_i(&mut *ctx.state.log_buf, &mut p2, b_price as i32);
        push_b(&mut *ctx.state.log_buf, &mut p2, b"(");
        push_i(&mut *ctx.state.log_buf, &mut p2, city_tax as i32);
        push_b(&mut *ctx.state.log_buf, &mut p2, b"%) discount:");
        push_i(&mut *ctx.state.log_buf, &mut p2, price as i32);
        push_b(&mut *ctx.state.log_buf, &mut p2, b"(");
        push_i(&mut *ctx.state.log_buf, &mut p2, desconto as i32);
        push_b(&mut *ctx.state.log_buf, &mut p2, b"%)");
        let say_bytes = &ctx.state.log_buf[..p2];
        ctx.sess
            .world
            .with_dispatch(|w| send_say(w, sink, target_id, say_bytes));
    }
    if item_index == 787 || item_index == 481 {
        ctx.sess.world.mobs[target_id].potion_count += 1;
        if ctx.sess.world.mobs[target_id].potion_count > ctx.state.cfg.potion_count {
            delete_shop_npc(ctx, sink, target_id);
        }
    }
    let eq0 = ctx.sess.world.mobs[target_id].mob.equip[0].index;
    if eq0 == 259 || eq0 == 230 {
        delete_shop_npc(ctx, sink, target_id);
    }
}
