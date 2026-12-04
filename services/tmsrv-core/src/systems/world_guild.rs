//! Guild-zone reporting, challenge betting, and war-winner scoring (`WorldEventSystem.cpp`).

use dbsrv_core::protocol::CLASS_MASTER_MORTAL;

use crate::dispatch::broadcast::send_guild_notice;
use crate::dispatch::unicast::{send_client_message, send_say};
use crate::loaders::language::LangArg;
use crate::packets::send_packets::{encode_guild_info, encode_guild_zone_report};
use crate::systems::world_event_state::{WorldEventContext, WorldEventSink, cstr_bytes, guild_name_bytes};
use crate::tables::spawn_tables::MSG_GUILD_INFO_OPCODE;
use crate::tables::world_event_tables::{
    DN_ANOTHER_TOWNSPEOPLE, DN_NEED_1000000_FOR_CHALLANGE, MSG_GUILD_ZONE_REPORT_OPCODE, NN_CHALLANGED,
    NN_CHAMPIONS_CANT_CHALLANGE, NN_ONLY_GUILD_MASTER_CAN, NN_ONLY_NAMED_GUILD, SSNN_GUILD_WAR_RESULT,
};
use crate::tables::{
    MAX_GRIDX, MAX_GRIDY, MAX_GUILD, MAX_GUILDZONE, MAX_LEVEL, MAX_MOB, MAX_SERVERGROUP, MAX_USER, MOB_EMPTY, USER_PLAY,
};

/// Sends current zone-owner guild IDs to DBServer (`GuildZoneReport`).
pub fn guild_zone_report(ctx: &WorldEventContext<'_>, sink: &mut dyn WorldEventSink) {
    let guilds: [i32; 5] = std::array::from_fn(|i| ctx.state.guild_zones[i].charge_guild);
    let pkt = encode_guild_zone_report(
        MSG_GUILD_ZONE_REPORT_OPCODE,
        ctx.state.server_index as i16,
        ctx.state.current_time,
        &guilds,
    );
    sink.on_db_send_packet(&pkt);
}

fn say_lang(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, mob: usize, msg_id: i32) {
    if let Some(copy) = ctx.lang.get_raw(msg_id).map(<[u8]>::to_vec) {
        ctx.with_dispatch(|w| send_say(w, sink, mob, &copy));
    }
}

/// Processes a guild-master city ownership challenge bid at an NPC (`Challange`).
pub fn challange(
    ctx: &mut WorldEventContext<'_>,
    sink: &mut dyn WorldEventSink,
    conn: usize,
    mob: usize,
    _coin: i32,
) -> i32 {
    if conn >= MAX_USER || conn >= ctx.mobs.len() || mob < MAX_USER || mob >= MAX_MOB.min(ctx.mobs.len()) {
        return 0;
    }
    let zone = i32::from(ctx.mobs[mob].mob.base_score.level);
    let guild = i32::from(ctx.mobs[conn].mob.guild);
    if zone < 0 || zone >= ctx.state.valid_guild || zone == 4 {
        return 0;
    }
    if ctx.mobs[conn].mob.guild_level != 9 {
        say_lang(ctx, sink, mob, NN_ONLY_GUILD_MASTER_CAN);
        return 0;
    }
    if ctx.state.guild_zones[zone as usize].charge_guild == guild {
        say_lang(ctx, sink, mob, NN_CHAMPIONS_CANT_CHALLANGE);
        return 0;
    }
    if i32::from(ctx.mobs[conn].extra.citizen) != ctx.state.server_index + 1 {
        say_lang(ctx, sink, mob, DN_ANOTHER_TOWNSPEOPLE);
        return 0;
    }

    let group = ctx.state.server_group;
    let server = guild / MAX_GUILD as i32;
    let us_guild = guild & (MAX_GUILD as i32 - 1);
    let unnamed = group >= 0
        && group < MAX_SERVERGROUP as i32
        && (0..16).contains(&server)
        && us_guild >= 0
        && us_guild < MAX_GUILD as i32
        && !ctx
            .guild_names
            .has_server_guild_name(group as usize, server as usize, us_guild as usize);
    if unnamed {
        say_lang(ctx, sink, mob, NN_ONLY_NAMED_GUILD);
        return 0;
    }

    let g_idx = guild as usize;
    if ctx.guild_info[g_idx].fame < 100 {
        let msg = ctx.lang.format(DN_NEED_1000000_FOR_CHALLANGE, &[LangArg::Int(100)]);
        ctx.with_dispatch(|w| send_say(w, sink, mob, &msg));
        return 0;
    }
    let coin = i32::from(ctx.guild_info[g_idx].fame);
    ctx.guild_info[g_idx].fame -= 100;
    let pkt = encode_guild_info(
        MSG_GUILD_INFO_OPCODE,
        conn as i16,
        ctx.state.current_time,
        guild,
        &ctx.guild_info[g_idx],
    );
    sink.on_db_send_packet(&pkt);
    if let Some(raw) = ctx.lang.get_raw(NN_CHALLANGED).map(<[u8]>::to_vec) {
        ctx.with_dispatch(|w| send_client_message(w, sink, conn, &raw));
    }
    let mname = String::from_utf8_lossy(cstr_bytes(&ctx.mobs[conn].mob.mob_name)).into_owned();
    sink.on_user_log(
        &format!("etc,challange guild:{guild} fame:{coin} zone:{zone}"),
        &mname,
        0,
    );

    let zu = zone as usize;
    if ctx.state.challanger_money[zu] < coin {
        ctx.state.guild_zones[zu].challange_guild = guild;
        ctx.state.challanger_money[zu] = coin;
        sink.on_write_challanger();
        sink.on_write_guild();
    }
    1
}

/// Clears pending challengers and challenge fame bids (`ClearChallanger`).
pub fn clear_challanger(ctx: &mut WorldEventContext<'_>) {
    let vg = ctx.state.valid_guild.clamp(0, MAX_GUILDZONE as i32) as usize;
    for i in 0..vg {
        ctx.state.guild_zones[i].challange_guild = 0;
        ctx.state.challanger_money[i] = 0;
    }
}

/// Computes surviving total-level score for city wars and awards zone ownership (`DecideWinner`).
pub fn decide_winner(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink) {
    let vg = ctx.state.valid_guild.clamp(0, MAX_GUILDZONE as i32) as usize;
    let mut survivors: Vec<(i32, i32, usize)> = Vec::with_capacity(32);

    for i in 0..vg {
        if i == 3 || i == 4 {
            continue;
        }
        let charge_guild = ctx.state.guild_zones[i].charge_guild;
        let challange_guild = ctx.state.guild_zones[i].challange_guild;
        if challange_guild == 0 {
            continue;
        }
        let g_charge_name = guild_name_bytes(ctx.guild_names, ctx.state.server_group, charge_guild);
        let g_chall_name = guild_name_bytes(ctx.guild_names, ctx.state.server_group, challange_guild);
        let (ax1, ay1, ax2, ay2) = (
            ctx.state.guild_zones[i].ax1,
            ctx.state.guild_zones[i].ay1,
            ctx.state.guild_zones[i].ax2,
            ctx.state.guild_zones[i].ay2,
        );

        let (mut charge_surv, mut chall_surv) = (0i32, 0i32);
        survivors.clear();
        if ctx.use_soa
            && let Some(soa) = ctx.broadcast_soa.as_deref()
        {
            for &id_u16 in &soa.active_play_ids {
                let id = usize::from(id_u16);
                let (px, py) = (ctx.mobs[id].target_x, ctx.mobs[id].target_y);
                if (ax1..=ax2).contains(&px)
                    && (ay1..=ay2).contains(&py)
                    && (0..MAX_GRIDX as i32).contains(&px)
                    && (0..MAX_GRIDY as i32).contains(&py)
                    && usize::from(ctx.mob_grid.get(px, py)) == id
                {
                    survivors.push((py, px, id));
                }
            }
            survivors.sort_unstable();
        } else {
            for y in ay1..=ay2 {
                if y < 0 || y >= MAX_GRIDY as i32 {
                    continue;
                }
                for x in ax1..=ax2 {
                    if x < 0 || x >= MAX_GRIDX as i32 {
                        continue;
                    }
                    let tmob = usize::from(ctx.mob_grid.get(x, y));
                    if tmob > 0 && tmob < MAX_USER && ctx.users[tmob].mode == USER_PLAY {
                        survivors.push((y, x, tmob));
                    }
                }
            }
        }

        for &(_, _, tmob) in &survivors {
            let m = &ctx.mobs[tmob];
            if m.mode == MOB_EMPTY || m.mob.current_score.hp <= 0 {
                continue;
            }
            let guild = i32::from(m.mob.guild);
            if guild == 0 || (guild != charge_guild && guild != challange_guild) {
                continue;
            }
            let lv = if m.extra.class_master != CLASS_MASTER_MORTAL {
                i32::from(m.mob.current_score.level) + MAX_LEVEL
            } else {
                i32::from(m.mob.current_score.level)
            };
            let mname = String::from_utf8_lossy(cstr_bytes(&m.mob.mob_name)).into_owned();
            sink.on_user_log(&format!("sys,guild war survive {mname}({guild}-{lv})"), "-system", 0);
            if guild == charge_guild {
                charge_surv += lv;
            } else {
                chall_surv += lv;
            }
        }

        sink.on_user_log(
            &format!("sys,guild war {i} result {charge_guild}({charge_surv}) {challange_guild}({chall_surv})"),
            "-system",
            0,
        );
        let notice = if charge_surv < chall_surv {
            ctx.state.guild_zones[i].charge_guild = challange_guild;
            ctx.state.guild_zones[i].charge_count = 0;
            ctx.lang.format(
                SSNN_GUILD_WAR_RESULT,
                &[
                    LangArg::Str(cstr_bytes(&g_chall_name)),
                    LangArg::Str(cstr_bytes(&g_charge_name)),
                    LangArg::Int(chall_surv),
                    LangArg::Int(charge_surv),
                ],
            )
        } else {
            if ctx.state.guild_zones[i].charge_count < 4 {
                ctx.state.guild_zones[i].charge_count += 1;
            }
            ctx.lang.format(
                SSNN_GUILD_WAR_RESULT,
                &[
                    LangArg::Str(cstr_bytes(&g_charge_name)),
                    LangArg::Str(cstr_bytes(&g_chall_name)),
                    LangArg::Int(charge_surv),
                    LangArg::Int(chall_surv),
                ],
            )
        };
        ctx.with_dispatch(|w| {
            send_guild_notice(w, sink, charge_guild, &notice);
            send_guild_notice(w, sink, challange_guild, &notice);
        });
        ctx.state.guild_zones[i].challange_guild = 0;
    }

    let z0 = ctx.state.guild_zones[0].charge_guild;
    if ctx.state.guild_zones[1].charge_guild == z0
        && ctx.state.guild_zones[2].charge_guild == z0
        && ctx.state.guild_zones[3].charge_guild == z0
    {
        ctx.state.guild_zones[4].charge_guild = z0;
    }
}
