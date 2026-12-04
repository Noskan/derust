//! Core pure session lookups, crown cleanup, math helpers, and account/handoff utils (`Server.cpp`).

#[path = "session_crown.rs"]
mod session_crown;

pub use session_crown::clear_crown;

use dbsrv_core::protocol::account_types::SelChar;
use dbsrv_core::protocol::types::{Item, ItemHandoff};
use dbsrv_core::protocol::{ACCOUNTNAME_LENGTH, MOB_PER_ACCOUNT};

use crate::dispatch::unicast::{send_client_message, send_score};
use crate::entities::progression::compute_mob_current_score;
use crate::systems::affect::{set_req_hp as affect_set_req_hp, set_req_mp as affect_set_req_mp};
use crate::systems::session_lifecycle::char_logout;
use crate::systems::session_state::{SessionContext, SessionSink};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::db_message_tables::{MAX_FAIL_ACCOUNT, MAX_ITEM_HANDOFF, NN_BAD_NETWORK_PACKETS};
use crate::tables::sec_timer_tables::USER_EMPTY;
use crate::tables::{MAX_USER, MOB_EMPTY, USER_PLAY};

#[inline]
pub fn is_imple(_user: usize) -> bool {
    false
}

/// Returns integer angle in `0..=3600` (`Server.cpp::GetAngle`).
#[must_use]
pub fn get_angle(x: i32, y: i32) -> i32 {
    if x == 0 || y == 0 {
        return 0;
    }
    let tangle = f64::from(y as f32).atan2(f64::from(x as f32));
    let mut angle = ((tangle * 3600.0) / 6.283_184) as i32;
    if angle < 0 {
        angle += 3600;
    }
    if angle > 3600 {
        angle -= 3600;
    }
    angle
}

/// Returns capped integer Euclidean step length `0..=100` (`Server.cpp::GetLength`).
#[must_use]
pub fn get_length(x: i32, y: i32) -> i32 {
    let valx = (x * x) as f32;
    let valy = (y * y) as f32;
    let valxy = valx + valy;
    if valxy > 100.0 {
        return 100;
    }
    if valxy <= 0.0 {
        return 0;
    }
    f64::from(valxy).sqrt() as i32
}

/// Returns `1` if character selection is exempt under `FREEEXP` (`Server.cpp::IsFree`).
#[must_use]
pub fn is_free(sel: &SelChar, free_exp: i32) -> i32 {
    if free_exp <= 0 {
        return 1;
    }
    for i in 0..MOB_PER_ACCOUNT {
        let lvl = i32::from(sel.score[i].level);
        if sel.mob_name[i][0] != 0 && lvl >= free_exp && lvl < 999 {
            return 1;
        }
    }
    0
}

/// Records a failed login account name in the 16-entry log table (`Server.cpp::AddFailAccount`).
pub fn add_fail_account(ctx: &mut SessionContext<'_, '_>, account: &[u8]) {
    let end = account.iter().position(|&b| b == 0).unwrap_or(account.len()).min(15);
    for slot in &mut ctx.session.fail_account {
        if slot[0] == 0 {
            slot.fill(0);
            slot[..end].copy_from_slice(&account[..end]);
            return;
        }
    }
}

/// Counts recent login failures matching `account` (`Server.cpp::CheckFailAccount`).
#[must_use]
pub fn check_fail_account(ctx: &SessionContext<'_, '_>, account: &[u8]) -> i32 {
    let key = cstr_bytes(account);
    let mut num = 0;
    for slot in &ctx.session.fail_account[..MAX_FAIL_ACCOUNT] {
        if slot[0] != 0 && cstr_bytes(slot) == key {
            num += 1;
        }
    }
    num
}

/// Finds connected user index matching `sock` (`Server.cpp::GetUserFromSocket`).
#[must_use]
pub fn get_user_from_socket(ctx: &SessionContext<'_, '_>, sock: i32) -> usize {
    if sock == 0 {
        return 0;
    }
    if ctx.world.use_soa
        && let Some(soa) = ctx.soa.as_deref()
    {
        if let Some(pos) = soa.active_sock_fds.iter().position(|&fd| fd == sock) {
            return usize::from(soa.active_user_ids[pos]);
        }
        return 0;
    }
    let n = MAX_USER.min(ctx.world.users.len());
    for (i, user) in ctx.world.users.iter().enumerate().take(n).skip(1) {
        if user.sock_fd == sock {
            return i;
        }
    }
    0
}

/// Finds first `USER_EMPTY` session slot in `1..MAX_USER` (`Server.cpp::GetEmptyUser`).
#[must_use]
pub fn get_empty_user(ctx: &SessionContext<'_, '_>) -> usize {
    if ctx.world.use_soa
        && let Some(soa) = ctx.soa.as_deref()
    {
        if soa.first_empty_hint > 0 && soa.modes.get(soa.first_empty_hint).copied() == Some(USER_EMPTY) {
            return soa.first_empty_hint;
        }
        for (i, &m) in soa.modes.iter().enumerate().skip(1) {
            if m == USER_EMPTY {
                return i;
            }
        }
        return 0;
    }
    let n = MAX_USER.min(ctx.world.users.len());
    for (i, user) in ctx.world.users.iter().enumerate().take(n).skip(1) {
        if user.mode == USER_EMPTY {
            return i;
        }
    }
    0
}

/// Finds online player slot by character name or `+ACCOUNT` uppercase lookup (`Server.cpp::GetUserByName`).
#[must_use]
pub fn get_user_by_name(ctx: &SessionContext<'_, '_>, name: &mut [u8]) -> usize {
    let by_acc = name.first().copied() == Some(b'+');
    let needle = if by_acc {
        let end = name[1..].iter().position(|&b| b == 0).unwrap_or(name.len() - 1);
        for b in &mut name[1..1 + end] {
            *b = b.to_ascii_uppercase();
        }
        cstr_bytes(&name[1..])
    } else {
        cstr_bytes(name)
    };
    if ctx.world.use_soa
        && let Some(soa) = ctx.soa.as_deref()
    {
        if by_acc {
            for (pos, acc) in soa.active_play_acc.iter().enumerate() {
                if cstr_bytes(acc) == needle {
                    return usize::from(soa.active_play_ids[pos]);
                }
            }
        } else {
            for (pos, mname) in soa.active_play_mob.iter().enumerate() {
                if cstr_bytes(mname) == needle {
                    return usize::from(soa.active_play_ids[pos]);
                }
            }
        }
        return 0;
    }
    let check = |i: usize| -> bool {
        if ctx.world.mobs[i].mode == MOB_EMPTY || ctx.world.users[i].mode != USER_PLAY {
            return false;
        }
        let hay = if by_acc {
            cstr_bytes(&ctx.world.users[i].account_name)
        } else {
            cstr_bytes(&ctx.world.mobs[i].mob.mob_name)
        };
        hay == needle
    };
    let n = MAX_USER.min(ctx.world.users.len()).min(ctx.world.mobs.len());
    for i in 1..n {
        if check(i) {
            return i;
        }
    }
    0
}

/// Accumulates anti-cheat error score and forces `CharLogOut` at `2_000_000_000` (`Server.cpp::AddCrackError`).
pub fn add_crack_error(
    ctx: &mut SessionContext<'_, '_>,
    sink: &mut dyn SessionSink,
    conn: usize,
    val: i32,
    kind: i32,
) -> bool {
    if conn >= MAX_USER || conn >= ctx.world.users.len() {
        return false;
    }
    if kind != 3 && kind != 8 && kind != 15 {
        let acc = String::from_utf8_lossy(cstr_bytes(&ctx.world.users[conn].account_name)).into_owned();
        sink.on_user_log(
            &format!("cra point: {val}  type: {kind}"),
            &acc,
            ctx.world.users[conn].ip,
        );
    }
    ctx.world.users[conn].num_error = ctx.world.users[conn].num_error.wrapping_add(val);
    if ctx.world.users[conn].num_error >= 2_000_000_000 {
        if let Some(raw) = ctx.world.lang.get_raw(NN_BAD_NETWORK_PACKETS).map(<[u8]>::to_vec) {
            ctx.world.with_dispatch(|w| send_client_message(w, sink, conn, &raw));
        }
        char_logout(ctx, sink, conn);
        let acc = String::from_utf8_lossy(cstr_bytes(&ctx.world.users[conn].account_name)).into_owned();
        sink.on_user_log(&format!("cra char logout type: {kind}"), &acc, ctx.world.users[conn].ip);
        return true;
    }
    false
}

/// Appends item provenance record to destination user's bounded handoff buffer (`Server.cpp::AddItemHandoff`).
pub fn add_item_handoff(
    ctx: &mut SessionContext<'_, '_>,
    sink: &mut dyn SessionSink,
    to: usize,
    from: usize,
    from_carry: i32,
    item: &Item,
) {
    if to >= MAX_USER || from >= MAX_USER || to >= ctx.session.ext.len() || from >= ctx.world.users.len() {
        return;
    }
    if ctx.session.ext[to].handoff_count >= MAX_ITEM_HANDOFF {
        let acc = String::from_utf8_lossy(cstr_bytes(&ctx.world.users[to].account_name)).into_owned();
        sink.on_user_log("err,item handoff full", &acc, ctx.world.users[to].ip);
        ctx.session.ext[to].handoffs.copy_within(1..MAX_ITEM_HANDOFF, 0);
        ctx.session.ext[to].handoff_count = MAX_ITEM_HANDOFF - 1;
    }
    let idx = ctx.session.ext[to].handoff_count;
    ctx.session.ext[to].handoff_count += 1;
    let mut from_acc = [0u8; ACCOUNTNAME_LENGTH];
    from_acc.copy_from_slice(&ctx.world.users[from].account_name[..ACCOUNTNAME_LENGTH]);
    ctx.session.ext[to].handoffs[idx] = ItemHandoff {
        from_account: from_acc,
        from_char: 0,
        from_carry,
        item: *item,
    };
}

/// Drains queued handoffs into `(count, out)` (`Server.cpp::TakeHandoffs`).
pub fn take_handoffs(ctx: &mut SessionContext<'_, '_>, conn: usize) -> (i32, [ItemHandoff; MAX_ITEM_HANDOFF]) {
    let cnt = ctx.session.ext[conn].handoff_count.min(MAX_ITEM_HANDOFF);
    let out = ctx.session.ext[conn].handoffs;
    ctx.session.ext[conn].handoff_count = 0;
    (cnt as i32, out)
}

pub fn set_req_hp(ctx: &mut SessionContext<'_, '_>, conn: usize) {
    affect_set_req_hp(ctx.world.users, ctx.world.mobs, conn);
}

pub fn set_req_mp(ctx: &mut SessionContext<'_, '_>, conn: usize) {
    affect_set_req_mp(ctx.world.users, ctx.world.mobs, conn);
}

fn clear_affect_kind(ctx: &mut SessionContext<'_, '_>, sink: &mut dyn SessionSink, conn: usize, kind: u8) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.world.mobs.len() {
        return;
    }
    let mut cleared = false;
    for af in &mut ctx.world.mobs[conn].affect {
        if af.kind == kind {
            *af = Default::default();
            cleared = true;
            break;
        }
    }
    if cleared {
        compute_mob_current_score(
            &mut ctx.world.mobs[conn],
            conn,
            ctx.world.users,
            &[],
            ctx.world.item_list,
            ctx.world.use_soa,
        );
        ctx.world.with_dispatch(|w| send_score(w, sink, conn));
    }
}

/// Removes affect type `28` (Hide) (`Server.cpp::DoRemoveHide`).
pub fn do_remove_hide(ctx: &mut SessionContext<'_, '_>, sink: &mut dyn SessionSink, conn: usize) {
    clear_affect_kind(ctx, sink, conn, 28);
}

/// Removes affect type `24` (Samaritano) (`Server.cpp::DoRemoveSamaritano`).
pub fn do_remove_samaritano(ctx: &mut SessionContext<'_, '_>, sink: &mut dyn SessionSink, conn: usize) {
    clear_affect_kind(ctx, sink, conn, 24);
}
