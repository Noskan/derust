//! Benchmark instrumentation sink for `workload_slice7` (hashes outgoing packets & boundary calls).

use std::collections::HashMap;
use std::path::Path;
use std::{fs, io};

use dbsrv_core::prng::Fnv1a64;
use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::npc_gen::parse_npc_gener_bytes;
use crate::loaders::{next_ws_token, read_mob_file, trim_c_eol};
use crate::packets::wr_u16;
use crate::systems::spawn_soa::{NpcGenRuntime, SpawnSink};
use crate::tables::spawn_tables::GTORRE;
use crate::tables::{MAX_NPCGENERATOR, MAX_USER, MSG_ACTION_OPCODE, MSG_SET_HP_DAM_OPCODE, NAME_LENGTH};
use crate::workload_slice7_setup::set_cstr;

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
        } else if (op == MSG_ACTION_OPCODE as u16 || op == 0x366 || op == 0x368)
            && len == 52
            && let Some(nul) = buf[24..48].iter().position(|&b| b == 0)
        {
            buf[24 + nul..48].fill(0);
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
        self.hash.write_u8(0xA3);
        self.hash_packet(-1, pkt);
    }

    fn on_log(&mut self, msg: &str) {
        if msg.starts_with("err,") || msg.starts_with("etc,") {
            self.hash.write_u8(0xC1);
            self.hash.write_i32(msg.len() as i32);
            self.hash.write_bytes(msg.as_bytes());
        }
    }

    fn on_read_mob_template(&mut self, mob_name: &[u8], _dir: &[u8]) -> Option<Mob> {
        let end = mob_name.iter().position(|&b| b == 0).unwrap_or(mob_name.len());
        let name_str = std::str::from_utf8(&mob_name[..end]).ok()?;
        read_mob_file(self.npc_dir, name_str, None)
    }
}

fn load_cached_mob(npc_dir: &Path, cache: &mut HashMap<Vec<u8>, Mob>, name: &[u8]) -> Option<Mob> {
    let trimmed = &name[..name.iter().position(|&b| b == 0).unwrap_or(name.len())];
    if trimmed.is_empty() {
        return None;
    }
    if let Some(m) = cache.get(trimmed) {
        return Some(m.clone());
    }
    let m = read_mob_file(npc_dir, std::str::from_utf8(trimmed).ok()?, None)?;
    cache.insert(trimmed.to_vec(), m.clone());
    Some(m)
}

pub(crate) fn load_base_npcgen(run_dir: &Path, npc_dir: &Path) -> io::Result<Vec<NpcGenRuntime>> {
    let raw = fs::read(run_dir.join("NPCGener.txt"))?;
    let mut raw_entries = parse_npc_gener_bytes(&raw, false);
    raw_entries.truncate(MAX_NPCGENERATOR);
    let mut names = vec![([0u8; NAME_LENGTH], [0u8; NAME_LENGTH]); raw_entries.len()];
    let mut cur: isize = -1;
    for line in raw.split(|&b| b == b'\n') {
        let t = trim_c_eol(line);
        if t.is_empty() || t[0] == b'/' {
            continue;
        }
        if t[0] == b'#' {
            cur += 1;
            if cur as usize >= names.len() {
                break;
            }
            continue;
        }
        if cur >= 0 {
            let (k, rest) = next_ws_token(t);
            let (v, _) = next_ws_token(rest);
            let idx = cur as usize;
            if k == b"Leader:" && v != b"0" {
                set_cstr(&mut names[idx].0, v);
            } else if k == b"Follower:" && v != b"0" {
                set_cstr(&mut names[idx].1, v);
            }
        }
    }

    let mut cache = HashMap::new();
    let mut out: Vec<NpcGenRuntime> = raw_entries
        .into_iter()
        .enumerate()
        .map(|(i, mut g)| {
            g.mode = 0;
            let leader = load_cached_mob(npc_dir, &mut cache, &names[i].0).map_or_else(Mob::default, |m| {
                g.mode = 1;
                m
            });
            let follower = load_cached_mob(npc_dir, &mut cache, &names[i].1).map_or_else(Mob::default, |m| {
                g.mode = 1;
                m
            });
            NpcGenRuntime {
                entry: g,
                leader,
                follower,
            }
        })
        .collect();

    if out.len() > 1606 {
        for (g, rt) in out.iter_mut().enumerate().take(16) {
            set_cstr(&mut rt.entry.fight_action[0], format!("Fight {g}").as_bytes());
        }
        (out[0].entry.min_group, out[0].entry.max_group, out[0].entry.max_num_mob) = (2, 4, 40);
        (out[1].entry.min_group, out[1].entry.max_group, out[1].entry.max_num_mob) = (1, 3, 40);
        (
            out[10].entry.min_group,
            out[10].entry.max_group,
            out[10].entry.max_num_mob,
        ) = (1, 2, 40);
        out[10].entry.segment_list_x[0] = 2240;
        out[10].entry.segment_list_y[0] = 2060;
        out[10].leader.base_score.merchant = 6;
        out[10].leader.base_score.level = 2;
        out[10].leader.current_score.level = 2;
        out[11].entry.minute_generate = 500;
        out[11].entry.segment_list_x[0] = 8;
        out[11].entry.segment_list_y[0] = 1;
        out[GTORRE].entry.min_group = 0;
        out[GTORRE].entry.max_group = 0;
        out[GTORRE].entry.max_num_mob = 16;
        out[GTORRE].entry.segment_list_x[0] = 2490;
        out[GTORRE].entry.segment_list_y[0] = 1885;
        out[GTORRE].entry.segment_range[0] = 2;

        let default_leader = out[0].leader.clone();
        for (q, slot) in out.iter_mut().enumerate().take(1607).skip(1560) {
            (slot.entry.max_num_mob, slot.entry.min_group, slot.entry.max_group) = (12, 0, 0);
            if slot.leader.mob_name[0] == 0 {
                slot.leader = default_leader.clone();
            }
            if !(2180..=2296).contains(&slot.entry.segment_list_x[0]) {
                slot.entry.segment_list_x[0] = 2200 + (q as i32 % 70);
            }
            if !(1160..=1269).contains(&slot.entry.segment_list_y[0]) {
                slot.entry.segment_list_y[0] = 1180 + (q as i32 % 60);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dispatch::DispatchSink;

    #[test]
    fn bench_sink_covers_dispatch_and_spawn_stubs() {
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
        let mut hp_dam = [0u8; 20];
        hp_dam[4..6].copy_from_slice(&(MSG_SET_HP_DAM_OPCODE as u16).to_le_bytes());
        assert!(sink.send_message(1, &hp_dam, true));
        assert!(!sink.send_message(999, &hp_dam, false));
        let mut act = [0u8; 52];
        act[4..6].copy_from_slice(&0x0366u16.to_le_bytes());
        assert!(sink.send_one_message(1, &act));
        sink.on_close_user(1);
        sink.on_set_req_hp(&mut users, &mobs, 0);
        sink.on_set_req_hp(&mut users, &mobs, 1);
        sink.on_set_req_mp(&mut users, &mobs, 0);
        sink.on_set_req_mp(&mut users, &mobs, 1);
        sink.on_set_circlet_sub_god(1);
        sink.on_do_item_level(1);
        sink.on_delete_mob(1000, 1);
        sink.on_generate_summon(1, 0, &Item::empty(), 1);
        let mut h = 0;
        assert_eq!(sink.on_update_item(0, 3, &mut h), 1);
        sink.on_mob_killed(1000, 1, 10, 20);
        sink.on_db_send_guild_info(&[0u8; 24]);
        assert!(load_cached_mob(Path::new("."), &mut HashMap::new(), b"").is_none());
    }
}
