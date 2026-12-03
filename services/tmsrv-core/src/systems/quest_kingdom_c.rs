//! Kingdom quest NPCs part C: `GOLD_DRAGON` + `CombineTreasureMap` (`Quest_Kingdom.cpp:810-965`).

use dbsrv_core::protocol::types::{Item, ItemEffect};

use crate::dispatch::unicast::{send_carry, send_item, send_score};
use crate::items::inventory::next_carry;
use crate::items::sanc::get_item_sanc;
use crate::items::visual::write_item_code_buf_len;
use crate::loaders::language::LangArg;
use crate::packets::quest_wire::{
    NN_CONGRATULATIONS, NN_EQUIP_WEAPON_TO_ENCHANT, NN_GATHER_7_CLISTALS, NN_NEXT_CHANCE, NN_ONLY_NOMAL_WEAPONS,
    NN_TREASURE_MAP, SN_I_WWILL_ENCHANT_YOUR_WEAPON, SN_NOW_I_WILL_ENCHANT_YOUR, TreasureEntry,
};
use crate::packets::send_packets::encode_message_db_record;
use crate::systems::item_bonus::set_item_bonus;
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::quest_ext_state::{
    QuestExtContext, QuestExtSink, clear_ext_carry_slot, put_ext_item, sync_and_send_carry,
};
use crate::systems::world_event_state::cstr_bytes;
use crate::systems::world_quest_state::{
    NPC_GOLD_DRAGON, apply_quest_affect, send_wq_emotion, send_wq_lang, send_wq_say_fmt, send_wq_say_lang,
};
use crate::tables::item_spawn_tables::MSG_MESSAGE_DB_RECORD_OPCODE;
use crate::tables::{ITEM_PLACE_EQUIP, MAX_CARRY};

/// Quest-scoped exact parity `CombineTreasureMap` (`ItemSpawnSystem.cpp:1471-1580`) with SoA sync.
pub(crate) fn combine_treasure_map_wq(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
) -> bool {
    const OFFSETS: [(usize, i16); 6] = [(0, 788), (1, 789), (9, 790), (10, 791), (18, 792), (19, 793)];
    let origin = if ctx.wq.sess.world.use_soa
        && let Some(wq) = ctx.wq.wq_soa.as_deref()
        && let Some(es) = ctx.ext_soa.as_deref()
    {
        es.find_treasure_map_origin(wq, conn, &ctx.wq.sess.world.mobs[conn].mob.carry)
    } else {
        (0..MAX_CARRY).find(|&i| {
            OFFSETS.iter().all(|&(off, exp)| {
                ctx.wq.sess.world.mobs[conn]
                    .mob
                    .carry
                    .get(i + off)
                    .is_some_and(|it| it.index == exp)
            })
        })
    };
    if let Some(i) = origin {
        let si = ctx.wq.sess.world.state.server_index;
        let acc = ctx.wq.sess.world.users[conn].account_name;
        let mname = ctx.wq.sess.world.mobs[conn].mob.mob_name;
        let mut lp = 0usize;
        let lb = &mut *ctx.wq.state.log_buf;
        push_b(lb, &mut lp, b"ETC treasure_map ");
        push_i(lb, &mut lp, si);
        push_b(lb, &mut lp, b" ");
        push_b(lb, &mut lp, cstr_bytes(&acc));
        push_b(lb, &mut lp, b" ");
        push_b(lb, &mut lp, cstr_bytes(&mname));
        let pkt = encode_message_db_record(
            MSG_MESSAGE_DB_RECORD_OPCODE,
            0,
            ctx.wq.sess.world.state.current_time,
            &lb[..lp],
        );
        sink.on_db_send_packet(&pkt);
        for &(off, _) in &OFFSETS {
            if i + off < MAX_CARRY {
                ctx.wq.sess.world.mobs[conn].mob.carry[i + off].index = 0;
                sync_and_send_carry(ctx, sink, conn, i + off);
            }
        }
        send_wq_lang(ctx.wq, sink, conn, NN_TREASURE_MAP);
        return true;
    }
    let mut converted = false;
    for i in 0..MAX_CARRY {
        let idx = ctx.wq.sess.world.mobs[conn].mob.carry[i].index;
        if (788..=793).contains(&idx) {
            ctx.wq.sess.world.mobs[conn].mob.carry[i].index = 485;
            sync_and_send_carry(ctx, sink, conn, i);
            converted = true;
        }
    }
    if converted {
        send_wq_lang(ctx.wq, sink, conn, NN_CONGRATULATIONS);
    }
    converted
}

fn log_gold_item(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    prefix: &[u8],
    item: &Item,
    to_gold_tag: bool,
) {
    let acc = ctx.wq.sess.world.users[conn].account_name;
    let ip = ctx.wq.sess.world.users[conn].ip;
    let mut ibuf = [0u8; 256];
    let n = write_item_code_buf_len(item, ctx.wq.sess.world.item_list, &mut ibuf);
    let mut lp = 0usize;
    let lb = &mut *ctx.wq.state.log_buf;
    push_b(lb, &mut lp, prefix);
    if to_gold_tag {
        push_b(lb, &mut lp, cstr_bytes(&acc));
        push_b(lb, &mut lp, b" 0");
    }
    push_b(lb, &mut lp, &ibuf[..n]);
    let tag_bytes = if to_gold_tag {
        b"_gold_".as_slice()
    } else {
        cstr_bytes(&acc)
    };
    sink.on_user_log(
        &String::from_utf8_lossy(&lb[..lp]),
        &String::from_utf8_lossy(tag_bytes),
        ip,
    );
}

fn finish_gold_treasure(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
    tr: TreasureEntry,
    x: usize,
) {
    let old = ctx.wq.sess.world.mobs[conn].mob.carry[x];
    log_gold_item(ctx, sink, conn, b"tra,_gold_ 0", &old, false);
    clear_ext_carry_slot(ctx, sink, conn, x);
    let roll = (ctx.wq.sess.world.rng.next_u16() % 1000) as i16;
    // Matches Quest_Kingdom.cpp:853 `g_pTreasure[x].Rate[1]` quirk safely (bounded read).
    let rate1 = ctx.cfg.treasure.get(x).map_or(0, |t| t.rate[1]);
    let reward = [tr.rate[0], rate1, tr.rate[2], tr.rate[3], tr.rate[4]]
        .iter()
        .zip(tr.target.iter())
        .find(|&(r, _)| roll < *r)
        .map_or_else(Item::empty, |(_, t)| *t);
    if reward.index == 0 {
        send_wq_say_lang(ctx.wq, sink, npc_index, NN_NEXT_CHANCE);
        return;
    }
    log_gold_item(ctx, sink, conn, b"tra,", &reward, true);
    put_ext_item(ctx, sink, conn, &reward);
    send_wq_say_lang(ctx.wq, sink, npc_index, NN_CONGRATULATIONS);
}

fn handle_gold_dragon(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
) {
    if combine_treasure_map_wq(ctx, sink, conn) {
        return;
    }
    for i in 0..8usize {
        let tr = ctx.cfg.treasure[i];
        if tr.source == 0 {
            continue;
        }
        let carry = &ctx.wq.sess.world.mobs[conn].mob.carry;
        let mut x = 0usize;
        while x < MAX_CARRY - 4 {
            if carry[x].index == tr.source {
                break;
            }
            x = next_carry(carry, x);
        }
        if x < MAX_CARRY - 4 {
            finish_gold_treasure(ctx, sink, conn, npc_index, tr, x);
            return;
        }
    }
    let crystals = if ctx.wq.sess.world.use_soa
        && let Some(wq) = ctx.wq.wq_soa.as_deref()
        && let Some(es) = ctx.ext_soa.as_deref()
    {
        es.find_7_crystals(wq, conn, &ctx.wq.sess.world.mobs[conn].mob.carry)
    } else {
        let mut out = [None; 7];
        let carry = &ctx.wq.sess.world.mobs[conn].mob.carry;
        let mut i = 0usize;
        while i < MAX_CARRY - 4 {
            let id = carry[i].index;
            if (421..=427).contains(&id) && out[(id - 421) as usize].is_none() {
                out[(id - 421) as usize] = Some(i);
            }
            i = next_carry(carry, i);
        }
        out
    };
    if !crystals.iter().all(Option::is_some) {
        send_wq_say_lang(ctx.wq, sink, npc_index, NN_GATHER_7_CLISTALS);
        return;
    }
    if ctx.wq.sess.world.mobs[conn].mob.equip[6].index == 0 {
        send_wq_say_lang(ctx.wq, sink, npc_index, NN_EQUIP_WEAPON_TO_ENCHANT);
        return;
    }
    let sanc = get_item_sanc(&ctx.wq.sess.world.mobs[conn].mob.equip[6]);
    if sanc > 0 {
        send_wq_say_lang(ctx.wq, sink, npc_index, NN_ONLY_NOMAL_WEAPONS);
        return;
    }
    let emo = if (ctx.wq.sess.world.mobs[conn].mob.equip[0].index / 10) == 0 {
        23
    } else {
        15
    };
    send_wq_emotion(ctx.wq, sink, conn, emo, 0);
    let old_eq6 = ctx.wq.sess.world.mobs[conn].mob.equip[6];
    let req_lv = ctx
        .wq
        .sess
        .world
        .item_list
        .get(i32::from(old_eq6.index))
        .map_or(0, |e| e.req_lvl);
    let drop_bonus = ctx.wq.sess.world.mobs[conn].drop_bonus;
    let mut new_eq6 = old_eq6;
    new_eq6.effects = [ItemEffect::default(); 3];
    set_item_bonus(
        &mut new_eq6,
        (25 * 7 / 10) + i32::from(req_lv),
        1,
        drop_bonus,
        ctx.wq.sess.world.item_list,
        ctx.wq.sess.world.rng,
        ctx.wq.sess.world.use_soa,
    );
    ctx.wq.sess.world.mobs[conn].mob.equip[6] = new_eq6;
    for slot in crystals.into_iter().flatten() {
        ctx.wq.sess.world.mobs[conn].mob.carry[slot] = Item::empty();
    }
    if ctx.wq.sess.world.use_soa {
        if let Some(wq) = ctx.wq.wq_soa.as_deref_mut() {
            wq.sync_carry(conn, &ctx.wq.sess.world.mobs[conn].mob.carry);
        }
        if let Some(es) = ctx.ext_soa.as_deref_mut() {
            es.sync_carry(conn, &ctx.wq.sess.world.mobs[conn].mob.carry);
        }
    }
    let mname = ctx.wq.sess.world.mobs[conn].mob.mob_name;
    ctx.wq.sess.world.with_dispatch(|w| send_carry(w, sink, conn));
    send_wq_lang(ctx.wq, sink, conn, SN_I_WWILL_ENCHANT_YOUR_WEAPON);
    ctx.wq
        .sess
        .world
        .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_EQUIP, 6, &new_eq6));
    send_wq_say_fmt(
        ctx.wq,
        sink,
        npc_index,
        SN_NOW_I_WILL_ENCHANT_YOUR,
        &[LangArg::Str(cstr_bytes(&mname))],
    );
    apply_quest_affect(ctx.wq, conn, 44, 200, 200);
    ctx.wq.sess.world.with_dispatch(|w| send_score(w, sink, conn));
    let acc = ctx.wq.sess.world.users[conn].account_name;
    let ip = ctx.wq.sess.world.users[conn].ip;
    let mut lp = 0usize;
    let lb = &mut *ctx.wq.state.log_buf;
    push_b(lb, &mut lp, b"etc,crystal 7-");
    push_i(lb, &mut lp, i32::from(new_eq6.index));
    push_b(lb, &mut lp, b" from ");
    for ef in &old_eq6.effects {
        push_i(lb, &mut lp, i32::from(ef.effect));
        push_b(lb, &mut lp, b":");
        push_i(lb, &mut lp, i32::from(ef.value));
        push_b(lb, &mut lp, b" ");
    }
    push_b(lb, &mut lp, b"to");
    for ef in &new_eq6.effects {
        push_b(lb, &mut lp, b" ");
        push_i(lb, &mut lp, i32::from(ef.effect));
        push_b(lb, &mut lp, b":");
        push_i(lb, &mut lp, i32::from(ef.value));
    }
    sink.on_user_log(
        &String::from_utf8_lossy(&lb[..lp]),
        &String::from_utf8_lossy(cstr_bytes(&acc)),
        ip,
    );
}

pub(crate) fn handle_quest_kingdom_c(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
    npc_mode: i32,
) -> bool {
    if npc_mode == NPC_GOLD_DRAGON {
        handle_gold_dragon(ctx, sink, conn, npc_index);
        true
    } else {
        false
    }
}
