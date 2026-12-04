//! Benchmark instrumentation sink for `workload_slice13`.

use dbsrv_core::prng::Fnv1a64;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::packets::wr_u16;
use crate::systems::client_state::ClientMessageSink;
use crate::systems::session_state::SessionSink;
use crate::systems::world_event_state::{WorldEventSink, WorldEventTime, cstr_bytes};
use crate::tables::client_message_tables::MSG_DB_ACCOUNT_LOGIN_OPCODE;
use crate::tables::spawn_tables::{MSG_GUILD_INFO_OPCODE, MSG_UPDATE_ITEM_OPCODE};
use crate::tables::{MAX_USER, MSG_ACTION_OPCODE, MSG_ATTACK_OPCODE, MSG_CREATE_MOB_OPCODE, MSG_SET_HP_DAM_OPCODE};

pub(crate) struct Slice13BenchSink {
    pub hash: Fnv1a64,
    pub current_time: u32,
    pub sock_active: [bool; MAX_USER],
}

impl Slice13BenchSink {
    pub fn new(sock_active: [bool; MAX_USER], current_time: u32) -> Self {
        Self {
            hash: Fnv1a64::new(),
            current_time,
            sock_active,
        }
    }

    #[inline]
    fn hash_packet_buf(&mut self, conn: i32, buf: &mut [u8]) {
        let len = buf.len();
        wr_u16(buf, 0, len as u16);
        buf[2] = 0;
        buf[3] = 0;
        buf[8..12].copy_from_slice(&self.current_time.to_le_bytes());
        let op = u16::from_le_bytes([buf[4], buf[5]]);
        if (op == MSG_SET_HP_DAM_OPCODE as u16 || op == MSG_UPDATE_ITEM_OPCODE as u16) && len == 20 {
            buf[18] = 0;
            buf[19] = 0;
        } else if op == MSG_GUILD_INFO_OPCODE as u16 && len == 24 {
            buf[23] = 0;
        } else if (op == MSG_ACTION_OPCODE as u16 || op == 0x366 || op == 0x368)
            && len == 52
            && let Some(nul) = buf[24..48].iter().position(|&b| b == 0)
        {
            buf[24 + nul..48].fill(0);
        } else if op == MSG_DB_ACCOUNT_LOGIN_OPCODE as u16
            && len == 120
            && let Some(nul) = buf[28..44].iter().position(|&b| b == 0)
        {
            buf[28 + nul..44].fill(0);
        } else if op == MSG_CREATE_MOB_OPCODE as u16
            && len >= 224
            && let Some(nul) = buf[20..36].iter().position(|&b| b == 0)
        {
            buf[20 + nul..36].fill(0);
        }
        self.hash.write_u8(0xA1);
        self.hash.write_i32(conn);
        self.hash.write_i32(len as i32);
        self.hash.write_bytes(buf);
    }

    #[cold]
    fn hash_packet_large(&mut self, conn: i32, msg: &[u8]) {
        let len = msg.len().min(4096);
        let mut large = [0u8; 4096];
        large[..len].copy_from_slice(&msg[..len]);
        self.hash_packet_buf(conn, &mut large[..len]);
    }

    #[inline]
    fn hash_packet_4096(&mut self, conn: i32, msg: &[u8]) {
        let len = msg.len().min(4096);
        if len <= 256 {
            let mut small = [0u8; 256];
            small[..len].copy_from_slice(&msg[..len]);
            self.hash_packet_buf(conn, &mut small[..len]);
        } else {
            self.hash_packet_large(conn, msg);
        }
    }
}

impl DispatchSink for Slice13BenchSink {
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

impl WorldEventSink for Slice13BenchSink {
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

impl SessionSink for Slice13BenchSink {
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

impl ClientMessageSink for Slice13BenchSink {
    fn on_delegate_opcode(&mut self, opcode: u16, conn: usize, raw: &[u8]) {
        self.hash.write_u8(0xD7);
        let tag = match opcode as i16 {
            MSG_ATTACK_OPCODE => "Exec_MSG_Attack",
            _ => "Exec_MSG_Other",
        };
        self.hash.write_bytes(tag.as_bytes());
        self.hash.write_i32(conn as i32);
        self.hash.write_i32(i32::from(opcode));
        if raw.len() >= 2 {
            let sz = u16::from_le_bytes([raw[0], raw[1]]);
            self.hash.write_i32(i32::from(sz));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bench_sink_covers_all_slice13_callbacks() {
        let mut active = [false; MAX_USER];
        active[1] = true;
        let mut sink = Slice13BenchSink::new(active, 100);
        let mut mobs = vec![ServerMob::default(); 2];
        let mut users = vec![UserSessionView::default(); 2];
        users[1].req_hp = -1;
        users[1].req_mp = -1;
        mobs[1].mob.current_score.hp = 40;
        mobs[1].mob.current_score.mp = 20;
        let mut gi = vec![GroundItem::default(); 2];
        let mut gn = GuildNameTable::new();
        let mut pkt = [0u8; 320];
        crate::packets::write_header(&mut pkt, 320, MSG_GUILD_INFO_OPCODE, 1, 10);
        assert!(DispatchSink::send_message(&mut sink, 1, &pkt, true));
        assert!(DispatchSink::send_one_message(&mut sink, 1, &pkt[..20]));
        assert!(!DispatchSink::send_message(&mut sink, 0, &pkt[..20], false));
        sink.on_close_user(1);
        sink.on_do_teleport(1, 2100, 2100);
        sink.on_set_req_hp(&mut users, &mobs, 1);
        sink.on_set_req_hp(&mut users, &mobs, 0);
        sink.on_set_req_mp(&mut users, &mobs, 1);
        sink.on_set_req_mp(&mut users, &mobs, 0);
        sink.on_set_circlet_sub_god(1);
        sink.on_do_item_level(1);
        sink.on_delete_mob(1, 2);
        sink.on_generate_summon(1, 1, &Item::empty(), 1);
        sink.on_do_great_teleport(1, 2105, 2105);
        sink.on_generate_mob(1, 2100, 2100);
        sink.on_create_mob(b"Guard", 2100, 2100, b"0", 1);
        let mut h = 0;
        assert_eq!(sink.on_update_world_item(&mut gi, 1, 1, &mut h), 1);
        assert_eq!(sink.on_create_ground_item(2100, 2100, &Item::empty(), 0, 1), 1);
        sink.on_db_send_packet(&pkt[..20]);
        sink.on_user_log("log", "ACC", 1);
        sink.on_process_client_message(1, &pkt[..20], 0);
        sink.on_write_challanger();
        sink.on_write_guild();
        sink.on_initialize_guild_names(&mut gn);
        sink.on_war_tower_guild_process(WorldEventTime::default());
        sink.on_crack_log(1, "crack");
        assert_eq!(sink.on_send_billing(1, b"ACC", 1, 1), 1);
        assert!(sink.on_put_item(1, &Item::empty(), true));
        sink.on_process_imple(1, 1000, "/reload");
        sink.on_flush_socket(1);
        sink.on_close_socket(1);
        sink.on_delegate_opcode(0x039D, 1, &pkt[..72]);
        assert!(!DispatchSink::send_message(&mut sink, 1, &pkt[..20], false));
    }
}
