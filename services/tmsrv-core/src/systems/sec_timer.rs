//! Primary 1-second server tick heartbeat (`ProcessSecMinTimer.cpp::ProcessSecTimer`).

use crate::dispatch::broadcast::{send_env_effect, send_env_effect_kingdom};
use crate::dispatch::unicast::{send_score, send_set_hp_mp};
use crate::systems::scheduled_events::{process_rune_quest_portals, process_scheduled_world_events};
use crate::systems::sec_timer_helpers::{
    apply_hp, apply_mp, check_idle, process_pista4_hazards, process_premium_item_dates,
};
use crate::systems::sec_timer_phases::{
    process_billing_and_autosave, process_sec_events_4s, process_secret_room_and_quests, process_shutdown_tick,
};
use crate::systems::sec_timer_state::{
    SecTimerContext, SecTimerSink, SecTimerTime, close_user_slot, for_each_active_user, for_each_play_user_st,
};
use crate::systems::world_area::{do_recall, send_damage, send_damage_kingdom};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::item_tables::{CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_SCELESTIAL};
use crate::tables::sec_timer_tables::{QUEST_FLAG_GUARDS, REINO_BLUE, REINO_RED, USER_SAVING4QUIT};
use crate::tables::{MAX_USER, USER_PLAY};

fn flush_and_hp_step(ctx: &mut SecTimerContext<'_, '_>, sink: &mut dyn SecTimerSink, sec: u32) {
    for_each_active_user(ctx, |ctx, bb| {
        if ctx.world.users[bb].mode != 0
            && ctx.world.users[bb].send_pos != 0
            && !sink.on_flush_socket(ctx.world.users, bb)
        {
            let acc = String::from_utf8_lossy(cstr_bytes(&ctx.world.users[bb].account_name)).into_owned();
            sink.on_user_log(
                &format!(
                    "err,send fail close {}/{} {}/{}",
                    bb, ctx.world.users[bb].sock_fd, ctx.world.users[bb].send_pos, ctx.world.users[bb].sent_pos
                ),
                &acc,
                ctx.world.users[bb].ip,
            );
            close_user_slot(ctx, sink, bb);
        }
        let (mx, my) = (ctx.world.mobs[bb].target_x / 128, ctx.world.mobs[bb].target_y / 128);
        let in_pesa = (mx == 9 && my == 1) || (mx == 8 && my == 2) || (mx == 10 && my == 2);
        let cm = ctx.world.mobs[bb].extra.class_master;
        if in_pesa
            && (cm == CLASS_MASTER_CELESTIAL || cm == CLASS_MASTER_CELESTIAL_CS || cm == CLASS_MASTER_SCELESTIAL)
            && i32::from(ctx.world.mobs[bb].mob.current_score.level) >= 180
        {
            do_recall(ctx.world, sink, bb);
        }
        process_rune_quest_portals(ctx, sink, bb);
    });
    process_secret_room_and_quests(ctx, sink, sec);
}

/// Executes one 1-second server tick (`ProcessSecMinTimer.cpp::ProcessSecTimer`).
pub fn process_sec_timer(ctx: &mut SecTimerContext<'_, '_>, sink: &mut dyn SecTimerSink, now: SecTimerTime) {
    if process_shutdown_tick(ctx, sink) {
        return;
    }
    ctx.state.sec_counter = ctx.state.sec_counter.wrapping_add(1);
    ctx.world.state.current_time = sink.on_tick_count();
    let sec = ctx.state.sec_counter;

    if !sec.is_multiple_of(120) {
        sink.on_read_macblock();
    }
    process_billing_and_autosave(ctx, sink);
    flush_and_hp_step(ctx, sink, sec);

    if sec.is_multiple_of(120) {
        process_premium_item_dates(ctx, sink, now);
    }
    if sec.is_multiple_of(2) {
        for_each_play_user_st(ctx, |ctx, i| {
            if ctx.world.users[i].mode != USER_PLAY || ctx.world.mobs[i].mob.current_score.hp <= 0 {
                return;
            }
            ctx.world.users[i].unk_2688 = 0;
            if apply_hp(ctx, i) {
                let _ = apply_mp(ctx, i);
                ctx.world.with_dispatch(|w| send_score(w, sink, i));
            } else if apply_mp(ctx, i) {
                ctx.world.with_dispatch(|w| send_set_hp_mp(w, sink, i));
            }
        });
    }
    if sec.is_multiple_of(20) {
        for_each_play_user_st(ctx, |ctx, i| {
            if ctx.world.users[i].mode != USER_PLAY || ctx.world.mobs[i].mob.current_score.hp <= 0 {
                return;
            }
            let inc = i32::from(ctx.world.mobs[i].mob.base_score.level) + 30;
            ctx.world.users[i].req_hp += inc;
            ctx.world.users[i].req_mp += inc;
            if apply_hp(ctx, i) {
                let _ = apply_mp(ctx, i);
                ctx.world.with_dispatch(|w| send_score(w, sink, i));
            } else if apply_mp(ctx, i) {
                ctx.world.with_dispatch(|w| send_set_hp_mp(w, sink, i));
            }
        });
    }
    if sec.is_multiple_of(2) {
        process_scheduled_world_events(ctx, sink, now);
        sink.on_process_decay_item();
    }
    if sec.is_multiple_of(4) {
        process_sec_events_4s(ctx, sink);
    }
    sink.on_castle_zakum_sec_timer();

    let (sec16, sec32) = ((sec % 16) as i32, (sec % 32) as i32);
    for_each_active_user(ctx, |ctx, i| {
        let mode = ctx.world.users[i].mode;
        if (i as i32 % 32) == sec32 && mode != 0 && mode != USER_SAVING4QUIT {
            check_idle(ctx, sink, i);
        }
        if (i as i32 % 16) == sec16
            && ctx.world.mobs[i].mob.current_score.hp > 0
            && ctx.world.users[i].mode == USER_PLAY
        {
            sink.on_regen_mob(i);
            sink.on_process_affect(i);
        }
        for &(flag, x1, y1, x2, y2) in &QUEST_FLAG_GUARDS {
            let (tx, ty) = (ctx.world.mobs[i].target_x, ctx.world.mobs[i].target_y);
            if ctx.world.mobs[i].quest_flag != flag
                && tx > x1
                && ty > y1
                && tx < x2
                && ty < y2
                && i32::from(ctx.world.mobs[i].mob.base_score.level) < 1000
            {
                do_recall(ctx.world, sink, i);
            }
        }
    });

    if ctx.world.state.br_state == 2
        && (MAX_USER as i32 % 8) == sec16
        && ctx.world.state.br_item > 0
        && ctx.world.state.br_mod >= 7
    {
        let (y_top, y_bot) = if ctx.world.state.br_mod < 9 {
            (1711, 1739)
        } else {
            (1718, 1733)
        };
        send_damage(ctx.world, sink, 2608, 1708, 2622, y_top);
        send_damage(ctx.world, sink, 2608, y_bot, 2622, 1743);
        ctx.world.with_dispatch(|w| {
            send_env_effect(w, sink, 2608, 1708, 2622, y_top, 32, 0);
            send_env_effect(w, sink, 2608, y_bot, 2622, 1743, 32, 0);
        });
    }
    if sec.is_multiple_of(6) {
        for &(x1, y1, x2, y2, clan) in &[
            (1050, 2108, 1070, 2146, REINO_BLUE),
            (1066, 2133, 1098, 2146, REINO_BLUE),
            (1230, 1947, 1245, 1988, REINO_RED),
            (1204, 1948, 1231, 1962, REINO_RED),
        ] {
            ctx.world
                .with_dispatch(|w| send_env_effect_kingdom(w, sink, x1, y1, x2, y2, 32, 0, clan));
            send_damage_kingdom(ctx.world, sink, x1, y1, x2, y2, clan);
        }
    }
    if sec.is_multiple_of(5) {
        process_pista4_hazards(ctx, sink);
    }

    if ctx.world.use_soa && ctx.soa.is_some() {
        let n = ctx.soa.as_deref().map_or(0, |s| s.active_merc_ids.len());
        for idx in 0..n {
            if let Some(k) = ctx.soa.as_deref().and_then(|s| s.active_merc_ids.get(idx).copied()) {
                let (ren, reb, gen_idx) = (
                    ctx.state.mob_merc[k].renew_time,
                    ctx.state.mob_merc[k].reborn_time,
                    ctx.state.mob_merc[k].generate_index,
                );
                if ren != 0 && reb != 0 && gen_idx != 0 {
                    if (sec as i32) % ren == 0 {
                        ctx.state.mob_merc[k].stock = ctx.state.mob_merc[k].max_stock;
                    }
                    if (sec as i32) % reb == 0 {
                        sink.on_generate_mob(gen_idx, 0, 0);
                    }
                }
            }
        }
    } else {
        for m in &mut ctx.state.mob_merc {
            if m.renew_time == 0 || m.reborn_time == 0 || m.generate_index == 0 {
                continue;
            }
            if (sec as i32) % m.renew_time == 0 {
                m.stock = m.max_stock;
            }
            if (sec as i32) % m.reborn_time == 0 {
                sink.on_generate_mob(m.generate_index, 0, 0);
            }
        }
    }
    sink.on_npc_movement_tick((sec % 6) as i32 + MAX_USER as i32);
    sink.on_mob_combat_tick((sec % 4) as i32, sec16);
}
