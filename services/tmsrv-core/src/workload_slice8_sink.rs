//! Benchmark instrumentation sink for `workload_slice8` (hashes outgoing packets & boundary calls).

use std::path::Path;

use dbsrv_core::prng::Fnv1a64;
use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::read_mob_file;
use crate::packets::wr_u16;
use crate::systems::mob_killed_state::MobKilledSink;
use crate::systems::spawn_soa::SpawnSink;
use crate::tables::effects::EF_DAMAGE;
use crate::tables::mob_killed_tables::MSG_UPDATE_EXP_RANKING_OPCODE;
use crate::tables::spawn_tables::{MSG_GUILD_INFO_OPCODE, MSG_UPDATE_ITEM_OPCODE};
use crate::tables::{MAX_USER, MSG_ACTION_OPCODE, MSG_CREATE_MOB_OPCODE, MSG_SET_HP_DAM_OPCODE};

pub(crate) struct BenchSink<'a> {
    pub hash: Fnv1a64,
    current_time: u32,
    sock_active: [bool; MAX_USER],
    npc_dir: &'a Path,
    pub ground_items: &'a mut [GroundItem],
}

impl<'a> BenchSink<'a> {
    pub fn new(
        sock_active: [bool; MAX_USER],
        current_time: u32,
        npc_dir: &'a Path,
        ground_items: &'a mut [GroundItem],
    ) -> Self {
        Self {
            hash: Fnv1a64::new(),
            current_time,
            sock_active,
            npc_dir,
            ground_items,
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
        if op == MSG_SET_HP_DAM_OPCODE as u16 && len == 20 {
            buf[18] = 0;
            buf[19] = 0;
        } else if op == MSG_GUILD_INFO_OPCODE as u16 && len == 24 {
            buf[23] = 0;
        } else if op == MSG_UPDATE_ITEM_OPCODE as u16 && len == 20 {
            buf[18] = 0;
            buf[19] = 0;
        } else if (op == MSG_ACTION_OPCODE as u16 || op == 0x366 || op == 0x368)
            && len == 52
            && let Some(nul) = buf[24..48].iter().position(|&b| b == 0)
        {
            buf[24 + nul..48].fill(0);
        } else if op == MSG_UPDATE_EXP_RANKING_OPCODE as u16
            && len == 64
            && let Some(nul) = buf[12..44].iter().position(|&b| b == 0)
        {
            buf[12 + nul..44].fill(0);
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

impl DispatchSink for BenchSink<'_> {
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

impl SpawnSink for BenchSink<'_> {
    fn on_remove_party(&mut self, conn: usize) {
        self.hash.write_u8(0xBF);
        self.hash.write_i32(conn as i32);
    }

    fn on_clear_area(&mut self, x1: i32, y1: i32, x2: i32, y2: i32) {
        self.hash.write_u8(0xC3);
        self.hash.write_i32(x1);
        self.hash.write_i32(y1);
        self.hash.write_i32(x2);
        self.hash.write_i32(y2);
    }

    fn on_put_item(&mut self, conn: usize, item: &Item, stack: bool) -> bool {
        self.hash.write_u8(0xC4);
        self.hash.write_i32(conn as i32);
        self.hash.write_i32(i32::from(item.index));
        self.hash.write_i32(i32::from(item.effects[0].effect));
        self.hash.write_i32(i32::from(item.effects[0].value));
        self.hash.write_i32(i32::from(stack));
        true
    }

    fn on_update_item(&mut self, gate_id: usize, state: i32, height: &mut i32) -> i32 {
        self.hash.write_u8(0xC5);
        self.hash.write_i32(gate_id as i32);
        self.hash.write_i32(state);
        if let Some(it) = self.ground_items.get_mut(gate_id) {
            it.state = state;
        }
        *height = 1;
        1
    }

    fn on_mob_killed(&mut self, target: usize, attacker: usize, pos_x: i32, pos_y: i32) {
        self.hash.write_u8(0xBB);
        self.hash.write_i32(target as i32);
        self.hash.write_i32(attacker as i32);
        self.hash.write_i32(pos_x);
        self.hash.write_i32(pos_y);
    }

    fn on_tm_reject(&mut self, reason: &str) {
        self.hash.write_u8(0xC2);
        self.hash.write_i32(reason.len() as i32);
        self.hash.write_bytes(reason.as_bytes());
    }

    fn on_db_send_guild_info(&mut self, pkt: &[u8]) {
        self.on_db_send_packet(pkt);
    }

    fn on_log(&mut self, msg: &str) {
        self.on_user_log(msg, "-system", 0);
    }

    fn on_read_mob_template(&mut self, mob_name: &[u8], _dir: &[u8]) -> Option<Mob> {
        let end = mob_name.iter().position(|&b| b == 0).unwrap_or(mob_name.len());
        let name_str = std::str::from_utf8(&mob_name[..end]).ok()?;
        read_mob_file(self.npc_dir, name_str, None)
    }
}

impl MobKilledSink for BenchSink<'_> {
    fn on_set_item_bonus(&mut self, item: &mut Item, level: i32, a3: i32, drop_bonus: i32) {
        self.hash.write_u8(0xCA);
        self.hash.write_i32(level);
        self.hash.write_i32(a3);
        self.hash.write_i32(drop_bonus);
        self.hash.write_i32(i32::from(item.index));
        item.effects[0].effect = EF_DAMAGE;
        item.effects[0].value = ((level + drop_bonus + a3) & 0x7F) as u8;
    }

    fn on_create_item(&mut self, x: i32, y: i32, item: &Item, rotate: i32, create: i32) -> i32 {
        self.hash.write_u8(0xC9);
        self.hash.write_i32(x);
        self.hash.write_i32(y);
        self.hash.write_i32(rotate);
        self.hash.write_i32(create);
        self.hash.write_i32(i32::from(item.index));
        self.hash.write_i32(i32::from(item.effects[0].effect));
        self.hash.write_i32(i32::from(item.effects[0].value));
        1
    }

    fn on_do_recall(&mut self, conn: usize) {
        self.hash.write_u8(0xC6);
        self.hash.write_i32(conn as i32);
    }

    fn on_clear_area_teleport(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, tx: i32, ty: i32) {
        self.hash.write_u8(0xC8);
        self.hash.write_i32(x1);
        self.hash.write_i32(y1);
        self.hash.write_i32(x2);
        self.hash.write_i32(y2);
        self.hash.write_i32(tx);
        self.hash.write_i32(ty);
    }

    fn on_write_game_config(&mut self) {
        self.hash.write_u8(0xCB);
    }

    fn on_db_send_packet(&mut self, pkt: &[u8]) {
        self.hash.write_u8(0xA3);
        self.hash_packet(-1, pkt);
    }

    fn on_user_log(&mut self, msg: &str, user_tag: &str, ip: u32) {
        if msg.starts_with("err,") || msg.starts_with("etc,") || msg.starts_with("etc ") || msg.starts_with("MobName:")
        {
            self.hash.write_u8(0xC1);
            self.hash.write_i32(msg.len() as i32);
            self.hash.write_bytes(msg.as_bytes());
            self.hash.write_i32(user_tag.len() as i32);
            self.hash.write_bytes(user_tag.as_bytes());
            self.hash.write_i32(ip as i32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packets::wr_u16;

    #[test]
    fn bench_sink_covers_all_dispatch_spawn_and_mob_killed_stubs() {
        let mut active = [false; MAX_USER];
        active[1] = true;
        let mut ground = vec![GroundItem::default(); 2];
        let mut users = vec![UserSessionView::default(); 3];
        users[1].req_hp = -5;
        users[1].req_mp = -5;
        let mut mobs = vec![ServerMob::default(); 3];
        mobs[1].mob.current_score.hp = 50;
        mobs[1].mob.current_score.mp = 40;
        let mut sink = BenchSink::new(active, 100, Path::new("."), &mut ground);
        for (op, sz) in [
            (MSG_SET_HP_DAM_OPCODE as u16, 20usize),
            (MSG_GUILD_INFO_OPCODE as u16, 24),
            (MSG_UPDATE_ITEM_OPCODE as u16, 20),
            (MSG_ACTION_OPCODE as u16, 52),
            (MSG_UPDATE_EXP_RANKING_OPCODE as u16, 64),
            (MSG_CREATE_MOB_OPCODE as u16, 232),
        ] {
            let mut pkt = vec![0u8; sz];
            wr_u16(&mut pkt, 4, op);
            assert!(sink.send_message(1, &pkt, true));
        }
        assert!(!sink.send_message(999, &[0u8; 16], false));
        assert!(sink.send_one_message(1, &[0u8; 20]));
        sink.on_close_user(1);
        sink.on_do_teleport(1, 10, 20);
        sink.on_set_req_hp(&mut users, &mobs, 0);
        sink.on_set_req_hp(&mut users, &mobs, 1);
        sink.on_set_req_mp(&mut users, &mobs, 0);
        sink.on_set_req_mp(&mut users, &mobs, 1);
        sink.on_set_circlet_sub_god(1);
        sink.on_do_item_level(1);
        sink.on_delete_mob(1000, 1);
        sink.on_generate_summon(1, 0, &Item::empty(), 1);
        sink.on_remove_party(1000);
        sink.on_clear_area(1, 2, 3, 4);
        assert!(sink.on_put_item(1, &Item::empty(), true));
        let mut h = 0;
        assert_eq!(sink.on_update_item(0, 3, &mut h), 1);
        sink.on_mob_killed(1000, 1, 10, 20);
        sink.on_tm_reject("reason");
        sink.on_db_send_guild_info(&[0u8; 24]);
        sink.on_log("err,test");
        assert!(sink.on_read_mob_template(b"\0", b"npc").is_none());
        let mut it = Item::empty();
        sink.on_set_item_bonus(&mut it, 50, 1, 2);
        assert_eq!(sink.on_create_item(10, 20, &it, 1, 1), 1);
        sink.on_do_recall(1);
        sink.on_clear_area_teleport(1, 2, 3, 4, 5, 6);
        sink.on_write_game_config();
        sink.on_db_send_packet(&[0u8; 16]);
        sink.on_user_log("MobName:hi", "acc", 1);
    }
}
