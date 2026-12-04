//! Duel and guild-vs-guild arena ranking (`WorldEventSystem.cpp::ProcessRanking`, `DoRanking`).

use crate::dispatch::broadcast::{send_env_effect, send_notice_area};
use crate::dispatch::unicast::{send_client_message, send_client_signal_parm};
use crate::loaders::language::LangArg;
use crate::packets::send_packets::encode_message_db_record;
use crate::systems::world_area::{send_damage, summon_guild};
use crate::systems::world_clear::clear_area_teleport;
use crate::systems::world_event_state::{
    WorldEventContext, WorldEventSink, copy_cstr_truncate, cstr_bytes, for_each_play_user, guild_name_bytes,
};
use crate::tables::item_spawn_tables::MSG_MESSAGE_DB_RECORD_OPCODE;
use crate::tables::spawn_tables::MSG_START_TIME_OPCODE;
use crate::tables::world_event_tables::{
    C_RANKING_1X, C_RANKING_1Y, C_RANKING_2X, C_RANKING_2Y, K_RANKING_1X, K_RANKING_1Y, K_RANKING_2X, K_RANKING_2Y,
    NN_BATTLE_STARTED, RANKING_1X, RANKING_1Y, RANKING_2X, RANKING_2Y, SS_S_S_DRAW, SS_S_WIN_BY_S,
};
use crate::tables::{ESCENE_FIELD, MAX_USER};

fn count_arena_survivors(ctx: &WorldEventContext<'_>) -> (i32, i32) {
    let (mut r1, mut r2) = (0, 0);
    for_each_play_user(ctx, |i| {
        if i == 0 || ctx.mobs[i].mob.current_score.hp <= 0 {
            return;
        }
        let (px, py) = (ctx.mobs[i].target_x, ctx.mobs[i].target_y);
        if (K_RANKING_1X..=K_RANKING_2X).contains(&px) && (K_RANKING_1Y..=K_RANKING_2Y).contains(&py) {
            if ctx.state.ranking_progress == 1 {
                if i as i32 == ctx.state.ranking1 {
                    r1 += 1;
                }
                if i as i32 == ctx.state.ranking2 {
                    r2 += 1;
                }
            } else {
                if i32::from(ctx.mobs[i].mob.guild) == ctx.state.ranking1 {
                    r1 += 1;
                }
                if i32::from(ctx.mobs[i].mob.guild) == ctx.state.ranking2 {
                    r2 += 1;
                }
            }
        }
    });
    (r1, r2)
}

/// Ticks active duel ranking hazards and awards arena winner on expiration (`ProcessRanking`).
pub fn process_ranking(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink) {
    if ctx.state.ranking_time <= 0 {
        return;
    }
    ctx.state.ranking_time -= 1;

    if ctx.state.ranking_time % 5 == 0 {
        let (r1, r2) = count_arena_survivors(ctx);
        if r1 == 0 || r2 == 0 {
            ctx.state.ranking_time = 0;
        }
    }

    if ctx.state.ranking_time >= 60 {
        if ctx.state.ranking_time >= 120 {
            if ctx.state.ranking_time < 180 {
                send_damage(ctx, sink, 142, 4007, 195, 4019);
                send_damage(ctx, sink, 142, 4070, 195, 4082);
                ctx.with_dispatch(|w| {
                    for (x1, y1, x2, y2) in [
                        (142, 4007, 168, 4018),
                        (142, 4071, 168, 4082),
                        (169, 4007, 195, 4018),
                        (169, 4071, 195, 4082),
                    ] {
                        send_env_effect(w, sink, x1, y1, x2, y2, 32, 0);
                    }
                });
            }
        } else {
            send_damage(ctx, sink, 142, 4007, 195, 4034);
            send_damage(ctx, sink, 142, 4055, 195, 4082);
            ctx.with_dispatch(|w| {
                for (x1, y1, x2, y2) in [
                    (142, 4007, 168, 4018),
                    (142, 4071, 168, 4082),
                    (142, 4019, 168, 4030),
                    (142, 4059, 168, 4070),
                    (168, 4007, 195, 4018),
                    (168, 4071, 195, 4082),
                    (168, 4019, 195, 4030),
                    (168, 4059, 195, 4070),
                ] {
                    send_env_effect(w, sink, x1, y1, x2, y2, 32, 0);
                }
            });
        }
    } else {
        send_damage(ctx, sink, 142, 4007, 195, 4042);
        send_damage(ctx, sink, 142, 4046, 195, 4082);
        ctx.with_dispatch(|w| {
            for (x1, y1, x2, y2) in [
                (142, 4007, 168, 4018),
                (142, 4071, 168, 4082),
                (142, 4019, 168, 4030),
                (142, 4059, 168, 4070),
                (142, 4031, 168, 4042),
                (142, 4047, 168, 4058),
                (168, 4007, 195, 4018),
                (168, 4071, 195, 4082),
                (168, 4019, 195, 4030),
                (168, 4059, 195, 4070),
                (168, 4031, 195, 4042),
                (168, 4047, 195, 4058),
            ] {
                send_env_effect(w, sink, x1, y1, x2, y2, 32, 0);
            }
        });
    }

    if ctx.state.ranking_time <= 0 {
        let (r1, r2) = count_arena_survivors(ctx);
        for arr in [
            &mut ctx.state.n_ranking1,
            &mut ctx.state.n_ranking2,
            &mut ctx.state.n_title1,
            &mut ctx.state.n_title2,
        ] {
            arr[15] = 0;
            arr[16] = 0;
        }
        if r1 == r2 {
            let msg = ctx.lang.format(
                SS_S_S_DRAW,
                &[
                    LangArg::Str(cstr_bytes(&ctx.state.n_ranking1)),
                    LangArg::Str(cstr_bytes(&ctx.state.n_ranking2)),
                ],
            );
            ctx.with_dispatch(|w| {
                send_notice_area(w, sink, &msg, C_RANKING_1X, C_RANKING_1Y, C_RANKING_2X, C_RANKING_2Y);
                send_notice_area(w, sink, &msg, K_RANKING_1X, K_RANKING_1Y, K_RANKING_2X, K_RANKING_2Y);
            });
        } else {
            let msg = if r1 <= r2 {
                ctx.lang.format(
                    SS_S_WIN_BY_S,
                    &[
                        LangArg::Str(cstr_bytes(&ctx.state.n_ranking2)),
                        LangArg::Str(cstr_bytes(&ctx.state.n_ranking1)),
                    ],
                )
            } else {
                ctx.lang.format(
                    SS_S_WIN_BY_S,
                    &[
                        LangArg::Str(cstr_bytes(&ctx.state.n_ranking1)),
                        LangArg::Str(cstr_bytes(&ctx.state.n_ranking2)),
                    ],
                )
            };
            // Matches C++ ordering: broadcast arena notices before DBServerSocket.SendOneMessage.
            ctx.with_dispatch(|w| {
                send_notice_area(w, sink, &msg, C_RANKING_1X, C_RANKING_1Y, C_RANKING_2X, C_RANKING_2Y);
                send_notice_area(w, sink, &msg, K_RANKING_1X, K_RANKING_1Y, K_RANKING_2X, K_RANKING_2Y);
            });
            let pkt = encode_message_db_record(MSG_MESSAGE_DB_RECORD_OPCODE, 0, ctx.state.current_time, &[]);
            sink.on_db_send_packet(&pkt);
        }
        ctx.state.ranking_progress = 0;
        ctx.state.ranking_time = 0;
        ctx.state.ranking1 = 0;
        ctx.state.ranking2 = 0;
        ctx.state.n_ranking1[0] = 0;
        ctx.state.n_ranking2[0] = 0;
        clear_area_teleport(
            ctx,
            sink,
            (K_RANKING_1X, K_RANKING_1Y, K_RANKING_2X, K_RANKING_2Y),
            (2572, 1752),
        );
    }
}

/// Starts a 1v1 or guild-vs-guild arena duel (`DoRanking`).
pub fn do_ranking(
    ctx: &mut WorldEventContext<'_>,
    sink: &mut dyn WorldEventSink,
    t_duel: i32,
    conn: usize,
    enemy: usize,
) {
    if t_duel == 0 {
        if conn >= MAX_USER || enemy >= MAX_USER || conn >= ctx.mobs.len() || enemy >= ctx.mobs.len() {
            return;
        }
        let duel_time = 121;
        let c_name = ctx.mobs[conn].mob.mob_name;
        let e_name = ctx.mobs[enemy].mob.mob_name;
        copy_cstr_truncate(&mut ctx.state.n_ranking1, &c_name);
        copy_cstr_truncate(&mut ctx.state.n_ranking2, &e_name);
        ctx.state.l_title1 = i32::from(ctx.mobs[conn].mob.current_score.level);
        ctx.state.l_title2 = i32::from(ctx.mobs[enemy].mob.current_score.level);
        sink.on_do_teleport(conn, RANKING_2X, RANKING_2Y);
        sink.on_do_teleport(enemy, RANKING_1X, RANKING_1Y);
        let msg = ctx.lang.format(
            NN_BATTLE_STARTED,
            &[LangArg::Str(cstr_bytes(&c_name)), LangArg::Str(cstr_bytes(&e_name))],
        );
        let parm = 2 * duel_time - 2;
        ctx.with_dispatch(|w| {
            send_client_message(w, sink, conn, &msg);
            send_client_message(w, sink, enemy, &msg);
            send_client_signal_parm(w, sink, conn, ESCENE_FIELD, MSG_START_TIME_OPCODE, parm);
            send_client_signal_parm(w, sink, enemy, ESCENE_FIELD, MSG_START_TIME_OPCODE, parm);
        });
        ctx.state.ranking_progress = 1;
        ctx.state.ranking1 = conn as i32;
        ctx.state.ranking2 = enemy as i32;
        ctx.state.ranking_time = duel_time;
        return;
    }
    if conn >= ctx.mobs.len() || enemy >= ctx.mobs.len() {
        return;
    }
    let (gr1, gr2) = (
        i32::from(ctx.mobs[conn].mob.guild),
        i32::from(ctx.mobs[enemy].mob.guild),
    );
    if gr1 <= 0 || gr2 <= 0 || gr1 == gr2 {
        return;
    }
    let duel_time = 301;
    ctx.state.ranking_progress = t_duel + 1;
    ctx.state.ranking1 = gr1;
    ctx.state.ranking2 = gr2;
    ctx.state.ranking_time = duel_time;
    let gn1 = guild_name_bytes(ctx.guild_names, ctx.state.server_group, gr1);
    let gn2 = guild_name_bytes(ctx.guild_names, ctx.state.server_group, gr2);
    copy_cstr_truncate(&mut ctx.state.n_ranking1, &gn1);
    copy_cstr_truncate(&mut ctx.state.n_ranking2, &gn2);
    copy_cstr_truncate(&mut ctx.state.n_title1, &ctx.mobs[conn].mob.mob_name);
    copy_cstr_truncate(&mut ctx.state.n_title2, &ctx.mobs[enemy].mob.mob_name);
    ctx.state.l_title1 = i32::from(ctx.mobs[conn].mob.current_score.level);
    ctx.state.l_title2 = i32::from(ctx.mobs[enemy].mob.current_score.level);

    if t_duel == 2 {
        return;
    }
    if t_duel == 3 {
        summon_guild(ctx, sink, gr1, RANKING_1X, RANKING_1Y, 100, 3);
        summon_guild(ctx, sink, gr2, RANKING_1X, RANKING_1Y, 100, 3);
        return;
    }

    let (mut jr1, mut jr2) = (5, 5);
    let start_notice = ctx
        .lang
        .get_raw(NN_BATTLE_STARTED)
        .map(<[u8]>::to_vec)
        .unwrap_or_default();
    let parm = 2 * duel_time - 2;
    for y in C_RANKING_1Y..=C_RANKING_2Y {
        for x in C_RANKING_1X..=C_RANKING_2X {
            let tmob = usize::from(ctx.mob_grid.get(x, y));
            if tmob == 0 || tmob >= MAX_USER {
                continue;
            }
            let mg = i32::from(ctx.mobs[tmob].mob.guild);
            if jr1 > 0 && mg == gr1 {
                jr1 -= 1;
                sink.on_do_teleport(tmob, RANKING_1X, RANKING_1Y);
                ctx.with_dispatch(|w| {
                    send_client_message(w, sink, tmob, &start_notice);
                    send_client_signal_parm(w, sink, tmob, ESCENE_FIELD, MSG_START_TIME_OPCODE, parm);
                });
            }
            if jr2 > 0 && mg == gr2 {
                jr2 -= 1;
                sink.on_do_teleport(tmob, RANKING_2X, RANKING_2Y);
                ctx.with_dispatch(|w| {
                    send_client_message(w, sink, tmob, &start_notice);
                    send_client_signal_parm(w, sink, tmob, ESCENE_FIELD, MSG_START_TIME_OPCODE, parm);
                });
            }
            if jr1 <= 0 || jr2 <= 0 {
                break;
            }
        }
    }
}
