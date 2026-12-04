//! Benchmark instrumentation sink for `workload_slice12` supporting `4096`-byte packets.

use dbsrv_core::prng::Fnv1a64;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::packets::wr_u16;
use crate::systems::session_state::SessionSink;
use crate::systems::world_event_state::{WorldEventSink, WorldEventTime, cstr_bytes};
use crate::tables::item_spawn_tables::MSG_MESSAGE_DB_RECORD_OPCODE;
use crate::tables::spawn_tables::{MSG_GUILD_INFO_OPCODE, MSG_UPDATE_ITEM_OPCODE};
use crate::tables::{MAX_USER, MSG_ACTION_OPCODE, MSG_CREATE_MOB_OPCODE, MSG_SET_HP_DAM_OPCODE};

pub(crate) struct Slice12BenchSink {
    pub hash: Fnv1a64,
    current_time: u32,
    sock_active: [bool; MAX_USER],
}

impl Slice12BenchSink {
    pub fn new(sock_active: [bool; MAX_USER], current_time: u32) -> Self {
        Self {
            hash: Fnv1a64::new(),
            current_time,
            sock_active,
        }
    }

    fn hash_packet_4096(&mut self, conn: i32, msg: &[u8]) {
        let len = msg.len().min(4096);
        let mut buf = [0u8; 4096];
        buf[..len].copy_from_slice(&msg[..len]);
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

impl DispatchSink for Slice12BenchSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], flush: bool) -> bool {
        let len = msg.len();
        let ok = if conn < MAX_USER && self.sock_active[conn] && (12..=4096).contains(&len) {
            self.hash_packet_4096(conn as i32, msg);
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

impl WorldEventSink for Slice12BenchSink {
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
        if (12..=4096).contains(&pkt.len()) {
            self.hash_packet_4096(-1, pkt);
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
        let n = msg.len().min(32);
        buf[..n].copy_from_slice(&msg[..n]);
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

impl SessionSink for Slice12BenchSink {
    fn on_crack_log(&mut self, conn: usize, msg: &str) {
        self.hash.write_u8(0xC2);
        self.hash.write_i32(conn as i32);
        self.hash.write_i32(msg.len() as i32);
        self.hash.write_bytes(msg.as_bytes());
    }

    fn on_send_billing(&mut self, conn: usize, account: &[u8], code: i32, flag: i32) -> i32 {
        self.hash.write_u8(0xD1);
        self.hash.write_i32(conn as i32);
        self.hash.write_bytes(cstr_bytes(account));
        self.hash.write_i32(code);
        self.hash.write_i32(flag);
        1
    }

    fn on_put_item(&mut self, conn: usize, item: &Item, b_stack: bool) -> bool {
        self.hash.write_u8(0xDB);
        self.hash.write_i32(conn as i32);
        self.hash.write_i32(i32::from(item.index));
        self.hash.write_i32(i32::from(b_stack));
        true
    }

    fn on_process_imple(&mut self, conn: usize, level: i32, cmd: &str) {
        self.hash.write_u8(0xE8);
        self.hash.write_i32(conn as i32);
        self.hash.write_i32(level);
        self.hash.write_bytes(cmd.as_bytes());
    }

    fn on_close_socket(&mut self, conn: usize) {
        if conn < MAX_USER {
            self.sock_active[conn] = false;
        }
    }

    fn on_flush_socket(&mut self, conn: usize) {
        self.hash.write_u8(0xA2);
        self.hash.write_i32(conn as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bench_sink_covers_all_slice12_callbacks() {
        let mut active = [false; MAX_USER];
        active[1] = true;
        let mut sink = Slice12BenchSink::new(active, 100);
        let mut mobs = vec![ServerMob::default(); 2];
        let mut users = vec![UserSessionView::default(); 2];
        users[1].req_hp = -1;
        users[1].req_mp = -1;
        mobs[1].mob.current_score.hp = 40;
        mobs[1].mob.current_score.mp = 20;
        let mut gi = vec![GroundItem::default(); 2];
        let mut gn = GuildNameTable::new();

        let mut big = vec![0u8; 3352];
        wr_u16(&mut big, 4, 0x0807);
        assert!(sink.send_message(1, &big, true));
        assert!(!sink.send_message(2, &big, false));
        assert!(sink.send_one_message(1, &big));
        sink.on_db_send_packet(&big);

        let mut p20 = [0u8; 20];
        wr_u16(&mut p20, 4, MSG_SET_HP_DAM_OPCODE as u16);
        assert!(sink.send_message(1, &p20, false));
        wr_u16(&mut p20, 4, MSG_UPDATE_ITEM_OPCODE as u16);
        assert!(sink.send_message(1, &p20, false));
        let mut p24 = [0u8; 24];
        wr_u16(&mut p24, 4, MSG_GUILD_INFO_OPCODE as u16);
        sink.on_db_send_packet(&p24);
        let mut p268 = [0u8; 268];
        wr_u16(&mut p268, 4, MSG_MESSAGE_DB_RECORD_OPCODE as u16);
        sink.on_db_send_packet(&p268);
        let mut p52 = [0u8; 52];
        wr_u16(&mut p52, 4, MSG_ACTION_OPCODE as u16);
        sink.send_message(1, &p52, false);
        let mut p224 = [0u8; 224];
        wr_u16(&mut p224, 4, MSG_CREATE_MOB_OPCODE as u16);
        sink.send_message(1, &p224, false);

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
        sink.on_crack_log(1, "crack");
        assert_eq!(sink.on_send_billing(1, b"ACC", 1, 1), 1);
        assert!(sink.on_put_item(1, &Item::empty(), true));
        sink.on_process_imple(0, 1000, "/reload");
        sink.on_flush_socket(1);
        sink.on_close_socket(1);
        assert_ne!(sink.hash.finish(), 0);
    }
}
