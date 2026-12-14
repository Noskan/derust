//! Main async Tokio event loop for `TMSrv`: boot, timers, network, `control.fifo`, and clean shutdown.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tmsrv_core::metrics::TmMetricId;
use tmsrv_core::systems::runtime_state::LogChannel;
use tmsrv_core::tables::MAX_USER;
use tmsrv_core::tables::sec_timer_tables::{USER_EMPTY, USER_SAVING4QUIT};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};

use super::config::DaemonConfig;
use super::control::{ControlCmd, control_fifo_path, open_control_fifo, spawn_control_task};
use super::logging::{flush_logs, write_metrics_file};
use super::net_io::{DbWriteCmd, NetEvent, connect_dbsrv, spawn_client_accept_loop};
use super::server_alert;
use crate::sink::LiveSink;
use crate::world::TmWorld;
use crate::world::dispatch::{dispatch_client_packet, dispatch_db_packet, save_all_players, tick_min, tick_sec};
use crate::world::loader::{boot_from_dir, reload_game_config, reload_guild, reload_guild_names, reload_npc_generator};
use crate::world::loader_files::{load_read_files, write_guild_state_files};

type ClientWriter = Option<(u64, mpsc::UnboundedSender<Vec<u8>>)>;

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Optional overrides for test harnesses (custom DB/game ports and lifecycle handles).
#[derive(Default)]
pub struct DaemonOptions {
    pub bind_ip: Option<Ipv4Addr>,
    pub game_port: Option<u16>,
    pub db_override: Option<(String, u16)>,
    pub ready_tx: Option<oneshot::Sender<u16>>,
    pub shutdown_rx: Option<oneshot::Receiver<()>>,
}

/// Runs `TMSrv` from `cfg` until clean shutdown (`SIGTERM`, `SIGINT`, `control.fifo exit`, or reboot).
pub async fn run_daemon(cfg: DaemonConfig) -> Result<(), String> {
    run_daemon_with_options(cfg, DaemonOptions::default()).await
}

/// Runs `TMSrv` with explicit bind/DB/lifecycle hooks for both production and TCP E2E tests.
pub async fn run_daemon_with_options(cfg: DaemonConfig, opts: DaemonOptions) -> Result<(), String> {
    let start_instant = Instant::now();
    let (mut world, mut sink) = boot_from_dir(cfg.run_dir.clone(), start_instant)?;
    flush_logs(&world.run_dir, &mut sink.logs);

    let (db_addr, db_port) = opts
        .db_override
        .unwrap_or_else(|| (world.db_server_addr.clone(), world.db_server_port));
    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel::<NetEvent>();
    let db_tx = connect_dbsrv(&db_addr, db_port, ev_tx.clone()).await?;
    sink.db_connected = true;
    world.sec_timer.db_sock_active = true;
    world.update_metrics_gauges(true);

    let bind_ip = opts.bind_ip.unwrap_or(Ipv4Addr::UNSPECIFIED);
    let listen_port = opts.game_port.unwrap_or(world.game_port);
    let listener = TcpListener::bind((bind_ip, listen_port))
        .await
        .map_err(|e| format!("bind {bind_ip}:{listen_port} failed: {e}"))?;
    let bound_port = listener.local_addr().map(|a| a.port()).unwrap_or(listen_port);
    if let Some(tx) = opts.ready_tx {
        let _ = tx.send(bound_port);
    }
    spawn_client_accept_loop(listener, ev_tx, cfg.proxy_protocol);

    let fifo = open_control_fifo(&cfg.run_dir);
    let (ctrl_tx, mut ctrl_rx) = mpsc::channel::<ControlCmd>(16);
    spawn_control_task(fifo, ctrl_tx);

    let mut sigterm =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).map_err(|e| e.to_string())?;
    let mut sigint =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt()).map_err(|e| e.to_string())?;
    let mut shutdown_rx = opts.shutdown_rx;

    if cfg.proxy_protocol {
        sink.push_log(
            LogChannel::General,
            "sys,proxy protocol v1 enabled (W2_PROXY_PROTOCOL)",
            "-system",
            0,
        );
    }
    if let Some(mdir) = cfg.metrics_dir.as_deref() {
        sink.push_log(
            LogChannel::General,
            "sys,metrics enabled (W2_METRICS_DIR)",
            "-system",
            0,
        );
        write_metrics_file(&mut world, Some(mdir), unix_now());
    }
    flush_logs(&world.run_dir, &mut sink.logs);

    let mut client_writers: Vec<ClientWriter> = vec![None; MAX_USER];
    let mut gen_to_slot: HashMap<u64, usize> = HashMap::new();
    let mut sec_tick = tokio::time::interval(Duration::from_millis(500));
    let mut min_tick = tokio::time::interval(Duration::from_secs(12));
    sec_tick.tick().await;
    min_tick.tick().await;
    let mut last_metrics_write = Instant::now();

    loop {
        flush_outboxes(&mut world, &mut sink, &mut client_writers, &mut gen_to_slot, &db_tx);
        flush_logs(&world.run_dir, &mut sink.logs);
        if sink.quit_requested.is_some() {
            break;
        }
        tokio::select! {
            Some(ev) = ev_rx.recv() => {
                handle_net_event(&mut world, &mut sink, &mut client_writers, &mut gen_to_slot, ev);
            }
            Some(cmd) = ctrl_rx.recv() => {
                if handle_control_cmd(&mut world, &mut sink, cmd) {
                    break;
                }
            }
            _ = sec_tick.tick() => {
                tick_sec(&mut world, &mut sink);
                if last_metrics_write.elapsed() >= Duration::from_secs(15) {
                    last_metrics_write = Instant::now();
                    write_metrics_file(&mut world, cfg.metrics_dir.as_deref(), unix_now());
                }
            }
            _ = min_tick.tick() => {
                tick_min(&mut world, &mut sink);
            }
            _ = sigterm.recv() => {
                break;
            }
            _ = sigint.recv() => {
                break;
            }
            _ = wait_optional_shutdown(&mut shutdown_rx) => {
                break;
            }
        }
    }

    shutdown_daemon(
        &mut world,
        &mut sink,
        &cfg,
        &db_tx,
        &mut client_writers,
        &mut gen_to_slot,
    )
    .await;
    Ok(())
}

async fn wait_optional_shutdown(rx: &mut Option<oneshot::Receiver<()>>) {
    match rx.as_mut() {
        Some(r) => {
            let _ = r.await;
        }
        None => std::future::pending::<()>().await,
    }
}

fn handle_net_event(
    world: &mut TmWorld,
    sink: &mut LiveSink,
    writers: &mut [ClientWriter],
    gen_to_slot: &mut HashMap<u64, usize>,
    ev: NetEvent,
) {
    match ev {
        NetEvent::ClientConnected {
            peer_ip,
            gen_id,
            out_tx,
        } => match world.on_client_accept(sink, peer_ip, gen_id) {
            Ok(slot) => {
                writers[slot] = Some((gen_id, out_tx));
                gen_to_slot.insert(gen_id, slot);
            }
            Err(_banner) => drop(out_tx),
        },
        NetEvent::ClientPacket { gen_id, raw } => {
            if let Some(&slot) = gen_to_slot.get(&gen_id) {
                dispatch_client_packet(world, sink, slot, &raw, false);
            }
        }
        NetEvent::ClientBadFrame { gen_id } => {
            world.client.metrics.add(TmMetricId::RejectedRead, 1.0);
            if let Some(&slot) = gen_to_slot.get(&gen_id) {
                let ip = world.users[slot].ip;
                sink.push_log(LogChannel::General, "err,readmessage bad frame", "-system", ip);
            }
        }
        NetEvent::ClientClosed { gen_id } => {
            if let Some(slot) = gen_to_slot.remove(&gen_id) {
                writers[slot] = None;
                world.on_client_disconnect(sink, slot);
            }
        }
        NetEvent::DbPacket(raw) => dispatch_db_packet(world, sink, &raw),
        NetEvent::DbDisconnected => {
            sink.db_connected = false;
            world.sec_timer.db_sock_active = false;
            for slot in 1..MAX_USER {
                if world.users[slot].mode == USER_SAVING4QUIT {
                    world.users[slot].mode = USER_EMPTY;
                    world.sync_user_slot(slot);
                }
            }
            world.update_metrics_gauges(false);
            sink.push_log(LogChannel::General, "err wsareaddb", "-system", 0);
        }
    }
}

fn handle_control_cmd(world: &mut TmWorld, sink: &mut LiveSink, cmd: ControlCmd) -> bool {
    match cmd {
        ControlCmd::Exit => true,
        ControlCmd::Reboot => {
            world.runtime.server_down = 1;
            world.sec_timer.server_down = 1;
            world.client.server_down = 1;
            world.imple.server_down = 1;
            false
        }
        ControlCmd::ReloadMob => {
            reload_npc_generator(world, sink, true);
            false
        }
        ControlCmd::SaveAll => {
            save_all_players(world, sink);
            false
        }
        ControlCmd::ReadGuild => {
            reload_guild(world);
            false
        }
        ControlCmd::ReadGuildName => {
            reload_guild_names(world);
            false
        }
        ControlCmd::ReadGameConfig => {
            reload_game_config(world);
            load_read_files(world, sink);
            world.sync_shared_scalars();
            false
        }
    }
}

fn flush_outboxes(
    world: &mut TmWorld,
    sink: &mut LiveSink,
    writers: &mut [ClientWriter],
    gen_to_slot: &mut HashMap<u64, usize>,
    db_tx: &mpsc::UnboundedSender<DbWriteCmd>,
) {
    for pkt in sink.db_outbox.drain(..) {
        let _ = db_tx.send(DbWriteCmd::Packet(pkt));
    }
    let default_tick = sink.tick_ms();
    for mut msg in sink.client_outbox.drain(..) {
        if msg.payload.len() >= 12
            && u32::from_le_bytes([msg.payload[8], msg.payload[9], msg.payload[10], msg.payload[11]]) == 0
        {
            msg.payload[8..12].copy_from_slice(&default_tick.to_le_bytes());
        }
        if msg.conn > 0
            && msg.conn < writers.len()
            && let Some((_, tx)) = &writers[msg.conn]
            && tx.send(msg.payload).is_err()
            && let Some((gid, _)) = writers[msg.conn].take()
        {
            gen_to_slot.remove(&gid);
        }
    }
    for (slot, wslot) in writers.iter_mut().enumerate().take(MAX_USER).skip(1) {
        if (world.users[slot].mode == USER_EMPTY || !world.users[slot].sock_active)
            && let Some((gid, tx)) = wslot.take()
        {
            gen_to_slot.remove(&gid);
            drop(tx);
        }
    }
}

async fn shutdown_daemon(
    world: &mut TmWorld,
    sink: &mut LiveSink,
    cfg: &DaemonConfig,
    db_tx: &mpsc::UnboundedSender<DbWriteCmd>,
    writers: &mut [ClientWriter],
    gen_to_slot: &mut HashMap<u64, usize>,
) {
    server_alert("Você realmente deseja desligar o server?", "Aviso!!!");
    save_all_players(world, sink);
    flush_outboxes(world, sink, writers, gen_to_slot, db_tx);
    write_guild_state_files(world);
    write_metrics_file(world, cfg.metrics_dir.as_deref(), unix_now());
    flush_logs(&world.run_dir, &mut sink.logs);
    let (ack_tx, ack_rx) = oneshot::channel();
    if db_tx.send(DbWriteCmd::DrainAndClose(ack_tx)).is_ok() {
        let _ = tokio::time::timeout(Duration::from_secs(15), ack_rx).await;
    }
    let _ = remove_fifo_if_present(&world.run_dir);
}

fn remove_fifo_if_present(run_dir: &Path) -> std::io::Result<()> {
    let p = control_fifo_path(run_dir);
    if p.exists() {
        std::fs::remove_file(p)?;
    }
    Ok(())
}
