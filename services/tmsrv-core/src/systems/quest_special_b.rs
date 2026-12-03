//! Special quest NPCs part B: `PERZEN`, `KIBITA`, `SOBREVIVENTE`, `GUARDA_REAL_EVT1` (`Quest_Special.cpp:366-617`).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::unicast::{send_client_signal_parm2, send_item, send_score};
use crate::items::date::{ItemDate, set_item_date_at};
use crate::items::inventory::next_carry;
use crate::items::stack::consume_item_amount;
use crate::loaders::language::LangArg;
use crate::packets::quest_wire::{
    AFFECT_1H, DD_JOINTOWNPEP, DN_CHANGE_COUNT, DN_TOWN_SORRY, DN_TOWN_SOUL_BUFF, DN_TOWN_SOUL_NOBUFF, SN_ITEM_ARRIVED,
};
use crate::packets::world_wire::MSG_QUEST_OPCODE;
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::quest_ext_state::{
    QuestExtContext, QuestExtSink, clear_ext_carry_slot, quest_local_time, quest_local_wday, send_guild_info_db,
    sync_and_send_carry,
};
use crate::systems::world_event_state::cstr_bytes;
use crate::systems::world_quest_state::{
    NPC_GUARDA_REAL_EVT1, NPC_KIBITA, NPC_PERZEN, NPC_SOBREVIVENTE, SN_BRINGITEM, recompute_wq_score,
    send_wq_fmt_client, send_wq_lang, send_wq_say_fmt,
};
use crate::tables::db_message_tables::MSG_SEND_ARCH_EFFECT_OPCODE;
use crate::tables::item_tables::CLASS_MASTER_MORTAL;
use crate::tables::{ESCENE_FIELD, ITEM_PLACE_EQUIP, MAX_CARRY};

fn handle_perzen(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
) {
    let req_idx = ctx.wq.sess.world.mobs[npc_index].mob.carry[0].index;
    let rw_idx = ctx.wq.sess.world.mobs[npc_index].mob.carry[1].index;
    let carry = &ctx.wq.sess.world.mobs[conn].mob.carry;
    let mut i = 0usize;
    while i < MAX_CARRY - 4 {
        if carry[i].index == req_idx {
            break;
        }
        i = next_carry(carry, i);
    }
    if i >= MAX_CARRY - 4 {
        let iname = ctx
            .wq
            .sess
            .world
            .item_list
            .get(i32::from(req_idx))
            .map_or([0u8; 64], |x| x.name);
        send_wq_say_fmt(
            ctx.wq,
            sink,
            npc_index,
            SN_BRINGITEM,
            &[LangArg::Str(cstr_bytes(&iname))],
        );
        return;
    }
    let lt = quest_local_time(ctx.cfg);
    let now_date = ItemDate {
        year: lt.year,
        month: lt.mon,
        day: lt.day,
    };
    let mut new_item = Item::new(rw_idx, Default::default());
    set_item_date_at(&mut new_item, 30, now_date);
    ctx.wq.sess.world.mobs[conn].mob.carry[i] = new_item;
    sync_and_send_carry(ctx, sink, conn, i);
    let mname = ctx.wq.sess.world.mobs[conn].mob.mob_name;
    let mut lp = 0usize;
    let lb = &mut *ctx.wq.state.log_buf;
    push_b(lb, &mut lp, b"etc,premium mount started type:");
    push_i(lb, &mut lp, i32::from(rw_idx));
    push_b(lb, &mut lp, b" name:");
    push_b(lb, &mut lp, cstr_bytes(&mname));
    push_b(lb, &mut lp, b" conn:");
    push_i(lb, &mut lp, conn as i32);
    sink.on_user_log(&String::from_utf8_lossy(&lb[..lp]), "-system", 0);
}

fn handle_kibita(ctx: &mut QuestExtContext<'_, '_, '_, '_>, sink: &mut dyn QuestExtSink, conn: usize) {
    if ctx.wq.sess.world.mobs[conn].extra.citizen == 0 && ctx.wq.sess.world.mobs[conn].mob.coin >= 4_000_000 {
        let srv_idx = ctx.wq.sess.world.state.server_index + 1;
        ctx.wq.sess.world.mobs[conn].mob.coin -= 4_000_000;
        ctx.wq.sess.world.mobs[conn].extra.citizen = srv_idx as i8;
        send_wq_lang(ctx.wq, sink, conn, DD_JOINTOWNPEP);
        let guild = usize::from(ctx.wq.sess.world.mobs[conn].mob.guild);
        if guild != 0 && ctx.wq.sess.world.mobs[conn].mob.guild_level == 9 && guild < ctx.wq.sess.world.guild_info.len()
        {
            ctx.wq.sess.world.guild_info[guild].citizen = srv_idx as i8;
            send_guild_info_db(ctx, sink, conn, guild);
        }
        let mname = ctx.wq.sess.world.mobs[conn].mob.mob_name;
        let mut lp = 0usize;
        let lb = &mut *ctx.wq.state.log_buf;
        push_b(lb, &mut lp, b"etc,set citizen server:");
        push_i(lb, &mut lp, srv_idx);
        push_b(lb, &mut lp, b" name:");
        push_b(lb, &mut lp, cstr_bytes(&mname));
        push_b(lb, &mut lp, b" conn:");
        push_i(lb, &mut lp, conn as i32);
        sink.on_user_log(&String::from_utf8_lossy(&lb[..lp]), "-system", 0);
        return;
    }

    let lt = quest_local_time(ctx.cfg);
    let wday = quest_local_wday(ctx.cfg);
    if ctx.cfg.kibita_soul
        && wday != 0
        && wday != 6
        && lt.hour == 21
        && ctx.wq.sess.world.mobs[conn].extra.class_master == CLASS_MASTER_MORTAL
        && ctx.wq.sess.world.mobs[conn].mob.current_score.level < 369
    {
        let mut i = 0usize;
        while i < MAX_CARRY - 4 {
            if ctx.wq.sess.world.mobs[conn].mob.carry[i].index == 420 {
                break;
            }
            i = next_carry(&ctx.wq.sess.world.mobs[conn].mob.carry, i);
        }
        if i >= MAX_CARRY - 4 {
            send_wq_lang(ctx.wq, sink, conn, DN_TOWN_SOUL_NOBUFF);
            return;
        }
        clear_ext_carry_slot(ctx, sink, conn, i);
        send_wq_lang(ctx.wq, sink, conn, DN_TOWN_SOUL_BUFF);
        let s_aff = ctx.wq.sess.world.mobs[conn]
            .affect
            .iter()
            .position(|a| a.kind == 29 || a.kind == 0);
        let Some(sa) = s_aff else {
            return;
        };
        let aff = &mut ctx.wq.sess.world.mobs[conn].affect[sa];
        aff.kind = 29;
        aff.level = 0;
        aff.value = 0;
        aff.time = AFFECT_1H as u32;
        recompute_wq_score(ctx.wq, conn);
        ctx.wq.sess.world.with_dispatch(|w| send_score(w, sink, conn));
        let dy = 1843 + i32::from(ctx.wq.sess.world.rng.next_u16() % 3);
        let dx = 2454 + i32::from(ctx.wq.sess.world.rng.next_u16() % 3);
        sink.on_do_teleport(conn, dx, dy);
        let mname = ctx.wq.sess.world.mobs[conn].mob.mob_name;
        let mut lp = 0usize;
        let lb = &mut *ctx.wq.state.log_buf;
        push_b(lb, &mut lp, b"etc,kibita limit of soul mortal name:");
        push_b(lb, &mut lp, cstr_bytes(&mname));
        push_b(lb, &mut lp, b" conn:");
        push_i(lb, &mut lp, conn as i32);
        sink.on_user_log(&String::from_utf8_lossy(&lb[..lp]), "-system", 0);
        return;
    }

    let cls = usize::from(ctx.wq.sess.world.mobs[conn].mob.class);
    let m = &ctx.wq.sess.world.mobs[conn];
    if m.extra.class_master == CLASS_MASTER_MORTAL
        && (m.mob.learned_skill[0] & (1 << 30)) == 0
        && m.mob.current_score.level >= 369
        && cls < 4
    {
        const STONES: [i16; 4] = [5334, 5336, 5335, 5337];
        let target = STONES[cls];
        let mut i = 0usize;
        while i < MAX_CARRY - 4 {
            if ctx.wq.sess.world.mobs[conn].mob.carry[i].index == target {
                break;
            }
            i = next_carry(&ctx.wq.sess.world.mobs[conn].mob.carry, i);
        }
        if i < MAX_CARRY - 4 {
            clear_ext_carry_slot(ctx, sink, conn, i);
            let m = &mut ctx.wq.sess.world.mobs[conn];
            m.mob.learned_skill[0] |= 1 << 30;
            let cape_id = match m.mob.clan {
                7 => 3194,
                8 => 3195,
                _ => 3196,
            };
            let eq15 = Item::new(cape_id, Default::default());
            m.mob.equip[15] = eq15;
            ctx.wq
                .sess
                .world
                .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_EQUIP, 15, &eq15));
            sink.on_char_logout(conn);
            let mname = ctx.wq.sess.world.mobs[conn].mob.mob_name;
            let mut lp = 0usize;
            let lb = &mut *ctx.wq.state.log_buf;
            push_b(lb, &mut lp, b"etc,learned limit of soul mortal name:");
            push_b(lb, &mut lp, cstr_bytes(&mname));
            push_b(lb, &mut lp, b" conn:");
            push_i(lb, &mut lp, conn as i32);
            sink.on_user_log(&String::from_utf8_lossy(&lb[..lp]), "-system", 0);
            let slot_parm = ctx.wq.sess.session.ext[conn].slot;
            ctx.wq.sess.world.with_dispatch(|w| {
                send_client_signal_parm2(w, sink, conn, ESCENE_FIELD, MSG_SEND_ARCH_EFFECT_OPCODE, slot_parm, 0)
            });
            return;
        }
    }
    send_wq_lang(ctx.wq, sink, conn, DN_TOWN_SORRY);
}

fn handle_sobrevivente(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
) {
    let mut i = 0usize;
    while i < MAX_CARRY - 4 {
        if ctx.wq.sess.world.mobs[conn].mob.carry[i].index == 4127 {
            break;
        }
        i = next_carry(&ctx.wq.sess.world.mobs[conn].mob.carry, i);
    }
    if i >= MAX_CARRY - 4 {
        let iname = ctx.wq.sess.world.item_list.get(4127).map_or([0u8; 64], |x| x.name);
        send_wq_say_fmt(
            ctx.wq,
            sink,
            npc_index,
            SN_BRINGITEM,
            &[LangArg::Str(cstr_bytes(&iname))],
        );
        ctx.wq
            .sess
            .world
            .rejects
            .record_motivo(MSG_QUEST_OPCODE as u16, "sem_item");
        return;
    }
    consume_item_amount(&mut ctx.wq.sess.world.mobs[conn].mob.carry[i], 1);
    sync_and_send_carry(ctx, sink, conn, i);
    ctx.wq.sess.world.mobs[conn].extra.kefra_ticket += 100;
    let ticket = ctx.wq.sess.world.mobs[conn].extra.kefra_ticket;
    let mname = ctx.wq.sess.world.mobs[conn].mob.mob_name;
    let mut lp = 0usize;
    let lb = &mut *ctx.wq.state.log_buf;
    push_b(lb, &mut lp, b"etc,kefraticket ticket:");
    push_i(lb, &mut lp, ticket);
    push_b(lb, &mut lp, b" name:");
    push_b(lb, &mut lp, cstr_bytes(&mname));
    push_b(lb, &mut lp, b" conn:");
    push_i(lb, &mut lp, conn as i32);
    sink.on_user_log(&String::from_utf8_lossy(&lb[..lp]), "-system", 0);
    send_wq_fmt_client(ctx.wq, sink, conn, DN_CHANGE_COUNT, &[LangArg::Int(ticket)]);
}

fn handle_guarda_real_evt1(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
) {
    let mut i = 0usize;
    while i < MAX_CARRY - 4 {
        if ctx.wq.sess.world.mobs[conn].mob.carry[i].index == 4055 {
            break;
        }
        i = next_carry(&ctx.wq.sess.world.mobs[conn].mob.carry, i);
    }
    if i < MAX_CARRY - 4 {
        clear_ext_carry_slot(ctx, sink, conn, i);
        let rd = ctx.wq.sess.world.rng.next_u16() % 100;
        let reward_id = if rd < 25 || (50..75).contains(&rd) { 413 } else { 412 };
        let iname = ctx.wq.sess.world.item_list.get(reward_id).map_or([0u8; 64], |x| x.name);
        send_wq_fmt_client(ctx.wq, sink, conn, SN_ITEM_ARRIVED, &[LangArg::Str(cstr_bytes(&iname))]);
        return;
    }
    let iname = ctx.wq.sess.world.item_list.get(4055).map_or([0u8; 64], |x| x.name);
    send_wq_say_fmt(
        ctx.wq,
        sink,
        npc_index,
        SN_BRINGITEM,
        &[LangArg::Str(cstr_bytes(&iname))],
    );
}

pub(crate) fn handle_quest_special_b(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
    npc_mode: i32,
) -> bool {
    match npc_mode {
        NPC_PERZEN => handle_perzen(ctx, sink, conn, npc_index),
        NPC_KIBITA => handle_kibita(ctx, sink, conn),
        NPC_SOBREVIVENTE => handle_sobrevivente(ctx, sink, conn, npc_index),
        NPC_GUARDA_REAL_EVT1 => handle_guarda_real_evt1(ctx, sink, conn, npc_index),
        _ => return false,
    }
    true
}
