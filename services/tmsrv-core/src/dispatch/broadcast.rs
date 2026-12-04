//! Global, area, kingdom, guild, weather, and chief broadcasts (`SendFunc.cpp`).

#[path = "broadcast_area.rs"]
mod broadcast_area;

pub use broadcast_area::{
    send_env_effect, send_env_effect_kingdom, send_env_effect_leader, send_guild_list, send_short_signal_parm2_area,
    send_signal_parm_area,
};

use crate::packets::send_packets::{encode_message_panel, encode_standard_parm};
use crate::tables::{
    ESCENE_FIELD, MAX_GUILDZONE, MAX_SERVER, MAX_USER, MSG_MESSAGE_PANEL_OPCODE, MSG_UPDATE_WEATHER_OPCODE, USER_PLAY,
};

use super::{DispatchSink, DispatchWorld};

fn is_guild_charged(charged: &[[i32; MAX_GUILDZONE]; MAX_SERVER], guild: i32) -> Option<(i32, i32)> {
    if guild <= 0 {
        return None;
    }
    let mut found = None;
    for (srv, row) in charged.iter().enumerate() {
        for (zone, &g) in row.iter().enumerate() {
            if g != 0 && g == guild {
                found = Some((srv as i32, zone as i32));
                break;
            }
        }
    }
    found
}

/// Broadcasts panel notice to every active player (`SendFunc.cpp::SendNotice`).
pub fn send_notice(world: &mut DispatchWorld<'_>, sink: &mut dyn DispatchSink, msg: &[u8]) {
    if msg.len() >= 2 && msg[0] == b'\'' && msg[1] == b'x' {
        return;
    }
    let buf = encode_message_panel(MSG_MESSAGE_PANEL_OPCODE, 0, world.current_time, msg);
    if let Some(soa) = world.soa.as_deref() {
        for &raw in &soa.active_play_ids {
            let i = usize::from(raw);
            if i != 0 {
                let _ = sink.send_message(i, &buf, false);
            }
        }
        return;
    }
    let limit = MAX_USER.min(world.users.len());
    for (i, user) in world.users.iter().enumerate().take(limit).skip(1) {
        if user.mode == USER_PLAY {
            let _ = sink.send_message(i, &buf, false);
        }
    }
}

/// Broadcasts panel notice to all guild leaders (`SendFunc.cpp::SendNoticeChief`).
pub fn send_notice_chief(world: &mut DispatchWorld<'_>, sink: &mut dyn DispatchSink, msg: &[u8]) {
    let buf = encode_message_panel(MSG_MESSAGE_PANEL_OPCODE, 0, world.current_time, msg);
    if let Some(soa) = world.soa.as_deref() {
        for &raw in &soa.active_play_ids {
            let i = usize::from(raw);
            if i != 0 && soa.guild_level[i] == 9 && soa.guild[i] > 0 {
                let _ = sink.send_message(i, &buf, false);
            }
        }
        return;
    }
    let limit = MAX_USER.min(world.users.len()).min(world.mobs.len());
    for i in 1..limit {
        if world.users[i].mode == USER_PLAY && world.mobs[i].mob.guild_level == 9 && world.mobs[i].mob.guild > 0 {
            let _ = sink.send_message(i, &buf, false);
        }
    }
}

/// Teleports city-owning guild chiefs safely, continuing past uncharged chiefs (`SendFunc.cpp::SendSummonChief`).
pub fn send_summon_chief(world: &DispatchWorld<'_>, sink: &mut dyn DispatchSink) {
    if let Some(soa) = world.soa.as_deref() {
        for &raw in &soa.active_play_ids {
            let i = usize::from(raw);
            if soa.guild_level[i] != 9 || soa.guild[i] == 0 {
                continue;
            }
            let Some((srv, zone)) = is_guild_charged(world.charged_guild_list, i32::from(soa.guild[i])) else {
                continue;
            };
            let base_x = (7 * srv) / 5 + 317;
            let ty = 4025 - (2 * srv) % 5;
            let tx = if (srv / 5) != 0 { base_x + zone } else { base_x - zone };
            sink.on_do_teleport(i, tx, ty);
        }
        return;
    }
    let limit = MAX_USER.min(world.users.len()).min(world.mobs.len());
    for i in 0..limit {
        if world.users[i].mode != USER_PLAY || world.mobs[i].mob.guild_level != 9 {
            continue;
        }
        let guild = i32::from(world.mobs[i].mob.guild);
        let Some((srv, zone)) = is_guild_charged(world.charged_guild_list, guild) else {
            continue;
        };
        let base_x = (7 * srv) / 5 + 317;
        let ty = 4025 - (2 * srv) % 5;
        let tx = if (srv / 5) != 0 { base_x + zone } else { base_x - zone };
        sink.on_do_teleport(i, tx, ty);
    }
}

/// Sends panel notice to players inside `[x1..=x2, y1..=y2]` (`SendFunc.cpp::SendNoticeArea`).
pub fn send_notice_area(
    world: &mut DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    msg: &[u8],
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
) {
    let buf = encode_message_panel(MSG_MESSAGE_PANEL_OPCODE, 0, world.current_time, msg);
    if let Some(soa) = world.soa.as_deref() {
        for &raw in &soa.active_play_ids {
            let i = usize::from(raw);
            if i != 0 && soa.pos_x[i] >= x1 && soa.pos_x[i] <= x2 && soa.pos_y[i] >= y1 && soa.pos_y[i] <= y2 {
                let _ = sink.send_message(i, &buf, false);
            }
        }
        return;
    }
    let limit = MAX_USER.min(world.users.len()).min(world.mobs.len());
    for i in 1..limit {
        let m = &world.mobs[i];
        if world.users[i].mode == USER_PLAY
            && m.target_x >= x1
            && m.target_x <= x2
            && m.target_y >= y1
            && m.target_y <= y2
        {
            let _ = sink.send_message(i, &buf, false);
        }
    }
}

/// Sends panel notice to online members of `guild` (`SendFunc.cpp::SendGuildNotice`).
pub fn send_guild_notice(world: &mut DispatchWorld<'_>, sink: &mut dyn DispatchSink, guild: i32, msg: &[u8]) {
    let buf = encode_message_panel(MSG_MESSAGE_PANEL_OPCODE, 0, world.current_time, msg);
    if let Some(soa) = world.soa.as_deref() {
        for &raw in &soa.active_play_ids {
            let i = usize::from(raw);
            if i != 0 && i32::from(soa.guild[i]) == guild {
                let _ = sink.send_message(i, &buf, false);
            }
        }
        return;
    }
    let limit = MAX_USER.min(world.users.len()).min(world.mobs.len());
    for i in 1..limit {
        if world.users[i].mode == USER_PLAY && i32::from(world.mobs[i].mob.guild) == guild {
            let _ = sink.send_message(i, &buf, false);
        }
    }
}

/// Sends raw packet to all active players except `conn` (`SendFunc.cpp::SyncMulticast`).
pub fn sync_multicast(world: &DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize, msg: &[u8], b_send: i32) {
    let flush = b_send != 0;
    if let Some(soa) = world.soa.as_deref() {
        for &raw in &soa.active_play_ids {
            let i = usize::from(raw);
            if i != conn {
                let _ = sink.send_message(i, msg, flush);
            }
        }
        return;
    }
    let limit = MAX_USER.min(world.users.len());
    for (i, user) in world.users.iter().enumerate().take(limit) {
        if user.mode == USER_PLAY && i != conn {
            let _ = sink.send_message(i, msg, flush);
        }
    }
}

/// Sends raw packet to realm/kingdom players except `conn` (`SendFunc.cpp::SyncKingdomMulticast`).
pub fn sync_kingdom_multicast(
    world: &DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    conn: usize,
    kingdom: i32,
    msg: &[u8],
    b_send: i32,
) {
    let flush = b_send != 0;
    if let Some(soa) = world.soa.as_deref() {
        for &raw in &soa.active_play_ids {
            let i = usize::from(raw);
            if i != conn && i32::from(soa.clan[i]) == kingdom && soa.king_chat[i] == 0 {
                let _ = sink.send_message(i, msg, flush);
            }
        }
        return;
    }
    let limit = MAX_USER.min(world.users.len()).min(world.mobs.len());
    for i in 0..limit {
        if world.users[i].mode == USER_PLAY
            && i != conn
            && i32::from(world.mobs[i].mob.clan) == kingdom
            && world.users[i].king_chat == 0
        {
            let _ = sink.send_message(i, msg, flush);
        }
    }
}

/// Broadcasts weather state (`16B`) to all active sockets (`SendFunc.cpp::SendWeather`).
pub fn send_weather(world: &DispatchWorld<'_>, sink: &mut dyn DispatchSink) {
    let buf = encode_standard_parm(
        MSG_UPDATE_WEATHER_OPCODE,
        ESCENE_FIELD,
        world.current_time,
        world.current_weather,
    );
    if let Some(soa) = world.soa.as_deref() {
        for &raw in &soa.active_play_ids {
            let i = usize::from(raw);
            if soa.sock_active[i] && !sink.send_message(i, &buf, false) {
                sink.on_close_user(i);
            }
        }
        return;
    }
    let limit = MAX_USER.min(world.users.len());
    for (i, user) in world.users.iter().enumerate().take(limit) {
        if user.mode == USER_PLAY && user.sock_active && !sink.send_message(i, &buf, false) {
            sink.on_close_user(i);
        }
    }
}

/// Broadcasts raw packet inside map block `(tx, ty)` (128×128 coarse tiles) (`MapaMulticast`).
pub fn mapa_multicast(
    world: &DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    tx: i32,
    ty: i32,
    msg: &[u8],
    b_send: i32,
) {
    let flush = b_send != 0;
    if let Some(soa) = world.soa.as_deref() {
        for &raw in &soa.active_play_ids {
            let i = usize::from(raw);
            if i != 0 && (soa.pos_x[i] / 128) == tx && (soa.pos_y[i] / 128) == ty {
                let _ = sink.send_message(i, msg, flush);
            }
        }
        return;
    }
    let limit = MAX_USER.min(world.users.len()).min(world.mobs.len());
    for i in 1..limit {
        if world.users[i].mode == USER_PLAY
            && (world.mobs[i].target_x / 128) == tx
            && (world.mobs[i].target_y / 128) == ty
        {
            let _ = sink.send_message(i, msg, flush);
        }
    }
}

/// Broadcasts raw packet inside `[x1..=x2, y1..=y2]` fixing C++'s `TargetY <= x2` bug (`SendMessageArea`).
#[allow(clippy::too_many_arguments)]
pub fn send_message_area(
    world: &DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    msg: &[u8],
    b_send: i32,
) {
    let flush = b_send != 0;
    if let Some(soa) = world.soa.as_deref() {
        for &raw in &soa.active_play_ids {
            let i = usize::from(raw);
            if soa.pos_x[i] >= x1 && soa.pos_x[i] <= x2 && soa.pos_y[i] >= y1 && soa.pos_y[i] <= y2 {
                let _ = sink.send_message(i, msg, flush);
            }
        }
        return;
    }
    let limit = MAX_USER.min(world.users.len()).min(world.mobs.len());
    for i in 0..limit {
        let m = &world.mobs[i];
        if world.users[i].mode == USER_PLAY
            && m.target_x >= x1
            && m.target_x <= x2
            && m.target_y >= y1
            && m.target_y <= y2
        {
            let _ = sink.send_message(i, msg, flush);
        }
    }
}
