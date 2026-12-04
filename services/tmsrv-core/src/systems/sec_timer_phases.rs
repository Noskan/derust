//! Sub-phases for the 1-second server tick (`ProcessSecMinTimer.cpp`).

use crate::dispatch::broadcast::{mapa_multicast, send_short_signal_parm2_area, send_signal_parm_area};
use crate::dispatch::unicast::send_client_message;
use crate::packets::send_packets::encode_standard_parm;
use crate::systems::sec_timer_state::{SecTimerContext, SecTimerSink, close_user_slot, for_each_play_user_st};
use crate::systems::world_clear::{clear_area, clear_area_quest, clear_area_teleport};
use crate::systems::world_event_state::{cstr_bytes, send_notice_logged};
use crate::systems::world_ranking::process_ranking;
use crate::tables::mob_killed_tables::{
    CARTA_POS, SECRET_ROOM_A_SALA1_MOB_1, SECRET_ROOM_A_SALA4_MOB_4, SECRET_ROOM_M_SALA1_MOB_1,
    SECRET_ROOM_M_SALA4_MOB_4, SECRET_ROOM_N_SALA1_MOB_1, SECRET_ROOM_N_SALA4_MOB_4,
};
use crate::tables::sec_timer_tables::{
    MSG_MOB_COUNT_OPCODE, MSG_MOB_LEFT_OPCODE, NET_READBILL, NN_CHILD_PAY, QUEST_CLEAR_RECTS, TIMER_SEC, USER_EMPTY,
    WATER_SCROLL_POS,
};
use crate::tables::spawn_tables::MSG_START_TIME_OPCODE;
use crate::tables::{ESCENE_FIELD, MAX_USER, MOB_EMPTY, USER_PLAY};

pub(crate) fn process_shutdown_tick(ctx: &mut SecTimerContext<'_, '_>, sink: &mut dyn SecTimerSink) -> bool {
    if ctx.state.server_down == 120 {
        if ctx.state.billing != 0 {
            let _ = sink.on_send_billing2(4, 196);
            ctx.state.billing = 0;
        }
        loop {
            if ctx.state.user_count >= MAX_USER {
                sink.on_user_log("sys,server down complete", "-system", 0);
                sink.on_loop_quit(0);
                return true;
            }
            if ctx.world.users[ctx.state.user_count].mode == USER_EMPTY {
                ctx.state.user_count += 1;
                continue;
            }
            break;
        }
        let uc = ctx.state.user_count;
        let len = ctx.world.users[uc].account_name.len();
        if len >= 2 {
            ctx.world.users[uc].account_name[len - 1] = 0;
            ctx.world.users[uc].account_name[len - 2] = 0;
        }
        let acc = String::from_utf8_lossy(cstr_bytes(&ctx.world.users[uc].account_name)).into_owned();
        let mode = ctx.world.users[uc].mode;
        sink.on_user_log(&format!("sys,save {uc} - {mode} - {acc}"), "-system", 0);
        close_user_slot(ctx, sink, uc);
        ctx.state.user_count += 1;
        return true;
    }
    if ctx.state.server_down > -1000 {
        if ctx.state.server_down <= 0 {
            ctx.state.server_down += 1;
        } else {
            if ctx.state.server_down % 20 == 1 {
                let msg_id = ctx.state.server_down / 20 + 17;
                if let Some(raw) = ctx.world.lang.get_raw(msg_id).map(<[u8]>::to_vec) {
                    send_notice_logged(ctx.world, sink, &raw);
                }
            }
            ctx.state.server_down += 1;
            if ctx.state.server_down == 120 {
                sink.on_loop_set_timer(TIMER_SEC, 200);
                return true;
            }
        }
    }
    false
}

pub(crate) fn process_billing_and_autosave(ctx: &mut SecTimerContext<'_, '_>, sink: &mut dyn SecTimerSink) {
    if ctx.state.billing != 0 && ctx.state.bill_counter > 0 && !ctx.state.bill_sock_active {
        ctx.state.bill_counter -= 1;
        if ctx.state.bill_counter <= 0 {
            let tick = sink.on_tick_count();
            ctx.world.state.current_time = tick;
            sink.on_user_log(&format!("err,start reconnect BILL {tick}"), "-system", 0);
            let addr = ctx.state.bill_server_addr.clone();
            let ret = sink.on_connect_bill_server(&addr, ctx.state.bill_server_port, ctx.state.local_ip, NET_READBILL);
            let tick2 = sink.on_tick_count();
            ctx.world.state.current_time = tick2;
            sink.on_user_log(&format!("err,start reconnect BILL {tick2}"), "-system", 0);
            if ret == 0 {
                sink.on_user_log("err,Reconnect BILL Server(x2) fail.", "-system", 0);
                ctx.state.billing = 0;
            } else {
                let _ = sink.on_send_billing2(4, 196);
            }
        }
    } else {
        ctx.state.bill_counter = 0;
    }

    if ctx.state.sec_counter.is_multiple_of(8) {
        for _ in 0..MAX_USER {
            if ctx.state.save_count >= MAX_USER {
                ctx.state.save_count = 1;
            }
            let sc = ctx.state.save_count;
            if ctx.world.users[sc].mode == USER_PLAY && ctx.world.mobs[sc].mode != MOB_EMPTY {
                if ctx.state.billing == 2
                    && ctx.world.users[sc].unk_2728 == 1
                    && i32::from(ctx.world.mobs[sc].mob.current_score.level) >= ctx.world.state.free_exp
                    && (ctx.state.g_hour <= 12 || ctx.state.g_hour >= 19)
                {
                    if let Some(raw) = ctx.world.lang.get_raw(NN_CHILD_PAY).map(<[u8]>::to_vec) {
                        ctx.world.with_dispatch(|w| send_client_message(w, sink, sc, &raw));
                    }
                    sink.on_char_logout(ctx.world.users, sc);
                    if let Some(soa) = ctx.world.broadcast_soa.as_deref_mut() {
                        soa.mark_disconnected(sc);
                    }
                } else {
                    sink.on_save_user(sc, 0);
                }
                ctx.state.save_count += 1;
                break;
            }
            ctx.state.save_count += 1;
        }
    }
    if ctx.state.db_sock_active && ctx.state.db_sock_pending_send {
        sink.on_flush_db_socket();
        ctx.state.db_sock_pending_send = false;
    }
}

pub(crate) fn process_sec_events_4s(ctx: &mut SecTimerContext<'_, '_>, sink: &mut dyn SecTimerSink) {
    process_ranking(ctx.world, sink);
    for (row, pos_row) in ctx.state.water_clear1.iter_mut().zip(WATER_SCROLL_POS.iter()) {
        for (j, (v_slot, &[wx, wy])) in row.iter_mut().zip(pos_row.iter()).enumerate() {
            let v = *v_slot;
            if v > 1 {
                *v_slot = v - 1;
            } else if v == 1 {
                let r = if j <= 7 { 8 } else { 12 };
                clear_area_teleport(ctx.world, sink, (wx - r, wy - r, wx + r, wy + r), (1965, 1769));
                *v_slot = 0;
            }
        }
    }
    if ctx.state.carta_time > 1 {
        ctx.state.carta_time -= 1;
    }
    if ctx.state.carta_time == 1 {
        ctx.state.carta_time = 60;
        match ctx.state.carta_sala {
            1 => clear_area_teleport(
                ctx.world,
                sink,
                (778, 3652, 832, 3698),
                (CARTA_POS[1][0], CARTA_POS[1][1]),
            ),
            2 => clear_area_teleport(
                ctx.world,
                sink,
                (836, 3652, 890, 3698),
                (CARTA_POS[2][0], CARTA_POS[2][1]),
            ),
            3 => clear_area_teleport(
                ctx.world,
                sink,
                (834, 3595, 889, 3645),
                (CARTA_POS[3][0], CARTA_POS[3][1]),
            ),
            _ => {}
        }
        if ctx.state.carta_sala == 4 {
            clear_area(ctx.world, sink, 776, 3595, 834, 3648);
            ctx.state.carta_time = 0;
            ctx.state.carta_sala = 0;
            sink.on_user_log("etc,clear secretroom", "-system", 0);
        } else {
            ctx.state.carta_sala += 1;
        }
        let parm = ctx.state.carta_time * 2;
        let pkt = encode_standard_parm(MSG_START_TIME_OPCODE, ESCENE_FIELD, ctx.world.state.current_time, parm);
        ctx.world.with_dispatch(|w| mapa_multicast(w, sink, 6, 28, &pkt, 0));
    }
}

fn sum_gen_range(npc_gen: &[crate::loaders::npc_gen::NpcGenEntry], start: usize, end: usize) -> i32 {
    if end >= npc_gen.len() {
        return 0;
    }
    npc_gen[start..=end].iter().map(|g| g.current_num_mob).sum()
}

pub(crate) fn process_secret_room_and_quests(ctx: &mut SecTimerContext<'_, '_>, sink: &mut dyn SecTimerSink, sec: u32) {
    if sec.is_multiple_of(12) {
        let npc_gen = &ctx.state.npc_gen;
        let s1 = sum_gen_range(
            npc_gen,
            SECRET_ROOM_N_SALA1_MOB_1 as usize,
            SECRET_ROOM_N_SALA1_MOB_1 as usize + 1,
        ) + sum_gen_range(
            npc_gen,
            SECRET_ROOM_M_SALA1_MOB_1 as usize,
            SECRET_ROOM_M_SALA1_MOB_1 as usize + 1,
        ) + sum_gen_range(
            npc_gen,
            SECRET_ROOM_A_SALA1_MOB_1 as usize,
            SECRET_ROOM_A_SALA1_MOB_1 as usize + 1,
        );
        let s2 = sum_gen_range(
            npc_gen,
            SECRET_ROOM_N_SALA1_MOB_1 as usize + 2,
            SECRET_ROOM_N_SALA1_MOB_1 as usize + 3,
        ) + sum_gen_range(
            npc_gen,
            SECRET_ROOM_M_SALA1_MOB_1 as usize + 2,
            SECRET_ROOM_M_SALA1_MOB_1 as usize + 3,
        ) + sum_gen_range(
            npc_gen,
            SECRET_ROOM_A_SALA1_MOB_1 as usize + 2,
            SECRET_ROOM_A_SALA1_MOB_1 as usize + 3,
        );
        let s3 = sum_gen_range(
            npc_gen,
            SECRET_ROOM_N_SALA1_MOB_1 as usize + 4,
            SECRET_ROOM_N_SALA1_MOB_1 as usize + 5,
        ) + sum_gen_range(
            npc_gen,
            SECRET_ROOM_M_SALA1_MOB_1 as usize + 4,
            SECRET_ROOM_M_SALA1_MOB_1 as usize + 5,
        ) + sum_gen_range(
            npc_gen,
            SECRET_ROOM_A_SALA1_MOB_1 as usize + 4,
            SECRET_ROOM_A_SALA1_MOB_1 as usize + 5,
        );
        let s4 = sum_gen_range(
            npc_gen,
            SECRET_ROOM_N_SALA1_MOB_1 as usize + 6,
            SECRET_ROOM_N_SALA4_MOB_4 as usize,
        ) + sum_gen_range(
            npc_gen,
            SECRET_ROOM_M_SALA1_MOB_1 as usize + 6,
            SECRET_ROOM_M_SALA4_MOB_4 as usize,
        ) + sum_gen_range(
            npc_gen,
            SECRET_ROOM_A_SALA1_MOB_1 as usize + 6,
            SECRET_ROOM_A_SALA4_MOB_4 as usize,
        );
        let pista6 = ctx.world.pista[6].party[0].mob_count;
        let (rvr_r, rvr_b) = (
            ctx.world.state.rvr_red_point as i16,
            ctx.world.state.rvr_blue_point as i16,
        );
        ctx.world.with_dispatch(|w| {
            send_signal_parm_area(w, sink, 778, 3651, 832, 3699, ESCENE_FIELD, MSG_MOB_LEFT_OPCODE, s1);
            send_signal_parm_area(w, sink, 836, 3651, 890, 3699, ESCENE_FIELD, MSG_MOB_LEFT_OPCODE, s2);
            send_signal_parm_area(w, sink, 832, 3594, 890, 3644, ESCENE_FIELD, MSG_MOB_LEFT_OPCODE, s3);
            send_signal_parm_area(w, sink, 780, 3594, 832, 3645, ESCENE_FIELD, MSG_MOB_LEFT_OPCODE, s4);
            send_signal_parm_area(
                w,
                sink,
                3330,
                1475,
                3448,
                1525,
                ESCENE_FIELD,
                MSG_MOB_LEFT_OPCODE,
                pista6,
            );
            send_short_signal_parm2_area(
                w,
                sink,
                1017,
                1911,
                1290,
                2183,
                ESCENE_FIELD,
                MSG_MOB_COUNT_OPCODE,
                rvr_r,
                rvr_b,
            );
        });
    }
    if sec.is_multiple_of(1200) {
        for &[x1, y1, x2, y2] in &QUEST_CLEAR_RECTS {
            clear_area_quest(ctx.world, sink, x1, y1, x2, y2);
        }
        clear_area(ctx.world, sink, 3570, 3446, 3965, 3711);
        for_each_play_user_st(ctx, |ctx, x| {
            if ctx.world.mobs[x].quest_flag != 0 && ctx.world.users[x].mode == USER_PLAY {
                ctx.world.mobs[x].quest_flag = 0;
            }
        });
    }
}
