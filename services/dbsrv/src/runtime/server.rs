//! Async Tokio daemon loop hosting `DB_PORT` (`7514`), `ADMIN_PORT` (`8895`),
//! `control.fifo`, OS signals, periodic imports, status page, and metrics exposition.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::MAX_SERVER;
use tokio::net::TcpListener;
use tokio::sync::mpsc;

use super::config::{init_state_from_dir, load_base_mobs, write_config, write_guild_info};
use super::control::{ControlCmd, open_control_fifo, spawn_control_task};
use super::imports::{
    append_log_line, flush_daily_logs, import_users, update_users, write_metrics_file, write_status_page,
};
use super::net_io::{NetEvent, spawn_admin_accept_loop, spawn_tm_accept_loop};
use crate::state::DbServerState;
use crate::state::admin_handlers::dispatch_admin_packet;
use crate::state::world_handlers::{dispatch_tmsrv_packet, on_tmsrv_accepted};
use crate::storage::StorageBackend;
use crate::wire::{ADMIN_PORT, DB_PORT};

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Runs the drop-in `DBSrv` daemon using `run_dir` (normally `.`) on standard ports (`7514` / `8895`).
pub async fn run_daemon(run_dir: &Path) -> Result<(), String> {
    run_daemon_with_ports(run_dir, DB_PORT, ADMIN_PORT).await
}

/// Runs the drop-in `DBSrv` daemon bound to explicit `db_port` and `admin_port` (e.g. `0` for tests).
pub async fn run_daemon_with_ports(run_dir: &Path, db_port: u16, admin_port: u16) -> Result<(), String> {
    let mut state = init_state_from_dir(run_dir)?;
    let (mut store, w2db_log) = StorageBackend::connect_from_dir(run_dir)
        .await
        .map_err(|e| e.to_string())?;
    if let Some(msg) = w2db_log {
        append_log_line(run_dir, "-system", &msg);
        let rlogs = store.reset_sessions().await;
        state.push_store_logs(rlogs);
    }

    let db_listener = TcpListener::bind(("0.0.0.0", db_port))
        .await
        .map_err(|e| format!("bind port {db_port} failed: {e}"))?;
    let admin_listener = TcpListener::bind(("0.0.0.0", admin_port))
        .await
        .map_err(|e| format!("bind port {admin_port} failed: {e}"))?;

    let fifo = open_control_fifo(run_dir);
    let (ctrl_tx, mut ctrl_rx) = mpsc::channel::<ControlCmd>(16);
    spawn_control_task(fifo, ctrl_tx);

    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel::<NetEvent>();
    spawn_tm_accept_loop(
        db_listener,
        state.server_list.clone(),
        state.server_index,
        state.local_ip,
        ev_tx.clone(),
        run_dir.to_path_buf(),
    );
    spawn_admin_accept_loop(admin_listener, ev_tx);

    let mut sigterm =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).map_err(|e| e.to_string())?;
    let mut sigint =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt()).map_err(|e| e.to_string())?;

    let start_unix = unix_now();
    if std::env::var_os("W2_METRICS_DIR").is_some_and(|v| !v.is_empty()) {
        append_log_line(run_dir, "-system", "sys,metrics enabled (W2_METRICS_DIR)");
        write_metrics_file(&mut state, start_unix, start_unix);
    }

    let mut tm_peers: Vec<(u64, Option<mpsc::UnboundedSender<Vec<u8>>>)> = vec![(0, None); MAX_SERVER];
    let mut admin_peers: Vec<(u64, Option<mpsc::UnboundedSender<Vec<u8>>>)> = vec![(0, None); 10];
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
    let mut sec_counter: u64 = 0;
    let mut rng = W2Rng::new(start_unix as u32 | 1);

    loop {
        drain_outboxes(&mut state, &tm_peers, &admin_peers);
        flush_daily_logs(run_dir, &mut state);

        tokio::select! {
            Some(cmd) = ctrl_rx.recv() => {
                match cmd {
                    ControlCmd::Exit => break,
                    ControlCmd::ReloadMobBase => {
                        if let Ok(mobs) = load_base_mobs(run_dir) {
                            state.base_mobs = mobs;
                        }
                    }
                }
            }
            _ = sigterm.recv() => break,
            _ = sigint.recv() => break,
            _ = tick.tick() => {
                sec_counter += 1;
                import_users(run_dir, &mut state, &mut store).await;
                update_users(run_dir, &mut state, &mut store).await;
                if sec_counter.is_multiple_of(15) {
                    write_metrics_file(&mut state, start_unix, unix_now());
                }
                if sec_counter.is_multiple_of(30) {
                    write_status_page(run_dir, &state, &mut rng);
                }
            }
            Some(ev) = ev_rx.recv() => {
                handle_net_event(ev, &mut state, &mut store, &mut tm_peers, &mut admin_peers).await;
            }
        }
    }

    drain_outboxes(&mut state, &tm_peers, &admin_peers);
    flush_daily_logs(run_dir, &mut state);
    write_config(run_dir, &state.config);
    write_guild_info(run_dir, &state.guild_info);
    write_metrics_file(&mut state, start_unix, unix_now());
    for (_, sender) in tm_peers.iter_mut().chain(admin_peers.iter_mut()) {
        *sender = None;
    }
    Ok(())
}

async fn handle_net_event(
    ev: NetEvent,
    state: &mut DbServerState,
    store: &mut StorageBackend,
    tm_peers: &mut [(u64, Option<mpsc::UnboundedSender<Vec<u8>>>)],
    admin_peers: &mut [(u64, Option<mpsc::UnboundedSender<Vec<u8>>>)],
) {
    match ev {
        NetEvent::TmConnected { slot, gen_id, tx } => {
            if slot < MAX_SERVER {
                tm_peers[slot] = (gen_id, Some(tx));
                on_tmsrv_accepted(state, slot);
            }
        }
        NetEvent::TmPacket { slot, payload } => {
            let _ = dispatch_tmsrv_packet(state, store, slot, &payload).await;
        }
        NetEvent::TmClosed { slot, gen_id } => {
            if slot < MAX_SERVER && tm_peers[slot].0 == gen_id {
                tm_peers[slot].1 = None;
                state.clear_channel(slot, store);
            }
        }
        NetEvent::AdminConnected { slot, gen_id, ip, tx } => {
            if slot < state.admins.len() {
                admin_peers[slot] = (gen_id, Some(tx));
                state.admins[slot].connected = true;
                state.admins[slot].ip_addr = ip;
                state.admins[slot].level = -1;
            }
        }
        NetEvent::AdminPacket { slot, payload } => {
            if slot < state.admins.len() {
                let _ = dispatch_admin_packet(state, store, slot, &payload).await;
            }
        }
        NetEvent::AdminClosed { slot, gen_id } => {
            if slot < state.admins.len() && admin_peers[slot].0 == gen_id {
                admin_peers[slot].1 = None;
                state.admins[slot] = Default::default();
            }
        }
    }
}

fn drain_outboxes(
    state: &mut DbServerState,
    tm_peers: &[(u64, Option<mpsc::UnboundedSender<Vec<u8>>>)],
    admin_peers: &[(u64, Option<mpsc::UnboundedSender<Vec<u8>>>)],
) {
    while let Some(out) = state.outbox.pop_front() {
        if let Some((_, Some(tx))) = tm_peers.get(out.conn) {
            let _ = tx.send(out.payload);
        }
    }
    while let Some(out) = state.admin_outbox.pop_front() {
        if let Some((_, Some(tx))) = admin_peers.get(out.admin_conn) {
            let _ = tx.send(out.payload);
        }
    }
}
