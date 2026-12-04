//! Drop distribution, Gold/Event/Common loops, Terra Mistica, respawns, and WarTower (`MobKilled_Drops.cpp`).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::dispatch::broadcast::send_notice;
use crate::dispatch::unicast::{send_client_message, send_etc, send_say};
use crate::loaders::language::LangArg;
use crate::packets::send_packets::encode_standard_parm;
use crate::systems::castle_zakum::castle_key_drop;
use crate::systems::mob_killed_events::{handle_kefra_kill, handle_noatum_gate, handle_world_drop_events};
use crate::systems::mob_killed_state::{MobKilledContext, MobKilledSink, cstr_slice, cstr_string};
use crate::systems::qol_loot_filter::{DropDecision, LOOT_MAX_COIN_CAP, encode_qol_loot_filter, evaluate_drop};
use crate::systems::spawn::delete_mob;
use crate::systems::spawn_generate::generate_mob;
use crate::systems::war_tower::war_tower_mob_killed;
use crate::tables::mob_killed_tables::{
    KEFRA_MOB_END, KEFRA_MOB_INITIAL, MSG_DB_ITEM_DAY_LOG_OPCODE, NN_WATCHING_TOWN_SUCCESS, RUNEQUEST_LV1_MOB_END,
    RUNEQUEST_LV1_MOB_INITIAL, RUNEQUEST_LV3_MOB_BOSS_END, RUNEQUEST_LV3_MOB_BOSS_INITIAL, SSD_S_GET_S, SSD_S_GET_S_D,
};
use crate::tables::spawn_tables::NN_CANT_GET_MORE_THAN_2G;
use crate::tables::{MAX_CARRY, MAX_ITEMLIST, MAX_USER, RUNEQUEST_LV2_MOB_END, RUNEQUEST_LV2_MOB_INITIAL};

fn process_gold_and_event_drop(
    ctx: &mut MobKilledContext<'_, '_, '_>,
    sink: &mut dyn MobKilledSink,
    target: usize,
    conn: usize,
) {
    let mob_coin = ctx.spawn.world.mobs[target].mob.coin;
    let t_lv = i32::from(ctx.spawn.world.mobs[target].mob.base_score.level);
    let max_gold_roll = if t_lv < 10 {
        2
    } else if t_lv < 20 {
        4
    } else if t_lv < 30 {
        6
    } else if t_lv < 50 {
        9
    } else {
        18
    };
    let roll = i32::from(ctx.spawn.rng.next_u16()) % (max_gold_roll + 1);
    if mob_coin != 0 && roll == 0 {
        let q = (mob_coin + 1) / 4;
        let bonus = (i32::from(ctx.spawn.rng.next_u16()) % (q + 1)) + q + mob_coin;
        let gained = (4 * bonus).min(2000);
        if gained + ctx.spawn.world.mobs[conn].mob.coin > 2_000_000_000 {
            if let Some(raw) = ctx.spawn.world.lang.get_raw(NN_CANT_GET_MORE_THAN_2G) {
                let msg = raw.to_vec();
                send_client_message(ctx.spawn.world, sink, conn, &msg);
            }
        } else {
            ctx.spawn.world.mobs[conn].mob.coin += gained;
            send_etc(ctx.spawn.world, sink, conn);
        }
    }

    let ev = ctx.state.ev;
    if ev.enabled != 0
        && ev.start_index != 0
        && ev.end_index != 0
        && ev.item > 0
        && (ev.item as usize) < MAX_ITEMLIST
        && ev.rate > 0
        && ev.current_index < ev.end_index
        && (i32::from(ctx.spawn.rng.next_u16()) % ev.rate) == 0
    {
        let mut item = Item::empty();
        item.index = ev.item as i16;
        let iname = ctx
            .spawn
            .world
            .item_list
            .get(ev.item)
            .map(|e| cstr_slice(&e.name))
            .unwrap_or(b"");
        let mob_name = ctx.spawn.world.mobs[conn].mob.mob_name;
        let msg = if ev.indexed != 0 {
            item.effects[0].effect = 62;
            item.effects[0].value = (ev.current_index / 256) as u8;
            item.effects[1].effect = 63;
            item.effects[1].value = ev.current_index as u8;
            item.effects[2].effect = 59;
            item.effects[2].value = ctx.spawn.rng.next_u16() as u8;
            ctx.spawn.world.lang.format(
                SSD_S_GET_S_D,
                &[
                    LangArg::Str(cstr_slice(&mob_name)),
                    LangArg::Str(iname),
                    LangArg::Int(ev.current_index),
                ],
            )
        } else {
            ctx.spawn
                .world
                .lang
                .format(SSD_S_GET_S, &[LangArg::Str(cstr_slice(&mob_name)), LangArg::Str(iname)])
        };
        if ev.notice != 0 {
            send_notice(ctx.spawn.world, sink, &msg);
        }
        ctx.state.ev.current_index += 1;
        let target_lv = i32::from(ctx.spawn.world.mobs[target].mob.current_score.level);
        sink.on_set_item_bonus(&mut item, target_lv, 0, 0);
        sink.on_put_item(conn, &item, true);
        sink.on_write_game_config();
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn process_common_drop_slot(
    ctx: &mut MobKilledContext<'_, '_, '_>,
    sink: &mut dyn MobKilledSink,
    target: usize,
    conn: usize,
    pos_x: i32,
    pos_y: i32,
    i: usize,
    target_level: i32,
) -> bool {
    let mut droprate = ctx.state.drop_rate[i];
    let dropbonus = ctx.state.drop_bonus[i] + ctx.spawn.world.mobs[conn].drop_bonus;
    if dropbonus != 100 {
        let scaled = 10_000 / (dropbonus + 1);
        droprate = scaled * droprate / 100;
    }
    let pos = i / 8;
    if i < 60 {
        if pos <= 2 {
            let pct = if target_level < 10 {
                4
            } else if target_level < 20 {
                5
            } else if target_level < 30 {
                6
            } else if target_level < 40 {
                7
            } else if target_level < 60 {
                8
            } else {
                99
            };
            droprate = pct * droprate / 100;
        }
    } else {
        let pct = if target_level < 170 {
            90
        } else if target_level < 200 {
            60
        } else if target_level < 230 {
            50
        } else if target_level < 255 {
            43
        } else if target_level < 320 {
            38
        } else {
            50
        };
        droprate = pct * droprate / 100;
    }
    if ctx.state.test_server != 0 {
        droprate /= 2;
    }
    if ctx.state.local_server != 0 {
        droprate /= 100;
    }
    if (ctx.spawn.world.mobs[conn].mob.rsv & 4) != 0 {
        let mut s2 = i32::from(ctx.spawn.world.mobs[conn].mob.current_score.special[2]);
        s2 = 100 - (s2 / 10 + 10);
        droprate = s2 * droprate / 100;
    }
    if (8..=10).contains(&i) {
        droprate = 4;
    }
    if i == 11 {
        droprate = 1;
    }
    if droprate >= 32_000 {
        droprate = 32_000;
    }
    droprate = if droprate <= 0 {
        0
    } else {
        i32::from(ctx.spawn.rng.next_u16()) % droprate
    };
    if droprate != 0 && i != 11 {
        return false;
    }

    let mut item = ctx.spawn.world.mobs[target].mob.carry[i];
    if item.index <= 390 || (item.index as usize) >= MAX_ITEMLIST || item.index == 454 {
        return false;
    }
    let Some(meta) = ctx.spawn.world.item_list.get(i32::from(item.index)) else {
        return false;
    };
    let (reqlv, itempos, iname_buf) = (meta.req_lvl, meta.pos, meta.name);
    if reqlv >= 140 && (droprate % 2) == 1 {
        return false;
    }

    let bonus = if conn > 0 && conn < MAX_USER {
        ctx.spawn.world.mobs[conn].drop_bonus
    } else {
        0
    };
    sink.on_set_item_bonus(&mut item, target_level, 0, bonus);
    let mut auto_sold_gold: Option<i32> = None;
    if castle_key_drop(ctx.spawn, sink, target, conn, pos_x, pos_y, &mut item) {
        let decision = if conn > 0 && conn < MAX_USER && conn < ctx.spawn.world.users.len() {
            evaluate_drop(
                &ctx.spawn.world.users[conn].loot_filter,
                &item,
                ctx.spawn.world.item_list,
            )
        } else {
            DropDecision::Keep
        };
        match decision {
            DropDecision::Keep => {
                sink.on_put_item(conn, &item, true);
            }
            DropDecision::AutoSell { gold } => {
                let cur_coin = i64::from(ctx.spawn.world.mobs[conn].mob.coin);
                let added = if gold > 0 && cur_coin < LOOT_MAX_COIN_CAP {
                    (LOOT_MAX_COIN_CAP - cur_coin).min(i64::from(gold)) as i32
                } else {
                    0
                };
                if added > 0 {
                    ctx.spawn.world.mobs[conn].mob.coin += added;
                    send_etc(ctx.spawn.world, sink, conn);
                }
                let filter = &mut ctx.spawn.world.users[conn].loot_filter;
                filter.sold_count = filter.sold_count.saturating_add(1);
                filter.gold_earned = filter.gold_earned.saturating_add(added as u32);
                let snapshot = *filter;
                let pkt = encode_qol_loot_filter(conn, ctx.spawn.world.current_time, &snapshot);
                let _ = DispatchSink::send_message(sink, conn, &pkt, false);
                auto_sold_gold = Some(added);
            }
        }
    }
    ctx.spawn.world.mobs[target].mob.carry[i] = item;

    let iname = String::from_utf8_lossy(cstr_slice(&iname_buf));
    let log_str = if let Some(gold) = auto_sold_gold {
        format!(
            "MobName:{} auto-vendeu o item: {}:{} (+{} gold) do mob:{}",
            cstr_string(&ctx.spawn.world.mobs[conn].mob.mob_name),
            iname,
            item.index,
            gold,
            cstr_string(&ctx.spawn.world.mobs[target].mob.mob_name)
        )
    } else {
        format!(
            "MobName:{} dropou o item: {}:{} {}.{}.{}.{}.{}.{} do mob:{}",
            cstr_string(&ctx.spawn.world.mobs[conn].mob.mob_name),
            iname,
            item.index,
            item.effects[0].effect,
            item.effects[0].value,
            item.effects[1].effect,
            item.effects[1].value,
            item.effects[2].effect,
            item.effects[2].value,
            cstr_string(&ctx.spawn.world.mobs[target].mob.mob_name)
        )
    };
    if conn > 0 && conn < MAX_USER {
        let acc = cstr_string(&ctx.spawn.world.users[conn].account_name);
        let ip = ctx.spawn.world.users[conn].ip;
        sink.on_user_log(&log_str, &acc, ip);
    }

    let pkt = encode_standard_parm(
        MSG_DB_ITEM_DAY_LOG_OPCODE,
        0,
        ctx.spawn.world.current_time,
        i32::from(item.index),
    );
    sink.on_db_send_packet(&pkt);

    if ctx.state.local_server != 0 && (itempos & 0xFE) != 0 && itempos != 128 && conn < MAX_USER {
        let say = format!(
            "{:<12} - {}({}:{}) {}({}:{})",
            cstr_string(&ctx.spawn.world.mobs[target].mob.mob_name),
            iname,
            target_level,
            reqlv,
            ctx.state.d_level,
            ctx.state.d_level1,
            ctx.state.d_level2
        );
        send_say(ctx.spawn.world, sink, conn, say.as_bytes());
    }
    (8..=10).contains(&i)
}

/// Processes boss/event hooks, gold, event/common drops, respawns, and despawns (`ProcessMobKilledDrops`).
pub fn process_mob_killed_drops(
    ctx: &mut MobKilledContext<'_, '_, '_>,
    sink: &mut dyn MobKilledSink,
    target: usize,
    conn: usize,
    pos_x: i32,
    pos_y: i32,
    generate_index: i32,
) {
    let alvo_x = if pos_x == 0 {
        ctx.spawn.world.mobs[target].target_x
    } else {
        pos_x
    };
    let alvo_y = if pos_y == 0 {
        ctx.spawn.world.mobs[target].target_y
    } else {
        pos_y
    };

    handle_kefra_kill(ctx, sink, target, conn);

    let h = ctx.spawn.world.heights.get(alvo_x, alvo_y).unwrap_or(127);
    if !(-50..=92).contains(&h) {
        delete_mob(ctx.spawn, sink, target, 1);
        return;
    }

    let gen_id = ctx.spawn.world.mobs[target].generate_index;
    if ctx.spawn.world.mobs[target].mob.equip[0].index == 220 && ctx.spawn.world.castle_state != 0 {
        if handle_noatum_gate(ctx, sink, target) {
            return;
        }
    } else {
        handle_world_drop_events(
            ctx,
            sink,
            target,
            conn,
            pos_x,
            pos_y,
            alvo_x,
            alvo_y,
            gen_id,
            generate_index,
        );
    }

    process_gold_and_event_drop(ctx, sink, target, conn);

    let target_level = i32::from(ctx.spawn.world.mobs[target].mob.current_score.level);
    if ctx.spawn.spawn_soa.is_some() {
        let mut mask = 0u64;
        for (i, it) in ctx.spawn.world.mobs[target].mob.carry.iter().enumerate() {
            if it.index != 0 {
                mask |= 1u64 << i;
            }
        }
        while mask != 0 {
            let i = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            if process_common_drop_slot(ctx, sink, target, conn, pos_x, pos_y, i, target_level) && (8..=10).contains(&i)
            {
                mask &= !((1u64 << 12) - 1);
            }
        }
    } else {
        let mut i = 0;
        while i < MAX_CARRY {
            if ctx.spawn.world.mobs[target].mob.carry[i].index != 0
                && process_common_drop_slot(ctx, sink, target, conn, pos_x, pos_y, i, target_level)
            {
                i = 11;
            }
            i += 1;
        }
    }

    let tface = ctx.spawn.world.mobs[target].mob.equip[0].index;
    if conn < MAX_USER
        && (tface == 239 || tface == 241)
        && ctx.spawn.rng.next_u16().is_multiple_of(20)
        && ctx.spawn.world.mobs[conn].extra.mortal_quests[1] == 1
    {
        if let Some(raw) = ctx.spawn.world.lang.get_raw(NN_WATCHING_TOWN_SUCCESS) {
            let msg = raw.to_vec();
            send_client_message(ctx.spawn.world, sink, conn, &msg);
        }
        ctx.spawn.world.mobs[conn].extra.mortal_quests[1] = 2;
    }

    delete_mob(ctx.spawn, sink, target, 1);

    if (RUNEQUEST_LV1_MOB_INITIAL..=RUNEQUEST_LV1_MOB_END).contains(&gen_id)
        || (RUNEQUEST_LV2_MOB_INITIAL..=RUNEQUEST_LV2_MOB_END).contains(&gen_id)
    {
        generate_mob(ctx.spawn, sink, gen_id as usize, 0, 0);
    }
    if (RUNEQUEST_LV3_MOB_BOSS_INITIAL..=RUNEQUEST_LV3_MOB_BOSS_END).contains(&gen_id)
        && ctx.state.pista[3].party[0].leader_id != 0
        && ctx.state.pista[3].party[0].mob_count != 0
    {
        let roll = i32::from(ctx.spawn.rng.next_u16()) % 7;
        generate_mob(ctx.spawn, sink, (RUNEQUEST_LV3_MOB_BOSS_INITIAL + roll) as usize, 0, 0);
        let pl = if ctx.spawn.world.mobs[conn].leader <= 0 {
            conn as i16
        } else {
            ctx.spawn.world.mobs[conn].leader as i16
        };
        for p in &mut ctx.state.pista[3].party {
            if p.leader_id == pl {
                p.mob_count += 1;
                break;
            }
        }
    }
    if (KEFRA_MOB_INITIAL..=KEFRA_MOB_END).contains(&generate_index) && ctx.state.kefra_live == 0 {
        generate_mob(ctx.spawn, sink, generate_index as usize, 0, 0);
    }
    war_tower_mob_killed(ctx.spawn, sink, target, conn, pos_x, pos_y);
}
