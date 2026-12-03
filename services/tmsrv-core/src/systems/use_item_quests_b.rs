//! Slice 24 Pedra Ideal (`Vol 211`), Pedra Misteriosa (`4148`), Escritura (`Vol 212`), Selo (`4146`).

use dbsrv_core::protocol::types::{Affect, Item, ItemEffect};

use crate::dispatch::unicast::{send_client_signal_parm2, send_emotion, send_etc, send_score};
use crate::loaders::language::LangArg;
use crate::packets::use_item_wire::{
    DD_NIGHTMARE_TIME, MsgUseItemWire, NN_CANT_WITH_ARMOR, NN_MY_KING_BLESS1, NN_ONLY_VILLAGE, encode_set_short_skill,
};
use crate::scores::bonus_points::{get_bonus_score_point, get_bonus_skill_point, get_hp_mp};
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::use_item_state::{
    UseItemContext, UseItemSink, consume_source_item, emit_item_log_player, recompute_use_score, send_use_fmt,
    send_use_item_at, send_use_lang,
};
use crate::tables::db_message_tables::MSG_SEND_ARCH_EFFECT_OPCODE;
use crate::tables::item_tables::{
    BASE_SIDCHM, CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_MORTAL,
    CLASS_MASTER_SCELESTIAL,
};
use crate::tables::{ESCENE_FIELD, ITEM_PLACE_EQUIP, MAX_AFFECT};
use crate::world::get_village;

#[inline]
fn reset_base_sidchm(bs: &mut dbsrv_core::protocol::types::Score, cls: usize, hp_mp_cls: usize) {
    bs.level = 0;
    bs.str_stat = BASE_SIDCHM[cls][0] as i16;
    bs.int_stat = BASE_SIDCHM[cls][1] as i16;
    bs.dex_stat = BASE_SIDCHM[cls][2] as i16;
    bs.con_stat = BASE_SIDCHM[cls][3] as i16;
    bs.special = [0; 4];
    bs.ac = 230;
    bs.damage = 0;
    bs.hp = BASE_SIDCHM[hp_mp_cls][4];
    bs.max_hp = BASE_SIDCHM[hp_mp_cls][4];
    bs.mp = BASE_SIDCHM[hp_mp_cls][5];
    bs.max_mp = BASE_SIDCHM[hp_mp_cls][5];
}

/// Handles `Vol == 211` (Pedra Ideal): Celestial->Sub-Celestial creation or Arch->Celestial promotion.
pub fn handle_pedra_ideal_211(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    amount: i32,
) -> bool {
    let m = &ctx.sess.world.mobs[conn];
    let cm = m.extra.class_master;
    if cm != CLASS_MASTER_ARCH && cm != CLASS_MASTER_CELESTIAL {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    if cm == CLASS_MASTER_ARCH && m.mob.current_score.level < 355 {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    if cm == CLASS_MASTER_ARCH && (m.mob.equip[1].index != 0 || m.extra.arch_quests[1] < 99) {
        if m.mob.equip[1].index != 0 {
            send_use_lang(ctx, sink, conn, NN_CANT_WITH_ARMOR);
        }
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    if cm == CLASS_MASTER_CELESTIAL && !(1760..=1763).contains(&m.mob.equip[11].index) {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    if cm == CLASS_MASTER_CELESTIAL && m.mob.current_score.level < 120 {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }

    if cm == CLASS_MASTER_CELESTIAL {
        let eq11 = (ctx.sess.world.mobs[conn].mob.equip[11].index - 1760) as usize;
        let cls = usize::from(ctx.sess.world.mobs[conn].mob.class);
        let mob = &mut ctx.sess.world.mobs[conn];
        mob.extra.class_master = CLASS_MASTER_CELESTIAL_CS;
        mob.extra.save_celestial[1].class = eq11 as i32;
        mob.extra.save_celestial[1].base_score = mob.mob.base_score;
        mob.extra.save_celestial[1].learned_skill = mob.mob.learned_skill[0];
        reset_base_sidchm(&mut mob.extra.save_celestial[1].base_score, cls, eq11);
        mob.extra.save_celestial[1].special_bonus = 855;
        mob.extra.save_celestial[1].learned_skill &= 0xFF00_0000;
        mob.extra.save_celestial[1].exp = 0;
        mob.extra.save_celestial[1].soul = mob.extra.soul;
        mob.mob.equip[11] = Item::empty();
        send_use_item_at(ctx, sink, conn, ITEM_PLACE_EQUIP, 11);

        consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
        let mut lp = 0usize;
        let lb = &mut *ctx.log_buf;
        push_b(lb, &mut lp, b"useitem,ideal stone used to make god2");
        emit_item_log_player(ctx, sink, conn, lp);
        send_use_lang(ctx, sink, conn, NN_MY_KING_BLESS1);
        return true;
    }

    let lv = ctx.sess.world.mobs[conn].mob.current_score.level;
    let ptlevel: i16 = if lv < 370 {
        1
    } else if lv < 380 {
        2
    } else if lv < 398 {
        3
    } else if lv == 398 {
        4
    } else {
        5
    };
    let cls = usize::from(ctx.sess.world.mobs[conn].mob.class);
    let mob = &mut ctx.sess.world.mobs[conn];
    mob.mob.equip[1] = Item::empty();
    if lv < 380 {
        mob.mob.equip[1].index = 3500;
    } else if lv < 399 {
        mob.mob.equip[1].index = 3501;
    } else if lv < 400 {
        mob.mob.equip[1].index = 3502;
    }
    mob.extra.celestial_levels[0] = ptlevel;
    mob.extra.class_master = CLASS_MASTER_CELESTIAL;
    reset_base_sidchm(&mut mob.mob.base_score, cls, cls);
    mob.mob.special_bonus = 855;
    mob.mob.learned_skill[0] = 1_073_741_824;
    mob.mob.exp = 0;
    mob.mob.equip[15] = Item::new(
        match mob.mob.clan {
            7 => 3197,
            8 => 3198,
            _ => 3199,
        },
        [ItemEffect::default(); 3],
    );
    let eq0_idx = mob.mob.equip[0].index as u8;
    mob.mob.equip[0].effects[1] = ItemEffect { effect: 98, value: 3 };
    mob.mob.equip[0].effects[2] = ItemEffect {
        effect: 106,
        value: eq0_idx,
    };
    send_use_lang(ctx, sink, conn, NN_MY_KING_BLESS1);

    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    let arch_lv = i32::from(ctx.sess.world.mobs[conn].extra.celestial_levels[0]);
    let cristal = i32::from(ctx.sess.world.mobs[conn].extra.arch_quests[4]);
    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"useitem,ideal stone used to make god ");
    push_i(lb, &mut lp, arch_lv);
    push_b(lb, &mut lp, b" ");
    push_i(lb, &mut lp, cristal);
    emit_item_log_player(ctx, sink, conn, lp);

    sink.on_char_logout(conn);
    let slot = ctx.sess.session.ext[conn].slot;
    ctx.sess.world.with_dispatch(|w| {
        send_client_signal_parm2(w, sink, conn, ESCENE_FIELD, MSG_SEND_ARCH_EFFECT_OPCODE, slot, 0);
    });
    true
}

/// Handles `item.index == 4148` (Pedra Misteriosa): Celestial <-> Sub-Celestial swap + SoA affect filter.
pub fn handle_pedra_misteriosa_4148(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    amount: i32,
) -> bool {
    let cm = ctx.sess.world.mobs[conn].extra.class_master;
    if cm != CLASS_MASTER_CELESTIAL_CS && cm != CLASS_MASTER_SCELESTIAL {
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    let village = get_village(ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    if !(0..5).contains(&village) {
        send_use_lang(ctx, sink, conn, NN_ONLY_VILLAGE);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }

    let (cl, ncl) = if cm == CLASS_MASTER_CELESTIAL_CS {
        (0usize, 1usize)
    } else {
        (1usize, 0usize)
    };
    {
        let m = &mut ctx.sess.world.mobs[conn];
        let ext = &mut ctx.sess.session.ext[conn];
        if cm == CLASS_MASTER_CELESTIAL_CS {
            m.extra.class_master = CLASS_MASTER_SCELESTIAL;
            m.extra.celestial_levels[1] = m.mob.base_score.level;
        } else {
            m.extra.class_master = CLASS_MASTER_CELESTIAL_CS;
            m.extra.celestial_levels[2] = m.mob.base_score.level;
        }
        let cur_c = &mut m.extra.save_celestial[cl];
        cur_c.base_score = m.mob.base_score;
        cur_c.class = i32::from(m.mob.class);
        cur_c.exp = m.mob.exp;
        cur_c.learned_skill = m.mob.learned_skill[0];
        cur_c.score_bonus = m.mob.score_bonus;
        cur_c.skill_bonus = m.mob.skill_bonus;
        cur_c.special_bonus = m.mob.special_bonus;
        cur_c.sp_x = m.mob.home_town_x;
        cur_c.sp_y = m.mob.home_town_y;
        cur_c.soul = m.extra.soul;
        cur_c.skill_bar1 = m.mob.short_skill;
        cur_c.skill_bar2 = ext.short_skill;

        let nxt = m.extra.save_celestial[ncl];
        m.mob.base_score = nxt.base_score;
        m.mob.class = nxt.class as u8;
        m.mob.exp = nxt.exp;
        m.mob.learned_skill[0] = nxt.learned_skill;
        m.mob.score_bonus = nxt.score_bonus;
        m.mob.skill_bonus = nxt.skill_bonus;
        m.mob.special_bonus = nxt.special_bonus;
        m.mob.home_town_x = nxt.sp_x;
        m.mob.home_town_y = nxt.sp_y;
        m.extra.soul = nxt.soul;
        m.mob.short_skill = nxt.skill_bar1;
        ext.short_skill = nxt.skill_bar2;

        if let Some(soa) = ctx.use_soa.as_deref_mut() {
            soa.clear_non_mystery_affects(conn, &mut m.affect);
        } else {
            for a in &mut m.affect[..MAX_AFFECT] {
                if !matches!(a.kind, 4 | 8 | 29 | 30 | 34 | 35 | 39) {
                    *a = Affect::default();
                }
            }
        }
        m.mob.equip[0].index = m.extra.mortal_face + 5 + i16::from(m.mob.class);
    }

    send_use_item_at(ctx, sink, conn, ITEM_PLACE_EQUIP, 0);
    let ss_pkt = {
        let nxt = &ctx.sess.world.mobs[conn].extra.save_celestial[ncl];
        encode_set_short_skill(&nxt.skill_bar1, &nxt.skill_bar2, ctx.sess.world.state.current_time)
    };
    sink.send_message(conn, &ss_pkt, false);

    {
        let spells = ctx.sess.spells;
        let m = &mut ctx.sess.world.mobs[conn];
        get_bonus_skill_point(&mut m.mob, &m.extra, spells);
        get_bonus_score_point(&mut m.mob, &m.extra);
        get_hp_mp(&mut m.mob, &m.extra);
    }
    recompute_use_score(ctx, conn);
    ctx.sess.world.with_dispatch(|w| {
        send_score(w, sink, conn);
        send_etc(w, sink, conn);
    });

    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"useitem,mistery stone change god2god");
    emit_item_log_player(ctx, sink, conn, lp);
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    true
}

/// Handles `Vol == 212` (Escritura do Pesadelo): 72,000s cooldown check and `NT += 13`.
pub fn handle_escritura_pesadelo_212(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    amount: i32,
) -> bool {
    let mtime = ctx.sess.world.state.now_secs;
    let last_nt = ctx.sess.world.mobs[conn].extra.last_nt;
    if mtime < last_nt + 72_000 {
        let rem = 72_000 - (mtime - last_nt);
        let rtime = rem / 60 / 60;
        let rmin = rem / 60 - rtime * 60;
        send_use_fmt(
            ctx,
            sink,
            conn,
            DD_NIGHTMARE_TIME,
            &[LangArg::Int(rtime as i32), LangArg::Int(rmin as i32)],
        );
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return true;
    }
    ctx.sess.world.mobs[conn].extra.last_nt = mtime;
    ctx.sess.world.mobs[conn].extra.nt += 13;

    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"useitem,nightmare entrance ticket ");
    push_i(lb, &mut lp, ctx.sess.world.mobs[conn].extra.nt);
    emit_item_log_player(ctx, sink, conn, lp);
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    true
}

/// Handles `item.index == 4146` (Selo do Guerreiro): `Fame += 10` + Mortal cape upgrade.
pub fn handle_selo_guerreiro_4146(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    pkt: &MsgUseItemWire,
    amount: i32,
) -> bool {
    ctx.sess.session.ext[conn].use_item_time = ctx.cfg.current_tick_ms as i32;
    let m = &mut ctx.sess.world.mobs[conn];
    if m.extra.fame >= 2_000_000_000 {
        m.extra.fame = 2_000_000_000;
    }
    m.extra.fame += 10;
    ctx.sess.world.with_dispatch(|w| send_emotion(w, sink, conn, 14, 3));

    let m = &mut ctx.sess.world.mobs[conn];
    let eq15 = m.mob.equip[15].index;
    if m.extra.class_master == CLASS_MASTER_MORTAL && m.mob.current_score.level >= 354 && !(3191..=3196).contains(&eq15)
    {
        m.mob.equip[15] = Item::new(
            match m.mob.clan {
                7 => 3191,
                8 => 3192,
                _ => 3193,
            },
            [ItemEffect::default(); 3],
        );
        send_use_item_at(ctx, sink, conn, ITEM_PLACE_EQUIP, 15);
    }

    let mut lp = 0usize;
    let lb = &mut *ctx.log_buf;
    push_b(lb, &mut lp, b"useitem,sealofwarrior ");
    push_i(lb, &mut lp, ctx.sess.world.mobs[conn].extra.fame);
    emit_item_log_player(ctx, sink, conn, lp);
    consume_source_item(ctx, conn, pkt.sour_type, pkt.sour_pos, amount);
    true
}
