//! Slice 24 Cristais (`Vol 187`), Pedra da Fúria (`3020`), Coragem (`4046/646`, `Vol 230`), and router.

use dbsrv_core::protocol::types::{Item, ItemEffect};

use crate::dispatch::unicast::{send_emotion, send_etc, send_score};
use crate::entities::progression::check_get_level;
use crate::items::inventory::next_carry;
use crate::loaders::language::LangArg;
use crate::packets::use_item_wire::{
    AFFECT_1D, AFFECT_1H, DN_LEVEL_LIMIT, DN_PLAY_QUEST, MsgUseItemWire, NN_CANT_EAT_MORE, NN_FAILURE, NN_LEVEL_LIMIT2,
    NN_NEED_BEFORE_QUEST, NN_YOUVE_DONE_IT_ALREADY,
};
use crate::scores::bonus_points::get_bonus_score_point;
use crate::systems::item_handlers_state::{get_item_pointer, push_b, push_i};
use crate::systems::use_item_dungeons::{handle_carta_duelo_20, handle_hunting_scroll_195, handle_pesadelo};
use crate::systems::use_item_quests_a::{handle_molar_gargula_194, handle_quest_items_191, is_any_celestial};
use crate::systems::use_item_quests_b::{
    handle_escritura_pesadelo_212, handle_pedra_ideal_211, handle_pedra_misteriosa_4148, handle_selo_guerreiro_4146,
};
use crate::systems::use_item_state::{
    UseItemContext, UseItemSink, consume_source_item, emit_item_log_player, recompute_use_score, send_use_fmt,
    send_use_item_at, send_use_lang,
};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::item_tables::{CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL};
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::world_tables::{NEXT_LEVEL, NEXT_LEVEL_CELESTIAL};
use crate::tables::{ITEM_PLACE_EQUIP, MAX_AFFECT, MAX_CARRY, MAX_CLEVEL, MAX_LEVEL};

/// Single-pass `Carry` sweep locating first slots of the 4 secret stones (`5334..=5337`) via `next_carry`.
#[must_use]
pub fn find_fury_stone_slots(carry: &[Item; MAX_CARRY]) -> Option<[usize; 4]> {
    let mut found = [usize::MAX; 4];
    let mut count = 0u8;
    let mut i = 0usize;
    while i < MAX_CARRY - 4 {
        let idx = carry[i].index;
        if (5334..=5337).contains(&idx) {
            let slot = (idx - 5334) as usize;
            if found[slot] == usize::MAX {
                found[slot] = i;
                count += 1;
                if count == 4 {
                    return Some(found);
                }
            }
        }
        i = next_carry(carry, i);
    }
    None
}

#[inline]
fn recompute_crystal_or_reset_level(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    exp_cost: i64,
    table: &[i64],
    limit: usize,
    init_lv: i32,
) {
    ctx.sess.world.mobs[conn].mob.exp -= exp_cost;
    let exp = ctx.sess.world.mobs[conn].mob.exp;
    let mut new_lv = init_lv;
    for i in 0..limit {
        if exp >= table[i] && exp <= table[i + 1] {
            new_lv = i as i32;
        }
    }
    ctx.sess.world.mobs[conn].mob.base_score.level = new_lv as i16;
    let use_soa = ctx.sess.world.use_soa;
    let w = &mut *ctx.sess.world;
    let chk = check_get_level(&mut w.mobs[conn], conn, w.users, &[], w.item_list, use_soa);
    if chk == 4 {
        sink.on_set_circlet_sub_god(conn);
    }
    let m = &mut ctx.sess.world.mobs[conn];
    get_bonus_score_point(&mut m.mob, &m.extra);
    recompute_use_score(ctx, conn);
    ctx.sess.world.with_dispatch(|w| {
        send_etc(w, sink, conn);
        send_score(w, sink, conn);
        send_emotion(w, sink, conn, 14, 3);
    });
}

/// Handles `Vol == 187` (Cristais `4106..=4109`) for Arch `>= 355`.
pub fn handle_cristais_187(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    item_idx: i16,
    amount: i32,
) -> bool {
    if ctx.sess.world.mobs[conn].extra.class_master != CLASS_MASTER_ARCH {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    if ctx.sess.world.mobs[conn].mob.current_score.level < 355 {
        send_use_fmt(ctx, sink, conn, DN_LEVEL_LIMIT, &[LangArg::Int(356)]);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let quest = i32::from(item_idx) - 4106 + 1;
    let cur_cristal = i32::from(ctx.sess.world.mobs[conn].extra.arch_quests[4]);
    if cur_cristal >= quest {
        send_use_lang(ctx, sink, conn, NN_YOUVE_DONE_IT_ALREADY);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    if cur_cristal != quest - 1 {
        send_use_lang(ctx, sink, conn, NN_NEED_BEFORE_QUEST);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    {
        let m = &mut ctx.sess.world.mobs[conn];
        m.extra.arch_quests[4] = quest as i8;
        match quest {
            1 => m.mob.base_score.max_mp += 80,
            2 => m.mob.base_score.ac += 30,
            3 => m.mob.base_score.max_hp += 80,
            _ => {
                m.mob.base_score.max_hp += 60;
                m.mob.base_score.max_mp += 60;
                m.mob.base_score.ac += 20;
            }
        }
    }
    recompute_crystal_or_reset_level(ctx, sink, conn, 100_000_000, &NEXT_LEVEL, MAX_LEVEL as usize, 0);

    let mut nbuf = [0u8; 64];
    let nlen = ctx.sess.world.item_list.get(i32::from(item_idx)).map_or(0, |e| {
        let b = cstr_bytes(&e.name);
        let n = b.len().min(nbuf.len());
        nbuf[..n].copy_from_slice(&b[..n]);
        n
    });
    send_use_fmt(ctx, sink, conn, DN_PLAY_QUEST, &[LangArg::Str(&nbuf[..nlen])]);

    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"useitem,archcristal complete etapa:");
    push_i(lb, &mut lp, quest);
    emit_item_log_player(ctx, sink, conn, lp);
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    true
}

#[inline]
fn next_fury_roll(ctx: &mut UseItemContext<'_, '_, '_>) -> i32 {
    let mut r = i32::from(ctx.sess.world.rng.next_u16()) % 115;
    if r > 100 {
        r -= 15;
    }
    r
}

/// Handles `item.index == 3020` (Pedra da Fúria): Cythera Arcana, Reset Celestial, and Lv90 quest.
pub fn handle_pedra_furia_3020(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    amount: i32,
) -> bool {
    let cm = ctx.sess.world.mobs[conn].extra.class_master;
    let lv = ctx.sess.world.mobs[conn].mob.current_score.level;
    if is_any_celestial(cm) && lv >= 199 {
        if ctx.sess.world.mobs[conn].extra.fame < 500 {
            send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
            return true;
        }
        if ctx.sess.world.mobs[conn].extra.circle == 0 {
            if let Some(mut slots) = find_fury_stone_slots(&ctx.sess.world.mobs[conn].mob.carry) {
                slots.sort_unstable();
                for &s in &slots {
                    ctx.sess.world.mobs[conn].mob.carry[s] = Item::empty();
                    send_use_item_at(ctx, sink, conn, ITEM_PLACE_CARRY, s as i32);
                }
                ctx.sess.world.mobs[conn].extra.fame -= 500;
                if next_fury_roll(ctx) < 30 {
                    let eq1 = &mut ctx.sess.world.mobs[conn].mob.equip[1];
                    if eq1.index == 0 {
                        *eq1 = Item::empty();
                    }
                    eq1.index = 3507;
                    send_use_item_at(ctx, sink, conn, ITEM_PLACE_EQUIP, 1);
                    send_use_fmt(ctx, sink, conn, DN_PLAY_QUEST, &[LangArg::Str(b"Cythera Arcana")]);
                    ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, 14, 3));
                    ctx.sess.world.mobs[conn].extra.circle = 1;
                    let mut lp = 0usize;
                    push_b(&mut *ctx.log_buf, &mut lp, b"useitem,furystone quest arcan complete.");
                    emit_item_log_player(ctx, sink, conn, lp);
                } else {
                    send_use_lang(ctx, sink, conn, NN_FAILURE);
                    let mut lp = 0usize;
                    push_b(&mut *ctx.log_buf, &mut lp, b"useitem,furystone quest arcan fail.");
                    emit_item_log_player(ctx, sink, conn, lp);
                }
                consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
                return true;
            }
            send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
            return true;
        } else if ctx.sess.world.mobs[conn].extra.celestial_quests[7] < 3 {
            ctx.sess.world.mobs[conn].extra.celestial_quests[7] += 1;
            ctx.sess.world.mobs[conn].extra.fame -= 500;
            let init_lv = i32::from(lv);
            recompute_crystal_or_reset_level(
                ctx,
                sink,
                conn,
                20_000_000,
                &NEXT_LEVEL_CELESTIAL,
                MAX_CLEVEL as usize,
                init_lv,
            );
            send_use_fmt(ctx, sink, conn, DN_PLAY_QUEST, &[LangArg::Str(b"Reset Celestial")]);
            let rst = i32::from(ctx.sess.world.mobs[conn].extra.celestial_quests[7]);
            let mut lp = 0usize;
            let lb = &mut *ctx.log_buf;
            push_b(lb, &mut lp, b"useitem,furystone quest reset ");
            push_i(lb, &mut lp, rst);
            emit_item_log_player(ctx, sink, conn, lp);
            consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
            return true;
        }
    }

    if cm != CLASS_MASTER_CELESTIAL {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    if lv < 89 {
        send_use_lang(ctx, sink, conn, NN_LEVEL_LIMIT2);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    if ctx.sess.world.mobs[conn].extra.celestial_quests[1] == 1 {
        send_use_lang(ctx, sink, conn, NN_YOUVE_DONE_IT_ALREADY);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    if ctx.sess.world.mobs[conn].extra.fame < 500 {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let roll = next_fury_roll(ctx);
    ctx.sess.world.mobs[conn].extra.fame -= 500;
    if roll < 60 {
        ctx.sess.world.mobs[conn].extra.celestial_quests[1] = 1;
        ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, 14, 3));
        send_use_fmt(ctx, sink, conn, DN_PLAY_QUEST, &[LangArg::Str(b"Lv90")]);
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        let prize = Item::new(3502, [ItemEffect::default(); 3]);
        sink.on_put_item(conn, &prize, true);
        let mut lp = 0usize;
        push_b(&mut *ctx.log_buf, &mut lp, b"useitem,furystone quest90 sucess");
        emit_item_log_player(ctx, sink, conn, lp);
    } else {
        send_use_lang(ctx, sink, conn, NN_FAILURE);
        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        let mut lp = 0usize;
        push_b(&mut *ctx.log_buf, &mut lp, b"useitem,furystone quest90 fail");
        emit_item_log_player(ctx, sink, conn, lp);
    }
    true
}

/// Handles `4046/646` (Remédio da Coragem) and `Vol == 230 && (647/3378)` (Elixir da Coragem).
#[allow(clippy::too_many_arguments)]
pub fn handle_courage_buff(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    amount: i32,
    value: u16,
    time: u32,
    log_msg: &[u8],
) -> bool {
    let slot = if let Some(soa) = ctx.use_soa.as_deref() {
        soa.find_empty_affect(conn, 30)
    } else {
        let mut hit = None;
        let mut empty = None;
        for (i, a) in ctx.sess.world.mobs[conn].affect[..MAX_AFFECT].iter().enumerate() {
            if a.kind == 30 {
                hit = Some(i as i32);
                break;
            }
            if a.kind == 0 && empty.is_none() {
                empty = Some(i as i32);
            }
        }
        hit.or(empty).unwrap_or(-1)
    };
    if slot == -1 {
        send_use_lang(ctx, sink, conn, NN_CANT_EAT_MORE);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let su = slot as usize;
    let cur = &mut ctx.sess.world.mobs[conn].affect[su];
    if cur.kind == 30 && cur.value != value {
        send_use_lang(ctx, sink, conn, NN_CANT_EAT_MORE);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    cur.kind = 30;
    cur.level = 1;
    cur.value = value;
    cur.time = time.min(324_000);
    if let Some(soa) = ctx.use_soa.as_deref_mut() {
        soa.update_affect(conn, su, 30);
    }
    recompute_use_score(ctx, conn);
    ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    let mut lp = 0usize;
    push_b(&mut *ctx.log_buf, &mut lp, log_msg);
    emit_item_log_player(ctx, sink, conn, lp);
    true
}

/// Dispatches `UseItem_QuestsAndDungeons` in canonical C++ priority order (`UseItem_Quests.cpp`).
pub fn handle_use_item_quests_and_dungeons(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    vol: i32,
    amount: i32,
) -> bool {
    let Some(item) = get_item_pointer(
        ctx.sess.world.mobs,
        ctx.sess.world.users,
        conn,
        pkt.sour_type,
        pkt.sour_pos,
    ) else {
        return false;
    };
    let idx = item.index;
    match vol {
        191 => handle_quest_items_191(ctx, sink, conn, pkt, idx),
        194 => handle_molar_gargula_194(ctx, sink, conn, pkt, amount),
        173..=175 => handle_pesadelo(ctx, sink, conn, pkt, vol, idx, amount),
        20 => handle_carta_duelo_20(ctx, sink, conn, pkt, idx, amount),
        195 => handle_hunting_scroll_195(ctx, sink, conn, pkt, idx, amount),
        211 => handle_pedra_ideal_211(ctx, sink, conn, pkt, amount),
        _ if idx == 4148 => handle_pedra_misteriosa_4148(ctx, sink, conn, pkt, amount),
        212 => handle_escritura_pesadelo_212(ctx, sink, conn, pkt, amount),
        _ if idx == 4146 => handle_selo_guerreiro_4146(ctx, sink, conn, pkt, amount),
        187 => handle_cristais_187(ctx, sink, conn, pkt, idx, amount),
        _ if idx == 3020 => handle_pedra_furia_3020(ctx, sink, conn, pkt, amount),
        _ if idx == 4046 || idx == 646 => handle_courage_buff(
            ctx,
            sink,
            conn,
            pkt,
            amount,
            500,
            100,
            b"useitem,remedio_da_coragem dam:500",
        ),
        230 if idx == 647 || idx == 3378 => handle_courage_buff(
            ctx,
            sink,
            conn,
            pkt,
            amount,
            2000,
            if idx != 3378 {
                AFFECT_1H as u32
            } else {
                (AFFECT_1D * 30) as u32
            },
            b"useitem,elixir_da_coragem dam:2000",
        ),
        _ => false,
    }
}
