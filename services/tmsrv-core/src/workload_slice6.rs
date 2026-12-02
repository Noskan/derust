//! Deterministic `tmsrv-core` Slice 6 benchmark & C++ parity workload (`AffectSystem` + `MobAISystem`).

use dbsrv_core::prng::Fnv1a64;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::{DispatchSink, DispatchWorld};
use crate::entities::{ServerMob, UserSessionView};
use crate::packets::{MsgAttack, wr_u16};
use crate::systems::affect::{regen_mob, set_affect, set_tick};
use crate::systems::affect_tick::process_affect;
use crate::systems::mob_ai::process_npc_movement_tick;
use crate::systems::mob_combat::process_mob_combat_tick;
use crate::systems::sim_soa::{SimContext, SimTickSink};
use crate::tables::{MAX_MOB, MAX_USER, MSG_ACTION_OPCODE, MSG_ATTACK_OPCODE, MSG_SET_HP_DAM_OPCODE};
use crate::workload_slice6_setup::{Slice6Workspace, setup_seed_world};

pub use crate::workload_slice6_setup::Slice6GameData;

const FIXED_CURRENT_TIME: u32 = 123_456;
const FIXED_NOW_SECS: i64 = 2_000_000_000;

struct BenchSink {
    hash: Fnv1a64,
    current_time: u32,
    sock_active: [bool; MAX_USER],
    user_play: [bool; MAX_USER],
}

impl BenchSink {
    fn new(sock_active: [bool; MAX_USER], user_play: [bool; MAX_USER], current_time: u32) -> Self {
        Self {
            hash: Fnv1a64::new(),
            current_time,
            sock_active,
            user_play,
        }
    }
}

impl DispatchSink for BenchSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], flush: bool) -> bool {
        let len = msg.len();
        let ok = if conn < MAX_USER && self.sock_active[conn] && (12..=600).contains(&len) {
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
            self.hash.write_i32(conn as i32);
            self.hash.write_i32(len as i32);
            self.hash.write_bytes(&buf[..len]);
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

impl SimTickSink for BenchSink {
    fn on_finish_castle_war(&mut self) {
        self.hash.write_u8(0xB8);
    }

    fn on_clear_crown(&mut self, conn: usize) {
        if conn > 0 && conn < MAX_USER && self.user_play[conn] {
            self.hash.write_u8(0xB7);
            self.hash.write_i32(conn as i32);
        }
    }

    fn on_process_client_message(&mut self, conn: usize, msg: &[u8], is_server: bool) {
        self.hash.write_u8(0xB9);
        self.hash.write_i32(conn as i32);
        self.hash.write_i32(i32::from(is_server));
        if msg.len() >= 2 {
            let sz = (u16::from_le_bytes([msg[0], msg[1]]) as usize).min(256).min(msg.len());
            self.hash.write_i32(sz as i32);
            self.hash.write_bytes(&msg[..sz]);
        }
    }

    fn on_set_battle(&mut self, mob: usize, target: usize) {
        self.hash.write_u8(0xBA);
        self.hash.write_i32(mob as i32);
        self.hash.write_i32(target as i32);
    }

    fn on_mob_killed(&mut self, target: usize, attacker: usize, pos_x: i32, pos_y: i32) {
        self.hash.write_u8(0xBB);
        self.hash.write_i32(target as i32);
        self.hash.write_i32(attacker as i32);
        self.hash.write_i32(pos_x);
        self.hash.write_i32(pos_y);
    }

    fn on_mob_attack(&mut self, attacker: usize, msg: &MsgAttack) {
        self.hash.write_u8(0xBC);
        self.hash.write_i32(attacker as i32);
        let raw = msg.encode_area(MSG_ATTACK_OPCODE);
        self.hash.write_bytes(&raw);
    }

    fn on_log(&mut self, msg: &str) {
        self.hash.write_u8(0xC1);
        let bytes = msg.as_bytes();
        self.hash.write_i32(bytes.len() as i32);
        self.hash.write_bytes(bytes);
    }
}

fn run_seed(ws: &mut Slice6Workspace, data: &Slice6GameData, seed: u32, use_soa: bool) -> u64 {
    let mut flags = setup_seed_world(ws, seed, use_soa);
    let _ = MAX_MOB;
    let slots = ws.player_slots;
    let mut gz4_guild = 99i32;
    let mut gz4_clan = 0i32;
    let mut pista6_mob_count = 10i32;
    let mut sink = BenchSink::new(ws.sock_active, ws.user_play, FIXED_CURRENT_TIME);

    let mut world = DispatchWorld {
        mobs: &mut ws.mobs,
        users: &mut ws.users,
        ground_items: &mut ws.ground_items,
        mob_grid: &mut ws.mob_grid,
        item_grid: &mut ws.item_grid,
        heights: &ws.heights,
        soa: if use_soa { Some(&mut ws.soa) } else { None },
        item_list: &data.items,
        lang: &data.lang,
        guild_names: &data.guild_names,
        rejects: &mut ws.rejects,
        guild_zones_tax_charge: &data.guild_zones_tax_charge,
        charged_guild_list: &data.charged_guild_list,
        guild_war: &data.guild_war,
        guild_ally: &data.guild_ally,
        pista4_leaders: [0; 3],
        summon_max_hp: &data.summon_max_hp,
        npc_gen_resists: &data.npc_gen_resists,
        current_time: FIXED_CURRENT_TIME,
        now_secs: FIXED_NOW_SECS,
        server_index: flags.server_index,
        server_group: 0,
        br_state: flags.br_state,
        rvr_state: flags.rvr_state,
        castle_state: 2,
        g_torre_state: 0,
        current_weather: flags.current_weather,
        newbie_event_server: 0,
    };
    let mut ctx = SimContext {
        world: &mut world,
        spells: &data.spells,
        attr: &data.attr,
        npc_gen: &data.npc_gen,
        valid_guild: crate::tables::MAX_GUILDZONE as i32,
        guild_zone4_charge_guild: &mut gz4_guild,
        guild_zone4_charge_clan: &mut gz4_clan,
        pista6_mob_count: &mut pista6_mob_count,
        mob_pos_soa: if use_soa { Some(&mut ws.mob_pos_soa) } else { None },
        sim_soa: if use_soa { Some(&mut ws.sim_soa) } else { None },
        rng: &mut flags.rng,
    };

    for sec in 0..16usize {
        for (k, &conn) in slots.iter().enumerate() {
            regen_mob(&mut ctx, &mut sink, conn);
            if (k + sec).is_multiple_of(4) {
                let skill = ((k + sec) % 90) as i32;
                set_affect(&mut ctx, conn, skill, 80, 100 + k as i32);
                set_tick(&mut ctx, conn, skill, 80, 100 + k as i32);
            }
            process_affect(&mut ctx, &mut sink, conn);
        }
        process_npc_movement_tick(&mut ctx, &mut sink, (sec % 6) + MAX_USER);
        process_mob_combat_tick(&mut ctx, &mut sink, sec % 4, sec % 16);
    }

    sink.hash.write_i32(gz4_guild);
    sink.hash.write_i32(gz4_clan);
    sink.hash.write_i32(pista6_mob_count);
    for &conn in &slots {
        let m = &ws.mobs[conn];
        let u = &ws.users[conn];
        sink.hash.write_i32(m.mob.current_score.hp);
        sink.hash.write_i32(m.mob.current_score.mp);
        sink.hash.write_i32(u.req_hp);
        sink.hash.write_i32(u.req_mp);
        sink.hash.write_i32(u.castle_status);
        sink.hash.write_i32(u.unk_2736);
        let mount_val = i16::from_le_bytes([m.mob.equip[14].effects[0].effect, m.mob.equip[14].effects[0].value]);
        sink.hash.write_i32(i32::from(mount_val));
        sink.hash.write_i32(i32::from(m.mob.equip[14].effects[2].effect));
    }
    for off in 0..180 {
        let m = &ws.mobs[1000 + off * 10];
        sink.hash.write_i32(m.mode);
        sink.hash.write_i32(m.mob.current_score.hp);
        sink.hash.write_i32(m.target_x);
        sink.hash.write_i32(m.target_y);
        sink.hash.write_i32(i32::from(m.current_target));
    }
    sink.hash.finish()
}

/// Runs deterministic `AffectSystem` + `MobAISystem` Slice 6 workload across `seeds * reps`.
#[must_use]
pub fn run_workload_slice6(seeds: u32, reps: usize, data: &Slice6GameData, use_soa: bool) -> (Vec<u64>, u64) {
    let mut ws = Slice6Workspace::new();
    let mut first_digests = Vec::with_capacity(seeds as usize);
    let mut combined = Fnv1a64::OFFSET;
    let total_reps = reps.max(1);
    for r in 0..total_reps {
        combined = Fnv1a64::OFFSET;
        for s in 0..seeds {
            let d = run_seed(&mut ws, data, s, use_soa);
            combined ^= d;
            combined = combined.wrapping_mul(Fnv1a64::PRIME);
            if r == 0 {
                first_digests.push(d);
            }
        }
    }
    (first_digests, combined)
}
