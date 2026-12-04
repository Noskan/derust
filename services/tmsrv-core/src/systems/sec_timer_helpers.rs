//! Per-tick HP/MP application, idle timeout eviction, item expiration, and Pista +4 hazards.

use dbsrv_core::protocol::types::Item;

use crate::dispatch::broadcast::send_env_effect_leader;
use crate::dispatch::unicast::send_item;
use crate::entities::progression::compute_mob_current_score;
use crate::items::date::{ItemDate, check_fairy_date, check_item_date_at};
use crate::netguard::NetGuard;
use crate::systems::sec_timer_state::{
    SecTimerContext, SecTimerSink, SecTimerTime, close_user_slot, for_each_play_user_st,
};
use crate::systems::world_area::send_damage_leader;
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::sec_timer_tables::{PISTA4_HAZARD_RECTS, USER_ACCEPT, USER_LOGIN};
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{ITEM_PLACE_EQUIP, MAX_USER, USER_PLAY};

/// Applies up to `2000` queued HP recovery toward `req_hp` (`Server.cpp::ApplyHp`).
pub fn apply_hp(ctx: &mut SecTimerContext<'_, '_>, conn: usize) -> bool {
    if conn >= MAX_USER || conn >= ctx.world.users.len() || conn >= ctx.world.mobs.len() {
        return false;
    }
    let max_hp = ctx.world.mobs[conn].mob.current_score.max_hp;
    if ctx.world.users[conn].req_hp > max_hp {
        ctx.world.users[conn].req_hp = max_hp;
    }
    let mut hp = ctx.world.mobs[conn].mob.current_score.hp;
    let req = ctx.world.users[conn].req_hp;
    if req <= hp {
        return false;
    }
    let diff = (req - hp).min(2000);
    hp = hp.saturating_add(diff).min(2_000_000_000).min(req);
    ctx.world.mobs[conn].mob.current_score.hp = hp;
    true
}

/// Applies up to `2000` queued MP recovery toward `req_mp` (`Server.cpp::ApplyMp`).
pub fn apply_mp(ctx: &mut SecTimerContext<'_, '_>, conn: usize) -> bool {
    if conn >= MAX_USER || conn >= ctx.world.users.len() || conn >= ctx.world.mobs.len() {
        return false;
    }
    let max_mp = ctx.world.mobs[conn].mob.current_score.max_mp;
    if ctx.world.users[conn].req_mp > max_mp {
        ctx.world.users[conn].req_mp = max_mp;
    }
    let mut mp = ctx.world.mobs[conn].mob.current_score.mp;
    let req = ctx.world.users[conn].req_mp;
    if req <= mp {
        return false;
    }
    let diff = (req - mp).min(2000);
    mp = mp.saturating_add(diff).min(2_000_000_000).min(req);
    ctx.world.mobs[conn].mob.current_score.mp = mp;
    true
}

/// Disconnects stalled login attempts (`> 60` ticks) and idle players (`> 720` ticks) (`Server.cpp::CheckIdle`).
pub fn check_idle(ctx: &mut SecTimerContext<'_, '_>, sink: &mut dyn SecTimerSink, conn: usize) {
    if conn >= MAX_USER || conn >= ctx.world.users.len() {
        return;
    }
    let ser = ctx.state.sec_counter as i32;
    let lst = ctx.world.users[conn].last_receive_time;
    if lst > ser || lst < ser - 1440 {
        ctx.world.users[conn].last_receive_time = ser;
    }
    let mode = ctx.world.users[conn].mode;
    let accept_or_login = mode == USER_ACCEPT || mode == USER_LOGIN;
    if NetGuard::is_login_expired(accept_or_login, ctx.state.sec_counter, ctx.world.users[conn].accept_sec) {
        let acc = String::from_utf8_lossy(cstr_bytes(&ctx.world.users[conn].account_name)).into_owned();
        let ip = ctx.world.users[conn].ip;
        sink.on_user_log(
            &format!("sys,disconnect login timeout mode:{mode} conn:{conn}"),
            &acc,
            ip,
        );
        close_user_slot(ctx, sink, conn);
        return;
    }
    if lst < ser - 720 {
        let logged_last = ctx.world.users[conn].last_receive_time;
        let acc = String::from_utf8_lossy(cstr_bytes(&ctx.world.users[conn].account_name)).into_owned();
        sink.on_user_log(
            &format!("sys,disconnect last:{logged_last} server:{ser} mode:{mode} conn:{conn}"),
            &acc,
            0,
        );
        close_user_slot(ctx, sink, conn);
    }
}

/// Expires timed mounts, costumes, fairies, and XP stones every `120` seconds (`ProcessSecMinTimer.cpp:279-325`).
pub(crate) fn process_premium_item_dates(
    ctx: &mut SecTimerContext<'_, '_>,
    sink: &mut dyn SecTimerSink,
    now: SecTimerTime,
) {
    let today = ItemDate {
        year: now.year,
        month: now.month,
        day: now.mday,
    };
    for_each_play_user_st(ctx, |ctx, user| {
        if ctx.world.users[user].mode != USER_PLAY {
            return;
        }
        for &(slot, lo, hi) in &[(14usize, 3980i16, 3989i16), (12usize, 4150i16, 4188i16)] {
            let it = ctx.world.mobs[user].mob.equip[slot];
            if (lo..=hi).contains(&it.index) && check_item_date_at(&it, today) {
                sink.on_user_log(&format!("etc,premium item end {}", it.index), "-system", 0);
                ctx.world.mobs[user].mob.equip[slot] = Item::empty();
                ctx.world
                    .with_dispatch(|w| send_item(w, sink, user, ITEM_PLACE_EQUIP, slot as i32, &Item::empty()));
            }
        }
        if (3900..=3913).contains(&ctx.world.mobs[user].mob.equip[13].index) {
            check_fairy_date(&mut ctx.world.mobs[user].mob.equip[13]);
            let fcopy = ctx.world.mobs[user].mob.equip[13];
            ctx.world
                .with_dispatch(|w| send_item(w, sink, user, ITEM_PLACE_EQUIP, 13, &fcopy));
            compute_mob_current_score(
                &mut ctx.world.mobs[user],
                user,
                ctx.world.users,
                &[],
                ctx.world.item_list,
                ctx.world.use_soa,
            );
        }
        for slot in [60usize, 61usize] {
            let it = ctx.world.mobs[user].mob.carry[slot];
            if it.index == 3467 && check_item_date_at(&it, today) {
                ctx.world.mobs[user].mob.carry[slot] = Item::empty();
                ctx.world
                    .with_dispatch(|w| send_item(w, sink, user, ITEM_PLACE_CARRY, slot as i32, &Item::empty()));
            }
        }
    });
}

/// Applies all 44 Pista +4 labyrinth environmental hazards (`ProcessSecMinTimer.cpp:518-608`).
pub(crate) fn process_pista4_hazards(ctx: &mut SecTimerContext<'_, '_>, sink: &mut dyn SecTimerSink) {
    for &[x1, y1, x2, y2] in &PISTA4_HAZARD_RECTS {
        ctx.world
            .with_dispatch(|w| send_env_effect_leader(w, sink, x1, y1, x2, y2, 32, 0));
        send_damage_leader(ctx.world, sink, x1, y1, x2, y2);
    }
}
