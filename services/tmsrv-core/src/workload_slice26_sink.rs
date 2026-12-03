//! Deterministic FNV-1a trace & filesystem/memory sink for Slice 26 C++ parity benchmarks.

use std::fs;
use std::path::PathBuf;

use crate::systems::runtime_state::{LogChannel, ServerRuntimeSink};

/// FNV-1a 64-bit word mix matching `legacy_tmsrv_slice26_bench.cpp::fnv_u64`.
#[inline]
#[must_use]
pub fn fnv_u64(mut h: u64, v: u64) -> u64 {
    h ^= v;
    h.wrapping_mul(0x0100_0000_01b3)
}

/// FNV-1a 64-bit raw byte mix matching `legacy_tmsrv_slice26_bench.cpp::fnv_bytes`.
#[inline]
#[must_use]
pub fn fnv_bytes(mut h: u64, data: &[u8]) -> u64 {
    for &b in data {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// FNV-1a 64-bit NUL-terminated string mix matching `legacy_tmsrv_slice26_bench.cpp::fnv_cstr`.
#[inline]
#[must_use]
pub fn fnv_cstr(mut h: u64, data: &[u8]) -> u64 {
    for &b in data {
        if b == 0 {
            break;
        }
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    fnv_u64(h, 0x01)
}

/// Mock script parameters driven identically in C++ and Rust workloads.
#[derive(Debug, Clone, Default)]
pub struct ScriptedSocketState {
    pub connect_db_results: [i32; 4],
    pub connect_db_pos: usize,
    pub connect_bill_result: i32,
    pub receive_ret: i32,
    pub receive_retry_ret: i32,
    pub receive_calls: usize,
    pub read_msg_count: i32,
    pub read_msg_err: i32,
    pub read_msg_err_code: i32,
    pub accept_ret: bool,
    pub netguard_ret: bool,
}

/// Deterministic `ServerRuntimeSink` recording callback hashes & RAM log streams.
pub struct BenchSlice26Sink {
    pub work_dir: PathBuf,
    pub use_mem_logs: bool,
    pub mock_time: i64,
    pub mock_tick: u32,
    pub trace_hash: u64,
    pub script: ScriptedSocketState,
    pub log_buf: Vec<u8>,
    pub chat_buf: Vec<u8>,
    pub item_buf: Vec<u8>,
}

impl BenchSlice26Sink {
    /// Creates a sink rooted at `work_dir`.
    #[must_use]
    pub fn new(work_dir: PathBuf) -> Self {
        Self {
            work_dir,
            use_mem_logs: false,
            mock_time: 1_733_250_000,
            mock_tick: 100_000,
            trace_hash: 0xcbf2_9ce4_8422_2325,
            script: ScriptedSocketState::default(),
            log_buf: Vec::with_capacity(131_072),
            chat_buf: Vec::with_capacity(65_536),
            item_buf: Vec::with_capacity(65_536),
        }
    }

    /// Resets per-iteration trace hash and clears in-memory log buffers.
    pub fn reset_trace(&mut self) {
        self.trace_hash = 0xcbf2_9ce4_8422_2325;
        self.log_buf.clear();
        self.chat_buf.clear();
        self.item_buf.clear();
    }

    #[inline]
    fn read_next_msg(&mut self, out: &mut [u8], err: &mut i32, err_code: &mut i32) -> usize {
        if self.script.read_msg_count <= 0 {
            *err = 0;
            *err_code = 0;
            return 0;
        }
        self.script.read_msg_count -= 1;
        *err = self.script.read_msg_err;
        *err_code = self.script.read_msg_err_code;
        out[0] = 0x42;
        1
    }
}

impl ServerRuntimeSink for BenchSlice26Sink {
    fn now_epoch(&mut self) -> i64 {
        self.mock_time
    }
    fn tick_count(&mut self) -> u32 {
        self.mock_tick
    }
    fn server_alert(&mut self, text: &str, caption: &str) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x102);
        self.trace_hash = fnv_cstr(self.trace_hash, text.as_bytes());
        self.trace_hash = fnv_cstr(self.trace_hash, caption.as_bytes());
    }
    fn open_log_file(&mut self, _channel: LogChannel, path: &str) {
        if !self.use_mem_logs {
            let p = self.work_dir.join(path.trim_start_matches("./"));
            let _ = fs::write(p, b"");
        }
    }
    fn write_log_line(&mut self, channel: LogChannel, line: &[u8]) {
        if !self.use_mem_logs {
            return;
        }
        match channel {
            LogChannel::General => {
                if self.log_buf.len() + line.len() <= 131_071 {
                    self.log_buf.extend_from_slice(line);
                }
            }
            LogChannel::Chat => {
                if self.chat_buf.len() + line.len() <= 65_535 {
                    self.chat_buf.extend_from_slice(line);
                }
            }
            LogChannel::Item => {
                if self.item_buf.len() + line.len() <= 65_535 {
                    self.item_buf.extend_from_slice(line);
                }
            }
        }
    }
    fn close_log_file(&mut self, _channel: LogChannel) {}
    fn read_text_file(&mut self, path: &str) -> Option<Vec<u8>> {
        fs::read(self.work_dir.join(path)).ok()
    }
    fn write_text_file(&mut self, path: &str, data: &[u8]) -> bool {
        fs::write(self.work_dir.join(path), data).is_ok()
    }

    fn w2_loop_init(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x103);
    }
    fn w2_loop_add_command(&mut self, id: i32, label: &str) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x104);
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(id as u32));
        self.trace_hash = fnv_cstr(self.trace_hash, label.as_bytes());
    }
    fn w2_loop_set_timer(&mut self, id: i32, ms: u32) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x105);
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(id as u32));
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(ms));
    }
    fn w2_loop_post_close(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x106);
    }
    fn w2_loop_quit(&mut self, code: i32) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x107);
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(code as u32));
    }
    fn w2_loop_run(&mut self) -> i32 {
        self.trace_hash = fnv_u64(self.trace_hash, 0x108);
        self.trace_hash = fnv_u64(self.trace_hash, 1);
        0
    }
    fn w2_close_socket(&mut self, fd: i32) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x109);
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(fd as u32));
    }
    fn w2_sleep_ms(&mut self, ms: u32) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x101);
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(ms));
    }

    fn base_init_module_dir(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x10A);
    }
    fn base_initialize_hit_rate(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x10B);
    }
    fn base_initialize_guild_name(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x10C);
    }
    fn read_files_ctor(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x10D);
    }
    fn read_guild(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x10E);
    }
    fn write_guild(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x10F);
    }
    fn read_castle_quest(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x110);
    }
    fn read_npc_generator(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x111);
    }
    fn tm_metrics_init(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x112);
    }
    fn tm_metric_add(&mut self, id: usize, n: i64) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x113);
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(id as u32));
        self.trace_hash = fnv_u64(self.trace_hash, n as u64);
    }
    fn tm_metrics_sec_timer(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x114);
    }
    fn process_sec_timer(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x115);
    }
    fn process_min_timer(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x116);
    }
    fn reboot(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x117);
    }
    fn save_all(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x118);
    }
    fn set_castle_door(&mut self, state: i32) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x119);
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(state as u32));
    }
    fn set_coloseum_door(&mut self, state: i32) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x11A);
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(state as u32));
    }
    fn set_coloseum_door2(&mut self, state: i32) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x11B);
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(state as u32));
    }
    fn guild_zone_report(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x11C);
    }
    fn generate_mob(&mut self, index: i32, x: i32, y: i32) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x11D);
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(index as u32));
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(x as u32));
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(y as u32));
    }
    fn send_billing2(&mut self, hostlong: i32) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x11E);
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(hostlong as u32));
    }

    fn connect_db_server(&mut self, host: &[u8], port: i32, ip: i32, channel: i32) -> i32 {
        self.trace_hash = fnv_u64(self.trace_hash, 0x128);
        self.trace_hash = fnv_cstr(self.trace_hash, host);
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(port as u32));
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(ip as u32));
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(channel as u32));
        let idx = self.script.connect_db_pos;
        if idx < 4 {
            self.script.connect_db_pos += 1;
        }
        self.script.connect_db_results[idx.min(3)]
    }
    fn connect_bill_server(&mut self, host: &[u8], port: i32, ip: i32, channel: i32) -> i32 {
        self.trace_hash = fnv_u64(self.trace_hash, 0x129);
        self.trace_hash = fnv_cstr(self.trace_hash, host);
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(port as u32));
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(ip as u32));
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(channel as u32));
        self.script.connect_bill_result
    }
    fn set_max_send_buffer(&mut self, size: i32) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x12A);
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(size as u32));
    }
    fn start_listen(&mut self, ip: i32, port: i32, channel: i32) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x127);
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(ip as u32));
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(port as u32));
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(channel as u32));
    }
    fn close_db_socket(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x126);
    }
    fn close_bill_socket(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x126);
    }
    fn send_db_message(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x12D);
    }
    fn send_bill_message(&mut self) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x12D);
    }
    fn drain_db_send(&mut self, timeout_ms: i32) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x12B);
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(timeout_ms as u32));
    }
    fn recv_db(&mut self) -> i32 {
        self.script.receive_calls += 1;
        self.trace_hash = fnv_u64(self.trace_hash, 0x12C);
        self.script.receive_ret
    }
    fn read_db_message(&mut self, out: &mut [u8], err: &mut i32, err_code: &mut i32) -> usize {
        self.read_next_msg(out, err, err_code)
    }
    fn process_db_message(&mut self, msg: &[u8]) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x120);
        if let Some(&b) = msg.first() {
            self.trace_hash = fnv_u64(self.trace_hash, u64::from(b));
        }
    }
    fn recv_bill(&mut self) -> i32 {
        self.script.receive_calls += 1;
        self.trace_hash = fnv_u64(self.trace_hash, 0x12C);
        self.script.receive_ret
    }
    fn read_bill_message(&mut self, out: &mut [u8], err: &mut i32, err_code: &mut i32) -> usize {
        self.read_next_msg(out, err, err_code)
    }
    fn process_bill_message(&mut self, msg: &[u8]) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x11F);
        if let Some(&b) = msg.first() {
            self.trace_hash = fnv_u64(self.trace_hash, u64::from(b));
        }
    }
    fn send_user_message(&mut self, _user_idx: usize) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x12D);
    }
    fn recv_user(&mut self, _user_idx: usize) -> (i32, i32) {
        self.script.receive_calls += 1;
        self.trace_hash = fnv_u64(self.trace_hash, 0x12C);
        let r = if self.script.receive_calls == 1 {
            self.script.receive_ret
        } else {
            self.script.receive_retry_ret
        };
        (r, 0)
    }
    fn read_user_message(&mut self, _user_idx: usize, out: &mut [u8], err: &mut i32, err_code: &mut i32) -> usize {
        self.read_next_msg(out, err, err_code)
    }
    fn process_client_message(&mut self, user_idx: usize, msg: &[u8], is_server: i32) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x121);
        self.trace_hash = fnv_u64(self.trace_hash, user_idx as u64);
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(is_server as u32));
        if let Some(&b) = msg.first() {
            self.trace_hash = fnv_u64(self.trace_hash, u64::from(b));
        }
    }
    fn accept_user(&mut self, _user_idx: usize, listen_sock: u32) -> (bool, u32) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x125);
        self.trace_hash = fnv_u64(self.trace_hash, u64::from(listen_sock));
        if self.script.accept_ret {
            (true, listen_sock + 100)
        } else {
            (false, 0)
        }
    }
    fn netguard_accept(&mut self, user_idx: usize) -> bool {
        self.trace_hash = fnv_u64(self.trace_hash, 0x122);
        self.trace_hash = fnv_u64(self.trace_hash, user_idx as u64);
        self.script.netguard_ret
    }
    fn send_client_message(&mut self, user_idx: usize, msg: &[u8]) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x123);
        self.trace_hash = fnv_u64(self.trace_hash, user_idx as u64);
        self.trace_hash = fnv_cstr(self.trace_hash, msg);
    }
    fn close_user(&mut self, user_idx: usize) {
        self.trace_hash = fnv_u64(self.trace_hash, 0x124);
        self.trace_hash = fnv_u64(self.trace_hash, user_idx as u64);
    }
}
