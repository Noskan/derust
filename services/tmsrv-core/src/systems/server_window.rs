//! Event loop dispatcher matching `server/tmsrv/core/Server_Window.cpp::OnServerEvent`.

use std::fmt::Write as _;

use crate::systems::runtime_soa::{
    RuntimeSoA, find_empty_user_scalar, find_empty_user_simd, find_user_from_socket_scalar, find_user_from_socket_simd,
};
use crate::systems::runtime_state::{
    ADMIN_RESERV, IDC_EXIT, IDC_MOBRELOAD, IDC_READGAMECONFIG, IDC_READGUILD, IDC_READGUILDNAME, IDC_REBOOT,
    IDC_SAVEALL, NET_ACCEPT, NET_READ, NET_READBILL, NET_READDB, RuntimeContext, ServerRuntimeSink, TIMER_MIN,
    TIMER_SEC, TM_PACKETS, TM_REJECTED_READ, W2_EVENT_CLOSE, W2_EVENT_COMMAND, W2_EVENT_TIMER, W2_NET_READ,
    W2_NET_WRITE, W2Event,
};
use crate::systems::server_config::read_config;
use crate::systems::server_logs::write_server_log;
use crate::tables::MAX_USER;

/// Legacy no-op status list hook (`Server_Window.cpp::BuildList`).
#[inline]
pub fn build_list() {}

fn fmt_temp_two(ctx: &mut RuntimeContext<'_>, prefix: &str, a: i32, sep: &str, b: i32) {
    let mut s = String::with_capacity(64);
    let _ = write!(s, "{prefix}{a}{sep}{b}");
    ctx.state.set_temp(s.as_bytes());
}

fn handle_timer_or_command(
    ctx: &mut RuntimeContext<'_>,
    sink: &mut dyn ServerRuntimeSink,
    ev: &W2Event,
    soa_fast: bool,
) {
    match ev.code {
        W2_EVENT_TIMER => {
            if ev.id == TIMER_SEC {
                sink.tm_metrics_sec_timer();
                sink.process_sec_timer();
            } else if ev.id == TIMER_MIN {
                sink.process_min_timer();
            }
        }
        W2_EVENT_COMMAND => match ev.id {
            IDC_EXIT => sink.w2_loop_post_close(),
            IDC_MOBRELOAD => sink.read_npc_generator(),
            IDC_REBOOT => ctx.state.server_down = 1,
            IDC_SAVEALL => sink.save_all(),
            IDC_READGUILD => sink.read_guild(),
            IDC_READGUILDNAME => sink.base_initialize_guild_name(),
            IDC_READGAMECONFIG => read_config(ctx, sink, soa_fast),
            _ => {}
        },
        W2_EVENT_CLOSE => {
            sink.server_alert("Você realmente deseja desligar o server?", "Aviso!!!");
            if ctx.state.config.billing != 0 {
                sink.send_billing2(4);
                ctx.state.config.billing = 0;
            }
            sink.write_guild();
            sink.drain_db_send(15_000);
            if ctx.state.log_open {
                sink.close_log_file(crate::systems::runtime_state::LogChannel::General);
                ctx.state.log_open = false;
            }
            sink.w2_loop_quit(0);
        }
        _ => {}
    }
}

fn handle_net_read_bill(
    ctx: &mut RuntimeContext<'_>,
    mut soa: Option<&mut RuntimeSoA>,
    sink: &mut dyn ServerRuntimeSink,
    ev: &W2Event,
) {
    if ev.net == W2_NET_WRITE {
        sink.send_bill_message();
        return;
    }
    if ev.net != W2_NET_READ {
        write_server_log(
            ctx,
            soa.as_deref_mut(),
            sink,
            b"err Billing Connection lost.",
            b"-system",
            0,
        );
        sink.close_bill_socket();
        ctx.state.bill_counter = 360;
        write_server_log(ctx, soa, sink, b"err,billing disconnected.", b"-system", 0);
        return;
    }
    let ret = sink.recv_bill();
    if ret != 1 {
        write_server_log(ctx, soa.as_deref_mut(), sink, b"err bill receive fail", b"-system", 0);
        sink.close_bill_socket();
        ctx.state.bill_counter = 360;
        return;
    }
    let mut msg_buf = [0u8; 8192];
    loop {
        let mut err = 0i32;
        let mut err_code = 0i32;
        let len = sink.read_bill_message(&mut msg_buf, &mut err, &mut err_code);
        if len == 0 {
            break;
        }
        if err == 1 || err == 2 {
            let mut s = String::with_capacity(48);
            let _ = write!(s, "err readbill ({err}),{err_code}");
            ctx.state.set_temp(s.as_bytes());
            write_server_log(ctx, soa.as_deref_mut(), sink, s.as_bytes(), b"-system", 0);
            break;
        }
        sink.process_bill_message(&msg_buf[..len]);
    }
}

fn reconnect_db_and_quit(
    ctx: &mut RuntimeContext<'_>,
    mut soa: Option<&mut RuntimeSoA>,
    sink: &mut dyn ServerRuntimeSink,
    sleep_on_ok: bool,
) {
    write_server_log(ctx, soa.as_deref_mut(), sink, b"err wsareaddb fail", b"-system", 0);
    sink.close_db_socket();
    let mut ret = 0i32;
    let ip = i32::from_le_bytes(ctx.state.local_ip);
    let addr = ctx.state.db_server_addr;
    let port = ctx.state.db_server_port;
    for _ in 0..2 {
        ret = sink.connect_db_server(&addr, port, ip, NET_READDB);
        if ret != 0 {
            break;
        }
        sink.w2_sleep_ms(200);
    }
    if ret == 0 {
        write_server_log(ctx, soa, sink, b"reconnect DB fail.", b"-system", 0);
        sink.w2_loop_quit(0);
        return;
    }
    if sleep_on_ok {
        sink.w2_sleep_ms(200);
    }
    sink.w2_loop_quit(0);
}

fn handle_net_read_db(
    ctx: &mut RuntimeContext<'_>,
    mut soa: Option<&mut RuntimeSoA>,
    sink: &mut dyn ServerRuntimeSink,
    ev: &W2Event,
) {
    if ev.net == W2_NET_WRITE {
        sink.send_db_message();
        return;
    }
    if ev.net != W2_NET_READ {
        reconnect_db_and_quit(ctx, soa, sink, true);
        return;
    }
    if sink.recv_db() == 0 {
        reconnect_db_and_quit(ctx, soa, sink, false);
        return;
    }
    let mut msg_buf = [0u8; 8192];
    loop {
        let mut err = 0i32;
        let mut err_code = 0i32;
        let len = sink.read_db_message(&mut msg_buf, &mut err, &mut err_code);
        if len == 0 {
            break;
        }
        if err == 1 || err == 2 {
            let mut s = String::with_capacity(48);
            let _ = write!(s, "err readdb ({err}),{err_code}");
            ctx.state.set_temp(s.as_bytes());
            write_server_log(ctx, soa.as_deref_mut(), sink, s.as_bytes(), b"-system", 0);
            break;
        }
        sink.process_db_message(&msg_buf[..len]);
    }
}

fn handle_net_read_user(
    ctx: &mut RuntimeContext<'_>,
    mut soa: Option<&mut RuntimeSoA>,
    sink: &mut dyn ServerRuntimeSink,
    ev: &W2Event,
) {
    let user_idx = if let Some(s) = soa.as_deref() {
        find_user_from_socket_simd(&s.sock_fd, ev.fd)
    } else {
        find_user_from_socket_scalar(ctx.users, ev.fd)
    };
    if user_idx == 0 {
        sink.w2_close_socket(ev.fd);
        return;
    }
    if ev.net == W2_NET_WRITE {
        sink.send_user_message(user_idx);
        return;
    }
    let (acct, ip, umode, mmode, rpos, ppos, spos) = {
        let u = &ctx.users[user_idx];
        let mm = ctx.mobs.get(user_idx).map_or(0, |m| m.mode);
        (u.account_name, u.ip, u.mode, mm, u.recv_pos, u.proc_pos, u.send_pos)
    };
    if ev.net != W2_NET_READ {
        fmt_temp_two(ctx, "clo,fd ", umode, "-", mmode);
        let t_copy = ctx.state.temp_bytes().to_vec();
        write_server_log(ctx, soa.as_deref_mut(), sink, &t_copy, &acct, ip);
        sink.close_user(user_idx);
        ctx.mark_user_empty(user_idx);
        if let Some(s) = soa {
            s.clear_user_slot(user_idx);
        }
        return;
    }
    let (ret, err_no) = sink.recv_user(user_idx);
    if ret == 0 {
        let mut s = String::with_capacity(64);
        let _ = write!(s, "err,socket {err_no} {rpos}-{ppos}-{spos} {umode}-{mmode}");
        ctx.state.set_temp(s.as_bytes());
        let (retry_ret, _) = sink.recv_user(user_idx);
        if retry_ret == 0 {
            write_server_log(ctx, soa.as_deref_mut(), sink, b"err,retry_recv fail", &acct, ip);
            sink.close_user(user_idx);
            ctx.mark_user_empty(user_idx);
            if let Some(s_mut) = soa {
                s_mut.clear_user_slot(user_idx);
            }
            return;
        }
    } else if ret == -1 {
        let mut s = String::with_capacity(64);
        let _ = write!(s, "clo,receive {rpos}-{ppos}-{spos} {umode}-{mmode}");
        ctx.state.set_temp(s.as_bytes());
        // Preserves legacy literal string format passed to Log in Server_Window.cpp:398.
        write_server_log(ctx, soa.as_deref_mut(), sink, b"clo,receive %d-%d-%d", &acct, ip);
        sink.close_user(user_idx);
        ctx.mark_user_empty(user_idx);
        if let Some(s_mut) = soa {
            s_mut.clear_user_slot(user_idx);
        }
        return;
    }

    let mut msg_buf = [0u8; 8192];
    loop {
        let mut err = 0i32;
        let mut err_code = 0i32;
        let len = sink.read_user_message(user_idx, &mut msg_buf, &mut err, &mut err_code);
        if len == 0 {
            break;
        }
        if err == 1 || err == 2 {
            ctx.users[user_idx].account_name[15] = 0;
            ctx.users[user_idx].account_name[14] = 0;
            let acct_trimmed = ctx.users[user_idx].account_name;
            if let Some(s_mut) = soa.as_deref_mut()
                && user_idx < MAX_USER
            {
                s_mut.account_name[user_idx][15] = 0;
                s_mut.account_name[user_idx][14] = 0;
            }
            let mut s = String::with_capacity(48);
            let _ = write!(s, "err,read ({err}),{err_code}");
            ctx.state.set_temp(s.as_bytes());
            write_server_log(ctx, soa, sink, s.as_bytes(), &acct_trimmed, ip);
            sink.tm_metric_add(TM_REJECTED_READ, 1);
            break;
        }
        sink.tm_metric_add(TM_PACKETS, 1);
        sink.process_client_message(user_idx, &msg_buf[..len], 0);
    }
}

fn handle_net_accept(
    ctx: &mut RuntimeContext<'_>,
    mut soa: Option<&mut RuntimeSoA>,
    sink: &mut dyn ServerRuntimeSink,
    ev: &W2Event,
) {
    if ev.error != 0 {
        write_server_log(ctx, soa, sink, b"err,- accept - wsagetselecterror", b"-system", 0);
        return;
    }
    let user_idx = if let Some(s) = soa.as_deref() {
        find_empty_user_simd(&s.user_mode)
    } else {
        find_empty_user_scalar(ctx.users)
    };
    if user_idx == 0 {
        write_server_log(ctx, soa, sink, b"err,accept fail - no empty", b"-system", 0);
        return;
    }
    let (ok, new_fd) = sink.accept_user(user_idx, ctx.listen_sock_fd);
    if !ok {
        return;
    }
    ctx.users[user_idx].mode = crate::tables::sec_timer_tables::USER_ACCEPT;
    ctx.users[user_idx].sock_fd = new_fd;
    if let Some(s_mut) = soa.as_deref_mut() {
        s_mut.set_user_slot(
            user_idx,
            ctx.users[user_idx].mode,
            new_fd,
            ctx.users[user_idx].ip,
            ctx.users[user_idx].account_name,
        );
    }
    if !sink.netguard_accept(user_idx) {
        sink.close_user(user_idx);
        ctx.mark_user_empty(user_idx);
        if let Some(s_mut) = soa {
            s_mut.clear_user_slot(user_idx);
        }
        return;
    }
    if user_idx >= MAX_USER - ADMIN_RESERV {
        let msg = ctx.state.msg_reconnect;
        sink.send_client_message(user_idx, &msg);
        sink.send_user_message(user_idx);
        sink.close_user(user_idx);
        ctx.mark_user_empty(user_idx);
        if let Some(s_mut) = soa {
            s_mut.clear_user_slot(user_idx);
        }
        return;
    }
    if ctx.state.server_down != -1000 {
        let msg = ctx.state.msg_reboot_no_conn;
        sink.send_client_message(user_idx, &msg);
        sink.close_user(user_idx);
        ctx.mark_user_empty(user_idx);
        if let Some(s_mut) = soa {
            s_mut.clear_user_slot(user_idx);
        }
    }
}

/// Scalar event dispatch (`Server_Window.cpp::OnServerEvent`).
pub fn on_server_event(ctx: &mut RuntimeContext<'_>, sink: &mut dyn ServerRuntimeSink, ev: &W2Event) {
    match ev.code {
        W2_EVENT_TIMER | W2_EVENT_COMMAND | W2_EVENT_CLOSE => handle_timer_or_command(ctx, sink, ev, false),
        NET_READBILL => handle_net_read_bill(ctx, None, sink, ev),
        NET_READDB => handle_net_read_db(ctx, None, sink, ev),
        NET_READ => handle_net_read_user(ctx, None, sink, ev),
        NET_ACCEPT => handle_net_accept(ctx, None, sink, ev),
        _ => {}
    }
}

/// SoA + SIMD-accelerated event dispatch (`Server_Window.cpp::OnServerEvent`).
pub fn on_server_event_soa(
    ctx: &mut RuntimeContext<'_>,
    soa: &mut RuntimeSoA,
    sink: &mut dyn ServerRuntimeSink,
    ev: &W2Event,
) {
    match ev.code {
        W2_EVENT_TIMER | W2_EVENT_COMMAND | W2_EVENT_CLOSE => handle_timer_or_command(ctx, sink, ev, true),
        NET_READBILL => handle_net_read_bill(ctx, Some(soa), sink, ev),
        NET_READDB => handle_net_read_db(ctx, Some(soa), sink, ev),
        NET_READ => handle_net_read_user(ctx, Some(soa), sink, ev),
        NET_ACCEPT => handle_net_accept(ctx, Some(soa), sink, ev),
        _ => {}
    }
}

/// Dispatches a contiguous event queue batch through [`on_server_event_soa`].
pub fn process_event_batch_soa(
    ctx: &mut RuntimeContext<'_>,
    soa: &mut RuntimeSoA,
    sink: &mut dyn ServerRuntimeSink,
    events: &[W2Event],
) {
    for ev in events {
        on_server_event_soa(ctx, soa, sink, ev);
    }
}
