//! Special quest NPCs part A: `MESTREHAB`, `COMP_SEPHI`, `BLACKORACLE`, `CARBUNCLE_WIND` (`Quest_Special.cpp:29-364`).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::unicast::{send_etc, send_score};
use crate::items::inventory::next_carry;
use crate::loaders::language::LangArg;
use crate::packets::quest_wire::{
    DN_NEED_D_SAPPHIRE, DN_NEED_D_SAPPHIRE2, DN_WANT_STAT_INIT, NN_CANT_WITH_ARMOR, NN_NEED_8_SEPHERA,
    NN_SEPHEROT_CREATED, NN_SET_SOUL, NN_SOUL_MERGED, NN_SOUL_N_8_SEPHERA, NN_STAT_INITIALIZED, SN_CARBUNCLEMSG,
};
use crate::scores::bonus_points::{get_bonus_score_point, get_hp_mp};
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::quest_ext_state::{
    QuestExtContext, QuestExtSink, clear_ext_carry_slot, consume_sapphires_ext, count_sapphires_ext, put_ext_item,
};
use crate::systems::quest_special_b::handle_quest_special_b;
use crate::systems::world_event_state::cstr_bytes;
use crate::systems::world_quest_state::{
    NN_LEVEL_LIMIT2, NPC_BLACKORACLE, NPC_CARBUNCLE_WIND, NPC_COMP_SEPHI, NPC_MESTREHAB, apply_quest_affect,
    recompute_wq_score, send_wq_lang, send_wq_say_fmt, send_wq_say_lang,
};
use crate::tables::MAX_CARRY;
use crate::tables::item_tables::{BASE_SIDCHM, CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL};

fn reset_stat_delta(stat: &mut i16, base: i32, score: &mut i32) {
    let diff = i32::from(*stat) - base;
    let take = diff.min(100);
    *stat = (i32::from(*stat) - take) as i16;
    *score += take;
}

fn handle_mestrehab(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
    confirm: i32,
) {
    let stat_sap = ctx.cfg.stat_sapphire;
    if confirm == 0 {
        send_wq_say_fmt(ctx.wq, sink, npc_index, DN_WANT_STAT_INIT, &[LangArg::Int(stat_sap)]);
        return;
    }
    if ctx.wq.sess.world.mobs[conn].mob.equip[1..8]
        .iter()
        .any(|e| e.index != 0)
    {
        send_wq_say_lang(ctx.wq, sink, npc_index, NN_CANT_WITH_ARMOR);
        return;
    }
    let (sap_total, has_retorno) = count_sapphires_ext(ctx, conn);
    if sap_total < stat_sap && !has_retorno {
        send_wq_say_fmt(ctx.wq, sink, npc_index, DN_NEED_D_SAPPHIRE2, &[LangArg::Int(stat_sap)]);
        return;
    }
    if has_retorno {
        let mut i = 0usize;
        while i < MAX_CARRY - 4 {
            if ctx.wq.sess.world.mobs[conn].mob.carry[i].index == 3336 {
                clear_ext_carry_slot(ctx, sink, conn, i);
                break;
            }
            i = next_carry(&ctx.wq.sess.world.mobs[conn].mob.carry, i);
        }
    } else {
        let to_take = sap_total.min(stat_sap);
        consume_sapphires_ext(ctx, sink, conn, to_take, false);
    }

    let cls = usize::from(ctx.wq.sess.world.mobs[conn].mob.class);
    if cls > 3 {
        return;
    }
    let m = &mut ctx.wq.sess.world.mobs[conn];
    let mut score = i32::from(m.mob.score_bonus);
    reset_stat_delta(&mut m.mob.base_score.str_stat, BASE_SIDCHM[cls][0], &mut score);
    reset_stat_delta(&mut m.mob.base_score.int_stat, BASE_SIDCHM[cls][1], &mut score);
    reset_stat_delta(&mut m.mob.base_score.dex_stat, BASE_SIDCHM[cls][2], &mut score);
    reset_stat_delta(&mut m.mob.base_score.con_stat, BASE_SIDCHM[cls][3], &mut score);
    let _ = score;

    let mname = m.mob.mob_name;
    let mut lp = 0usize;
    let lb = &mut *ctx.wq.state.log_buf;
    push_b(lb, &mut lp, b"etc,mestre_hab resetscore 100 name:");
    push_b(lb, &mut lp, cstr_bytes(&mname));
    push_b(lb, &mut lp, b" conn:");
    push_i(lb, &mut lp, conn as i32);
    sink.on_user_log(&String::from_utf8_lossy(&lb[..lp]), "-system", 0);

    let m = &mut ctx.wq.sess.world.mobs[conn];
    let _ = get_bonus_score_point(&mut m.mob, &m.extra);
    let _ = get_hp_mp(&mut m.mob, &m.extra);
    apply_quest_affect(ctx.wq, conn, 44, 20, 20);
    ctx.wq.sess.world.with_dispatch(|w| {
        send_score(w, sink, conn);
        send_etc(w, sink, conn);
    });
    send_wq_lang(ctx.wq, sink, conn, NN_STAT_INITIALIZED);
}

fn handle_comp_sephi(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
    confirm: i32,
) {
    if confirm == 0 {
        send_wq_say_lang(ctx.wq, sink, npc_index, NN_SOUL_N_8_SEPHERA);
        return;
    }
    let stone_cnt = if ctx.wq.sess.world.use_soa
        && let Some(wq) = ctx.wq.wq_soa.as_deref()
        && let Some(es) = ctx.ext_soa.as_deref()
    {
        es.count_sephira_stones(wq, conn, &ctx.wq.sess.world.mobs[conn].mob.carry)
    } else {
        let carry = &ctx.wq.sess.world.mobs[conn].mob.carry;
        let mut seen = 0u8;
        let mut i = 0usize;
        while i < MAX_CARRY - 4 {
            let idx = carry[i].index;
            if (1744..=1751).contains(&idx) {
                seen |= 1u8 << (idx - 1744);
            }
            i = next_carry(carry, i);
        }
        seen.count_ones() as usize
    };
    if stone_cnt < 8 || ctx.wq.sess.world.mobs[conn].mob.coin < 30_000_000 {
        send_wq_say_lang(ctx.wq, sink, npc_index, NN_NEED_8_SEPHERA);
        return;
    }
    ctx.wq.sess.world.mobs[conn].mob.coin -= 30_000_000;
    ctx.wq.sess.world.with_dispatch(|w| send_etc(w, sink, conn));

    for j in 0..8i16 {
        let target = 1744 + j;
        let mut i = 0usize;
        while i < MAX_CARRY - 4 {
            if ctx.wq.sess.world.mobs[conn].mob.carry[i].index == target {
                clear_ext_carry_slot(ctx, sink, conn, i);
                break;
            }
            i = next_carry(&ctx.wq.sess.world.mobs[conn].mob.carry, i);
        }
    }
    let npc_cls = i16::from(ctx.wq.sess.world.mobs[npc_index].mob.class);
    let reward = Item::new(1760 + npc_cls, Default::default());
    put_ext_item(ctx, sink, conn, &reward);
    send_wq_say_lang(ctx.wq, sink, npc_index, NN_SEPHEROT_CREATED);
    let mname = ctx.wq.sess.world.mobs[conn].mob.mob_name;
    let mut lp = 0usize;
    let lb = &mut *ctx.wq.state.log_buf;
    push_b(lb, &mut lp, b"etc,sephirot create class:");
    push_i(lb, &mut lp, i32::from(npc_cls));
    push_b(lb, &mut lp, b" name:");
    push_b(lb, &mut lp, cstr_bytes(&mname));
    push_b(lb, &mut lp, b" conn:");
    push_i(lb, &mut lp, conn as i32);
    sink.on_user_log(&String::from_utf8_lossy(&lb[..lp]), "-system", 0);
}

fn handle_blackoracle(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
) {
    let soul_slot = {
        let carry = &ctx.wq.sess.world.mobs[conn].mob.carry;
        let mut i = 0usize;
        while i < MAX_CARRY - 4 {
            if carry[i].index == 1740 {
                break;
            }
            i = next_carry(carry, i);
        }
        i
    };
    if soul_slot >= MAX_CARRY - 4
        || ctx.wq.sess.world.mobs[conn]
            .mob
            .carry
            .get(soul_slot + 1)
            .is_none_or(|it| it.index != 1741)
    {
        send_wq_say_lang(ctx.wq, sink, npc_index, NN_SET_SOUL);
        return;
    }
    let (sap, _) = count_sapphires_ext(ctx, conn);
    if sap < 10 {
        send_wq_say_fmt(ctx.wq, sink, npc_index, DN_NEED_D_SAPPHIRE, &[LangArg::Int(10)]);
        return;
    }
    consume_sapphires_ext(ctx, sink, conn, 10, true);
    clear_ext_carry_slot(ctx, sink, conn, soul_slot);
    clear_ext_carry_slot(ctx, sink, conn, soul_slot + 1);
    let stone = Item::new(1742, Default::default());
    put_ext_item(ctx, sink, conn, &stone);
    send_wq_say_lang(ctx.wq, sink, npc_index, NN_SOUL_MERGED);
    let mname = ctx.wq.sess.world.mobs[conn].mob.mob_name;
    let mut lp = 0usize;
    let lb = &mut *ctx.wq.state.log_buf;
    push_b(lb, &mut lp, b"etc,stone_immortality create name:");
    push_b(lb, &mut lp, cstr_bytes(&mname));
    push_b(lb, &mut lp, b" conn:");
    push_i(lb, &mut lp, conn as i32);
    sink.on_user_log(&String::from_utf8_lossy(&lb[..lp]), "-system", 0);
}

fn handle_carbuncle_wind(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
) {
    let cm = ctx.wq.sess.world.mobs[conn].extra.class_master;
    if (cm != CLASS_MASTER_MORTAL && cm != CLASS_MASTER_ARCH)
        || ctx.wq.sess.world.mobs[conn].mob.current_score.level >= 100
    {
        send_wq_say_lang(ctx.wq, sink, npc_index, NN_LEVEL_LIMIT2);
        return;
    }
    let skills = ctx.wq.sess.world.mobs[npc_index].mob.short_skill;
    for &sk in skills.iter().take(4) {
        if sk != 255 {
            apply_quest_affect(ctx.wq, conn, i32::from(sk), 400, 200);
        }
    }
    recompute_wq_score(ctx.wq, conn);
    ctx.wq.sess.world.with_dispatch(|w| send_score(w, sink, conn));
    let mname = ctx.wq.sess.world.mobs[conn].mob.mob_name;
    send_wq_say_fmt(
        ctx.wq,
        sink,
        npc_index,
        SN_CARBUNCLEMSG,
        &[LangArg::Str(cstr_bytes(&mname))],
    );
    let mut lp = 0usize;
    let lb = &mut *ctx.wq.state.log_buf;
    push_b(lb, &mut lp, b"etc,carbuncle buff name:");
    push_b(lb, &mut lp, cstr_bytes(&mname));
    push_b(lb, &mut lp, b" conn:");
    push_i(lb, &mut lp, conn as i32);
    sink.on_user_log(&String::from_utf8_lossy(&lb[..lp]), "-system", 0);
}

/// Dispatches `Quest_Special.cpp` NPCs (`MESTREHAB`, `COMP_SEPHI`, `BLACKORACLE`, `CARBUNCLE_WIND`, `PERZEN`, `KIBITA`, `SOBREVIVENTE`, `GUARDA_REAL_EVT1`).
#[inline(never)]
pub fn handle_quest_special(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
    confirm: i32,
    npc_mode: i32,
) -> bool {
    match npc_mode {
        NPC_MESTREHAB => handle_mestrehab(ctx, sink, conn, npc_index, confirm),
        NPC_COMP_SEPHI => handle_comp_sephi(ctx, sink, conn, npc_index, confirm),
        NPC_BLACKORACLE => handle_blackoracle(ctx, sink, conn, npc_index),
        NPC_CARBUNCLE_WIND => handle_carbuncle_wind(ctx, sink, conn, npc_index),
        other => return handle_quest_special_b(ctx, sink, conn, npc_index, other),
    }
    true
}
