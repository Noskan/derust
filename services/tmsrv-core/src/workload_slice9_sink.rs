//! Benchmark instrumentation sink for `workload_slice9` (hashes outgoing packets & boundary calls).

use dbsrv_core::prng::Fnv1a64;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::entities::{ServerMob, UserSessionView};
use crate::packets::wr_u16;
use crate::systems::item_spawn_soa::ItemSpawnSink;
use crate::tables::item_spawn_tables::MSG_MESSAGE_DB_RECORD_OPCODE;
use crate::tables::spawn_tables::MSG_UPDATE_ITEM_OPCODE;
use crate::tables::{MAX_USER, MSG_ACTION_OPCODE, MSG_CREATE_MOB_OPCODE};

pub(crate) struct Slice9BenchSink {
    pub hash: Fnv1a64,
    current_time: u32,
    sock_active: [bool; MAX_USER],
}

impl Slice9BenchSink {
    pub fn new(sock_active: [bool; MAX_USER], current_time: u32) -> Self {
        Self {
            hash: Fnv1a64::new(),
            current_time,
            sock_active,
        }
    }

    pub fn hash_packet(&mut self, conn: i32, msg: &[u8]) {
        let len = msg.len();
        let mut buf = [0u8; 600];
        buf[..len].copy_from_slice(msg);
        wr_u16(&mut buf, 0, len as u16);
        buf[2] = 0;
        buf[3] = 0;
        buf[8..12].copy_from_slice(&self.current_time.to_le_bytes());
        let op = u16::from_le_bytes([buf[4], buf[5]]);
        if op == MSG_UPDATE_ITEM_OPCODE as u16 && len == 20 {
            buf[19] = 0;
        } else if op == MSG_MESSAGE_DB_RECORD_OPCODE as u16
            && len == 268
            && let Some(nul) = buf[12..268].iter().position(|&b| b == 0)
        {
            buf[12 + nul..268].fill(0);
        } else if (op == MSG_ACTION_OPCODE as u16 || op == 0x366 || op == 0x368)
            && len == 52
            && let Some(nul) = buf[24..48].iter().position(|&b| b == 0)
        {
            buf[24 + nul..48].fill(0);
        } else if op == MSG_CREATE_MOB_OPCODE as u16
            && len >= 224
            && let Some(nul) = buf[20..36].iter().position(|&b| b == 0)
        {
            buf[20 + nul..36].fill(0);
        }
        self.hash.write_u8(0xA1);
        self.hash.write_i32(conn);
        self.hash.write_i32(len as i32);
        self.hash.write_bytes(&buf[..len]);
    }
}

impl DispatchSink for Slice9BenchSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], flush: bool) -> bool {
        let len = msg.len();
        let ok = if conn < MAX_USER && self.sock_active[conn] && (12..=600).contains(&len) {
            self.hash_packet(conn as i32, msg);
            true
        } else {
            false
        };
        if flush {
            self.hash.write_u8(0xA2);
            self.hash.write_i32(conn as i32);
        }
        ok
    }

    fn send_one_message(&mut self, conn: usize, msg: &[u8]) -> bool {
        self.hash.write_u8(0xA3);
        self.send_message(conn, msg, false)
    }

    fn on_close_user(&mut self, conn: usize) {
        self.hash.write_u8(0xB1);
        self.hash.write_i32(conn as i32);
    }

    fn on_do_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.hash.write_u8(0xB2);
        self.hash.write_i32(mob as i32);
        self.hash.write_i32(x);
        self.hash.write_i32(y);
    }

    fn on_set_req_hp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        if conn == 0 || conn >= MAX_USER || conn >= users.len() || conn >= mobs.len() {
            return;
        }
        if users[conn].req_hp < 0 {
            users[conn].req_hp = 0;
        }
        if users[conn].req_hp < mobs[conn].mob.current_score.hp {
            users[conn].req_hp = mobs[conn].mob.current_score.hp;
        }
    }

    fn on_set_req_mp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        if conn == 0 || conn >= MAX_USER || conn >= users.len() || conn >= mobs.len() {
            return;
        }
        if users[conn].req_mp < 0 {
            users[conn].req_mp = 0;
        }
        if users[conn].req_mp < mobs[conn].mob.current_score.mp {
            users[conn].req_mp = mobs[conn].mob.current_score.mp;
        }
    }

    fn on_set_circlet_sub_god(&mut self, conn: usize) {
        self.hash.write_u8(0xB3);
        self.hash.write_i32(conn as i32);
    }

    fn on_do_item_level(&mut self, conn: usize) {
        self.hash.write_u8(0xB4);
        self.hash.write_i32(conn as i32);
    }

    fn on_delete_mob(&mut self, mob: usize, reason: i32) {
        self.hash.write_u8(0xB5);
        self.hash.write_i32(mob as i32);
        self.hash.write_i32(reason);
    }

    fn on_generate_summon(&mut self, conn: usize, summon_id: i32, item: &Item, num: i32) {
        self.hash.write_u8(0xB6);
        self.hash.write_i32(conn as i32);
        self.hash.write_i32(summon_id);
        self.hash.write_i32(i32::from(item.index));
        self.hash.write_i32(num);
    }
}

impl ItemSpawnSink for Slice9BenchSink {
    fn on_save_user(&mut self, conn: usize, export: i32) {
        self.hash.write_u8(0xD1);
        self.hash.write_i32(conn as i32);
        self.hash.write_i32(export);
    }

    fn on_db_send_packet(&mut self, pkt: &[u8]) {
        self.hash.write_u8(0xA3);
        if (12..=600).contains(&pkt.len()) {
            self.hash_packet(-1, pkt);
        }
    }

    fn on_user_log(&mut self, msg: &str, user_tag: &str, ip: u32) {
        self.hash.write_u8(0xC1);
        self.hash.write_i32(msg.len() as i32);
        self.hash.write_bytes(msg.as_bytes());
        self.hash.write_i32(user_tag.len() as i32);
        self.hash.write_bytes(user_tag.as_bytes());
        self.hash.write_i32(ip as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bench_sink_covers_dispatch_and_item_spawn_methods() {
        let mut active = [false; MAX_USER];
        active[1] = true;
        let mut sink = Slice9BenchSink::new(active, 100);
        let mut users = vec![UserSessionView::default(); 2];
        let mut mobs = vec![ServerMob::default(); 2];
        users[1].req_hp = -1;
        users[1].req_mp = -1;
        mobs[1].mob.current_score.hp = 50;
        mobs[1].mob.current_score.mp = 25;
        let mut db_rec = [0u8; 268];
        wr_u16(&mut db_rec, 4, MSG_MESSAGE_DB_RECORD_OPCODE as u16);
        db_rec[12] = b'A';
        sink.on_db_send_packet(&db_rec);
        let mut upd = [0u8; 20];
        wr_u16(&mut upd, 4, MSG_UPDATE_ITEM_OPCODE as u16);
        assert!(sink.send_message(1, &upd, false));
        let mut cmob = [0u8; 224];
        wr_u16(&mut cmob, 4, MSG_CREATE_MOB_OPCODE as u16);
        cmob[20] = b'M';
        assert!(sink.send_message(1, &cmob, false));
        let mut act = [0u8; 52];
        wr_u16(&mut act, 4, MSG_ACTION_OPCODE as u16);
        assert!(sink.send_one_message(1, &act));
        assert!(!sink.send_message(2, &act, true));
        sink.on_close_user(1);
        sink.on_do_teleport(1, 2, 3);
        sink.on_set_req_hp(&mut users, &mobs, 0);
        sink.on_set_req_mp(&mut users, &mobs, 0);
        sink.on_set_req_hp(&mut users, &mobs, 1);
        sink.on_set_req_mp(&mut users, &mobs, 1);
        sink.on_set_circlet_sub_god(1);
        sink.on_do_item_level(1);
        sink.on_delete_mob(1, 3);
        sink.on_generate_summon(1, 0, &Item::empty(), 1);
        sink.on_save_user(1, 0);
        sink.on_user_log("tra,acc 0item", "_lvlreward_", 0x7F00_0001);
        assert_eq!(users[1].req_hp, 50);
        assert_eq!(users[1].req_mp, 25);
        assert_ne!(sink.hash.finish(), 0);
    }
}
