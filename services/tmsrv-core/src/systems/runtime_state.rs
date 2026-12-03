//! Core runtime constants, UTC calendar helpers, state, and I/O sink for TMSrv Slice 26
//! (`Server_Config.cpp`, `Server_Logs.cpp`, `Main.cpp`, `Server_Window.cpp`).

use dbsrv_core::protocol::types::Item;

use crate::loaders::config::GameConfig;
use crate::loaders::level_item::LevelItemTable;
use crate::loaders::world_tables::ServerListTable;
use crate::metrics::TmMetricId;
use crate::tables::db_message_tables::MAX_FAIL_ACCOUNT;
use crate::tables::sec_timer_tables::USER_EMPTY;
use crate::tables::{MAX_SERVERGROUP, MAX_USER, NAME_LENGTH};

/// Event loop codes (`server/common/EventLoop.h`).
pub const W2_EVENT_TIMER: i32 = 1;
pub const W2_EVENT_COMMAND: i32 = 2;
pub const W2_EVENT_CLOSE: i32 = 3;

/// Socket event bitflags (`server/common/EventLoop.h`).
pub const W2_NET_READ: i32 = 0x01;
pub const W2_NET_WRITE: i32 = 0x02;
pub const W2_NET_ACCEPT: i32 = 0x08;
pub const W2_NET_CLOSE: i32 = 0x20;

/// Socket event channels (`server/common/CPSock.h`).
pub const NET_READ: i32 = 200;
pub const NET_READDB: i32 = 102;
pub const NET_ACCEPT: i32 = 103;
pub use crate::tables::sec_timer_tables::NET_READBILL;

/// Timer IDs (`server/common/Basedef.h`).
pub use crate::tables::sec_timer_tables::TIMER_SEC;
pub const TIMER_MIN: i32 = 1;

/// Operator menu / control FIFO command IDs (`server/common/Basedef.h`).
pub const IDC_EXIT: i32 = 9000;
pub const IDC_MOBRELOAD: i32 = 9001;
pub const IDC_REBOOT: i32 = 9002;
pub const IDC_SAVEALL: i32 = 9003;
pub const IDC_READGUILD: i32 = 9004;
pub const IDC_READGUILDNAME: i32 = 9005;
pub const IDC_READGAMECONFIG: i32 = 9006;

/// Network/boot constants (`server/common/Basedef.h`, `Server.h`, `Language.h`).
pub const GAME_PORT: i32 = 8281;
pub const DB_SERVER_PORT: i32 = 7514;
pub const ADMIN_RESERV: usize = 10;
pub const KEFRA_MOB_INITIAL: i32 = 397;
pub const KEFRA_MOB_END: i32 = 400;
pub const NN_SERVER_REBOOT_CANT_CONNECT: usize = 35;
pub const NN_RECONNECT: usize = 191;

/// Metrics IDs (`ServerMetrics.h`).
pub const TM_PACKETS: usize = TmMetricId::Packets as usize;
pub const TM_REJECTED_READ: usize = TmMetricId::RejectedRead as usize;

/// Server event structure matching `W2Event` (`server/common/EventLoop.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct W2Event {
    pub code: i32,
    pub id: i32,
    pub fd: i32,
    pub net: i32,
    pub error: i32,
}

/// Active TMSrv log streams (`Server_Logs.cpp`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogChannel {
    General,
    Chat,
    Item,
}

/// Broken-down UTC calendar components matching `struct tm` fields used by `Server_Logs.cpp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TmParts {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub min: u8,
    pub sec: u8,
}

/// Converts Unix epoch seconds to UTC calendar fields (`TZ=UTC`) via Howard Hinnant's
/// pure-integer civil-from-days algorithm, eliminating glibc `localtime()` global state.
#[must_use]
#[inline]
pub fn epoch_to_utc_tm(epoch_sec: i64) -> TmParts {
    let days = epoch_sec.div_euclid(86_400);
    let rem = epoch_sec.rem_euclid(86_400) as u32;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + i64::from(m <= 2)) as i32;
    TmParts {
        year,
        month: m as u8,
        day: d as u8,
        hour: (rem / 3_600) as u8,
        min: ((rem % 3_600) / 60) as u8,
        sec: (rem % 60) as u8,
    }
}

/// Lean per-user connection & identity slot for `Server_Window` and `Server_Logs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RuntimeUserSlot {
    pub account_name: [u8; 16],
    pub mode: i32,
    pub ip: u32,
    pub sock_fd: u32,
    pub recv_pos: i32,
    pub proc_pos: i32,
    pub send_pos: i32,
}

/// Lean mob descriptor for `CrackLog` diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RuntimeMobSlot {
    pub mode: i32,
    pub mob_name: [u8; NAME_LENGTH],
}

/// Mutable global state owned by the TMSrv core runtime (`Main.cpp`, `Server_*.cpp`).
#[derive(Debug, Clone)]
pub struct ServerRuntimeState {
    pub config: GameConfig,
    pub level_items: LevelItemTable,
    pub server_list: ServerListTable,
    pub config_ready: i32,
    pub server_down: i32,
    pub server_group: i32,
    pub server_index: i32,
    pub num_server_in_group: i32,
    pub local_ip: [u8; 4],
    pub db_server_addr: [u8; 32],
    pub db_server_port: i32,
    pub bill_server_addr: [u8; 32],
    pub bill_server_port: i32,
    pub bill_counter: i32,
    pub test_server: i32,
    pub local_server: i32,
    pub kefra_live: i32,
    pub current_time: u32,
    pub last_log_day: i32,
    pub last_chat_log_day: i32,
    pub last_item_log_day: i32,
    pub db_recv_pos: i32,
    pub db_proc_pos: i32,
    pub db_send_pos: i32,
    pub bill_recv_pos: i32,
    pub bill_proc_pos: i32,
    pub bill_send_pos: i32,
    pub fail_account: [[u8; 16]; MAX_FAIL_ACCOUNT],
    pub temp_buf: [u8; 4096],
    pub temp_len: usize,
    pub log_open: bool,
    pub chat_log_open: bool,
    pub item_log_open: bool,
    pub msg_reconnect: [u8; 128],
    pub msg_reboot_no_conn: [u8; 128],
}

impl Default for ServerRuntimeState {
    fn default() -> Self {
        let mut msg_reconn = [0u8; 128];
        msg_reconn[..9].copy_from_slice(b"Reconnect");
        let mut msg_reboot = [0u8; 128];
        msg_reboot[..12].copy_from_slice(b"RebootNoConn");
        Self {
            config: GameConfig::default_legacy(),
            level_items: LevelItemTable::new(),
            server_list: ServerListTable::new(),
            config_ready: 0,
            server_down: -1000,
            server_group: 0,
            server_index: 0,
            num_server_in_group: 0,
            local_ip: [0u8; 4],
            db_server_addr: [0u8; 32],
            db_server_port: 0,
            bill_server_addr: [0u8; 32],
            bill_server_port: 0,
            bill_counter: 0,
            test_server: 0,
            local_server: 0,
            kefra_live: 0,
            current_time: 0,
            last_log_day: 0,
            last_chat_log_day: 0,
            last_item_log_day: 0,
            db_recv_pos: 0,
            db_proc_pos: 0,
            db_send_pos: 0,
            bill_recv_pos: 0,
            bill_proc_pos: 0,
            bill_send_pos: 0,
            fail_account: [[0u8; 16]; MAX_FAIL_ACCOUNT],
            temp_buf: [0u8; 4096],
            temp_len: 0,
            log_open: false,
            chat_log_open: false,
            item_log_open: false,
            msg_reconnect: msg_reconn,
            msg_reboot_no_conn: msg_reboot,
        }
    }
}

impl ServerRuntimeState {
    /// Stores `bytes` into scratch `temp_buf` (`Server.h::temp[4096]`), NUL-terminated.
    pub fn set_temp(&mut self, bytes: &[u8]) {
        let n = bytes.len().min(self.temp_buf.len().saturating_sub(1));
        self.temp_buf[..n].copy_from_slice(&bytes[..n]);
        self.temp_buf[n] = 0;
        self.temp_len = n;
    }

    /// Active slice of `temp_buf`.
    #[must_use]
    pub fn temp_bytes(&self) -> &[u8] {
        &self.temp_buf[..self.temp_len]
    }

    /// Resets runtime config fields back to C++ boot baseline.
    pub fn reset_boot_tables(&mut self) {
        self.config.treasures = Default::default();
        self.server_group = 0;
        self.server_index = 0;
        self.num_server_in_group = 0;
        self.db_server_addr = [0u8; 32];
        self.db_server_port = 0;
        self.test_server = 0;
        self.local_server = 0;
        self.local_ip = [0u8; 4];
        self.fail_account = [[0u8; 16]; MAX_FAIL_ACCOUNT];
    }

    /// Updates `(cls, kind, level)` slot cleanly.
    pub fn push_level_item(&mut self, cls: usize, kind: usize, level: usize, item: Item) {
        self.level_items.push_reward(cls, kind, level, item);
    }

    /// Returns count of configured servers in the active server group.
    #[must_use]
    pub fn count_group_servers(&self) -> i32 {
        let g = self.server_group as usize;
        if g >= MAX_SERVERGROUP {
            return 1;
        }
        let mut cnt = 0i32;
        for s in 1..crate::tables::MAX_SERVERNUMBER {
            if self.server_list.get(g, s).is_some_and(|a| !a.is_empty()) {
                cnt += 1;
            }
        }
        cnt.clamp(1, 10)
    }
}

/// Abstract OS, socket, filesystem, and timer sink decoupling Slice 26 from syscalls.
pub trait ServerRuntimeSink {
    fn now_epoch(&mut self) -> i64;
    fn tick_count(&mut self) -> u32;
    fn server_alert(&mut self, text: &str, caption: &str);
    fn open_log_file(&mut self, channel: LogChannel, path: &str);
    fn write_log_line(&mut self, channel: LogChannel, line: &[u8]);
    fn close_log_file(&mut self, channel: LogChannel);
    fn read_text_file(&mut self, path: &str) -> Option<Vec<u8>>;
    fn write_text_file(&mut self, path: &str, data: &[u8]) -> bool;

    fn w2_loop_init(&mut self);
    fn w2_loop_add_command(&mut self, id: i32, label: &str);
    fn w2_loop_set_timer(&mut self, id: i32, ms: u32);
    fn w2_loop_post_close(&mut self);
    fn w2_loop_quit(&mut self, code: i32);
    fn w2_loop_run(&mut self) -> i32;
    fn w2_close_socket(&mut self, fd: i32);
    fn w2_sleep_ms(&mut self, ms: u32);

    fn base_init_module_dir(&mut self);
    fn base_initialize_hit_rate(&mut self);
    fn base_initialize_guild_name(&mut self);
    fn read_files_ctor(&mut self);
    fn read_guild(&mut self);
    fn write_guild(&mut self);
    fn read_castle_quest(&mut self);
    fn read_npc_generator(&mut self);

    fn tm_metrics_init(&mut self);
    fn tm_metric_add(&mut self, id: usize, n: i64);
    fn tm_metrics_sec_timer(&mut self);
    fn process_sec_timer(&mut self);
    fn process_min_timer(&mut self);

    fn reboot(&mut self);
    fn save_all(&mut self);
    fn set_castle_door(&mut self, state: i32);
    fn set_coloseum_door(&mut self, state: i32);
    fn set_coloseum_door2(&mut self, state: i32);
    fn guild_zone_report(&mut self);
    fn generate_mob(&mut self, index: i32, x: i32, y: i32);
    fn send_billing2(&mut self, hostlong: i32);

    fn connect_db_server(&mut self, host: &[u8], port: i32, ip: i32, channel: i32) -> i32;
    fn connect_bill_server(&mut self, host: &[u8], port: i32, ip: i32, channel: i32) -> i32;
    fn set_max_send_buffer(&mut self, size: i32);
    fn start_listen(&mut self, ip: i32, port: i32, channel: i32);
    fn close_db_socket(&mut self);
    fn close_bill_socket(&mut self);
    fn send_db_message(&mut self);
    fn send_bill_message(&mut self);
    fn drain_db_send(&mut self, timeout_ms: i32);
    fn recv_db(&mut self) -> i32;
    fn read_db_message(&mut self, out: &mut [u8], err: &mut i32, err_code: &mut i32) -> usize;
    fn process_db_message(&mut self, msg: &[u8]);
    fn recv_bill(&mut self) -> i32;
    fn read_bill_message(&mut self, out: &mut [u8], err: &mut i32, err_code: &mut i32) -> usize;
    fn process_bill_message(&mut self, msg: &[u8]);

    fn send_user_message(&mut self, user_idx: usize);
    fn recv_user(&mut self, user_idx: usize) -> (i32, i32);
    fn read_user_message(&mut self, user_idx: usize, out: &mut [u8], err: &mut i32, err_code: &mut i32) -> usize;
    fn process_client_message(&mut self, user_idx: usize, msg: &[u8], is_server: i32);
    fn accept_user(&mut self, user_idx: usize, listen_sock: u32) -> (bool, u32);
    fn netguard_accept(&mut self, user_idx: usize) -> bool;
    fn send_client_message(&mut self, user_idx: usize, msg: &[u8]);
    fn close_user(&mut self, user_idx: usize);
}

/// Combined mutable runtime context passed across Slice 26 handlers.
pub struct RuntimeContext<'a> {
    pub state: &'a mut ServerRuntimeState,
    pub users: &'a mut [RuntimeUserSlot],
    pub mobs: &'a mut [RuntimeMobSlot],
    pub listen_sock_fd: u32,
}

impl<'a> RuntimeContext<'a> {
    /// Clears an active connection slot back to `USER_EMPTY`.
    #[inline]
    pub fn mark_user_empty(&mut self, idx: usize) {
        if idx > 0 && idx < MAX_USER && idx < self.users.len() {
            self.users[idx].mode = USER_EMPTY;
            self.users[idx].sock_fd = 0;
        }
    }
}
