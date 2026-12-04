//! Primary 1-minute server maintenance & world clock tick (`ProcessSecMinTimer.cpp::ProcessMinTimer`).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::broadcast::send_weather;
use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::items::ability::get_item_ability;
use crate::loaders::get_week_number;
use crate::packets::builders::build_create_item;
use crate::systems::sec_timer_state::{SecTimerContext, SecTimerSink, SecTimerTime, for_each_active_user};
use crate::systems::world_clear::clear_area;
use crate::systems::world_event_state::cstr_bytes;
use crate::systems::world_guild_process::guild_process;
use crate::tables::sec_timer_tables::{DUNGEON_ITEM, DUNGEON_POS};
use crate::tables::world_event_tables::STATE_LOCKED;
use crate::tables::{MAX_GUILDZONE, MAX_ITEM, MAX_ITEMLIST, MAX_MOB, MSG_CREATE_ITEM_OPCODE, NAME_LENGTH, STATE_OPEN};

fn close_quest_gates(ctx: &mut SecTimerContext<'_, '_>, sink: &mut dyn SecTimerSink) {
    let lim = ctx.state.dw_init_item.min(ctx.state.init_items.len());
    for i in 17..lim {
        let ipx = i32::from(ctx.state.init_items[i].pos_x);
        let ipy = i32::from(ctx.state.init_items[i].pos_y);
        let ipg = usize::from(ctx.world.item_grid.get(ipx, ipy));
        if ipg >= MAX_ITEM || ipg >= ctx.world.ground_items.len() {
            continue;
        }
        let s_idx = ctx.world.ground_items[ipg].item.index;
        if s_idx <= 0 || (s_idx as usize) >= MAX_ITEMLIST {
            continue;
        }
        let i_key = get_item_ability(&ctx.world.ground_items[ipg].item, 39, ctx.world.item_list);
        if i_key != 0 && ctx.world.ground_items[ipg].state == STATE_OPEN && i_key < 15 {
            if ctx.world.ground_items[ipg].delay == 0 {
                ctx.world.ground_items[ipg].delay = 1;
                continue;
            }
            let mut h = ctx.world.ground_items[ipg].height;
            let _ = sink.on_update_world_item(ctx.world.ground_items, ipg, 3, &mut h);
            ctx.world.ground_items[ipg].height = h;
            ctx.world.ground_items[ipg].state = STATE_LOCKED;
            ctx.world.ground_items[ipg].delay = 0;

            let gz_charge: [(i32, i32); MAX_GUILDZONE] = std::array::from_fn(|k| {
                (
                    ctx.world.state.guild_zones[k].charge_count,
                    ctx.world.state.guild_zones[k].charge_guild,
                )
            });
            let mut msg = build_create_item(ctx.world.ground_items, ipg, &gz_charge, ctx.world.state.server_index);
            msg.height = 0;
            msg.create = 0;
            msg.client_tick = ctx.world.state.current_time;
            let mut raw = msg.encode(MSG_CREATE_ITEM_OPCODE);
            ctx.world
                .with_dispatch(|w| grid_multicast_pos(w, sink, ipx, ipy, &mut raw, 0));
        }
    }
}

fn generate_scheduled_mobs(ctx: &mut SecTimerContext<'_, '_>, sink: &mut dyn SecTimerSink) {
    let min_c = ctx.state.min_counter as i32;
    let visit_one = |ctx: &mut SecTimerContext<'_, '_>, sink: &mut dyn SecTimerSink, i: usize| {
        let mg = ctx.state.npc_gen[i].minute_generate;
        if matches!(i, 0 | 1 | 2 | 5 | 6 | 7) || mg <= 0 {
            return;
        }
        if (min_c % mg) != ((i as i32) % mg) {
            return;
        }
        sink.on_generate_mob(i as i32, 0, 0);
        if (500..1000).contains(&mg) {
            ctx.state.npc_gen[i].minute_generate = (i32::from(ctx.world.rng.next_u16()) % 500) + 500;
        } else if (1000..2000).contains(&mg) {
            ctx.state.npc_gen[i].minute_generate = (i32::from(ctx.world.rng.next_u16()) % 1000) + 1000;
        } else if (2000..3800).contains(&mg) {
            ctx.state.npc_gen[i].minute_generate = (i32::from(ctx.world.rng.next_u16()) % 1800) + 2000;
        } else if mg >= 3800 {
            ctx.state.npc_gen[i].minute_generate = (i32::from(ctx.world.rng.next_u16()) % 1000) + 3800;
            if ctx.state.dungeon_event != 0 {
                let rpos = (usize::from(ctx.world.rng.next_u16())) % 30;
                let (dpx, dpy) = (DUNGEON_POS[rpos][0], DUNGEON_POS[rpos][1]);
                let rnd_l = (i32::from(ctx.world.rng.next_u16()) % 5) + 5;
                for _ in 0..rnd_l {
                    let item_i = (usize::from(ctx.world.rng.next_u16())) % 10;
                    let mut prize = Item::new(DUNGEON_ITEM[item_i], Default::default());
                    sink.on_set_item_bonus(&mut prize, 0, 0, 0);
                    let rot = i32::from(ctx.world.rng.next_u16()) % 4;
                    let _ = sink.on_create_ground_item(dpx, dpy, &prize, rot, 1);
                }
            }
        }
    };
    if ctx.world.use_soa && ctx.soa.is_some() {
        let n = ctx.soa.as_deref().map_or(0, |s| s.active_gen_ids.len());
        for idx in 0..n {
            if let Some(i) = ctx.soa.as_deref().and_then(|s| s.active_gen_ids.get(idx).copied()) {
                visit_one(ctx, sink, i);
            }
        }
    } else {
        for i in 0..ctx.state.npc_gen.len() {
            visit_one(ctx, sink, i);
        }
    }
}

/// Executes one 1-minute server maintenance tick (`ProcessSecMinTimer.cpp::ProcessMinTimer`).
pub fn process_min_timer(ctx: &mut SecTimerContext<'_, '_>, sink: &mut dyn SecTimerSink, mut now: SecTimerTime) {
    if now.mday != ctx.state.last_log_day {
        let mut last = ctx.state.last_log_day;
        sink.on_start_log(&mut last);
        ctx.state.last_log_day = last;
    }
    if now.mday != ctx.state.last_chat_log_day {
        let mut last = ctx.state.last_chat_log_day;
        sink.on_start_chat_log(&mut last);
        ctx.state.last_chat_log_day = last;
    }
    if now.mday != ctx.state.last_item_log_day {
        let mut last = ctx.state.last_item_log_day;
        sink.on_start_item_log(&mut last);
        ctx.state.last_item_log_day = last;
    }

    if ctx.state.min_counter.is_multiple_of(2) {
        let n_srv = ctx.world.state.num_server_in_group;
        let newbie_srv = if n_srv > 0 { (now.mday - 1) % n_srv } else { -1 };
        if ctx.world.state.local_server != 0 || ctx.world.state.server_index == newbie_srv {
            ctx.world.state.newbie_event_server = 1;
        } else if ctx.world.state.newbie_event_server == 1 && ctx.world.state.server_index != newbie_srv {
            for_each_active_user(ctx, |ctx, i| {
                if ctx.world.users[i].mode != 0 && ctx.world.users[i].sock_active && ctx.world.users[i].trade_mode == 1
                {
                    sink.on_remove_trade(ctx.world.users, i);
                }
            });
            ctx.world.state.newbie_event_server = 0;
        }
        let w_num = get_week_number(now.epoch_secs);
        let (w_mod, w_day) = (w_num % 7, w_num / 7);
        ctx.world.state.castle_server = i32::from(w_mod == 0 && (w_day % 2) == (ctx.world.state.server_index % 2));
    }

    for z in 0..MAX_GUILDZONE {
        let id = ctx.state.guild_imposto_id[z];
        if id == 0 || id >= MAX_MOB.min(ctx.world.mobs.len()) || ctx.world.mobs[id].mob.current_score.hp <= 0 {
            continue;
        }
        let mut name = [0u8; NAME_LENGTH];
        name.copy_from_slice(&ctx.world.mobs[id].mob.mob_name[..NAME_LENGTH]);
        for b in &mut name {
            if *b == b' ' {
                *b = b'_';
            }
        }
        if !sink.on_save_guild_imposto(&ctx.world.mobs[id], cstr_bytes(&name)) {
            sink.on_user_log("-system", "fail - save npc imposto file", 0);
            return;
        }
    }

    let guild_now = now;
    if ctx.world.state.force_week_mode != -1 {
        now.wday = -1;
    }
    let _ = now;
    sink.on_castle_zakum_min_timer();

    if ctx.state.kingdom1_clear == 1 {
        ctx.state.kingdom1_clear = 2;
    } else if ctx.state.kingdom1_clear == 2 {
        ctx.state.kingdom1_clear = 0;
        clear_area(ctx.world, sink, 1676, 1556, 1776, 1636);
    }
    if ctx.state.kingdom2_clear == 1 {
        ctx.state.kingdom2_clear = 2;
    } else if ctx.state.kingdom2_clear == 2 {
        ctx.state.kingdom2_clear = 0;
        clear_area(ctx.world, sink, 1676, 1816, 1776, 1892);
    }

    if ctx.state.min_counter.is_multiple_of(10) {
        for slot in &mut ctx.state.fail_account {
            slot.fill(0);
        }
    }
    ctx.world.state.current_time = sink.on_tick_count();

    close_quest_gates(ctx, sink);
    generate_scheduled_mobs(ctx, sink);

    ctx.state.min_counter = ctx.state.min_counter.wrapping_add(1);
    let rnd_weather = i32::from(ctx.world.rng.next_u16()) % 1200;
    if ctx.state.force_weather == -1 {
        let cur = ctx.state.current_weather;
        let next_w = if (0..260).contains(&rnd_weather) && cur != 0 {
            Some(0)
        } else if (30..50).contains(&rnd_weather) && cur != 1 {
            Some(1)
        } else if (55..60).contains(&rnd_weather) && cur != 2 {
            Some(2)
        } else {
            None
        };
        if let Some(wval) = next_w {
            ctx.state.current_weather = wval;
            ctx.world.with_dispatch(|w| {
                w.current_weather = wval;
                send_weather(w, sink);
            });
        }
    } else if ctx.state.force_weather != ctx.state.current_weather {
        ctx.state.current_weather = ctx.state.force_weather;
        let wval = ctx.state.current_weather;
        ctx.world.with_dispatch(|w| {
            w.current_weather = wval;
            send_weather(w, sink);
        });
    }

    guild_process(ctx.world, sink, guild_now.as_world_event_time());
}
