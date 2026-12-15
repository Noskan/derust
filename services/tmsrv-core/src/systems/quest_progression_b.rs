//! Progression NPCs part B: `TREINADORNEWBIE1..4`, `CAPAVERDE_*`, `MOLARGARGULA`, `QUEST_CAPAREAL`, `LIDER_APRENDIZ`.

use dbsrv_core::protocol::types::{Item, ItemEffect};
use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL};

use crate::dispatch::unicast::{send_carry, send_etc, send_item, send_score};
use crate::items::sanc::set_item_sanc;
use crate::loaders::language::LangArg;
use crate::systems::item_bonus::set_item_bonus;
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::world_event_state::cstr_bytes;
use crate::systems::world_quest_state::*;
use crate::tables::{ITEM_PLACE_EQUIP, MAX_CARRY, MAX_ITEMLIST};

#[inline]
fn log_sys_name_conn(ctx: &mut WorldQuestContext<'_, '_, '_>, sink: &mut dyn WorldQuestSink, tag: &[u8], conn: usize) {
    let mname = ctx.sess.world.mobs[conn].mob.mob_name;
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    push_b(lbuf, &mut lp, tag);
    push_b(lbuf, &mut lp, cstr_bytes(&mname));
    push_b(lbuf, &mut lp, b" conn:");
    push_i(lbuf, &mut lp, conn as i32);
    emit_wq_log(lbuf, lp, b"-system", 0, sink);
}

#[inline]
fn check_mortal_lvl(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    conn: usize,
    npc_index: usize,
    min_lvl: i16,
    max_lvl: i16,
) -> bool {
    if ctx.sess.world.mobs[conn].extra.class_master != CLASS_MASTER_MORTAL {
        send_wq_say_lang(ctx, sink, npc_index, NN_LEVEL_LIMIT2);
        return false;
    }
    let lvl = ctx.sess.world.mobs[conn].mob.current_score.level;
    if !(min_lvl..max_lvl).contains(&lvl) {
        send_wq_say_lang(ctx, sink, npc_index, NN_LEVEL_LIMIT);
        return false;
    }
    true
}

fn newbie_check(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    conn: usize,
    npc_index: usize,
    stage: i8,
    item_id: i16,
    msgs: (i32, i32, i32, i32),
) -> Option<usize> {
    let cm = ctx.sess.world.mobs[conn].extra.class_master;
    let lvl = i32::from(ctx.sess.world.mobs[conn].mob.current_score.level);
    if cm != CLASS_MASTER_MORTAL
        || lvl >= ctx.state.free_exp
        || ctx.sess.world.mobs[conn].extra.mortal_quests[0] != stage
    {
        send_wq_say_lang(ctx, sink, npc_index, msgs.0);
        return None;
    }
    let slot = find_carry_item(ctx, conn, item_id);
    if slot >= MAX_CARRY - 4 {
        send_wq_say_lang(ctx, sink, npc_index, msgs.1);
        return None;
    }
    let mname = ctx.sess.world.mobs[conn].mob.mob_name;
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    push_b(lbuf, &mut lp, b"etc,newbiequest");
    push_i(lbuf, &mut lp, i32::from(stage) + 1);
    push_b(lbuf, &mut lp, b" complete name:");
    push_b(lbuf, &mut lp, cstr_bytes(&mname));
    push_b(lbuf, &mut lp, b" conn:");
    push_i(lbuf, &mut lp, conn as i32);
    emit_wq_log(lbuf, lp, b"-system", 0, sink);

    ctx.sess.world.mobs[conn].extra.mortal_quests[0] = stage + 1;
    send_wq_say_lang(ctx, sink, npc_index, msgs.2);
    send_wq_lang(ctx, sink, conn, msgs.3);
    Some(slot)
}

fn finish_newbie_buffs(ctx: &mut WorldQuestContext<'_, '_, '_>, sink: &mut dyn WorldQuestSink, conn: usize) {
    apply_quest_affect(ctx, conn, 44, 200, 200);
    ctx.sess.world.with_dispatch(|w| {
        send_score(w, sink, conn);
        send_carry(w, sink, conn);
    });
}

fn handle_newbie_trainer(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    conn: usize,
    npc_index: usize,
    npc_mode: i32,
) {
    match npc_mode {
        NPC_TREINADORNEWBIE1 => {
            if newbie_check(
                ctx,
                sink,
                conn,
                npc_index,
                0,
                451,
                (
                    NN_NEWBIE_QUEST_ALREADY1,
                    NN_NEWBIE_QUEST_CHEERUP1,
                    NN_NEWBIE_QUEST_COMPLETE1,
                    NN_NEWBIE_QUEST_REWARD1,
                ),
            )
            .is_none()
            {
                return;
            }
            let pot = Item::new(
                682,
                [
                    ItemEffect { effect: 61, value: 20 },
                    ItemEffect::default(),
                    ItemEffect::default(),
                ],
            );
            put_wq_item(ctx, sink, conn, &pot);
            finish_newbie_buffs(ctx, sink, conn);
        }
        NPC_TREINADORNEWBIE2 => {
            if newbie_check(
                ctx,
                sink,
                conn,
                npc_index,
                1,
                452,
                (
                    NN_NEWBIE_QUEST_ALREADY2,
                    NN_NEWBIE_QUEST_CHEERUP2,
                    NN_NEWBIE_QUEST_COMPLETE2,
                    NN_NEWBIE_QUEST_REWARD2,
                ),
            )
            .is_none()
            {
                return;
            }
            let weapon_id = ctx.sess.world.mobs[conn].mob.equip[6].index;
            if weapon_id > 0 && (weapon_id as usize) < MAX_ITEMLIST {
                let req_lv = ctx
                    .sess
                    .world
                    .item_list
                    .get(i32::from(weapon_id))
                    .map_or(0, |it| it.req_lvl);
                if req_lv > 39 {
                    return;
                }
                let mut eq = ctx.sess.world.mobs[conn].mob.equip[6];
                eq.effects = [ItemEffect::default(); 3];
                set_item_bonus(
                    &mut eq,
                    i32::from(50 + req_lv),
                    1,
                    0,
                    ctx.sess.world.item_list,
                    ctx.sess.world.rng,
                    ctx.sess.world.use_soa,
                );
                ctx.sess.world.mobs[conn].mob.equip[6] = eq;
                ctx.sess
                    .world
                    .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_EQUIP, 6, &eq));
            }
            finish_newbie_buffs(ctx, sink, conn);
        }
        NPC_TREINADORNEWBIE3 => {
            if newbie_check(
                ctx,
                sink,
                conn,
                npc_index,
                2,
                453,
                (
                    NN_NEWBIE_QUEST_ALREADY3,
                    NN_NEWBIE_QUEST_CHEERUP3,
                    NN_NEWBIE_QUEST_COMPLETE3,
                    NN_NEWBIE_QUEST_REWARD3,
                ),
            )
            .is_none()
            {
                return;
            }
            // Preserves C++ quirk: reads Equip[6].sIndex inside loop j=1..8.
            for j in 1..8 {
                let item_id = ctx.sess.world.mobs[conn].mob.equip[6].index;
                if item_id > 0 && (item_id as usize) < MAX_ITEMLIST {
                    let req_lv = ctx
                        .sess
                        .world
                        .item_list
                        .get(i32::from(item_id))
                        .map_or(0, |it| it.req_lvl);
                    let mut eq = ctx.sess.world.mobs[conn].mob.equip[j];
                    eq.effects = [ItemEffect::default(); 3];
                    set_item_bonus(
                        &mut eq,
                        i32::from(50 + req_lv),
                        1,
                        0,
                        ctx.sess.world.item_list,
                        ctx.sess.world.rng,
                        ctx.sess.world.use_soa,
                    );
                    let _ = set_item_sanc(&mut eq, 3, 0);
                    ctx.sess.world.mobs[conn].mob.equip[j] = eq;
                    ctx.sess
                        .world
                        .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_EQUIP, j as i32, &eq));
                }
            }
            finish_newbie_buffs(ctx, sink, conn);
        }
        NPC_TREINADORNEWBIE4 => {
            let Some(slot) = newbie_check(
                ctx,
                sink,
                conn,
                npc_index,
                3,
                524,
                (
                    NN_NEWBIE_QUEST_ALREADY4,
                    NN_NEWBIE_QUEST_CHEERUP4,
                    NN_NEWBIE_QUEST_COMPLETE4,
                    NN_NEWBIE_QUEST_REWARD4,
                ),
            ) else {
                return;
            };
            ctx.sess.world.mobs[conn].mob.carry[slot] = Item::empty();
            sync_wq_carry_slot(ctx, conn, slot, 0);
            let reward = match ctx.sess.world.rng.next_u16() % 3 {
                0 => Item::new(
                    682,
                    [
                        ItemEffect { effect: 61, value: 20 },
                        ItemEffect::default(),
                        ItemEffect::default(),
                    ],
                ),
                1 => Item::new(481, [ItemEffect::default(); 3]),
                _ => Item::new(652, [ItemEffect::default(); 3]),
            };
            put_wq_item(ctx, sink, conn, &reward);
            finish_newbie_buffs(ctx, sink, conn);
        }
        _ => {}
    }
}

struct MortalTpSpec {
    min_lvl: i16,
    max_lvl: i16,
    base_xy: (i32, i32),
    log_prefix: &'static [u8],
    log_first: bool,
}

const TP_CAPAVERDE: MortalTpSpec = MortalTpSpec {
    min_lvl: 99,
    max_lvl: 150,
    base_xy: (2245, 1576),
    log_prefix: b"etc,quest_aprendiz1 npcteleport name:",
    log_first: false,
};
const TP_MOLAR: MortalTpSpec = MortalTpSpec {
    min_lvl: 199,
    max_lvl: 254,
    base_xy: (817, 4062),
    log_prefix: b"etc,quest_molar1 npcteleport name:",
    log_first: true,
};
const TP_CAPAREAL: MortalTpSpec = MortalTpSpec {
    min_lvl: 199,
    max_lvl: 254,
    base_xy: (1740, 1725),
    log_prefix: b"etc,questreal npcteleport name:",
    log_first: false,
};

fn mortal_teleport(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    conn: usize,
    npc_index: usize,
    spec: &MortalTpSpec,
) {
    if !check_mortal_lvl(ctx, sink, conn, npc_index, spec.min_lvl, spec.max_lvl) {
        return;
    }
    if spec.log_first {
        log_sys_name_conn(ctx, sink, spec.log_prefix, conn);
    }
    // x86_64 GCC evaluates C++ `DoTeleport(conn, x_rand, y_rand)` right-to-left (`dy` before `dx`).
    let dy = spec.base_xy.1 + i32::from(ctx.sess.world.rng.next_u16() % 5) - 3;
    let dx = spec.base_xy.0 + i32::from(ctx.sess.world.rng.next_u16() % 5) - 3;
    sink.on_do_teleport(conn, dx, dy);
    if !spec.log_first {
        log_sys_name_conn(ctx, sink, spec.log_prefix, conn);
    }
}

fn grant_aprendiz_cape(ctx: &mut WorldQuestContext<'_, '_, '_>, sink: &mut dyn WorldQuestSink, conn: usize) {
    let cape = Item::new(4006, [ItemEffect::default(); 3]);
    ctx.sess.world.mobs[conn].mob.equip[15] = cape;
    ctx.sess
        .world
        .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_EQUIP, 15, &cape));
    recompute_wq_score(ctx, conn);
    ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
    send_wq_emotion(ctx, sink, conn, 14, 3);
    send_wq_fmt_client(ctx, sink, conn, DN_PLAY_QUEST, &[LangArg::Str(b"Formatura Aprendiz")]);
}

fn handle_juli_teleport(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    conn: usize,
    npc_index: usize,
    to_gelo: bool,
) {
    const JULI_FEE: i32 = 1_000;
    if ctx.sess.world.mobs[conn].mob.coin < JULI_FEE {
        send_wq_say_lang(ctx, sink, npc_index, NN_NOT_ENOUGH_MONEY);
        return;
    }
    ctx.sess.world.mobs[conn].mob.coin -= JULI_FEE;
    ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
    let (dx, dy, tag) = if to_gelo {
        (3650, 3110, b"etc,juli_teleport to:gelo name:".as_slice())
    } else {
        (2480, 1716, b"etc,juli_teleport to:azran name:".as_slice())
    };
    sink.on_do_teleport(conn, dx, dy);
    log_sys_name_conn(ctx, sink, tag, conn);
}

/// Handles progression NPCs part B; returns `true` if `npc_mode` was handled.
#[inline(never)]
pub(crate) fn handle_quest_progression_b(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    conn: usize,
    npc_index: usize,
    _confirm: i32,
    npc_mode: i32,
) -> bool {
    match npc_mode {
        NPC_TREINADORNEWBIE1..=NPC_TREINADORNEWBIE4 => handle_newbie_trainer(ctx, sink, conn, npc_index, npc_mode),
        NPC_CAPAVERDE_TELEPORT => mortal_teleport(ctx, sink, conn, npc_index, &TP_CAPAVERDE),
        NPC_CAPAVERDE_TRADE => {
            if !check_mortal_lvl(ctx, sink, conn, npc_index, 99, 150) {
                return true;
            }
            if ctx.sess.world.mobs[conn].mob.equip[13].index != 4080 {
                let iname = ctx.sess.world.item_list.get(4080).map_or([0u8; 64], |it| it.name);
                send_wq_say_fmt(
                    ctx,
                    sink,
                    npc_index,
                    SN_WANTEQUIPITEM,
                    &[LangArg::Str(cstr_bytes(&iname))],
                );
                return true;
            }
            if ctx.sess.world.mobs[conn].mob.equip[15].index != 0 {
                send_wq_say_lang(ctx, sink, npc_index, NN_YOUVE_DONE_IT_ALREADY);
                return true;
            }
            log_sys_name_conn(ctx, sink, b"etc,quest_aprendiz2 complete name:", conn);
            ctx.sess.world.mobs[conn].mob.equip[13] = Item::empty();
            ctx.sess
                .world
                .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_EQUIP, 13, &Item::empty()));
            grant_aprendiz_cape(ctx, sink, conn);
        }
        NPC_MOLARGARGULA => mortal_teleport(ctx, sink, conn, npc_index, &TP_MOLAR),
        NPC_QUEST_CAPAREAL => mortal_teleport(ctx, sink, conn, npc_index, &TP_CAPAREAL),
        NPC_LIDER_APRENDIZ => {
            if ctx.sess.world.mobs[conn].extra.class_master != CLASS_MASTER_ARCH {
                send_wq_say_fmt(ctx, sink, npc_index, SN_NEEDCLASS, &[LangArg::Str(b"Arch")]);
                return true;
            }
            let blvl = ctx.sess.world.mobs[conn].mob.base_score.level;
            if !(99..=149).contains(&blvl) {
                send_wq_say_lang(ctx, sink, npc_index, NN_LEVEL_LIMIT2);
                return true;
            }
            if ctx.sess.world.mobs[conn].mob.equip[15].index != 0 {
                send_wq_say_lang(ctx, sink, npc_index, NN_YOUVE_DONE_IT_ALREADY);
                return true;
            }
            log_sys_name_conn(ctx, sink, b"etc,quest_aprendiz_arch complete name:", conn);
            grant_aprendiz_cape(ctx, sink, conn);
        }
        NPC_JULI_GELO_TO_AZRAN => handle_juli_teleport(ctx, sink, conn, npc_index, false),
        NPC_JULI_AZRAN_TO_GELO => handle_juli_teleport(ctx, sink, conn, npc_index, true),
        _ => return false,
    }
    true
}
