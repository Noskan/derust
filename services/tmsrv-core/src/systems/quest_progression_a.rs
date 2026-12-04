//! Progression NPCs part A: `MOUNT_MASTER`, `ZAKUM`, `AMU_MISTICO`, `COVEIRO..ELFOS`, `JEFFI`, `SHAMA`.

use dbsrv_core::protocol::types::Item;
use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL};

use crate::dispatch::unicast::{send_carry, send_etc, send_item, send_score};
use crate::items::ability::{get_item_ability, get_item_ability_soa};
use crate::items::stack::consume_item_amount;
use crate::loaders::language::LangArg;
use crate::scores::bonus_points::get_bonus_skill_point;
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::mount::mount_process;
use crate::systems::world_area::get_user_in_area;
use crate::systems::world_event_state::cstr_bytes;
use crate::systems::world_quest_state::*;
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{ITEM_PLACE_EQUIP, MAX_CARRY, MAX_PARTY, MAX_USER, NAME_LENGTH};

struct DungeonTicket {
    min_lvl: i16,
    max_lvl: i16,
    ticket_id: i16,
    flag: i8,
    base_x: i32,
    base_y: i32,
    log_tag: &'static [u8],
}

const DUNGEONS: [DungeonTicket; 5] = [
    DungeonTicket {
        min_lvl: 39,
        max_lvl: 115,
        ticket_id: 4038,
        flag: 1,
        base_x: 2398,
        base_y: 2105,
        log_tag: b"etc,quest256 ticket coveiro name:",
    },
    DungeonTicket {
        min_lvl: 115,
        max_lvl: 190,
        ticket_id: 4039,
        flag: 2,
        base_x: 2234,
        base_y: 1714,
        log_tag: b"etc,quest256 ticket jardineiro name:",
    },
    DungeonTicket {
        min_lvl: 190,
        max_lvl: 265,
        ticket_id: 4040,
        flag: 3,
        base_x: 464,
        base_y: 3902,
        log_tag: b"etc,quest256 ticket kaizen name:",
    },
    DungeonTicket {
        min_lvl: 265,
        max_lvl: 320,
        ticket_id: 4041,
        flag: 4,
        base_x: 668,
        base_y: 3756,
        log_tag: b"etc,quest256 ticket hidra name:",
    },
    DungeonTicket {
        min_lvl: 320,
        max_lvl: 350,
        ticket_id: 4042,
        flag: 5,
        base_x: 1322,
        base_y: 4041,
        log_tag: b"etc,quest256 ticket elfos name:",
    },
];

#[inline]
fn log_sys_name_lvl(ctx: &mut WorldQuestContext<'_, '_, '_>, sink: &mut dyn WorldQuestSink, tag: &[u8], conn: usize) {
    let mname = ctx.sess.world.mobs[conn].mob.mob_name;
    let blvl = i32::from(ctx.sess.world.mobs[conn].mob.base_score.level);
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    push_b(lbuf, &mut lp, tag);
    push_b(lbuf, &mut lp, cstr_bytes(&mname));
    push_b(lbuf, &mut lp, b" level:");
    push_i(lbuf, &mut lp, blvl);
    emit_wq_log(lbuf, lp, b"-system", 0, sink);
}

fn handle_mount_master(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    conn: usize,
    npc_index: usize,
    confirm: i32,
) {
    let mount = ctx.sess.world.mobs[conn].mob.equip[14];
    let mount_idx = i32::from(mount.index);
    if !(2330..2390).contains(&mount_idx) {
        send_wq_say_lang(ctx, sink, npc_index, NN_CURE_ANIMALS);
        return;
    }
    let hp_sval = i16::from_le_bytes([mount.effects[0].effect, mount.effects[0].value]);
    if hp_sval > 0 {
        send_wq_say_lang(ctx, sink, npc_index, NN_CURE_ANIMALS);
        return;
    }
    let price = ctx.sess.world.item_list.get(mount_idx).map_or(0, |it| it.price);
    if confirm == 0 {
        let iname = ctx.sess.world.item_list.get(mount_idx).map_or([0u8; 64], |it| it.name);
        send_wq_say_fmt(
            ctx,
            sink,
            npc_index,
            DS_S_CURE_PRICE_D,
            &[LangArg::Str(cstr_bytes(&iname)), LangArg::Int(price)],
        );
        return;
    }
    if ctx.sess.world.mobs[conn].mob.coin < price {
        send_wq_lang(ctx, sink, conn, NN_NOT_ENOUGH_MONEY);
        return;
    }
    if !(0..=2_000_000_000).contains(&price) {
        return;
    }
    ctx.sess.world.mobs[conn].mob.coin -= price;
    let vit0 = if ctx.sess.world.use_soa {
        get_item_ability_soa(&mount, 79, ctx.sess.world.item_list)
    } else {
        get_item_ability(&mount, 79, ctx.sess.world.item_list)
    };
    let vit = vit0 - i32::from(ctx.sess.world.rng.next_u16() % 3);
    if vit > 0 {
        send_wq_say_lang(ctx, sink, npc_index, NN_CURED);
        let b20 = 20i16.to_le_bytes();
        let eq = &mut ctx.sess.world.mobs[conn].mob.equip[14];
        eq.effects[1].value = vit as u8;
        eq.effects[0].effect = b20[0];
        eq.effects[0].value = b20[1];
        eq.effects[2].effect = 5;
    } else {
        send_wq_say_lang(ctx, sink, npc_index, NN_CURE_FAILED);
        ctx.sess.world.mobs[conn].mob.equip[14] = Item::empty();
    }
    recompute_wq_score(ctx, conn);
    let eq_copy = ctx.sess.world.mobs[conn].mob.equip[14];
    let items = ctx.sess.world.item_list;
    ctx.sess.world.with_dispatch(|w| {
        send_score(w, sink, conn);
        send_item(w, sink, conn, ITEM_PLACE_EQUIP, 14, &eq_copy);
        mount_process(w, items, sink, conn, None);
        send_etc(w, sink, conn);
    });
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    push_b(lbuf, &mut lp, b"etc,mount ressurect index:");
    push_i(lbuf, &mut lp, i32::from(eq_copy.index));
    push_b(lbuf, &mut lp, b" vit:");
    push_i(lbuf, &mut lp, vit);
    push_b(lbuf, &mut lp, b" - ");
    push_i(lbuf, &mut lp, i32::from(eq_copy.effects[1].effect));
    emit_wq_log(lbuf, lp, b"-system", 0, sink);
}

fn handle_jeffi(ctx: &mut WorldQuestContext<'_, '_, '_>, sink: &mut dyn WorldQuestSink, conn: usize, npc_index: usize) {
    let eq13 = ctx.sess.world.mobs[conn].mob.equip[13].index;
    if eq13 == 447 || eq13 == 692 {
        let price = if eq13 == 447 { 1_000_000 } else { 5_000_000 };
        if ctx.sess.world.mobs[conn].mob.coin >= price {
            ctx.sess.world.mobs[conn].mob.coin -= price;
            let base = if price == 1_000_000 { 448 } else { 693 };
            ctx.sess.world.mobs[conn].mob.equip[13].index = base + (ctx.sess.world.rng.next_u16() % 3) as i16;
            let eq_copy = ctx.sess.world.mobs[conn].mob.equip[13];
            ctx.sess.world.with_dispatch(|w| {
                send_item(w, sink, conn, ITEM_PLACE_EQUIP, 13, &eq_copy);
                send_etc(w, sink, conn);
            });
            send_wq_say_lang(ctx, sink, npc_index, NN_PROCESSING_COMPLETE);
            apply_quest_affect(ctx, conn, 44, 20, 20);
            ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
            log_sys_name_lvl(ctx, sink, b"etc,jeffi make reset50-100 name:", conn);
        } else {
            let msg_id = if price == 1_000_000 {
                NN_NEED_1000000_GOLD
            } else {
                NN_NEED_5000000_GOLD
            };
            send_wq_say_lang(ctx, sink, npc_index, msg_id);
        }
        return;
    }

    let (mut ori, mut lac) = if ctx.sess.world.use_soa
        && let Some(soa) = ctx.wq_soa.as_deref()
    {
        soa.count_jeffi_particles(conn, &ctx.sess.world.mobs[conn].mob.carry)
    } else {
        let carry = &ctx.sess.world.mobs[conn].mob.carry;
        let (mut o, mut l) = (0i32, 0i32);
        let mut i = 0usize;
        while i < MAX_CARRY - 4 {
            let slot = &carry[i];
            let qty = if slot.effects[0].effect == 61 {
                i32::from(slot.effects[0].value)
            } else {
                1
            };
            if slot.index == 419 {
                o += qty;
            }
            if slot.index == 420 {
                l += qty;
            }
            i = crate::items::inventory::next_carry(carry, i);
        }
        (o, l)
    };
    if ori < 10 && lac < 10 {
        send_wq_say_lang(ctx, sink, npc_index, NN_NEED_10_PARTICLE);
        return;
    }
    if ctx.sess.world.mobs[conn].mob.coin < 1_000_000 {
        send_wq_say_lang(ctx, sink, npc_index, NN_NEED_1000000_GOLD);
        return;
    }
    while ori >= 10 || lac >= 10 {
        if ori >= 10 {
            combine_jeffi_particles(ctx, conn, 419, 412);
            ori -= 10;
        }
        if lac >= 10 {
            combine_jeffi_particles(ctx, conn, 420, 413);
            lac -= 10;
        }
    }
    send_wq_say_lang(ctx, sink, npc_index, NN_PROCESSING_COMPLETE);
    ctx.sess.world.mobs[conn].mob.coin -= 1_000_000;
    apply_quest_affect(ctx, conn, 44, 20, 20);
    ctx.sess.world.with_dispatch(|w| {
        send_score(w, sink, conn);
        send_carry(w, sink, conn);
        send_etc(w, sink, conn);
    });
    log_sys_name_lvl(ctx, sink, b"etc,jeffi make lac_ori name:", conn);
}

fn handle_shama(ctx: &mut WorldQuestContext<'_, '_, '_>, sink: &mut dyn WorldQuestSink, conn: usize, npc_index: usize) {
    let circle = ctx.sess.world.mobs[conn].mob.equip[13].index;
    let (ncircle, circlemode) = if (448..=450).contains(&circle) {
        (circle - 448, 1)
    } else if (693..=695).contains(&circle) {
        (circle - 693, 2)
    } else {
        send_wq_say_lang(ctx, sink, npc_index, NN_NEED_PURE_DIVINE);
        return;
    };
    if circlemode == 1 && ctx.sess.world.mobs[conn].extra.circle == 1 {
        send_wq_say_lang(ctx, sink, npc_index, NN_YOUVE_DONE_IT_ALREADY);
        return;
    }
    let special_reset = if circlemode == 2 { 100 } else { 50 };
    let mut special = i32::from(ctx.sess.world.mobs[conn].mob.special_bonus);
    for slot in &mut ctx.sess.world.mobs[conn].mob.base_score.special {
        let cur = i32::from(*slot);
        if cur <= special_reset {
            special += cur;
            *slot = 0;
        } else {
            special += special_reset;
            *slot = (cur - special_reset) as i16;
        }
    }
    ctx.sess.world.mobs[conn].mob.special_bonus = special as u16;
    if circlemode == 1 {
        ctx.sess.world.mobs[conn].extra.circle = 1;
    }
    match ncircle {
        0 => ctx.sess.world.mobs[conn].mob.learned_skill[0] &= !0x0000_00FF,
        1 => ctx.sess.world.mobs[conn].mob.learned_skill[0] &= !0x0000_FF00,
        2 => ctx.sess.world.mobs[conn].mob.learned_skill[0] &= !0x00FF_0000,
        _ => {}
    }
    let m = &mut ctx.sess.world.mobs[conn];
    let _ = get_bonus_skill_point(&mut m.mob, &m.extra, ctx.sess.spells);
    m.mob.equip[13] = Item::empty();
    let eq_copy = Item::empty();
    ctx.sess.world.with_dispatch(|w| {
        send_item(w, sink, conn, ITEM_PLACE_EQUIP, 13, &eq_copy);
        send_etc(w, sink, conn);
    });
    send_wq_say_lang(ctx, sink, npc_index, NN_INITIALIZE_SKILL);
    apply_quest_affect(ctx, conn, 44, 20, 20);
    ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
    send_wq_lang(ctx, sink, conn, NN_QEST06_COMPLETE);
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let mut lp = 0usize;
    let lbuf = &mut *ctx.state.log_buf;
    push_b(lbuf, &mut lp, b"etc,device circle quest item:");
    push_i(lbuf, &mut lp, i32::from(circle));
    push_b(lbuf, &mut lp, b" mode:");
    push_i(lbuf, &mut lp, circlemode);
    push_b(lbuf, &mut lp, b" type:");
    push_i(lbuf, &mut lp, i32::from(ncircle));
    emit_wq_log(lbuf, lp, &acc, ip, sink);
}

/// Handles progression NPCs part A; returns `true` if `npc_mode` was handled.
#[inline(never)]
pub(crate) fn handle_quest_progression_a(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    conn: usize,
    npc_index: usize,
    confirm: i32,
    npc_mode: i32,
) -> bool {
    match npc_mode {
        NPC_MOUNT_MASTER => handle_mount_master(ctx, sink, conn, npc_index, confirm),
        NPC_ZAKUM => {
            let mut area_name = [0u8; NAME_LENGTH];
            let count = get_user_in_area(ctx.sess.world, 2180, 1160, 2296, 1270, &mut area_name);
            if count < 1 {
                send_wq_say_lang(ctx, sink, npc_index, NN_ZAKUM_QUEST_EMPTY);
            } else {
                send_wq_say_fmt(
                    ctx,
                    sink,
                    npc_index,
                    SD_ZAKUM_QUEST_BY_S_N,
                    &[LangArg::Str(cstr_bytes(&area_name)), LangArg::Int(count - 1)],
                );
            }
        }
        NPC_AMU_MISTICO => {
            if ctx.sess.world.mobs[conn].extra.mortal_quests[1] != 0
                || ctx.sess.world.mobs[conn].extra.class_master != CLASS_MASTER_MORTAL
            {
                send_wq_say_lang(ctx, sink, npc_index, NN_HURRY_HELPING_THEM);
            } else if confirm == 0 {
                send_wq_say_lang(ctx, sink, npc_index, NN_MONSTER_ATTAKING_US_HELP);
            } else if ctx.sess.world.mobs[conn].leader != 0
                || !ctx.sess.world.mobs[conn].party_list[..MAX_PARTY]
                    .iter()
                    .any(|&p| p > 0 && p < MAX_USER as i16)
            {
                send_wq_say_lang(ctx, sink, npc_index, NN_PARTY_ONLY);
            } else {
                ctx.sess.world.mobs[conn].extra.mortal_quests[1] = 1;
                send_wq_lang(ctx, sink, conn, NN_GET_WATCHING_TOWN_MISSION);
                let mname = ctx.sess.world.mobs[conn].mob.mob_name;
                let mut lp = 0usize;
                let lbuf = &mut *ctx.state.log_buf;
                push_b(lbuf, &mut lp, b"etc,mysticalland complete. name:");
                push_b(lbuf, &mut lp, cstr_bytes(&mname));
                emit_wq_log(lbuf, lp, b"-system", 0, sink);
            }
        }
        NPC_QUEST_COVEIRO..=NPC_QUEST_ELFOS => {
            let d = &DUNGEONS[(npc_mode - NPC_QUEST_COVEIRO) as usize];
            let cm = ctx.sess.world.mobs[conn].extra.class_master;
            if cm != CLASS_MASTER_MORTAL && cm != CLASS_MASTER_ARCH {
                send_wq_say_lang(ctx, sink, npc_index, NN_LEVEL_LIMIT2);
                return true;
            }
            let lvl = ctx.sess.world.mobs[conn].mob.current_score.level;
            if lvl < d.min_lvl || lvl >= d.max_lvl {
                send_wq_say_lang(ctx, sink, npc_index, NN_LEVEL_LIMIT);
                return true;
            }
            let slot = find_carry_item(ctx, conn, d.ticket_id);
            if slot >= MAX_CARRY - 4 {
                let it = ctx.sess.world.item_list.get(i32::from(d.ticket_id));
                let iname = it.map_or([0u8; 64], |x| x.name);
                send_wq_say_fmt(ctx, sink, npc_index, SN_BRINGITEM, &[LangArg::Str(cstr_bytes(&iname))]);
                return true;
            }
            consume_item_amount(&mut ctx.sess.world.mobs[conn].mob.carry[slot], 1);
            let updated = ctx.sess.world.mobs[conn].mob.carry[slot];
            sync_wq_carry_slot(ctx, conn, slot, updated.index);
            ctx.sess
                .world
                .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, slot as i32, &updated));
            ctx.sess.world.mobs[conn].quest_flag = i32::from(d.flag);
            // x86_64 GCC evaluates C++ `DoTeleport(conn, x_rand, y_rand)` right-to-left (`dy` before `dx`).
            let dy = d.base_y + i32::from(ctx.sess.world.rng.next_u16() % 5) - 3;
            let dx = d.base_x + i32::from(ctx.sess.world.rng.next_u16() % 5) - 3;
            sink.on_do_teleport(conn, dx, dy);
            log_sys_name_lvl(ctx, sink, d.log_tag, conn);
        }
        NPC_JEFFI => handle_jeffi(ctx, sink, conn, npc_index),
        NPC_SHAMA => handle_shama(ctx, sink, conn, npc_index),
        _ => return false,
    }
    true
}
