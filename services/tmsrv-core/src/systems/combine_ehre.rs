//! Safe Rust port of `_MSG_CombineItemEhre` (`_MSG_CombineItemEhre.cpp`, 8 recipes).

use dbsrv_core::protocol::types::Item;

use crate::combine::match_combine_ehre;
use crate::dispatch::unicast::{send_emotion, send_etc, send_item, send_score};
use crate::entities::progression::{check_get_level, compute_mob_current_score};
use crate::items::ability::get_item_ability_nosanc;
use crate::items::sanc::{get_item_sanc, set_item_sanc};
use crate::scores::bonus_points::get_bonus_score_point;
use crate::systems::combine_soa::CombineSoA;
use crate::systems::combine_state::{
    CombineContext, CombineHandlerSink, NN_COMBINE_FAILED, NN_PROCESSING_COMPLETE, NN_WRONG_COMBINATION,
    consume_combine_slots, emit_combine_log, log_combine_inputs, log_combine_success_item, roll_combine_115,
    send_carry_slot, send_combine_complete, send_combine_lang, send_combine_lang_ratio, set_carry_only,
    validate_combine_inputs, write_carry_and_send,
};
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::MAX_CLEVEL;
use crate::tables::effects::{EF_AC, EF_CRITICAL2, EF_HP, EF_HPADD2, EF_MPADD2};
use crate::tables::item_tables::{
    CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL, SOUL_C, SOUL_CD, SOUL_D, SOUL_DC, SOUL_F, SOUL_FC,
    SOUL_FD, SOUL_I, SOUL_IC, SOUL_ID,
};
use crate::tables::world_tables::NEXT_LEVEL_CELESTIAL;

fn apply_subgod_circlet(ctx: &mut CombineContext<'_, '_, '_>, sink: &mut dyn CombineHandlerSink, conn: usize) {
    if ctx.sess.world.mobs[conn].extra.class_master != CLASS_MASTER_SCELESTIAL {
        return;
    }
    const TIERS: [(i16, usize, u8, u8); 4] = [(120, 2, 30, 40), (150, 3, 35, 50), (180, 4, 45, 60), (199, 5, 50, 70)];
    let level = ctx.sess.world.mobs[conn].mob.base_score.level;
    for &(req_lv, q_idx, ac_val, hp_val) in &TIERS {
        if level == req_lv && ctx.sess.world.mobs[conn].extra.celestial_quests[q_idx] == 0 {
            ctx.sess.world.mobs[conn].extra.celestial_quests[q_idx] = 1;
            if ctx.sess.world.mobs[conn].mob.equip[1].index != 0 {
                let eq1 = &mut ctx.sess.world.mobs[conn].mob.equip[1];
                eq1.effects[1].effect = EF_AC;
                eq1.effects[1].value = ac_val;
                eq1.effects[2].effect = EF_HP;
                eq1.effects[2].value = hp_val;
                let copy = *eq1;
                ctx.sess.world.with_dispatch(|w| send_item(w, sink, conn, 0, 1, &copy));
            }
        }
    }
}

#[inline]
fn apply_ehre_jewel(out: &mut Item, stone_idx: i16) {
    let (eff, step, cap, clamped) = match stone_idx {
        661 => (70u8, 2u8, 100u8, 20u8),
        662 => (69u8, 2u8, 20u8, 20u8),
        663 => (71u8, 10u8, 100u8, 100u8),
        _ => return,
    };
    for eff_slot in &mut out.effects[1..=2] {
        if eff_slot.effect == eff {
            let v = eff_slot.value.saturating_add(step);
            eff_slot.value = if v >= cap { clamped } else { v };
            return;
        }
    }
    for eff_slot in &mut out.effects[1..=2] {
        if eff_slot.effect == 0 {
            eff_slot.effect = eff;
            eff_slot.value = step;
            return;
        }
    }
}

#[inline]
fn resolve_ehre_soul(i0: i16, i1: i16, i2: i16) -> Option<i8> {
    Some(match (i0, i1, i2) {
        (2441, 2441, 2441) => SOUL_FC,
        (2442, 2442, 2442) => SOUL_IC,
        (2443, 2443, 2443) => SOUL_DC,
        (2444, 2444, 2444) => SOUL_FD,
        (2441, 2442, 2443) => SOUL_ID,
        (2441, 2443, 2444) => SOUL_CD,
        (2442, 2443, 2444) => SOUL_F,
        (2442, 2441, 2443) => SOUL_I,
        (2443, 2442, 2444) => SOUL_C,
        (2444, 2441, 2443) => SOUL_D,
        _ => return None,
    })
}

fn find_celestial_level_scalar(exp: i64) -> i32 {
    let mut lv = 0i32;
    for i in 0..MAX_CLEVEL as usize {
        if exp >= NEXT_LEVEL_CELESTIAL[i] && exp <= NEXT_LEVEL_CELESTIAL[i + 1] {
            lv = i as i32;
        }
    }
    lv
}

/// Executes `_MSG_CombineItemEhre` (`_MSG_CombineItemEhre.cpp`).
pub fn exec_msg_combine_ehre(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    let Some(pkt) = validate_combine_inputs(ctx, sink, conn, raw, b"err,msg_CombineEhre - item remove or changed.")
    else {
        return;
    };
    let combine = match_combine_ehre(&pkt.items);
    let reject = |ctx: &mut CombineContext<'_, '_, '_>, sink: &mut dyn CombineHandlerSink| {
        send_combine_lang(ctx, sink, conn, NN_WRONG_COMBINATION);
        send_combine_complete(ctx, sink, conn, 0);
    };
    if combine == 0 {
        reject(ctx, sink);
        return;
    }

    let mob = &ctx.sess.world.mobs[conn];
    if combine == 5
        && (mob.mob.exp < 5_000_000
            || mob.extra.class_master == CLASS_MASTER_MORTAL
            || mob.extra.class_master == CLASS_MASTER_ARCH
            || mob.mob.current_score.level < 39)
    {
        reject(ctx, sink);
        return;
    }
    if (combine == 6 || combine == 7) && mob.mob.coin < 1_000_000 {
        reject(ctx, sink);
        return;
    }
    if combine == 3 || combine == 4 {
        let list = ctx.sess.world.item_list;
        let hp = get_item_ability_nosanc(&pkt.items[2], EF_HPADD2, list);
        let mp = get_item_ability_nosanc(&pkt.items[2], EF_MPADD2, list);
        let crit = get_item_ability_nosanc(&pkt.items[2], EF_CRITICAL2, list);
        if hp >= 20
            || mp >= 20
            || crit >= 100
            || (hp >= 10 && mp >= 10)
            || (hp >= 10 && crit >= 50)
            || (mp >= 10 && crit >= 50)
        {
            reject(ctx, sink);
            return;
        }
    }

    consume_combine_slots(ctx, sink, conn, &pkt, 0, false, false);
    let _ = log_combine_inputs(ctx, sink, conn, &pkt, b"*** Item combine ehre. ***");
    let rnd = roll_combine_115(ctx);
    let mut rate = ctx.state.cfg.comp_rates.ehre_rate[combine as usize];
    let ipos = if (1..=5).contains(&combine) {
        i32::from(pkt.inven_pos[2])
    } else if combine == 6 || combine == 7 {
        i32::from(pkt.inven_pos[0])
    } else {
        -1
    };

    if (combine == 6 || combine == 7) && ctx.sess.world.mobs[conn].mob.coin >= 1_000_000 {
        ctx.sess.world.mobs[conn].mob.coin -= 1_000_000;
        ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
    }

    if combine == 5 && ctx.sess.world.mobs[conn].mob.exp >= 5_000_000 {
        ctx.sess.world.mobs[conn].mob.exp -= 5_000_000;
        let clv = i32::from(ctx.sess.world.mobs[conn].mob.current_score.level);
        if clv < 150 {
            rate = 30;
        } else if clv < 160 {
            rate = 35;
        } else if clv < 170 {
            rate = 40;
        } else if clv < 180 {
            rate = 50;
        } else if clv < 190 {
            rate = 70;
        } else if clv <= MAX_CLEVEL {
            rate = 100;
        }
        let exp = ctx.sess.world.mobs[conn].mob.exp;
        let use_soa = ctx.sess.world.use_soa;
        let newlevel = if use_soa && ctx.combine_soa.is_some() {
            CombineSoA::find_celestial_level_fast(exp)
        } else {
            find_celestial_level_scalar(exp)
        };
        ctx.sess.world.mobs[conn].mob.base_score.level = newlevel as i16;
        let check = {
            let w = &mut *ctx.sess.world;
            check_get_level(&mut w.mobs[conn], conn, w.users, &[], w.item_list, use_soa)
        };
        if check == 4 {
            apply_subgod_circlet(ctx, sink, conn);
        }
        {
            let m = &mut ctx.sess.world.mobs[conn];
            let extra = m.extra;
            let _ = get_bonus_score_point(&mut m.mob, &extra);
            let w = &mut *ctx.sess.world;
            compute_mob_current_score(&mut w.mobs[conn], conn, w.users, &[], w.item_list, use_soa);
        }
        ctx.sess.world.with_dispatch(|w| {
            send_etc(w, sink, conn);
            send_score(w, sink, conn);
            send_emotion(w, sink, conn, 14, 3);
        });
    }

    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;

    if rnd <= rate || ctx.state.cfg.local_server {
        if combine == 8 {
            if let Some(soul) = resolve_ehre_soul(pkt.items[0].index, pkt.items[1].index, pkt.items[2].index) {
                ctx.sess.world.mobs[conn].extra.soul = soul;
            }
            send_combine_lang(ctx, sink, conn, NN_PROCESSING_COMPLETE);
            send_combine_complete(ctx, sink, conn, 1);
            let mut p = 0usize;
            push_b(&mut *ctx.state.msg_buf, &mut p, cstr_bytes(&acc));
            push_b(&mut *ctx.state.msg_buf, &mut p, b" soul:");
            push_i(
                &mut *ctx.state.msg_buf,
                &mut p,
                i32::from(ctx.sess.world.mobs[conn].extra.soul),
            );
            emit_combine_log(&ctx.state.msg_buf[..p], b"*** Combine ehre sucess ***", ip, true, sink);
            return;
        }
        let pos = ipos as usize;
        let out = match combine {
            1 => {
                let mut it = Item {
                    index: 412,
                    ..Item::empty()
                };
                it.effects[0].effect = 61;
                it.effects[0].value = 10;
                it
            }
            2 => {
                let mut it = Item {
                    index: 4148,
                    ..Item::empty()
                };
                it.effects[0].effect = 61;
                it.effects[0].value = 10;
                it
            }
            3 | 4 => {
                let mut it = pkt.items[2];
                apply_ehre_jewel(&mut it, pkt.items[0].index);
                apply_ehre_jewel(&mut it, pkt.items[1].index);
                let _ = set_item_sanc(&mut it, 7, 0);
                it
            }
            5 => {
                let mut it = pkt.items[2];
                it.effects[0].effect = 43;
                let sanc = get_item_sanc(&it);
                let _ = set_item_sanc(&mut it, sanc + 1, 0);
                it
            }
            6 => {
                let mut it = pkt.items[0];
                it.effects[2].value = (11 + (pkt.items[1].index - 4190)) as u8;
                it
            }
            7 => {
                let mut it = pkt.items[0];
                it.effects[2].value = 0;
                it
            }
            _ => Item::empty(),
        };
        set_carry_only(ctx, conn, pos, out);
        send_combine_lang(ctx, sink, conn, NN_PROCESSING_COMPLETE);
        send_combine_complete(ctx, sink, conn, 1);
        log_combine_success_item(ctx, sink, conn, pos, b"*** Combine ehre sucess ***");
        send_carry_slot(ctx, sink, conn, pos);
    } else {
        if combine == 5 {
            let pos2 = i32::from(pkt.inven_pos[2]) as usize;
            write_carry_and_send(ctx, sink, conn, pos2, pkt.items[2]);
        }
        send_combine_lang_ratio(ctx, sink, conn, NN_COMBINE_FAILED, rnd, rate);
        send_combine_complete(ctx, sink, conn, 2);
        emit_combine_log(b"*** Combine ehre fail ***", cstr_bytes(&acc), ip, true, sink);
    }
}
