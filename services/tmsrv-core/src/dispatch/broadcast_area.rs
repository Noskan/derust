//! Area, environmental effect, and guild relation broadcasts (`SendFunc.cpp`).

use crate::loaders::language::LangArg;
use crate::packets::send_packets::encode_env_effect;
use crate::tables::{
    ESCENE_FIELD, MAX_USER, MSG_ENV_EFFECT_OPCODE, NN_NO_GUILD_MEMBERS, SN_ALLY_FROM_S, SN_ALLY_TO_S, SN_WAR_FROM_S,
    SN_WAR_TO_S, SN_YOUR_ARE_AT_WAR, USER_PLAY,
};

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_client_message, send_client_signal_parm, send_client_signal_short_parm2};
use crate::dispatch::{DispatchSink, DispatchWorld};

/// Emits visual environment effect over box center (`SendFunc.cpp::SendEnvEffect`).
#[allow(clippy::too_many_arguments)]
pub fn send_env_effect(
    world: &mut DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    effect: i16,
    effect_parm: i16,
) {
    let mut buf = encode_env_effect(
        MSG_ENV_EFFECT_OPCODE,
        ESCENE_FIELD,
        world.current_time,
        x1 as i16,
        y1 as i16,
        x2 as i16,
        y2 as i16,
        effect,
        effect_parm,
    );
    grid_multicast_pos(world, sink, x1 + (x2 - x1) / 2, y1 + (y2 - y1) / 2, &mut buf, 0);
}

/// Emits environment effect only if non-`clan` players stand inside `[x1..x2, y1..y2]` (`SendEnvEffectKingdom`).
#[allow(clippy::too_many_arguments)]
pub fn send_env_effect_kingdom(
    world: &mut DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    effect: i16,
    effect_parm: i16,
    clan: i32,
) {
    let mut have_user = false;
    'scan: for x in x1..x2 {
        for y in y1..y2 {
            let tmob = usize::from(world.mob_grid.get(x, y));
            if tmob > 0 && tmob < MAX_USER && tmob < world.mobs.len() && i32::from(world.mobs[tmob].mob.clan) != clan {
                have_user = true;
                break 'scan;
            }
        }
    }
    if have_user {
        send_env_effect(world, sink, x1, y1, x2, y2, effect, effect_parm);
    }
}

/// Emits environment effect when non-leader players occupy `[x1..x2, y1..y2]` and no `Pista[4]` leader is inside (`SendEnvEffectLeader`).
#[allow(clippy::too_many_arguments)]
pub fn send_env_effect_leader(
    world: &mut DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    effect: i16,
    effect_parm: i16,
) {
    let mut have_leader = false;
    let mut b_send = false;
    for x in x1..x2 {
        for y in y1..y2 {
            let tmob = i32::from(world.mob_grid.get(x, y));
            if tmob <= 0 || tmob >= MAX_USER as i32 {
                continue;
            }
            if world.pista4_leaders.contains(&tmob) {
                have_leader = true;
            } else {
                b_send = true;
            }
        }
    }
    if !have_leader && b_send {
        send_env_effect(world, sink, x1, y1, x2, y2, effect, effect_parm);
    }
}

/// Sends `SendClientSignalParm` to every online player inside `[x1..x2, y1..y2]` (`SendSignalParmArea`).
#[allow(clippy::too_many_arguments)]
pub fn send_signal_parm_area(
    world: &DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    id: i16,
    signal: i16,
    parm: i32,
) {
    for x in x1..x2 {
        for y in y1..y2 {
            let tmob = usize::from(world.mob_grid.get(x, y));
            if tmob > 0 && tmob < MAX_USER && tmob < world.users.len() && world.users[tmob].mode == USER_PLAY {
                send_client_signal_parm(world, sink, tmob, id, signal, parm);
            }
        }
    }
}

/// Sends `SendClientSignalShortParm2` to online players inside `[x1..x2, y1..y2]` (`SendShortSignalParm2Area`).
#[allow(clippy::too_many_arguments)]
pub fn send_short_signal_parm2_area(
    world: &DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    id: i16,
    signal: i16,
    parm1: i16,
    parm2: i16,
) {
    for x in x1..x2 {
        for y in y1..y2 {
            let tmob = usize::from(world.mob_grid.get(x, y));
            if tmob > 0 && tmob < MAX_USER && tmob < world.users.len() && world.users[tmob].mode == USER_PLAY {
                send_client_signal_short_parm2(world, sink, tmob, id, signal, parm1, parm2);
            }
        }
    }
}

fn collect_guild_members(world: &DispatchWorld<'_>, guild: usize, out: &mut [u16; MAX_USER]) -> usize {
    let mut count = 0usize;
    if let Some(soa) = world.soa.as_deref() {
        for &raw in &soa.active_play_ids {
            let i = usize::from(raw);
            if usize::from(soa.guild[i]) == guild {
                out[count] = raw;
                count += 1;
            }
        }
        return count;
    }
    let limit = MAX_USER.min(world.users.len()).min(world.mobs.len());
    for i in 0..limit {
        if world.users[i].mode == USER_PLAY && usize::from(world.mobs[i].mob.guild) == guild {
            out[count] = i as u16;
            count += 1;
        }
    }
    count
}

/// Formats guild member list and corrected war/ally relations for `conn` (`SendFunc.cpp::SendGuildList`).
pub fn send_guild_list(world: &mut DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize) {
    if conn == 0 || conn >= MAX_USER || conn >= world.mobs.len() {
        return;
    }
    let guild = usize::from(world.mobs[conn].mob.guild);
    if guild == 0 {
        return;
    }
    let mut member_ids = [0u16; MAX_USER];
    let members = collect_guild_members(world, guild, &mut member_ids);
    let mut line = Vec::<u8>::with_capacity(96);
    for &raw in &member_ids[..members] {
        if line.len() >= 70 {
            send_client_message(world, sink, conn, &line);
            line.clear();
        }
        let mraw = &world.mobs[usize::from(raw)].mob.mob_name;
        let len = mraw.iter().position(|&b| b == 0).unwrap_or(mraw.len());
        line.extend_from_slice(&mraw[..len]);
        line.push(b' ');
    }
    if !line.is_empty() {
        send_client_message(world, sink, conn, &line);
    }
    if members == 0 {
        let mut empty_buf = [0u8; 128];
        let src = world.lang.get_raw(NN_NO_GUILD_MEMBERS).unwrap_or(b"");
        let len = src.len().min(empty_buf.len());
        empty_buf[..len].copy_from_slice(&src[..len]);
        send_client_message(world, sink, conn, &empty_buf[..len]);
    }

    let mut msg_buf = Vec::<u8>::with_capacity(128);
    let mut gname_buf = [0u8; 32];
    let g_names = world.guild_names;
    let sg = world.server_group;
    let gwar = world.guild_war.get(guild).copied().unwrap_or(0) as usize;
    let mut found_war = 0usize;
    if gwar > 0 {
        g_names.get_guild_name_into(sg, gwar as u16, &mut gname_buf);
        let glen = gname_buf.iter().position(|&b| b == 0).unwrap_or(gname_buf.len());
        let gname = &gname_buf[..glen];
        let tpl = if world.guild_war.get(gwar).copied().unwrap_or(0) as usize == guild {
            found_war = gwar;
            SN_YOUR_ARE_AT_WAR
        } else {
            SN_WAR_TO_S
        };
        world.lang.format_into(tpl, &[LangArg::Str(gname)], &mut msg_buf);
        send_client_message(world, sink, conn, &msg_buf);
    }
    for (j, &target) in world.guild_war.iter().enumerate().skip(1) {
        if target as usize == guild && j != found_war {
            g_names.get_guild_name_into(sg, j as u16, &mut gname_buf);
            let glen = gname_buf.iter().position(|&b| b == 0).unwrap_or(gname_buf.len());
            world
                .lang
                .format_into(SN_WAR_FROM_S, &[LangArg::Str(&gname_buf[..glen])], &mut msg_buf);
            send_client_message(world, sink, conn, &msg_buf);
        }
    }
    let ally = world.guild_ally.get(guild).copied().unwrap_or(0) as usize;
    if ally > 0 {
        g_names.get_guild_name_into(sg, ally as u16, &mut gname_buf);
        let glen = gname_buf.iter().position(|&b| b == 0).unwrap_or(gname_buf.len());
        world
            .lang
            .format_into(SN_ALLY_TO_S, &[LangArg::Str(&gname_buf[..glen])], &mut msg_buf);
        send_client_message(world, sink, conn, &msg_buf);
    }
    for (j, &target) in world.guild_ally.iter().enumerate().skip(1) {
        if target as usize == guild && j != ally {
            g_names.get_guild_name_into(sg, j as u16, &mut gname_buf);
            let glen = gname_buf.iter().position(|&b| b == 0).unwrap_or(gname_buf.len());
            world
                .lang
                .format_into(SN_ALLY_FROM_S, &[LangArg::Str(&gname_buf[..glen])], &mut msg_buf);
            send_client_message(world, sink, conn, &msg_buf);
        }
    }
}
