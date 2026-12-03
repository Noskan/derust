//! Kingdom quest NPCs part A: `KING`, `KINGDOM` (`Quest_Kingdom.cpp:29-546`).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::unicast::{send_equip, send_item};
use crate::items::inventory::next_carry;
use crate::loaders::language::LangArg;
use crate::packets::quest_wire::{
    DN_NEED_D_SAPPHIRE, MSG_SET_CLAN_OPCODE, MsgDbCreateArchWire, NN_LEAVING_KINGDOM, NN_MY_KING_BLESS1,
    NN_MY_KING_BLESS2, NN_NEED_LEVEL, NN_NOT_EQUIP_SATURDAY,
};
use crate::packets::send_packets::encode_standard_parm;
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::quest_ext_state::{
    QuestExtContext, QuestExtSink, clear_ext_carry_slot, consume_sapphires_ext, count_sapphires_ext,
    multicast_ext_mob_aoi, quest_local_wday, send_guild_info_db, send_update_sapphire_db, sync_and_send_carry,
};
use crate::systems::quest_kingdom_b::handle_quest_kingdom_b;
use crate::systems::quest_kingdom_c::handle_quest_kingdom_c;
use crate::systems::world_event_state::cstr_bytes;
use crate::systems::world_quest_state::{
    NPC_KING, NPC_KINGDOM, emit_wq_log, recompute_wq_score, send_wq_fmt_client, send_wq_lang, send_wq_say_lang,
};
use crate::tables::item_tables::{
    CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL,
};
use crate::tables::{ITEM_PLACE_EQUIP, MAX_CARRY, MOB_WAITDB};

/// Computes canonical C++ sapphire count requirement for `King` when `rei_clan == 8`.
#[must_use]
#[inline]
pub fn king_sapphire_requirement(sapphire: i32, rei_clan: i32) -> i32 {
    if rei_clan != 8 {
        return sapphire;
    }
    match sapphire {
        1 => 60,
        2 => 32,
        4 => 16,
        16 => 4,
        32 => 2,
        64 => 1,
        other => other,
    }
}

#[inline]
fn resolve_cape_clan_and_mode(mut clan: i32, cape_idx: i16) -> (i32, i32) {
    match cape_idx {
        543 | 734 | 3191 | 3194 | 3197 => clan = 7,
        544 | 735 | 3192 | 3195 | 3198 => clan = 8,
        545 | 736 => clan = 7,
        546 | 737 => clan = 8,
        _ => {}
    }
    let cape_mode = match cape_idx {
        543 | 544 | 3191 | 3194 | 3192 | 3195 | 3197 | 3198 => 2,
        545 | 546 | 549 | 3193 | 3196 => 1,
        _ => 0,
    };
    (clan, cape_mode)
}

#[inline]
fn bless_msg_id(clan: i32) -> i32 {
    if clan == 7 {
        NN_MY_KING_BLESS1
    } else {
        NN_MY_KING_BLESS2
    }
}

fn find_4_element_stones(ctx: &QuestExtContext<'_, '_, '_, '_>, conn: usize) -> Option<[usize; 4]> {
    let carry = &ctx.wq.sess.world.mobs[conn].mob.carry;
    if ctx.wq.sess.world.use_soa
        && let Some(wq) = ctx.wq.wq_soa.as_deref()
        && let Some(es) = ctx.ext_soa.as_deref()
    {
        let arr = es.find_element_stones(wq, conn, carry);
        return Some([arr[0]?, arr[1]?, arr[2]?, arr[3]?]);
    }
    let mut slots = [None; 4];
    let mut i = 0usize;
    while i < MAX_CARRY - 4 {
        let idx = carry[i].index;
        if (5334..=5337).contains(&idx) {
            let k = (idx - 5334) as usize;
            if slots[k].is_none() {
                slots[k] = Some(i);
            }
        }
        i = next_carry(carry, i);
    }
    Some([slots[0]?, slots[1]?, slots[2]?, slots[3]?])
}

pub(crate) fn send_eq_item(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    slot: i32,
    item: &Item,
) {
    ctx.wq
        .sess
        .world
        .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_EQUIP, slot, item));
}

fn finish_king_mantle(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    rei_clan: i32,
    saphire_rem: i32,
    reset_fame: bool,
) {
    let cape_item = ctx.wq.sess.world.mobs[conn].mob.equip[15];
    send_eq_item(ctx, sink, conn, 15, &cape_item);
    send_wq_lang(ctx.wq, sink, conn, bless_msg_id(rei_clan));
    let guild = usize::from(ctx.wq.sess.world.mobs[conn].mob.guild);
    if guild != 0 && ctx.wq.sess.world.mobs[conn].mob.guild_level == 9 && guild < ctx.wq.sess.world.guild_info.len() {
        ctx.wq.sess.world.guild_info[guild].clan = rei_clan as i8;
        if reset_fame {
            ctx.wq.sess.world.guild_info[guild].fame = 0;
        }
        send_guild_info_db(ctx, sink, conn, guild);
    }
    let (acc, ip) = (
        ctx.wq.sess.world.users[conn].account_name,
        ctx.wq.sess.world.users[conn].ip,
    );
    let mut lp = 0usize;
    let lb = &mut *ctx.wq.state.log_buf;
    push_b(lb, &mut lp, b"etc,get mantle ");
    push_i(lb, &mut lp, i32::from(cape_item.index));
    push_b(lb, &mut lp, b" - sapphire:");
    push_i(lb, &mut lp, saphire_rem);
    emit_wq_log(lb, lp, &acc, ip, sink);
}

fn try_king_stones_or_arch(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
    eq11: i16,
) -> bool {
    if let Some([s0, s1, s2, s3]) = find_4_element_stones(ctx, conn) {
        let mut order = [(s0, true), (s1, false), (s2, false), (s3, false)];
        order.sort_by_key(|&(slot, _)| slot);
        for (slot, is_water) in order {
            if is_water {
                ctx.wq.sess.world.mobs[conn].mob.carry[slot] = Item::new(5338, Default::default());
                sync_and_send_carry(ctx, sink, conn, slot);
            } else {
                clear_ext_carry_slot(ctx, sink, conn, slot);
            }
        }
        ctx.wq.sess.world.mobs[conn].mob.equip[10] = Item::empty();
        ctx.wq.sess.world.mobs[conn].mob.equip[11] = Item::empty();
        send_eq_item(ctx, sink, conn, 10, &Item::empty());
        send_eq_item(ctx, sink, conn, 11, &Item::empty());
        send_wq_say_lang(ctx.wq, sink, npc_index, NN_MY_KING_BLESS1);
        let mname = ctx.wq.sess.world.mobs[conn].mob.mob_name;
        let lvl = i32::from(ctx.wq.sess.world.mobs[conn].mob.base_score.level);
        let mut lp = 0usize;
        let lb = &mut *ctx.wq.state.log_buf;
        push_b(lb, &mut lp, b"etc,king make ideal_stone name:");
        push_b(lb, &mut lp, cstr_bytes(&mname));
        push_b(lb, &mut lp, b" level:");
        push_i(lb, &mut lp, lvl);
        sink.on_user_log(&String::from_utf8_lossy(&lb[..lp]), "-system", 0);
        return true;
    }
    let m = &ctx.wq.sess.world.mobs[conn];
    if m.extra.class_master == CLASS_MASTER_MORTAL && m.mob.current_score.level >= 299 && m.mode != MOB_WAITDB {
        let (cls, mface, mslot, mname) = (
            i32::from(eq11 - 1760),
            i32::from(m.extra.mortal_face),
            ctx.wq.sess.session.ext[conn].slot,
            m.mob.mob_name,
        );
        let wire = MsgDbCreateArchWire {
            id: conn as i16,
            mob_name: mname,
            mob_class: cls,
            mortal_face: mface,
            mortal_slot: mslot,
        }
        .encode(ctx.wq.sess.world.state.current_time);
        ctx.wq.sess.world.mobs[conn].mode = MOB_WAITDB;
        sink.on_db_send_packet(&wire);
        let (acc, ip) = (
            ctx.wq.sess.world.users[conn].account_name,
            ctx.wq.sess.world.users[conn].ip,
        );
        let mut lp = 0usize;
        let lb = &mut *ctx.wq.state.log_buf;
        push_b(lb, &mut lp, b"etc,king_arch name:");
        push_b(lb, &mut lp, cstr_bytes(&mname));
        push_b(lb, &mut lp, b" class:");
        push_i(lb, &mut lp, cls);
        push_b(lb, &mut lp, b" mortalface:");
        push_i(lb, &mut lp, mface);
        push_b(lb, &mut lp, b" mortalslot:");
        push_i(lb, &mut lp, mslot);
        emit_wq_log(lb, lp, &acc, ip, sink);
        return true;
    }
    false
}

fn handle_king(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
    confirm: i32,
) {
    let rei_clan = i32::from(ctx.wq.sess.world.mobs[npc_index].mob.clan);
    let m_clan = i32::from(ctx.wq.sess.world.mobs[conn].mob.clan);
    let cape_idx = ctx.wq.sess.world.mobs[conn].mob.equip[15].index;
    let (clan, cape_mode) = resolve_cape_clan_and_mode(m_clan, cape_idx);
    if clan != 0 && clan != rei_clan {
        return;
    }
    let req_saph = king_sapphire_requirement(ctx.cfg.sapphire, rei_clan);
    if confirm == 0 {
        send_wq_fmt_client(ctx.wq, sink, conn, DN_NEED_D_SAPPHIRE, &[LangArg::Int(req_saph)]);
        return;
    }
    let (eq10, eq11) = (
        ctx.wq.sess.world.mobs[conn].mob.equip[10].index,
        ctx.wq.sess.world.mobs[conn].mob.equip[11].index,
    );
    if eq10 == 1742 && (1760..=1763).contains(&eq11) && try_king_stones_or_arch(ctx, sink, conn, npc_index, eq11) {
        return;
    }
    if cape_mode >= 2 {
        send_wq_lang(ctx.wq, sink, conn, bless_msg_id(rei_clan));
        return;
    }
    let cm = ctx.wq.sess.world.mobs[conn].extra.class_master;
    if matches!(
        cm,
        CLASS_MASTER_CELESTIAL | CLASS_MASTER_CELESTIAL_CS | CLASS_MASTER_SCELESTIAL
    ) {
        if cape_idx != 3199 {
            return;
        }
        if count_sapphires_ext(ctx, conn).0 < req_saph {
            send_wq_fmt_client(ctx.wq, sink, conn, DN_NEED_D_SAPPHIRE, &[LangArg::Int(req_saph)]);
            return;
        }
        send_update_sapphire_db(ctx, sink, rei_clan == 7);
        let rem = consume_sapphires_ext(ctx, sink, conn, req_saph, true);
        ctx.wq.sess.world.mobs[conn].mob.equip[15].index = if rei_clan == 7 { 3197 } else { 3198 };
        finish_king_mantle(ctx, sink, conn, rei_clan, rem, true);
        return;
    }
    let c_lvl = ctx.wq.sess.world.mobs[conn].mob.current_score.level;
    if c_lvl < 219 || (cape_mode == 1 && c_lvl < 255) {
        send_wq_lang(ctx.wq, sink, conn, NN_NEED_LEVEL);
        return;
    }
    let bypass = ctx.wq.sess.world.mobs[conn].mob.equip[13].index == 4081;
    if count_sapphires_ext(ctx, conn).0 < req_saph && !bypass {
        send_wq_fmt_client(ctx.wq, sink, conn, DN_NEED_D_SAPPHIRE, &[LangArg::Int(req_saph)]);
        return;
    }
    send_update_sapphire_db(ctx, sink, rei_clan == 7);
    let rem = if bypass {
        ctx.wq.sess.world.mobs[conn].mob.equip[13] = Item::empty();
        send_eq_item(ctx, sink, conn, 13, &Item::empty());
        req_saph
    } else {
        consume_sapphires_ext(ctx, sink, conn, req_saph, true)
    };
    let eq15 = &mut ctx.wq.sess.world.mobs[conn].mob.equip[15];
    if cape_mode == 0 {
        if cape_idx != 548 {
            *eq15 = Item::empty();
        }
        eq15.index = if rei_clan == 7 { 545 } else { 546 };
    } else if cape_mode == 1 {
        eq15.index = match cape_idx {
            3193 => {
                if rei_clan == 7 {
                    3191
                } else {
                    3192
                }
            }
            3196 => {
                if rei_clan == 7 {
                    3194
                } else {
                    3195
                }
            }
            _ => {
                if cape_idx != 549 {
                    *eq15 = Item::empty();
                }
                if rei_clan == 7 { 543 } else { 544 }
            }
        };
    }
    finish_king_mantle(ctx, sink, conn, rei_clan, rem, false);
}

fn handle_kingdom(ctx: &mut QuestExtContext<'_, '_, '_, '_>, sink: &mut dyn QuestExtSink, conn: usize, confirm: i32) {
    let clan = i32::from(ctx.wq.sess.world.mobs[conn].mob.clan);
    let wday = quest_local_wday(ctx.cfg);
    if wday == 0 || wday == 6 {
        send_wq_lang(ctx.wq, sink, conn, NN_NOT_EQUIP_SATURDAY);
        return;
    }
    if clan != 7 && clan != 8 {
        send_wq_lang(ctx.wq, sink, conn, NN_MY_KING_BLESS2);
        return;
    }
    if confirm == 0 {
        send_wq_lang(ctx.wq, sink, conn, NN_LEAVING_KINGDOM);
        return;
    }
    if count_sapphires_ext(ctx, conn).0 < 16 {
        send_wq_fmt_client(ctx.wq, sink, conn, DN_NEED_D_SAPPHIRE, &[LangArg::Int(16)]);
        return;
    }
    consume_sapphires_ext(ctx, sink, conn, 16, true);
    let eq15 = &mut ctx.wq.sess.world.mobs[conn].mob.equip[15];
    eq15.index = match eq15.index {
        543 | 544 => 549,
        545 | 546 => 548,
        3191 | 3192 => 3193,
        3194 | 3195 => 3196,
        3197 | 3198 => 3199,
        other => other,
    };
    let eq_copy = *eq15;
    send_wq_lang(ctx.wq, sink, conn, bless_msg_id(clan));
    send_eq_item(ctx, sink, conn, 15, &eq_copy);
    recompute_wq_score(ctx.wq, conn);
    let post_clan = i32::from(ctx.wq.sess.world.mobs[conn].mob.clan);
    let mut set_clan_pkt = encode_standard_parm(
        MSG_SET_CLAN_OPCODE,
        conn as i16,
        ctx.wq.sess.world.state.current_time,
        post_clan,
    );
    multicast_ext_mob_aoi(ctx, sink, conn, &mut set_clan_pkt);
    ctx.wq.sess.world.with_dispatch(|w| send_equip(w, sink, conn, conn));
    let (acc, ip) = (
        ctx.wq.sess.world.users[conn].account_name,
        ctx.wq.sess.world.users[conn].ip,
    );
    sink.on_user_log("etc,remove mantle", &String::from_utf8_lossy(cstr_bytes(&acc)), ip);
}

/// Dispatches `Quest_Kingdom.cpp` NPCs (`KING`, `KINGDOM`, `URNAMMU`, `UXMAL`, dragons, `EXPLOIT_LEADER`, `GODGOVERNMENT`).
#[inline(never)]
pub fn handle_quest_kingdom(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    npc_index: usize,
    confirm: i32,
    npc_mode: i32,
) -> bool {
    match npc_mode {
        NPC_KING => handle_king(ctx, sink, conn, npc_index, confirm),
        NPC_KINGDOM => handle_kingdom(ctx, sink, conn, confirm),
        other => {
            return handle_quest_kingdom_b(ctx, sink, conn, npc_index, other)
                || handle_quest_kingdom_c(ctx, sink, conn, npc_index, other);
        }
    }
    true
}
