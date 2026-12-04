//! Deterministic FNV-1a parity sink + unit test coverage for `workload_slice20`.

use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::systems::session_state::SessionSink;
use crate::systems::world_event_state::{WorldEventSink, WorldEventTime};
use crate::systems::world_quest_state::{
    NPC_ARZAN_DRAGON, NPC_BLACKORACLE, NPC_CARBUNCLE_WIND, NPC_COMP_SEPHI, NPC_EXPLOIT_LEADER, NPC_GODGOVERNMENT,
    NPC_GOLD_DRAGON, NPC_GUARDA_REAL_EVT1, NPC_KIBITA, NPC_KING, NPC_KINGDOM, NPC_MESTREHAB, NPC_PERZEN,
    NPC_SOBREVIVENTE, NPC_URNAMMU, NPC_UXMAL, WorldQuestSink,
};
use crate::tables::{MAX_USER, MSG_CREATE_MOB_OPCODE, MSG_CREATE_MOB_TRADE_OPCODE};

pub(crate) struct Slice20BenchSink {
    pub hash: u64,
    pub current_time: u32,
    pub sock_active: [bool; MAX_USER],
}

impl Slice20BenchSink {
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
            for &b in &raw[12..len] {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        }
        self.hash = h;
    }
}

impl DispatchSink for Slice20BenchSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], flush: bool) -> bool {
        let len = msg.len();
        let ok = if conn < self.sock_active.len() && self.sock_active[conn] && (12..=4096).contains(&len) {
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
    fn on_do_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.hash_u8(0xB8);
        self.hash_i32(mob as i32);
        self.hash_i32(x);
        self.hash_i32(y);
    }
    fn on_set_req_hp(&mut self, _: &mut [UserSessionView], _: &[ServerMob], _: usize) {}
    fn on_set_req_mp(&mut self, _: &mut [UserSessionView], _: &[ServerMob], _: usize) {}
    fn on_set_circlet_sub_god(&mut self, _: usize) {}
    fn on_do_item_level(&mut self, _: usize) {}
    fn on_delete_mob(&mut self, mob: usize, reason: i32) {
        self.hash_u8(0xB5);
        self.hash_i32(mob as i32);
        self.hash_i32(reason);
    }
    fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
}

impl WorldEventSink for Slice20BenchSink {
    fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
    fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
    fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
    fn on_update_world_item(&mut self, _: &mut [GroundItem], _: usize, _: i32, _: &mut i32) -> i32 {
        0
    }
    fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 {
        1
    }
    fn on_db_send_packet(&mut self, msg: &[u8]) {
        self.hash_u8(0xA3);
        if (12..=4096).contains(&msg.len()) {
            self.hash_packet(-1, msg);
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

impl SessionSink for Slice20BenchSink {
    fn on_crack_log(&mut self, conn: usize, msg: &str) {
        self.hash_u8(0xC2);
        self.hash_i32(conn as i32);
        self.hash_i32(msg.len() as i32);
        self.hash_bytes(msg.as_bytes());
    }
    fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 {
        1
    }
    fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool {
        true
    }
    fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
    fn on_close_socket(&mut self, _: usize) {}
    fn on_flush_socket(&mut self, _: usize) {}
}

impl WorldQuestSink for Slice20BenchSink {
    fn on_remove_trade(&mut self, conn: usize) {
        self.hash_u8(0xD3);
        self.hash_i32(conn as i32);
    }
    fn on_quest_kingdom(
        &mut self,
        conn: usize,
        npc_index: usize,
        confirm: i32,
        npc_mode: i32,
        npc_merc: i32,
        npc_grade: i32,
    ) -> bool {
        if !matches!(
            npc_mode,
            NPC_KING
                | NPC_KINGDOM
                | NPC_URNAMMU
                | NPC_UXMAL
                | NPC_ARZAN_DRAGON
                | NPC_GOLD_DRAGON
                | NPC_EXPLOIT_LEADER
                | NPC_GODGOVERNMENT
        ) {
            return false;
        }
        self.hash_u8(0xD1);
        self.hash_i32(conn as i32);
        self.hash_i32(npc_index as i32);
        self.hash_i32(confirm);
        self.hash_i32(npc_mode);
        self.hash_i32(npc_merc);
        self.hash_i32(npc_grade);
        true
    }
    fn on_quest_special(
        &mut self,
        conn: usize,
        npc_index: usize,
        confirm: i32,
        npc_mode: i32,
        npc_merc: i32,
        npc_grade: i32,
    ) -> bool {
        if !matches!(
            npc_mode,
            NPC_MESTREHAB
                | NPC_COMP_SEPHI
                | NPC_BLACKORACLE
                | NPC_CARBUNCLE_WIND
                | NPC_PERZEN
                | NPC_KIBITA
                | NPC_SOBREVIVENTE
                | NPC_GUARDA_REAL_EVT1
        ) {
            return false;
        }
        self.hash_u8(0xD2);
        self.hash_i32(conn as i32);
        self.hash_i32(npc_index as i32);
        self.hash_i32(confirm);
        self.hash_i32(npc_mode);
        self.hash_i32(npc_merc);
        self.hash_i32(npc_grade);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sink_hashes_all_world_quest_events() {
        let mut s = Slice20BenchSink::new();
        s.reset(100, 4);
        assert!(s.send_message(1, &[0u8; 16], true));
        assert!(s.send_one_message(1, &[0u8; 16]));
        s.on_do_teleport(1, 2000, 2000);
        s.on_delete_mob(2, 1);
        s.on_db_send_packet(&[0u8; 16]);
        s.on_user_log("u", "t", 1);
        s.on_crack_log(1, "C");
        s.on_remove_trade(1);
        assert!(s.on_quest_kingdom(1, 1001, 1, NPC_KING, 14, 0));
        assert!(!s.on_quest_kingdom(1, 1001, 1, 999, 0, 0));
        assert!(s.on_quest_special(1, 1001, 1, NPC_MESTREHAB, 31, 0));
        assert!(!s.on_quest_special(1, 1001, 1, 999, 0, 0));
        assert_ne!(s.hash, 0xcbf2_9ce4_8422_2325);
    }
}
