//! Core world dispatchers: client accept/disconnect, packet routing, 500ms/12s ticks, and save-all.

use std::net::Ipv4Addr;
use std::time::Instant;

use dbsrv_core::protocol::market_wire::{DB_MARKET_NOTIFY_OPCODE, DB_MARKET_RESP_OPCODE};
use tmsrv_core::entities::UserSessionView;
use tmsrv_core::metrics::TmMetricId;
use tmsrv_core::systems::client_message::process_client_message;
use tmsrv_core::systems::db_message::process_db_message;
use tmsrv_core::systems::market::{exec_db_market_notify, exec_db_market_resp};
use tmsrv_core::systems::min_timer::process_min_timer;
use tmsrv_core::systems::sec_timer::process_sec_timer;
use tmsrv_core::systems::sec_timer_state::SecTimerTime;
use tmsrv_core::systems::session_lifecycle::{close_user, save_user};
use tmsrv_core::systems::world_event_state::WorldEventSink;
use tmsrv_core::tables::client_message_tables::ADMIN_RESERV;
use tmsrv_core::tables::sec_timer_tables::{USER_ACCEPT, USER_EMPTY, USER_SAVING4QUIT};
use tmsrv_core::tables::{MAX_USER, USER_PLAY};

use super::{TmWorld, actions};
use crate::sink::{LiveSink, cstr_slice};

fn current_sec_timer_time(sink: &LiveSink) -> SecTimerTime {
    let now = sink.wall_clock_parts();
    SecTimerTime {
        year: now.year,
        month: now.month,
        mday: now.mday,
        wday: now.wday,
        hour: now.hour,
        min: now.min,
        sec: now.sec,
        epoch_secs: now.epoch_secs,
    }
}

impl TmWorld {
    /// Allocates a slot for an incoming client connection after running `NetGuard` and admin/reboot guards.
    pub fn on_client_accept(&mut self, sink: &mut LiveSink, peer_ip: Ipv4Addr, gen_id: u64) -> Result<usize, Vec<u8>> {
        self.refresh_clock(sink);
        let ip_u32 = u32::from_le_bytes(peer_ip.octets());
        let now_ms = sink.tick_ms();
        let slot = self
            .users
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, u)| u.mode == USER_EMPTY && !u.sock_active)
            .map(|(i, _)| i);
        let Some(slot) = slot else {
            sink.on_user_log("err,accept fail - no empty", "-system", 0);
            return Err(Vec::new());
        };
        let active_same_ip = self
            .users
            .iter()
            .skip(1)
            .filter(|u| u.sock_active && u.ip == ip_u32)
            .count();
        if self
            .client
            .netguard
            .check_accept(ip_u32, active_same_ip, now_ms)
            .is_err()
        {
            self.client.metrics.add(TmMetricId::ConnectionsRefused, 1.0);
            sink.on_user_log(
                &format!("err,netguard refused accept from {peer_ip}"),
                "-system",
                ip_u32,
            );
            return Err(Vec::new());
        }
        if slot >= MAX_USER - ADMIN_RESERV {
            return Err(cstr_slice(&self.runtime.msg_reconnect).to_vec());
        }
        if self.runtime.server_down != -1000 {
            return Err(cstr_slice(&self.runtime.msg_reboot_no_conn).to_vec());
        }

        self.mobs[slot].leader = 0;
        self.mobs[slot].party_list.fill(0);
        self.mobs[slot].last_req_party = 0;
        self.users[slot] = UserSessionView {
            mode: USER_ACCEPT,
            sock_active: true,
            sock_fd: (gen_id & 0x7FFF_FFFF) as i32,
            ip: ip_u32,
            last_receive_time: self.sec_timer.sec_counter as i32,
            accept_sec: self.sec_timer.sec_counter,
            ..UserSessionView::default()
        };
        sink.active_user_socks[slot] = true;
        self.sync_user_slot(slot);
        Ok(slot)
    }

    /// Cleans up player state when TCP socket `slot` disconnects.
    pub fn on_client_disconnect(&mut self, sink: &mut LiveSink, slot: usize) {
        if slot == 0 || slot >= MAX_USER {
            return;
        }
        if self.users[slot].sock_active {
            self.with_session_ctx(|s| {
                close_user(s, sink, slot);
            });
            actions::drain_actions(self, sink);
        }
        if !sink.db_connected && self.users[slot].mode == USER_SAVING4QUIT {
            self.users[slot].mode = USER_EMPTY;
        }
        self.users[slot].sock_active = false;
        self.users[slot].sock_fd = 0;
        sink.active_user_socks[slot] = false;
        self.sync_user_slot(slot);
    }
}

/// Routes a single decrypted frame from client `conn` through `tmsrv-core` and drains deferred actions.
pub fn dispatch_client_packet(world: &mut TmWorld, sink: &mut LiveSink, conn: usize, raw: &[u8], is_server: bool) {
    world.refresh_clock(sink);
    if conn > 0 && conn < MAX_USER && world.users[conn].mode == USER_PLAY {
        world.last_play_pos[conn] = (world.mobs[conn].target_x, world.mobs[conn].target_y);
    }
    world.client.metrics.add(TmMetricId::Packets, 1.0);
    let opcode = if raw.len() >= 6 {
        u16::from_le_bytes([raw[4], raw[5]])
    } else {
        0
    };
    let saved = world.rejects.push_scope(conn, opcode, !is_server);
    world.with_client_ctx(|ctx| {
        process_client_message(ctx, sink, conn, raw, is_server);
    });
    actions::drain_actions(world, sink);
    world.rejects.pop_scope(saved);
    world.sync_user_slot(conn);
}

/// Routes a single decrypted frame from `DBSrv` through `tmsrv-core` and drains deferred actions.
pub fn dispatch_db_packet(world: &mut TmWorld, sink: &mut LiveSink, raw: &[u8]) {
    world.refresh_clock(sink);
    if raw.len() >= 6 {
        let opcode = i16::from_le_bytes([raw[4], raw[5]]);
        if opcode == DB_MARKET_RESP_OPCODE {
            world.with_trade_ctx(|ctx| exec_db_market_resp(ctx, sink, raw));
            actions::drain_actions(world, sink);
            return;
        }
        if opcode == DB_MARKET_NOTIFY_OPCODE {
            world.with_trade_ctx(|ctx| exec_db_market_notify(ctx, sink, raw));
            actions::drain_actions(world, sink);
            return;
        }
    }
    world.with_session_ctx(|ctx| {
        process_db_message(ctx, sink, raw);
    });
    actions::drain_actions(world, sink);
}

/// Runs the 500ms simulation tick (`TIMER_SEC`), records tick timing metrics, and updates gauges.
pub fn tick_sec(world: &mut TmWorld, sink: &mut LiveSink) {
    let started = Instant::now();
    world.refresh_clock(sink);
    world.sec_timer.db_sock_active = sink.db_connected;
    let now = current_sec_timer_time(sink);
    world.with_sec_timer_ctx(|ctx| {
        process_sec_timer(ctx, sink, now);
    });
    world.session.sec_counter = world.sec_timer.sec_counter;
    actions::drain_actions(world, sink);
    world.runtime.server_down = world.sec_timer.server_down;
    world.client.server_down = world.sec_timer.server_down;
    world.imple.server_down = world.sec_timer.server_down;
    world.client.metrics.record_tick(started.elapsed().as_secs_f64());
    world.update_metrics_gauges(sink.db_connected);
}

/// Runs the 12-second world tick (`TIMER_MIN`) and drains queued deferred actions.
pub fn tick_min(world: &mut TmWorld, sink: &mut LiveSink) {
    world.refresh_clock(sink);
    let now = current_sec_timer_time(sink);
    world.with_sec_timer_ctx(|ctx| {
        process_min_timer(ctx, sink, now);
    });
    actions::drain_actions(world, sink);
    world.update_metrics_gauges(sink.db_connected);
}

/// Flushes every `USER_PLAY` character save packet to `DBSrv` (`IDC_SAVEALL`).
pub fn save_all_players(world: &mut TmWorld, sink: &mut LiveSink) {
    let active: Vec<usize> = (1..MAX_USER).filter(|&c| world.users[c].mode == USER_PLAY).collect();
    world.with_session_ctx(|ctx| {
        for conn in active {
            save_user(ctx, sink, conn, 0);
        }
    });
    actions::drain_actions(world, sink);
}
