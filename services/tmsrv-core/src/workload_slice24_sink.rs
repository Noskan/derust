//! Deterministic FNV-1a parity sink for `workload_slice24` matching `legacy_tmsrv_slice24_bench.cpp`.

use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::systems::session_state::SessionSink;
use crate::systems::use_item_state::UseItemSink;
use crate::systems::world_event_state::{WorldEventSink, WorldEventTime};
use crate::tables::{MAX_USER, MSG_CREATE_MOB_OPCODE, MSG_CREATE_MOB_TRADE_OPCODE};

pub(crate) struct Slice24BenchSink {
    pub hash: u64,
    pub current_time: u32,
    pub sock_active: [bool; MAX_USER],
}

impl Slice24BenchSink {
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
        } else {
            for &b in &raw[12..] {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        }
        self.hash = h;
    }
}

impl DispatchSink for Slice24BenchSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], flush: bool) -> bool {
        if msg.len() < 12 || msg.len() > 4096 {
            return false;
        }
        if conn < MAX_USER && !self.sock_active[conn] {
            return false;
        }
        self.hash_packet(conn as i32, msg);
        if flush {
            self.hash_u8(0xA2);
            self.hash_i32(conn as i32);
        }
        true
    }
    fn send_one_message(&mut self, conn: usize, msg: &[u8]) -> bool {
        self.hash_u8(0xA3);
        if msg.len() < 12 || msg.len() > 4096 {
            return false;
        }
        if conn < MAX_USER && !self.sock_active[conn] {
            return false;
        }
        self.hash_packet(conn as i32, msg);
        true
    }
    fn on_close_user(&mut self, _: usize) {}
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
    fn on_set_circlet_sub_god(&mut self, conn: usize) {
        self.hash_u8(0xB3);
        self.hash_i32(conn as i32);
    }
    fn on_do_item_level(&mut self, conn: usize) {
        self.hash_u8(0xB4);
        self.hash_i32(conn as i32);
    }
    fn on_delete_mob(&mut self, mob: usize, reason: i32) {
        self.hash_u8(0xB5);
        self.hash_i32(mob as i32);
        self.hash_i32(reason);
    }
    fn on_generate_summon(&mut self, conn: usize, id: i32, item: &Item, mode: i32) {
        self.hash_u8(0xBC);
        self.hash_i32(conn as i32);
        self.hash_i32(id);
        self.hash_i32(if item.index == 0 { -1 } else { i32::from(item.index) });
        self.hash_i32(mode);
    }
}

impl WorldEventSink for Slice24BenchSink {
    fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
    fn on_generate_mob(&mut self, idx: i32, px: i32, py: i32) {
        self.hash_u8(0xB6);
        self.hash_i32(idx);
        self.hash_i32(px);
        self.hash_i32(py);
    }
    fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
    fn on_update_world_item(&mut self, _: &mut [GroundItem], _: usize, _: i32, _: &mut i32) -> i32 {
        0
    }
    fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 {
        0
    }
    fn on_db_send_packet(&mut self, pkt: &[u8]) {
        self.hash_u8(0xA3);
        if pkt.len() >= 12 && pkt.len() <= 4096 {
            self.hash_packet(-1, pkt);
        }
    }
    fn on_user_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.hash_u8(0xC1);
        self.hash_i32(msg.len() as i32);
        self.hash_bytes(msg.as_bytes());
        self.hash_i32(tag.len() as i32);
        self.hash_bytes(tag.as_bytes());
        self.hash_i32(ip as i32);
    }
    fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
    fn on_write_challanger(&mut self) {}
    fn on_write_guild(&mut self) {}
    fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
    fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
}

impl SessionSink for Slice24BenchSink {
    fn on_crack_log(&mut self, conn: usize, msg: &str) {
        self.hash_u8(0xC2);
        self.hash_i32(conn as i32);
        self.hash_i32(msg.len() as i32);
        self.hash_bytes(msg.as_bytes());
    }
    fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 {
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
    fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
    fn on_close_socket(&mut self, _: usize) {}
    fn on_flush_socket(&mut self, _: usize) {}
}

impl UseItemSink for Slice24BenchSink {
    fn on_item_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.hash_u8(0xC3);
        self.hash_i32(msg.len() as i32);
        self.hash_bytes(msg.as_bytes());
        self.hash_i32(tag.len() as i32);
        self.hash_bytes(tag.as_bytes());
        self.hash_i32(ip as i32);
    }
    fn on_add_crack_error(&mut self, conn: usize, val: i32, err_type: i32) {
        self.hash_u8(0xC4);
        self.hash_i32(conn as i32);
        self.hash_i32(val);
        self.hash_i32(err_type);
    }
    fn on_remove_trade(&mut self, conn: usize) {
        self.hash_u8(0xD3);
        self.hash_i32(conn as i32);
    }
    fn on_rebuild_generator(&mut self) {
        self.hash_u8(0xB9);
    }
    fn on_char_logout(&mut self, conn: usize) {
        self.hash_u8(0xD8);
        self.hash_i32(conn as i32);
    }
    fn on_use_item_quests_dungeons(&mut self, _: usize, _: i32, _: i32) -> bool {
        false
    }
    fn on_use_item_gems_mithril(&mut self, _: usize, _: i32, _: i32) -> bool {
        false
    }
    fn on_use_item_extractions_specials(&mut self, _: usize, _: i32, _: i32) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systems::use_item_state::UseItemContext;

    #[test]
    fn sink_hashes_all_slice24_callbacks() {
        let mut s = Slice24BenchSink::new();
        s.reset(100, 4);
        assert!(!s.send_message(1, &[0u8; 4], false));
        assert!(!s.send_message(99, &[0u8; 16], false));
        assert!(s.send_message(1, &[0u8; 16], true));
        let mut cm = [0u8; 228];
        cm[4..6].copy_from_slice(&(MSG_CREATE_MOB_OPCODE as u16).to_le_bytes());
        cm[20..24].copy_from_slice(b"Hero");
        assert!(s.send_message(1, &cm, false));
        assert!(!s.send_one_message(1, &[0u8; 4]));
        assert!(!s.send_one_message(99, &[0u8; 16]));
        assert!(s.send_one_message(1, &[0u8; 16]));
        s.on_close_user(1);
        s.on_do_teleport(1, 2100, 2100);
        s.on_set_req_hp(&mut [], &[], 0);
        s.on_set_req_mp(&mut [], &[], 0);
        s.on_set_circlet_sub_god(1);
        s.on_do_item_level(1);
        s.on_delete_mob(2, 1);
        s.on_generate_summon(1, 0, &Item::empty(), 1);
        s.on_do_great_teleport(1, 0, 0);
        s.on_generate_mob(5, 2100, 2100);
        s.on_create_mob(b"", 0, 0, b"", 0);
        assert_eq!(s.on_update_world_item(&mut [], 0, 0, &mut 0), 0);
        assert_eq!(s.on_create_ground_item(0, 0, &Item::empty(), 0, 0), 0);
        s.on_db_send_packet(&[0u8; 16]);
        s.on_user_log("u", "t", 1);
        s.on_process_client_message(1, &[], 0);
        s.on_write_challanger();
        s.on_write_guild();
        s.on_initialize_guild_names(&mut GuildNameTable::new());
        s.on_war_tower_guild_process(WorldEventTime::default());
        s.on_crack_log(1, "C");
        assert_eq!(s.on_send_billing(1, b"", 0, 0), 1);
        assert!(s.on_put_item(1, &Item::empty(), true));
        s.on_process_imple(1, 0, "");
        s.on_close_socket(1);
        s.on_flush_socket(1);
        s.on_item_log("i", "t", 1);
        s.on_add_crack_error(1, 1, 15);
        s.on_remove_trade(1);
        s.on_rebuild_generator();
        s.on_char_logout(1);
        assert!(!s.on_use_item_quests_dungeons(1, 1, 1));
        assert!(!s.on_use_item_gems_mithril(1, 1, 1));
        assert!(!s.on_use_item_extractions_specials(1, 1, 1));
        assert_ne!(s.hash, 0xcbf2_9ce4_8422_2325);
        let _ = std::mem::size_of::<UseItemContext<'_, '_, '_>>();
    }
}
