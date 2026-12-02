//! Benchmark instrumentation sink for `workload_slice10`.

use dbsrv_core::prng::Fnv1a64;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::packets::wr_u16;
use crate::systems::world_event_state::{WorldEventSink, WorldEventTime};
use crate::tables::item_spawn_tables::MSG_MESSAGE_DB_RECORD_OPCODE;
use crate::tables::spawn_tables::{MSG_GUILD_INFO_OPCODE, MSG_UPDATE_ITEM_OPCODE};
use crate::tables::{MAX_USER, MSG_ACTION_OPCODE, MSG_CREATE_MOB_OPCODE, MSG_SET_HP_DAM_OPCODE};

pub(crate) struct Slice10BenchSink {
    pub hash: Fnv1a64,
    current_time: u32,
    sock_active: [bool; MAX_USER],
}

impl Slice10BenchSink {
    pub fn new(sock_active: [bool; MAX_USER], current_time: u32) -> Self {
        Self {
            hash: Fnv1a64::new(),
            current_time,
            sock_active,
        }
    }

    pub fn set_time(&mut self, current_time: u32) {
        self.current_time = current_time;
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
        if (op == MSG_SET_HP_DAM_OPCODE as u16 || op == MSG_UPDATE_ITEM_OPCODE as u16) && len == 20 {
            buf[18] = 0;
            buf[19] = 0;
        } else if op == MSG_GUILD_INFO_OPCODE as u16 && len == 24 {
            buf[23] = 0;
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

impl DispatchSink for Slice10BenchSink {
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
        self.hash.write_u8(0xCE);
        self.hash.write_i32(conn as i32);
    }

    fn on_do_item_level(&mut self, conn: usize) {
        self.hash.write_u8(0xCF);
        self.hash.write_i32(conn as i32);
    }

    fn on_delete_mob(&mut self, mob: usize, reason: i32) {
        self.hash.write_u8(0xB5);
        self.hash.write_i32(mob as i32);
        self.hash.write_i32(reason);
    }

    fn on_generate_summon(&mut self, _conn: usize, _summon_id: i32, _item: &Item, _num: i32) {}
}

impl WorldEventSink for Slice10BenchSink {
    fn on_do_great_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.hash.write_u8(0xB3);
        self.hash.write_i32(mob as i32);
        self.hash.write_i32(x);
        self.hash.write_i32(y);
    }

    fn on_generate_mob(&mut self, gen_idx: i32, pos_x: i32, pos_y: i32) {
        self.hash.write_u8(0xB6);
        self.hash.write_i32(gen_idx);
        self.hash.write_i32(pos_x);
        self.hash.write_i32(pos_y);
    }

    fn on_create_mob(&mut self, name: &[u8], pos_x: i32, pos_y: i32, dir: &[u8], kind: i32) {
        self.hash.write_u8(0xB7);
        self.hash.write_bytes(name);
        self.hash.write_i32(pos_x);
        self.hash.write_i32(pos_y);
        self.hash.write_bytes(dir);
        self.hash.write_i32(kind);
    }

    fn on_update_world_item(
        &mut self,
        ground_items: &mut [GroundItem],
        gate: usize,
        state: i32,
        out_height: &mut i32,
    ) -> i32 {
        self.hash.write_u8(0xC5);
        self.hash.write_i32(gate as i32);
        self.hash.write_i32(state);
        if let Some(g) = ground_items.get_mut(gate) {
            g.state = state;
            g.delay = 0;
        }
        *out_height = 2;
        1
    }

    fn on_create_ground_item(&mut self, x: i32, y: i32, item: &Item, rotate: i32, create: i32) -> i32 {
        self.hash.write_u8(0xC6);
        self.hash.write_i32(x);
        self.hash.write_i32(y);
        self.hash.write_i32(i32::from(item.index));
        self.hash.write_i32(rotate);
        self.hash.write_i32(create);
        1
    }

    fn on_db_send_packet(&mut self, pkt: &[u8]) {
        self.hash.write_u8(0xA3);
        if (12..=600).contains(&pkt.len()) {
            self.hash_packet(-1, pkt);
        }
    }

    fn on_user_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.on_user_log_bytes(msg.as_bytes(), tag, ip);
    }

    fn on_user_log_bytes(&mut self, msg: &[u8], tag: &str, ip: u32) {
        self.hash.write_u8(0xC1);
        self.hash.write_i32(msg.len() as i32);
        self.hash.write_bytes(msg);
        self.hash.write_i32(tag.len() as i32);
        self.hash.write_bytes(tag.as_bytes());
        self.hash.write_i32(ip as i32);
    }

    fn on_process_client_message(&mut self, conn: usize, msg: &[u8], is_server: i32) {
        self.hash.write_u8(0xB9);
        self.hash.write_i32(conn as i32);
        self.hash.write_i32(is_server);
        let mut buf = [0u8; 32];
        let copy_n = msg.len().min(32);
        buf[..copy_n].copy_from_slice(&msg[..copy_n]);
        if let Some(nul) = buf[14..30].iter().position(|&b| b == 0) {
            buf[14 + nul..30].fill(0);
        }
        buf[30] = 0;
        buf[31] = 0;
        self.hash.write_bytes(&buf);
    }

    fn on_write_challanger(&mut self) {
        self.hash.write_u8(0xCA);
    }

    fn on_write_guild(&mut self) {
        self.hash.write_u8(0xCB);
    }

    fn on_initialize_guild_names(&mut self, guild_names: &mut GuildNameTable) {
        *guild_names = GuildNameTable::new();
    }

    fn on_war_tower_guild_process(&mut self, time: WorldEventTime) {
        self.hash.write_u8(0xCD);
        self.hash.write_i32(time.wday);
        self.hash.write_i32(time.hour);
        self.hash.write_i32(time.min);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bench_sink_covers_all_world_event_callbacks() {
        let mut active = [false; MAX_USER];
        active[1] = true;
        let mut sink = Slice10BenchSink::new(active, 100);
        let mut mobs = vec![ServerMob::default(); 2];
        let mut users = vec![UserSessionView::default(); 2];
        users[1].req_hp = -1;
        users[1].req_mp = -1;
        mobs[1].mob.current_score.hp = 40;
        mobs[1].mob.current_score.mp = 20;
        let mut gi = vec![GroundItem::default(); 2];
        let mut gn = GuildNameTable::new();

        let mut p20 = [0u8; 20];
        wr_u16(&mut p20, 4, MSG_SET_HP_DAM_OPCODE as u16);
        assert!(sink.send_message(1, &p20, true));
        assert!(!sink.send_message(2, &p20, false));
        wr_u16(&mut p20, 4, MSG_UPDATE_ITEM_OPCODE as u16);
        assert!(sink.send_one_message(1, &p20));
        let mut p24 = [0u8; 24];
        wr_u16(&mut p24, 4, MSG_GUILD_INFO_OPCODE as u16);
        sink.on_db_send_packet(&p24);
        sink.on_close_user(1);
        sink.on_do_teleport(1, 2, 3);
        sink.on_set_req_hp(&mut users, &mobs, 0);
        sink.on_set_req_mp(&mut users, &mobs, 0);
        sink.on_set_req_hp(&mut users, &mobs, 1);
        sink.on_set_req_mp(&mut users, &mobs, 1);
        sink.on_set_circlet_sub_god(1);
        sink.on_do_item_level(1);
        sink.on_delete_mob(1, 2);
        sink.on_generate_summon(1, 0, &Item::empty(), 1);
        sink.on_do_great_teleport(1, 4, 5);
        sink.on_generate_mob(1, 0, 0);
        sink.on_create_mob(b"GATE", 10, 20, b"npc", 0);
        let mut h = 0;
        assert_eq!(sink.on_update_world_item(&mut gi, 1, 1, &mut h), 1);
        assert_eq!(sink.on_create_ground_item(1, 2, &Item::empty(), 0, 1), 1);
        sink.on_user_log("msg", "-system", 0);
        sink.on_process_client_message(1, &[0; 32], 1);
        sink.on_write_challanger();
        sink.on_write_guild();
        sink.on_initialize_guild_names(&mut gn);
        sink.on_war_tower_guild_process(WorldEventTime {
            mday: 1,
            wday: 3,
            hour: 21,
            min: 2,
        });
        assert_ne!(sink.hash.finish(), 0);
    }
}
