//! Async Tokio daemon loop hosting `DB_PORT` (`7514`), `ADMIN_PORT` (`8895`),
//! `control.fifo`, OS signals, per-account PostgreSQL execution, periodic imports/maintenance,
//! status page, and metrics exposition.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::MAX_SERVER;
use tokio::net::TcpListener;
use tokio::sync::mpsc;

use super::async_ops::{AccountExecutor, DbCompletion, apply_completion, dispatch_tm_packet_pg};
use super::config::{apply_world_state_from_db, init_state_from_dir, load_base_mobs, write_config, write_guild_info};
use super::control::{ControlCmd, open_control_fifo, spawn_control_task};
use super::imports::{
    append_log_line, flush_daily_logs, import_users, run_file_imports_pg, update_users, write_metrics_file,
    write_status_page,
};
use super::net_io::{NetEvent, spawn_admin_accept_loop, spawn_tm_accept_loop};
use crate::state::DbServerState;
use crate::state::admin_handlers::dispatch_admin_packet;
use crate::state::world_handlers::{dispatch_tmsrv_packet, on_tmsrv_accepted};
use crate::storage::StorageBackend;
use crate::wire::{ADMIN_PORT, DB_PORT};

const PRUNE_INTERVAL_SECS: u64 = 6 * 3600;
const MARKET_EXPIRE_INTERVAL_SECS: u64 = 5 * 60;
const SHUTDOWN_DRAIN_TIMEOUT: Duration = Duration::from_secs(45);

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

async fn recv_completion(rx: &mut Option<mpsc::UnboundedReceiver<DbCompletion>>) -> Option<DbCompletion> {
    match rx {
        Some(r) => r.recv().await,
        None => std::future::pending().await,
    }
}

/// Runs the drop-in `DBSrv` daemon using `run_dir` (normally `.`) on standard ports (`7514` / `8895`).
pub async fn run_daemon(run_dir: &Path) -> Result<(), String> {
    run_daemon_with_ports(run_dir, DB_PORT, ADMIN_PORT).await
}

/// Runs the drop-in `DBSrv` daemon bound to explicit `db_port` and `admin_port` (e.g. `0` for tests).
pub async fn run_daemon_with_ports(run_dir: &Path, db_port: u16, admin_port: u16) -> Result<(), String> {
    let (store, w2db_log) = StorageBackend::connect_from_dir(run_dir)
        .await
        .map_err(|e| e.to_string())?;
    run_daemon_with_backend(run_dir, db_port, admin_port, store, w2db_log).await
}

/// Runs the drop-in `DBSrv` daemon with an explicit pre-initialized [`StorageBackend`] (useful for isolated tests).
pub async fn run_daemon_with_backend(
    run_dir: &Path,
    db_port: u16,
    admin_port: u16,
    mut store: StorageBackend,
    w2db_log: Option<String>,
) -> Result<(), String> {
    let mut state = init_state_from_dir(run_dir)?;
    if let Some(msg) = w2db_log {
        append_log_line(run_dir, "-system", &msg);
        let rlogs = store.reset_sessions().await;
        state.push_store_logs(rlogs);
        if let Some((cfg_opt, guilds, ranking)) = store.load_world_state(state.server_index as i16).await? {
            let need_seed_cfg = cfg_opt.is_none();
            let (g_count, r_count) = (guilds.len(), ranking.len());
            apply_world_state_from_db(&mut state, cfg_opt, &guilds, &ranking);
            if need_seed_cfg {
                store.persist_world_config(state.server_index as i16, state.config);
            }
            append_log_line(
                run_dir,
                "-system",
                &format!(
                    "sys,world_state carregado do Postgres (sapphire={}, guilds={g_count}, ranking={r_count})",
                    state.config.sapphire
                ),
            );
        }
    }

    let (mut executor, mut done_rx) = match store.pg() {
        Some(pg) => {
            let (exec, rx) = AccountExecutor::new(pg.clone());
            (Some(exec), Some(rx))
        }
        None => (None, None),
    };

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
    let tm_accept_handle = spawn_tm_accept_loop(
        db_listener,
        state.server_list.clone(),
        state.server_index,
        state.local_ip,
        ev_tx.clone(),
        run_dir.to_path_buf(),
    );
    let admin_accept_handle = spawn_admin_accept_loop(admin_listener, ev_tx);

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
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut sec_counter: u64 = 0;
    let mut rng = W2Rng::new(start_unix as u32 | 1);
    let import_running = Arc::new(AtomicBool::new(false));
    let prune_running = Arc::new(AtomicBool::new(false));
    let market_expire_running = Arc::new(AtomicBool::new(false));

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
            Some(comp) = recv_completion(&mut done_rx) => {
                if let Some(exec) = executor.as_mut() {
                    apply_completion(comp, &mut state, exec).await;
                }
            }
            _ = tick.tick() => {
                sec_counter += 1;
                if let Some(exec) = executor.as_mut() {
                    exec.reap_finished();
                    if import_running
                        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                        .is_ok()
                    {
                        let flag = Arc::clone(&import_running);
                        let pg = exec.pg().clone();
                        let dir = run_dir.to_path_buf();
                        let sidx = state.server_index;
                        let done_tx = exec.done_tx();
                        tokio::spawn(async move {
                            let logs = run_file_imports_pg(&dir, sidx, &pg).await;
                            if !logs.is_empty() {
                                let _ = done_tx.send(DbCompletion::BackgroundLogs { logs, meta: None });
                            }
                            flag.store(false, Ordering::Release);
                        });
                    }
                    if sec_counter.is_multiple_of(PRUNE_INTERVAL_SECS)
                        && prune_running
                            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                            .is_ok()
                    {
                        let flag = Arc::clone(&prune_running);
                        let pg = exec.pg().clone();
                        let done_tx = exec.done_tx();
                        tokio::spawn(async move {
                            let logs = match pg.prune_maintenance(w2db::store::DEFAULT_ORPHAN_TTL_DAYS).await {
                                Ok(rep) if rep.deleted_orphans > 0 || rep.deleted_registrations > 0 => vec![(
                                    format!(
                                        "sys,w2db prune orphans={} expired_registrations={}",
                                        rep.deleted_orphans, rep.deleted_registrations
                                    ),
                                    "-system".to_string(),
                                )],
                                Ok(_) => Vec::new(),
                                Err(e) => vec![(format!("err,w2db prune: {e}"), "-system".to_string())],
                            };
                            if !logs.is_empty() {
                                let _ = done_tx.send(DbCompletion::BackgroundLogs { logs, meta: None });
                            }
                            flag.store(false, Ordering::Release);
                        });
                    }
                    if sec_counter.is_multiple_of(MARKET_EXPIRE_INTERVAL_SECS)
                        && market_expire_running
                            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                            .is_ok()
                    {
                        let flag = Arc::clone(&market_expire_running);
                        let pool = exec.pg().pool().clone();
                        let done_tx = exec.done_tx();
                        tokio::spawn(async move {
                            let logs = match w2db::market::expire_stale(&pool).await {
                                Ok(rep) if rep.expired_listings > 0 || rep.expired_buy_orders > 0 => vec![(
                                    format!(
                                        "sys,market expire listings={} buy_orders={}",
                                        rep.expired_listings, rep.expired_buy_orders
                                    ),
                                    "-system".to_string(),
                                )],
                                Ok(_) => Vec::new(),
                                Err(e) => vec![(format!("err,market expire: {e}"), "-system".to_string())],
                            };
                            if !logs.is_empty() {
                                let _ = done_tx.send(DbCompletion::BackgroundLogs { logs, meta: None });
                            }
                            flag.store(false, Ordering::Release);
                        });
                    }
                } else {
                    import_users(run_dir, &mut state, &mut store).await;
                    update_users(run_dir, &mut state, &mut store).await;
                }
                if sec_counter.is_multiple_of(15) {
                    write_metrics_file(&mut state, start_unix, unix_now());
                }
                if sec_counter.is_multiple_of(30) {
                    write_status_page(run_dir, &state, &mut rng);
                }
            }
            Some(ev) = ev_rx.recv() => {
                handle_net_event(ev, &mut state, &mut store, executor.as_mut(), &mut tm_peers, &mut admin_peers).await;
            }
        }
    }

    // Stop accepting new TCP peers and enqueue any already-buffered network events (e.g. final SAVING_QUIT).
    tm_accept_handle.abort();
    admin_accept_handle.abort();
    while let Ok(ev) = ev_rx.try_recv() {
        handle_net_event(
            ev,
            &mut state,
            &mut store,
            executor.as_mut(),
            &mut tm_peers,
            &mut admin_peers,
        )
        .await;
    }

    if let (Some(exec), Some(mut rx)) = (executor, done_rx) {
        exec.drain(&mut rx, &mut state, &tm_peers, &admin_peers, SHUTDOWN_DRAIN_TIMEOUT)
            .await;
    }

    if store.is_w2db() {
        let rlogs = store.reset_sessions().await;
        state.push_store_logs(rlogs);
    }

    drain_outboxes(&mut state, &tm_peers, &admin_peers);
    flush_daily_logs(run_dir, &mut state);
    if !store.is_w2db() {
        write_config(run_dir, &state.config);
        write_guild_info(run_dir, &state.guild_info);
    }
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
    executor: Option<&mut AccountExecutor>,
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
            if let Some(exec) = executor {
                let _ = dispatch_tm_packet_pg(state, store, exec, slot, &payload).await;
            } else {
                let _ = dispatch_tmsrv_packet(state, store, slot, &payload).await;
            }
        }
        NetEvent::TmClosed { slot, gen_id } => {
            if slot < MAX_SERVER && tm_peers[slot].0 == gen_id {
                tm_peers[slot].1 = None;
                if let Some(exec) = executor {
                    for acc in state.drain_channel_sessions(slot) {
                        exec.enqueue_clear_session(acc);
                    }
                } else {
                    state.clear_channel(slot, store).await;
                }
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
