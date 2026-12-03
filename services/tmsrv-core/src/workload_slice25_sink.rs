//! Deterministic FNV-1a parity sink for `workload_slice25` matching `legacy_tmsrv_slice25_bench.cpp`.

use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::config::GameConfig;
use crate::loaders::guild_names::GuildNameTable;
use crate::systems::imple_state::ImpleSink;
use crate::systems::session_state::SessionSink;
use crate::systems::world_event_state::{WorldEventSink, WorldEventTime, cstr_bytes};
use crate::tables::spawn_tables::{MSG_GUILD_INFO_OPCODE, MSG_UPDATE_ITEM_OPCODE};
use crate::tables::{MAX_ADMIN, MAX_USER, MSG_CREATE_MOB_OPCODE, MSG_CREATE_MOB_TRADE_OPCODE};

pub(crate) struct Slice25BenchSink {
    pub hash: u64,
    pub current_time: u32,
    pub sock_active: [bool; MAX_USER],
}

impl Slice25BenchSink {
    pub fn new() -> Self {
        Self {
            hash: 0xcbf2_9ce4_8422_2325,
            current_time: 0,
            sock_active: [false; MAX_USER],
        }
    }

    pub fn reset(&mut self, now: u32, players: usize) {
        self.hash = 0xcbf2_9ce4_8422_2325;
        self.current_time = now;
        self.sock_active.fill(false);
        for c in 1..=players {
            if c < self.sock_active.len() {
                self.sock_active[c] = true;
            }
        }
    }

    #[inline]
    pub fn hash_u8(&mut self, b: u8) {
        self.hash ^= u64::from(b);
        self.hash = self.hash.wrapping_mul(0x0100_0000_01b3);
    }

    #[inline]
    pub fn hash_bytes(&mut self, data: &[u8]) {
        for &b in data {
            self.hash_u8(b);
        }
    }

    #[inline]
    pub fn hash_i32(&mut self, v: i32) {
        self.hash_bytes(&v.to_le_bytes());
    }

    #[inline(always)]
    fn hash_create_mob_body(mut h: u64, raw: &[u8]) -> u64 {
        for &b in &raw[12..20] {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        let end = raw[20..36].iter().position(|&b| b == 0).unwrap_or(16);
        for &b in &raw[20..20 + end] {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        for _ in end..16 {
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        for &b in &raw[36..] {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h
    }

    #[inline]
    fn hash_packet(&mut self, conn: i32, raw: &[u8]) {
        let len = raw.len().min(4096);
        let raw = &raw[..len];
        let op = u16::from_le_bytes([raw[4], raw[5]]);
        let cb = conn.to_le_bytes();
        let lb = (len as i32).to_le_bytes();
        let l2 = (len as u16).to_le_bytes();
        let tb = self.current_time.to_le_bytes();
        let prefix = [
            0xA1, cb[0], cb[1], cb[2], cb[3], lb[0], lb[1], lb[2], lb[3], l2[0], l2[1], 0, 0, raw[4], raw[5], raw[6],
            raw[7], tb[0], tb[1], tb[2], tb[3],
        ];
        let mut h = self.hash;
        for &b in &prefix {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        if (op == MSG_CREATE_MOB_OPCODE as u16 || op == MSG_CREATE_MOB_TRADE_OPCODE as u16) && len >= 224 {
            h = Self::hash_create_mob_body(h, raw);
        } else if op == MSG_UPDATE_ITEM_OPCODE as u16 && len == 20 {
            for (i, &b) in raw[12..].iter().enumerate() {
                let v = if 12 + i == 19 { 0 } else { b };
                h ^= u64::from(v);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        } else if op == MSG_GUILD_INFO_OPCODE as u16 && len == 24 {
            for (i, &b) in raw[12..].iter().enumerate() {
                let v = if 12 + i == 23 { 0 } else { b };
                h ^= u64::from(v);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        } else {
            for &b in &raw[12..] {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        }
        self.hash = h;
    }
}

impl DispatchSink for Slice25BenchSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], _flush: bool) -> bool {
        let len = msg.len();
        if conn < MAX_USER && self.sock_active[conn] && (12..=4096).contains(&len) {
            self.hash_packet(conn as i32, msg);
            true
        } else {
            false
        }
    }

    fn send_one_message(&mut self, conn: usize, msg: &[u8]) -> bool {
        self.hash_u8(0xA3);
        self.send_message(conn, msg, false)
    }

    fn on_close_user(&mut self, conn: usize) {
        self.hash_u8(0xDB);
        self.hash_i32(conn as i32);
    }

    fn on_do_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.hash_u8(0xB8);
        self.hash_i32(mob as i32);
        self.hash_i32(x);
        self.hash_i32(y);
    }

    fn on_set_req_hp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        if conn > 0 && conn < MAX_USER && conn < users.len() && conn < mobs.len() {
            users[conn].req_hp = users[conn].req_hp.min(mobs[conn].mob.current_score.max_hp);
        }
    }

    fn on_set_req_mp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        if conn > 0 && conn < MAX_USER && conn < users.len() && conn < mobs.len() {
            users[conn].req_mp = users[conn].req_mp.min(mobs[conn].mob.current_score.max_mp);
        }
    }

    fn on_set_circlet_sub_god(&mut self, _conn: usize) {}
    fn on_do_item_level(&mut self, _conn: usize) {}
    fn on_delete_mob(&mut self, mob: usize, reason: i32) {
        self.hash_u8(0xB5);
        self.hash_i32(mob as i32);
        self.hash_i32(reason);
    }
    fn on_generate_summon(&mut self, _conn: usize, _summon_id: i32, _item: &Item, _num: i32) {}
}

impl WorldEventSink for Slice25BenchSink {
    fn on_do_great_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.hash_u8(0xDC);
        self.hash_i32(mob as i32);
        self.hash_i32(x);
        self.hash_i32(y);
    }

    fn on_generate_mob(&mut self, gen_idx: i32, pos_x: i32, pos_y: i32) {
        self.hash_u8(0xB6);
        self.hash_i32(gen_idx);
        self.hash_i32(pos_x);
        self.hash_i32(pos_y);
    }

    fn on_create_mob(&mut self, name: &[u8], pos_x: i32, pos_y: i32, dir: &[u8], kind: i32) {
        self.hash_u8(0xE0);
        self.hash_bytes(cstr_bytes(name));
        self.hash_i32(pos_x);
        self.hash_i32(pos_y);
        self.hash_bytes(cstr_bytes(dir));
        self.hash_i32(kind);
    }

    fn on_update_world_item(
        &mut self,
        ground_items: &mut [GroundItem],
        gate: usize,
        state: i32,
        out_height: &mut i32,
    ) -> i32 {
        self.hash_u8(0xC5);
        self.hash_i32(gate as i32);
        self.hash_i32(state);
        if let Some(g) = ground_items.get_mut(gate) {
            g.state = state;
            g.delay = 0;
        }
        *out_height = 2;
        1
    }

    fn on_create_ground_item(&mut self, x: i32, y: i32, item: &Item, rotate: i32, create: i32) -> i32 {
        self.hash_u8(0xC6);
        self.hash_i32(x);
        self.hash_i32(y);
        self.hash_i32(i32::from(item.index));
        self.hash_i32(rotate);
        self.hash_i32(create);
        1
    }

    fn on_db_send_packet(&mut self, pkt: &[u8]) {
        self.hash_u8(0xA3);
        if (12..=4096).contains(&pkt.len()) {
            self.hash_packet(-1, pkt);
        }
    }

    fn on_user_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.on_user_log_bytes(msg.as_bytes(), tag, ip);
    }

    fn on_user_log_bytes(&mut self, msg: &[u8], tag: &str, ip: u32) {
        self.hash_u8(0xC1);
        self.hash_i32(msg.len() as i32);
        self.hash_bytes(msg);
        self.hash_i32(tag.len() as i32);
        self.hash_bytes(tag.as_bytes());
        self.hash_i32(ip as i32);
    }

    fn on_process_client_message(&mut self, _conn: usize, _msg: &[u8], _is_server: i32) {}
    fn on_write_challanger(&mut self) {
        self.hash_u8(0xCA);
    }
    fn on_write_guild(&mut self) {
        self.hash_u8(0xCB);
    }
    fn on_initialize_guild_names(&mut self, guild_names: &mut GuildNameTable) {
        *guild_names = GuildNameTable::new();
        self.hash_u8(0xDF);
    }
    fn on_war_tower_guild_process(&mut self, _time: WorldEventTime) {}
}

impl SessionSink for Slice25BenchSink {
    fn on_crack_log(&mut self, _conn: usize, _msg: &str) {}
    fn on_send_billing(&mut self, _conn: usize, _account: &[u8], _code: i32, _flag: i32) -> i32 {
        1
    }
    fn on_put_item(&mut self, conn: usize, item: &Item, b_stack: bool) -> bool {
        self.hash_u8(0xB7);
        self.hash_i32(conn as i32);
        self.hash_u8(u8::from(b_stack));
        self.hash_bytes(&(item.index as u16).to_le_bytes());
        for ef in &item.effects {
            self.hash_u8(ef.effect);
            self.hash_u8(ef.value);
        }
        true
    }
    fn on_process_imple(&mut self, _conn: usize, _level: i32, _cmd: &str) {}
    fn on_close_socket(&mut self, _conn: usize) {}
    fn on_flush_socket(&mut self, _conn: usize) {}
}

impl ImpleSink for Slice25BenchSink {
    fn on_char_log_out(&mut self, conn: usize) {
        self.hash_u8(0xD8);
        self.hash_i32(conn as i32);
    }
    fn on_build_list(&mut self) {
        self.hash_u8(0xD5);
    }
    fn on_reload_files(&mut self) {}
    fn on_save_npc_mob(&mut self, _filename: &[u8], _mob: &Mob) -> bool {
        false
    }
    fn on_read_npc_mob(&mut self, _filename: &[u8]) -> Option<Mob> {
        None
    }
    fn on_set_timer(&mut self, timer: i32, val: u32) {
        self.hash_u8(0xD6);
        self.hash_i32(timer);
        self.hash_i32(val as i32);
    }
    fn on_write_game_config(&mut self, _cfg: &GameConfig) {
        self.hash_u8(0xD4);
    }
    fn on_create_mob(&mut self, name: &[u8], x: i32, y: i32, dir: &[u8], kind: i32) -> i32 {
        self.hash_u8(0xE0);
        self.hash_bytes(cstr_bytes(name));
        self.hash_i32(x);
        self.hash_i32(y);
        self.hash_bytes(cstr_bytes(dir));
        self.hash_i32(kind);
        1
    }
    fn on_restart_logs(&mut self) {
        self.hash_u8(0xD7);
        self.hash_u8(0xD9);
        self.hash_u8(0xDA);
    }
    fn on_read_npc_generator(&mut self) {
        self.hash_u8(0xD1);
    }
    fn on_read_guild(&mut self) {
        self.hash_u8(0xCF);
    }
    fn on_read_biserver(&mut self) -> Option<([u8; 32], i32)> {
        None
    }
    fn on_connect_bill_server(&mut self, addr: &[u8], port: i32, local_ip: i32, msg: i32) -> i32 {
        self.hash_u8(0xD0);
        self.hash_bytes(cstr_bytes(addr));
        self.hash_i32(port);
        self.hash_i32(local_ip);
        self.hash_i32(msg);
        1
    }
    fn on_rebuild_generator(&mut self) {
        self.hash_u8(0xB9);
    }
    fn on_read_admin(&mut self) {
        self.hash_u8(0xD2);
    }
    fn on_write_admin_ips(&mut self, _ips: &[u32; MAX_ADMIN]) {}
    fn on_mob_killed(&mut self, target: usize, killer: usize, px: i32, py: i32) {
        self.hash_u8(0xE1);
        self.hash_i32(target as i32);
        self.hash_i32(killer as i32);
        self.hash_i32(px);
        self.hash_i32(py);
    }
}
