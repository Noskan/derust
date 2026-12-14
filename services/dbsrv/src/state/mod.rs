//! Core DBSrv runtime state, session registry wrapper, metrics counters, guild tables, and logs.

pub mod account_handlers;
pub mod admin_handlers;
pub mod login_handlers;
pub mod save_handlers;
pub mod session_ops;
pub mod world_handlers;

use std::collections::VecDeque;

use dbsrv_core::guild::{DbConfig, DbMetrics, GuildInfo, GuildTransferTable};
use dbsrv_core::protocol::account_types::{AccountFile, Mob};
use dbsrv_core::protocol::{MAX_SERVER, MAX_USER};
use dbsrv_core::ranking::GrindRanking;
use dbsrv_core::sessions::{SessionIdx, SessionRegistry};

use crate::wire::MAX_GUILDZONE;

/// Metric slot constants mirroring `ServerMetrics.cpp`.
pub mod metric_idx {
    pub const ACCOUNTS_ONLINE: usize = 0;
    pub const TMSRV_CONNECTED: usize = 1;
    pub const LOGIN_FAIL_PASSWORD: usize = 2;
    pub const LOGIN_FAIL_NO_ACCOUNT: usize = 3;
    pub const LOGIN_FAIL_LOCKED: usize = 4;
    pub const LOGIN_FAIL_BLOCKED: usize = 5;
    pub const LOGIN_FAIL_NUMERIC: usize = 6;
    pub const SAVES: usize = 7;
    pub const W2DB_FAILURES: usize = 8;
    pub const W2DB_PENDING: usize = 9;
    pub const DUPE_SUSPECTS: usize = 10;
    pub const BUG_REPORTS: usize = 11;
}

/// Outbound packet queued for a specific `TMSrv` channel connection (`conn` in `0..MAX_SERVER`).
#[derive(Debug, Clone)]
pub struct OutPacket {
    pub conn: usize,
    pub payload: Vec<u8>,
}

/// Outbound packet queued for a connected NP/Admin client.
#[derive(Debug, Clone)]
pub struct AdminOutPacket {
    pub admin_conn: usize,
    pub payload: Vec<u8>,
}

/// Admin client session state (`CUser` for `pAdmin[MAX_ADMIN]`).
#[derive(Debug, Clone)]
pub struct AdminSession {
    pub connected: bool,
    pub ip_addr: String,
    pub level: i32,
    pub name: [u8; 16],
    pub disable_id: Option<SessionIdx>,
    pub year: i32,
    pub year_day: i32,
    pub encode1: i32,
    pub encode2: i32,
}

impl Default for AdminSession {
    fn default() -> Self {
        Self {
            connected: false,
            ip_addr: String::new(),
            level: -1,
            name: [0; 16],
            disable_id: None,
            year: 0,
            year_day: 0,
            encode1: 0,
            encode2: 0,
        }
    }
}

/// Complete mutable server state owned by the DBSrv event loop / task.
#[derive(Debug)]
pub struct DbServerState {
    pub server_index: usize,
    pub local_ip: [u8; 4],
    pub config: DbConfig,
    pub base_mobs: [Mob; 4],
    pub sessions: SessionRegistry,
    pub ranking: GrindRanking,
    pub guild_transfers: GuildTransferTable,
    pub guild_info: Vec<GuildInfo>,
    pub guild_war: Vec<u16>,
    pub guild_ally: Vec<u16>,
    pub charged_guild_list: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    pub item_day_log: Vec<i32>,
    pub metrics: DbMetrics,
    pub tmsrv_connected: [bool; MAX_SERVER],
    pub tmsrv_user_counts: [i32; MAX_SERVER],
    pub admins: [AdminSession; 10],
    pub admin_credentials: Vec<(String, String, i32)>,
    pub server_list: Vec<[String; MAX_SERVER + 1]>,
    pub outbox: VecDeque<OutPacket>,
    pub admin_outbox: VecDeque<AdminOutPacket>,
    pub logs: VecDeque<(String, String, u32)>,
    prev_online_gauge: i64,
    prev_servers_gauge: i64,
}

impl Default for DbServerState {
    fn default() -> Self {
        Self::new(0, [127, 0, 0, 1])
    }
}

impl DbServerState {
    /// Creates an initialized `DbServerState` with 65,536 guild slots and default `DbMetrics`.
    #[must_use]
    pub fn new(server_index: usize, local_ip: [u8; 4]) -> Self {
        Self {
            server_index,
            local_ip,
            config: DbConfig {
                sapphire: 8,
                last_capsule: 0,
            },
            base_mobs: std::array::from_fn(|_| Mob::default()),
            sessions: SessionRegistry::new(),
            ranking: GrindRanking::new(),
            guild_transfers: GuildTransferTable::default(),
            guild_info: vec![GuildInfo::default(); 65_536],
            guild_war: vec![0; 65_536],
            guild_ally: vec![0; 65_536],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            item_day_log: vec![0; 6500],
            metrics: DbMetrics::dbsrv_default(),
            tmsrv_connected: [false; MAX_SERVER],
            tmsrv_user_counts: [0; MAX_SERVER],
            admins: std::array::from_fn(|_| AdminSession::default()),
            admin_credentials: Vec::new(),
            server_list: Vec::new(),
            outbox: VecDeque::new(),
            admin_outbox: VecDeque::new(),
            logs: VecDeque::new(),
            prev_online_gauge: 0,
            prev_servers_gauge: 0,
        }
    }

    /// Pushes an entry to the daily server log queue.
    pub fn log_msg(&mut self, msg: impl Into<String>, acc: impl Into<String>, ip: u32) {
        self.logs.push_back((msg.into(), acc.into(), ip));
    }

    /// Flushes `(msg, acc)` storage log lines returned by `StorageBackend`.
    pub fn push_store_logs(&mut self, items: Vec<(String, String)>) {
        for (m, a) in items {
            self.logs.push_back((m, a, 0));
        }
    }

    /// Queues a packet for `TMSrv` channel `conn` if connected.
    pub fn send_tmsrv(&mut self, conn: usize, payload: Vec<u8>) {
        if conn < MAX_SERVER && self.tmsrv_connected[conn] {
            self.outbox.push_back(OutPacket { conn, payload });
        }
    }

    /// Queues a signal packet (`MSG_STANDARD` / `MSG_STANDARDPARM*`) to `conn`.
    pub fn send_signal(&mut self, conn: usize, kind: i16, id: u16, parms: &[i32]) {
        let pkt = crate::wire::encode_signal(kind, id, parms);
        self.send_tmsrv(conn, pkt);
    }

    /// Broadcasts a packet to all connected `TMSrv` channels.
    pub fn broadcast_tmsrv(&mut self, payload: &[u8]) {
        for conn in 0..MAX_SERVER {
            if self.tmsrv_connected[conn] {
                self.outbox.push_back(OutPacket {
                    conn,
                    payload: payload.to_vec(),
                });
            }
        }
    }

    /// Synchronizes gauge values into `dbsrv_core::guild::DbMetrics` using cached deltas.
    pub fn refresh_gauges(&mut self) {
        let online = self.sessions.online_count() as i64;
        let d_online = online - self.prev_online_gauge;
        if d_online != 0 {
            self.metrics.add(metric_idx::ACCOUNTS_ONLINE, d_online as f64);
            self.prev_online_gauge = online;
        }
        let servers = self.tmsrv_connected.iter().filter(|&&c| c).count() as i64;
        let d_servers = servers - self.prev_servers_gauge;
        if d_servers != 0 {
            self.metrics.add(metric_idx::TMSRV_CONNECTED, d_servers as f64);
            self.prev_servers_gauge = servers;
        }
    }

    /// Updates `tmsrv_user_counts` on account login/logout tracking.
    pub fn record_channel_login(&mut self, conn: usize, delta: i32) {
        if conn < MAX_SERVER {
            self.tmsrv_user_counts[conn] = (self.tmsrv_user_counts[conn] + delta).max(0);
        }
    }

    /// Resolves local `year`/`yday` for ban expiration checks (`CFileDB_AccountPackets.cpp:214`).
    #[must_use]
    pub fn is_date_banned(file: &AccountFile, tm_year: i32, tm_yday: i32) -> bool {
        if file.info.year == 0 || file.info.year_day == 0 {
            return false;
        }
        file.info.year > tm_year || (file.info.year == tm_year && file.info.year_day >= tm_yday)
    }

    /// Removes all sessions belonging to disconnected `TMSrv` channel `conn` from RAM and returns
    /// their account names so callers can clear `online_since` in PostgreSQL in FIFO order.
    pub fn drain_channel_sessions(&mut self, conn: usize) -> Vec<String> {
        self.tmsrv_connected[conn] = false;
        self.tmsrv_user_counts[conn] = 0;
        let to_remove: Vec<(SessionIdx, String)> = (0..MAX_USER)
            .filter_map(|uid| {
                let idx = SessionIdx::from_conn_user(conn, uid).ok()?;
                let sess = self.sessions.get(idx)?;
                Some((idx, crate::wire::read_cstr(&sess.file.info.account_name)))
            })
            .collect();
        let mut names = Vec::with_capacity(to_remove.len());
        for (idx, acc) in to_remove {
            self.sessions.remove(idx);
            names.push(acc);
        }
        names
    }

    /// Clears sessions belonging to disconnected `TMSrv` channel `conn` and updates `online_since`.
    pub async fn clear_channel(&mut self, conn: usize, store: &mut crate::storage::StorageBackend) {
        let names = self.drain_channel_sessions(conn);
        for acc in names {
            let logs = store.set_session(&acc, false).await;
            self.push_store_logs(logs);
            store.forget(&acc);
        }
    }
}
