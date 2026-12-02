//! Periodic server event clock state machine: Castle, Battle Royale, Colosseum, RvR (`WorldEventSystem.cpp::GuildProcess`).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::broadcast::send_notice_area;
use crate::dispatch::grid_multicast::send_grid_mob;
use crate::dispatch::unicast::send_client_signal_parm;
use crate::loaders::language::LangArg;
use crate::systems::world_area::summon_guild;
use crate::systems::world_clear::{
    clear_area, clear_area_guild, clear_area_level, clear_area_teleport, clear_guild_pk_zone,
};
use crate::systems::world_doors::{
    delete_coloseum, finish_castle_war, generate_coloseum, set_arena_door, set_castle_door, set_coloseum_door,
    set_coloseum_door2,
};
use crate::systems::world_event_state::{
    WorldEventContext, WorldEventSink, WorldEventTime, for_each_play_user_mut, send_notice_logged,
};
use crate::systems::world_guild::{clear_challanger, decide_winner, guild_zone_report};
use crate::systems::world_social::remove_party;
use crate::tables::mob_killed_tables::{RVRTORRE_1, RVRTORRE_2, TORRE_NOATUM1};
use crate::tables::world_event_tables::{
    DD_KINGDOMWAR_BEGIN, DD_KINGDOMWAR_END, DD_KINGDOMWAR_START, DN_CASTLE_CLOSED, DN_CASTLE_OPENED,
    DN_CASTLE_WILL_BE_CLOSED, DN_CASTLE_WILL_BE_OPEN, NN_BR_READY1, NN_BR_READY2, NN_BR_READY3, NN_BR_REWARDED,
    NN_BR_START1, NN_BR_START2, NN_BR_START3, NN_GUILD_BATTLE_NOTICE1, NN_GUILD_BATTLE_NOTICE2,
    NN_GUILD_BATTLE_NOTICE3, NN_GUILD_BATTLE_NOTICE4, NN_GUILD_BATTLE_NOTICE5, NN_GUILD_BATTLE_NOTICE6, STATE_LOCKED,
};
use crate::tables::{ESCENE_FIELD, MAX_GUILDZONE, MAX_ITEMLIST, MAX_MOB, MAX_USER, STATE_OPEN};

#[inline]
fn send_raw_notice(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, msg_id: i32) {
    if let Some(raw) = ctx.lang.get_raw(msg_id).map(<[u8]>::to_vec) {
        send_notice_logged(ctx, sink, &raw);
    }
}

fn strip_br_arena_parties(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink) {
    for_each_play_user_mut(ctx, |ctx, k| {
        if (2604..=2648).contains(&ctx.mobs[k].target_x) && (1708..=1744).contains(&ctx.mobs[k].target_y) {
            ctx.with_dispatch(|w| send_grid_mob(w, sink, k));
            if ctx.mobs[k].leader != 0 {
                remove_party(ctx, sink, k);
            }
        }
    });
}

fn process_castle_and_br(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, t: WorldEventTime) {
    if ctx.state.castle_server == 1 && t.hour == 21 {
        if ctx.state.castle_state == 0 && t.min < 5 {
            let msg = ctx.lang.format(DN_CASTLE_WILL_BE_OPEN, &[LangArg::Int(t.hour - 17)]);
            send_notice_logged(ctx, sink, &msg);
            ctx.state.castle_state = 1;
            let cs = ctx.state.castle_state;
            for_each_play_user_mut(ctx, |ctx, j| {
                ctx.with_dispatch(|w| send_client_signal_parm(w, sink, j, ESCENE_FIELD, 940, cs));
            });
        } else if ctx.state.castle_state == 1 && t.min > 5 && t.min < 10 {
            let owner = ctx.state.guild_zones[4].charge_guild;
            clear_area_guild(ctx, sink, 1036, 1672, 1144, 1764, owner);
            for &(x1, y1, x2, y2) in &[
                (1129, 1705, 1129, 1709),
                (1116, 1705, 1116, 1709),
                (1094, 1688, 1094, 1692),
                (1087, 1609, 1087, 1713),
                (1050, 1690, 1050, 1690),
                (1046, 1690, 1047, 1691),
                (1124, 1708, 1124, 1708),
            ] {
                clear_area_teleport(ctx, sink, (x1, y1, x2, y2), (1057, 1742));
            }
            set_castle_door(ctx, sink, STATE_LOCKED);
            for i in 0..3 {
                sink.on_generate_mob(i + TORRE_NOATUM1, 0, 0);
                ctx.state.live_tower[i as usize] = 1;
            }
            let msg = ctx.lang.format(DN_CASTLE_OPENED, &[LangArg::Int(t.hour - 17)]);
            send_notice_logged(ctx, sink, &msg);
            ctx.state.castle_state = 2;
        } else if ctx.state.castle_state == 2 && t.min > 50 {
            let msg = ctx.lang.format(DN_CASTLE_WILL_BE_CLOSED, &[LangArg::Int(t.hour - 17)]);
            send_notice_logged(ctx, sink, &msg);
            ctx.state.castle_state = 3;
        } else if ctx.state.castle_state == 3 && t.min > 55 {
            let msg = ctx.lang.format(DN_CASTLE_CLOSED, &[LangArg::Int(t.hour - 17)]);
            send_notice_logged(ctx, sink, &msg);
            finish_castle_war(ctx, sink);
        }
    }

    let n_srv = ctx.state.num_server_in_group;
    let newbie_srv = if n_srv > 0 { (t.mday - 1) % n_srv } else { -1 };
    if (ctx.state.test_server != 0 || ctx.state.local_server != 0 || ctx.state.server_index == newbie_srv)
        && ctx.state.br_item > 0
    {
        let (tmmin2, tmmin) = (t.min / 20, t.min % 20);
        ctx.state.br_mod = tmmin;
        ctx.state.br_grid = tmmin2;
        if t.hour == ctx.state.br_hour && ctx.state.br_state == 0 && tmmin == 0 {
            ctx.state.br_state = 1;
            let (mid, min_lv) = match tmmin2 {
                0 => (NN_BR_READY1, Some(100)),
                1 => (NN_BR_READY2, Some(200)),
                _ => (NN_BR_READY3, None),
            };
            let msg = ctx.lang.get_raw(mid).map(<[u8]>::to_vec).unwrap_or_default();
            ctx.with_dispatch(|w| send_notice_area(w, sink, &msg, 2580, 1708, 2665, 1765));
            if let Some(lo) = min_lv {
                clear_area_level(ctx, sink, (2604, 1708, 2648, 1744), (lo, 400));
            }
            strip_br_arena_parties(ctx, sink);
        } else if t.hour == ctx.state.br_hour && ctx.state.br_state == 1 && tmmin == 5 {
            set_coloseum_door(ctx, sink, STATE_LOCKED);
            ctx.state.br_state = 2;
            let (mid, min_lv) = match tmmin2 {
                0 => (NN_BR_START1, Some(100)),
                1 => (NN_BR_START2, Some(200)),
                _ => (NN_BR_START3, None),
            };
            let msg = ctx.lang.get_raw(mid).map(<[u8]>::to_vec).unwrap_or_default();
            ctx.with_dispatch(|w| send_notice_area(w, sink, &msg, 2580, 1688, 2665, 1765));
            if let Some(lo) = min_lv {
                clear_area_level(ctx, sink, (2604, 1708, 2648, 1744), (lo, 400));
            }
            set_coloseum_door(ctx, sink, STATE_LOCKED);
            strip_br_arena_parties(ctx, sink);
        } else if t.hour == ctx.state.br_hour && ctx.state.br_state == 2 && tmmin == 13 {
            if ctx.state.br_item > 0 && ctx.state.br_item < MAX_ITEMLIST as i32 {
                let it = Item::new(ctx.state.br_item as i16, Default::default());
                let rot = i32::from(ctx.rng.next_u16()) % 4;
                let ok = sink.on_create_ground_item(2621, 1726, &it, rot, 1);
                sink.on_user_log(&format!("etc,britem created {}/{ok}", ctx.state.br_item), "-system", 0);
            }
            ctx.state.br_state = 3;
            let msg = ctx.lang.get_raw(NN_BR_REWARDED).map(<[u8]>::to_vec).unwrap_or_default();
            ctx.with_dispatch(|w| send_notice_area(w, sink, &msg, 2580, 1688, 2665, 1765));
        }
        if t.hour == ctx.state.br_hour && ctx.state.br_state == 3 && tmmin >= 14 {
            set_coloseum_door(ctx, sink, STATE_OPEN);
            ctx.state.br_state = 0;
        }
    }
}

fn process_colosseum_and_battle(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, t: WorldEventTime) {
    let is_colo_hr = t.hour == ctx.state.guild_hour || t.hour == ctx.state.newbie_hour;
    let is_guild_hr = t.hour == ctx.state.guild_hour;
    if is_colo_hr && t.min >= 3 && ctx.state.colo_state == 0 {
        set_coloseum_door(ctx, sink, STATE_LOCKED);
        ctx.state.colo_state = 1;
        if t.hour == ctx.state.newbie_hour {
            ctx.state.colo_150_limit = 1;
            clear_area_level(ctx, sink, (2604, 1708, 2648, 1744), (150, 400));
        }
    } else if is_colo_hr && t.min >= 4 && ctx.state.colo_state == 1 {
        generate_coloseum(ctx, sink, if is_guild_hr { 0 } else { 5 });
        ctx.state.colo_state = 2;
    } else if is_colo_hr && t.min >= 5 && ctx.state.colo_state == 2 {
        set_coloseum_door2(ctx, sink, STATE_OPEN);
        ctx.state.colo_state = 3;
    } else if is_colo_hr && t.min >= 7 && ctx.state.colo_state == 3 {
        generate_coloseum(ctx, sink, if is_guild_hr { 1 } else { 6 });
        ctx.state.colo_state = 4;
    } else if is_colo_hr && t.min >= 9 && ctx.state.colo_state == 4 {
        let (a, b) = if is_guild_hr { (0, 1) } else { (5, 6) };
        generate_coloseum(ctx, sink, a);
        generate_coloseum(ctx, sink, b);
        ctx.state.colo_state = 5;
    } else if is_colo_hr && t.min >= 11 && ctx.state.colo_state == 5 {
        let (a, b) = if is_guild_hr { (1, 2) } else { (6, 7) };
        generate_coloseum(ctx, sink, a);
        generate_coloseum(ctx, sink, b);
        ctx.state.colo_state = 6;
    } else if is_colo_hr && t.min >= 13 && ctx.state.colo_state == 6 {
        let (a, b) = if is_guild_hr { (1, 2) } else { (6, 7) };
        generate_coloseum(ctx, sink, a);
        generate_coloseum(ctx, sink, b);
        ctx.state.colo_state = 7;
    } else if is_colo_hr && t.min >= 15 && ctx.state.colo_state == 7 {
        set_coloseum_door(ctx, sink, STATE_OPEN);
        set_coloseum_door2(ctx, sink, STATE_LOCKED);
        delete_coloseum(ctx, sink);
        ctx.state.colo_state = 8;
        ctx.state.colo_150_limit = 0;
    } else if is_colo_hr && t.min < 3 && ctx.state.colo_state == 8 {
        ctx.state.colo_state = 0;
        ctx.state.tax_changed.fill(0);
        ctx.state.colo_150_limit = 0;
    }

    if t.hour == ctx.state.newbie_hour && t.min == 54 {
        ctx.state.potion_ready = 0;
    }
    if t.hour == ctx.state.newbie_hour && t.min == 55 && ctx.state.potion_ready == 0 {
        sink.on_generate_mob(22, 0, 0);
        ctx.state.potion_ready = 1;
    }

    let mut day = ctx.state.guild_day - 1;
    if day < 0 {
        day += 7;
    }
    let fweek = if ctx.state.force_week_mode != -1 { -1 } else { t.wday };
    let (wm, fw, gd, gh) = (
        ctx.state.week_mode,
        ctx.state.force_week_mode,
        ctx.state.guild_day,
        ctx.state.guild_hour,
    );

    if wm == 0 && ((fweek == gd && t.hour >= gh) || fw == 1) {
        send_raw_notice(ctx, sink, NN_GUILD_BATTLE_NOTICE1);
        ctx.state.week_mode = 1;
    } else if wm == 1 && ((fweek == gd && t.hour >= gh && t.min > 2) || fw == 2) {
        send_raw_notice(ctx, sink, NN_GUILD_BATTLE_NOTICE2);
        clear_guild_pk_zone(ctx, sink);
        ctx.state.week_mode = 2;
        set_arena_door(ctx, sink, STATE_LOCKED);
        let max_s = ctx.state.num_guild_battle;
        let vg = ctx.state.valid_guild.clamp(0, MAX_GUILDZONE as i32);
        for n in 0..vg {
            let gz = ctx.state.guild_zones[n as usize];
            if n != 4 && gz.challange_guild != 0 && gz.charge_guild != 0 {
                summon_guild(ctx, sink, gz.charge_guild, gz.hx, gz.hy, max_s, n);
            }
        }
        for n in 0..vg {
            let gz = ctx.state.guild_zones[n as usize];
            if n != 4 && gz.challange_guild != 0 {
                summon_guild(ctx, sink, gz.challange_guild, gz.gx, gz.gy, max_s, n);
            }
        }
    } else if wm == 2 && ((fweek == gd && t.hour >= gh && t.min > 5) || fw == 3) {
        send_raw_notice(ctx, sink, NN_GUILD_BATTLE_NOTICE3);
        ctx.state.week_mode = 3;
        set_arena_door(ctx, sink, STATE_OPEN);
    } else if wm == 3 && ((fweek == gd && t.hour >= gh && t.min > 20) || fw == 4) {
        send_raw_notice(ctx, sink, NN_GUILD_BATTLE_NOTICE4);
        decide_winner(ctx, sink);
        clear_guild_pk_zone(ctx, sink);
        clear_challanger(ctx);
        sink.on_write_challanger();
        set_arena_door(ctx, sink, STATE_LOCKED);
        ctx.state.week_mode = 4;
        guild_zone_report(ctx, sink);
    } else if wm == 4 && (fweek == day || fw == 5) {
        send_raw_notice(ctx, sink, NN_GUILD_BATTLE_NOTICE5);
        ctx.state.week_mode = 5;
    } else if wm == 5 && (fweek == gd || fw == 0) {
        send_raw_notice(ctx, sink, NN_GUILD_BATTLE_NOTICE6);
        ctx.state.week_mode = 0;
        for i in 0..MAX_GUILDZONE {
            if i != 4 && ctx.state.guild_zones[i].challange_guild == 0 && ctx.state.guild_zones[i].charge_count < 4 {
                ctx.state.guild_zones[i].charge_count += 1;
            }
        }
    }
}

/// Runs periodic server clock checks for Castle, BR, Colosseum, Guild Battles, and optional RvR (`GuildProcess`).
pub fn guild_process(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, t: WorldEventTime) {
    if t.hour == 3 && ctx.state.guild_name_initialized == 0 {
        sink.on_initialize_guild_names(ctx.guild_names);
        sink.on_user_log("sys,GuildName initialized", "-system", 0);
        ctx.state.guild_name_initialized = 1;
    }
    if t.hour > 3 && ctx.state.guild_name_initialized == 1 {
        ctx.state.guild_name_initialized = 0;
    }

    process_castle_and_br(ctx, sink, t);
    process_colosseum_and_battle(ctx, sink, t);

    if ctx.state.rvr_on
        && ctx.state.newbie_event_server == 1
        && t.wday != 0
        && t.wday != 6
        && t.hour == ctx.state.rvr_hour
    {
        if ctx.state.rvr_state == 0 && t.min < 5 {
            let msg = ctx.lang.format(
                DD_KINGDOMWAR_BEGIN,
                &[LangArg::Int(5), LangArg::Int(ctx.state.server_index + 1)],
            );
            send_notice_logged(ctx, sink, &msg);
            ctx.state.rvr_state = 1;
        }
        if ctx.state.rvr_state == 1 && t.min >= 5 {
            sink.on_generate_mob(RVRTORRE_1, 0, 0);
            sink.on_generate_mob(RVRTORRE_2, 0, 0);
            send_raw_notice(ctx, sink, DD_KINGDOMWAR_START);
            ctx.state.rvr_state = 2;
            ctx.state.rvr_red_point = 0;
            ctx.state.rvr_blue_point = 0;
        }
        if ctx.state.rvr_state == 2 && t.min >= 29 {
            ctx.state.rvr_state = 3;
        }
        if ctx.state.rvr_state == 3 && t.min == 34 {
            clear_area(ctx, sink, 1020, 1916, 1286, 2178);
            for i in MAX_USER..MAX_MOB.min(ctx.mobs.len()) {
                if ctx.mobs[i].generate_index == RVRTORRE_1 || ctx.mobs[i].generate_index == RVRTORRE_2 {
                    ctx.delete_npc(sink, i, 1);
                }
            }
            send_raw_notice(ctx, sink, DD_KINGDOMWAR_END);
            ctx.state.rvr_state = 0;
            ctx.state.rvr_red_point = 0;
            ctx.state.rvr_blue_point = 0;
        }
    }
    sink.on_war_tower_guild_process(t);
}
