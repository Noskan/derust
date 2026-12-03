//! Deterministic FNV-1a parity sink + unit test coverage for `workload_slice15`.

use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::systems::item_handlers_state::ItemHandlerSink;
use crate::systems::item_spawn_soa::ItemSpawnSink;
use crate::systems::session_state::SessionSink;
use crate::systems::world_event_state::{WorldEventSink, WorldEventTime, cstr_bytes};
use crate::tables::MSG_CREATE_MOB_OPCODE;

pub(crate) struct Slice15BenchSink {
    pub hash: u64,
    pub current_time: u32,
    pub sock_active: [bool; crate::tables::MAX_USER],
}

impl Slice15BenchSink {
    pub fn new() -> Self {
        Self {
            hash: 0xcbf2_9ce4_8422_2325,
            current_time: 0,
            sock_active: [false; crate::tables::MAX_USER],
        }
    }

    pub fn reset(&mut self, now: u32, players: &[usize]) {
        self.hash = 0xcbf2_9ce4_8422_2325;
        self.current_time = now;
        self.sock_active.fill(false);
        for &c in players {
            if c < crate::tables::MAX_USER {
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

    #[cold]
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
        if op == MSG_CREATE_MOB_OPCODE as u16 && len >= 224 {
            h = Self::hash_create_mob_body(h, raw);
        } else {
            for &b in &raw[12..len] {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        }
        self.hash = h;
    }

    #[inline]
    fn hash_tagged_log(&mut self, prefix: u8, msg: &str, tag: &str, ip: u32) {
        let mut h = self.hash;
        h ^= u64::from(prefix);
        h = h.wrapping_mul(0x0100_0000_01b3);
        for &b in &(msg.len() as i32).to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        for &b in msg.as_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        for &b in &(tag.len() as i32).to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        for &b in tag.as_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        for &b in &(ip as i32).to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        self.hash = h;
    }
}

impl DispatchSink for Slice15BenchSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], flush: bool) -> bool {
        let len = msg.len();
        let ok = if conn < crate::tables::MAX_USER && self.sock_active[conn] && (12..=4096).contains(&len) {
            self.hash_packet(conn as i32, msg);
            true
        } else {
            false
        };
        if flush {
            self.hash_u8(0xA2);
            self.hash_i32(conn as i32);
        }
        ok
    }
    fn send_one_message(&mut self, conn: usize, msg: &[u8]) -> bool {
        self.hash_u8(0xA3);
        self.send_message(conn, msg, false)
    }
    fn on_close_user(&mut self, _: usize) {}
    fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
    fn on_set_req_hp(&mut self, _: &mut [UserSessionView], _: &[ServerMob], _: usize) {}
    fn on_set_req_mp(&mut self, _: &mut [UserSessionView], _: &[ServerMob], _: usize) {}
    fn on_set_circlet_sub_god(&mut self, conn: usize) {
        self.hash_u8(0xCE);
        self.hash_i32(conn as i32);
    }
    fn on_do_item_level(&mut self, conn: usize) {
        self.hash_u8(0xCF);
        self.hash_i32(conn as i32);
    }
    fn on_delete_mob(&mut self, mob: usize, reason: i32) {
        self.hash_u8(0xB5);
        self.hash_i32(mob as i32);
        self.hash_i32(reason);
    }
    fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
}

impl WorldEventSink for Slice15BenchSink {
    fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
    fn on_generate_mob(&mut self, idx: i32, px: i32, py: i32) {
        self.hash_u8(0xB6);
        self.hash_i32(idx);
        self.hash_i32(px);
        self.hash_i32(py);
    }
    fn on_create_mob(&mut self, name: &[u8], px: i32, py: i32, dir: &[u8], kind: i32) {
        self.hash_u8(0xB7);
        self.hash_bytes(cstr_bytes(name));
        self.hash_i32(px);
        self.hash_i32(py);
        self.hash_bytes(cstr_bytes(dir));
        self.hash_i32(kind);
    }
    fn on_update_world_item(&mut self, ground: &mut [GroundItem], gate: usize, state: i32, out_h: &mut i32) -> i32 {
        if let Some(g) = ground.get_mut(gate) {
            if g.state == state {
                return 0;
            }
            g.state = state;
            *out_h = 2;
            1
        } else {
            0
        }
    }
    fn on_create_ground_item(&mut self, x: i32, y: i32, item: &Item, rot: i32, cr: i32) -> i32 {
        self.hash_u8(0xC6);
        self.hash_i32(x);
        self.hash_i32(y);
        self.hash_i32(i32::from(item.index));
        self.hash_i32(rot);
        self.hash_i32(cr);
        1
    }
    fn on_db_send_packet(&mut self, msg: &[u8]) {
        self.hash_u8(0xA3);
        if msg.len() >= 12 {
            self.hash_packet(-1, msg);
        }
    }
    fn on_user_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.hash_tagged_log(0xC1, msg, tag, ip);
    }
    fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
    fn on_write_challanger(&mut self) {
        self.hash_u8(0xCA);
    }
    fn on_write_guild(&mut self) {
        self.hash_u8(0xCB);
    }
    fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
    fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
}

impl ItemSpawnSink for Slice15BenchSink {
    fn on_save_user(&mut self, _: usize, _: i32) {}
    fn on_db_send_packet(&mut self, pkt: &[u8]) {
        WorldEventSink::on_db_send_packet(self, pkt);
    }
    fn on_user_log(&mut self, msg: &str, user_tag: &str, ip: u32) {
        WorldEventSink::on_user_log(self, msg, user_tag, ip);
    }
}

impl SessionSink for Slice15BenchSink {
    fn on_crack_log(&mut self, conn: usize, msg: &str) {
        self.hash_u8(0xC2);
        self.hash_i32(conn as i32);
        self.hash_i32(msg.len() as i32);
        self.hash_bytes(msg.as_bytes());
    }
    fn on_send_billing(&mut self, a1: usize, a2: &[u8], a3: i32, a4: i32) -> i32 {
        self.hash_u8(0xD1);
        self.hash_i32(a1 as i32);
        self.hash_bytes(cstr_bytes(a2));
        self.hash_i32(a3);
        self.hash_i32(a4);
        1
    }
    fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool {
        true
    }
    fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
    fn on_close_socket(&mut self, _: usize) {}
    fn on_flush_socket(&mut self, conn: usize) {
        self.hash_u8(0xA2);
        self.hash_i32(conn as i32);
    }
}

impl ItemHandlerSink for Slice15BenchSink {
    fn on_item_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.hash_tagged_log(0xC3, msg, tag, ip);
    }
    fn on_tm_reject(&mut self, _: &str) {}
    fn on_open_castle_gate(&mut self, _: usize, _: usize, _: &[u8]) -> bool {
        false
    }
    fn on_item_delete_mob(&mut self, mob: usize, reason: i32) {
        self.on_delete_mob(mob, reason);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bench_sink_covers_all_slice15_callbacks() {
        let mut s = Slice15BenchSink::new();
        s.reset(100, &[1]);
        let item = Item::default();
        assert!(!s.send_message(1, &[0u8; 4], false));
        let mut pkt = [0u8; 300];
        pkt[4..6].copy_from_slice(&MSG_CREATE_MOB_OPCODE.to_le_bytes());
        assert!(s.send_message(1, &pkt, true));
        assert!(s.send_one_message(1, &[0u8; 12]));
        s.on_close_user(1);
        s.on_do_teleport(1, 0, 0);
        s.on_set_req_hp(&mut [], &[], 0);
        s.on_set_req_mp(&mut [], &[], 0);
        s.on_set_circlet_sub_god(1);
        s.on_do_item_level(1);
        s.on_delete_mob(2, 1);
        s.on_item_delete_mob(2, 1);
        s.on_generate_summon(1, 0, &item, 1);
        s.on_do_great_teleport(1, 0, 0);
        s.on_generate_mob(1, 2, 3);
        s.on_create_mob(b"A", 1, 2, b"B", 3);
        let mut g = vec![GroundItem::default()];
        let mut h = 0;
        assert_eq!(s.on_update_world_item(&mut g, 0, 1, &mut h), 1);
        assert_eq!(s.on_update_world_item(&mut g, 0, 1, &mut h), 0);
        assert_eq!(s.on_update_world_item(&mut g, 5, 1, &mut h), 0);
        assert_eq!(s.on_create_ground_item(1, 2, &item, 0, 0), 1);
        WorldEventSink::on_db_send_packet(&mut s, &[0u8; 12]);
        ItemSpawnSink::on_db_send_packet(&mut s, &[0u8; 12]);
        ItemSpawnSink::on_save_user(&mut s, 1, 0);
        WorldEventSink::on_user_log(&mut s, "hi", "ACC", 1);
        ItemSpawnSink::on_user_log(&mut s, "hi", "ACC", 1);
        s.on_item_log("dropitem, x", "ACC", 1);
        s.on_process_client_message(1, &[0u8; 12], 0);
        s.on_write_challanger();
        s.on_write_guild();
        s.on_initialize_guild_names(&mut GuildNameTable::new());
        s.on_war_tower_guild_process(WorldEventTime {
            mday: 1,
            wday: 0,
            hour: 0,
            min: 0,
        });
        s.on_crack_log(1, "err");
        assert_eq!(s.on_send_billing(1, b"A", 0, 0), 1);
        assert!(s.on_put_item(1, &item, true));
        s.on_process_imple(1, 0, "");
        s.on_close_socket(1);
        s.on_flush_socket(1);
        s.on_tm_reject("drop_desligado");
        assert!(!s.on_open_castle_gate(1, 0, &[]));
        assert_ne!(s.hash, 0);
    }
}
