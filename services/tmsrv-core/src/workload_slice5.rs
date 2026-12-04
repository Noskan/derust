//! Deterministic `tmsrv-core` Slice 5 benchmark & C++ parity workload (`SendFunc` & `MountSystem`).

use dbsrv_core::prng::Fnv1a64;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::broadcast::{
    mapa_multicast, send_env_effect, send_env_effect_kingdom, send_env_effect_leader, send_guild_list,
    send_guild_notice, send_message_area, send_notice, send_notice_area, send_notice_chief,
    send_short_signal_parm2_area, send_signal_parm_area, send_summon_chief, send_weather, sync_kingdom_multicast,
    sync_multicast,
};
use crate::dispatch::grid_multicast::{grid_multicast_move, grid_multicast_pos, party_grid_multicast, send_grid_mob};
use crate::dispatch::unicast::{
    send_add_party, send_affect, send_auto_trade, send_cargo_coin, send_carry, send_chat, send_client_message,
    send_client_message_ok, send_client_signal, send_client_signal_parm, send_client_signal_parm2,
    send_client_signal_parm3, send_client_signal_short_parm2, send_create_item, send_create_mob, send_emotion,
    send_equip, send_etc, send_hp_mode, send_item, send_pk_info, send_remove_item, send_remove_mob, send_remove_party,
    send_req_party, send_say, send_score, send_set_hp_mp, send_shop_list, send_war_info,
};
use crate::dispatch::{DispatchSink, DispatchWorld};
use crate::entities::{ServerMob, UserSessionView};
use crate::packets::builders::{build_action, build_create_mob};
use crate::packets::send_packets::{encode_cnf_mob_kill, encode_message_chat, encode_motion, encode_standard_parm};
use crate::packets::{wr_i16, wr_u16};
use crate::systems::mount::{link_mount_hp, mount_process, process_adult_mount};
use crate::tables::{
    MAX_USER, MSG_ACTION_OPCODE, MSG_CNF_MOB_KILL_OPCODE, MSG_CREATE_MOB_OPCODE, MSG_MESSAGE_CHAT_OPCODE,
    MSG_MOTION_OPCODE, MSG_PK_INFO_OPCODE,
};
use crate::workload_slice5_setup::{Slice5Workspace, fmt_prefix_u32, setup_seed_world};

pub use crate::workload_slice5_setup::Slice5GameData;

const FIXED_CURRENT_TIME: u32 = 123_456;
const FIXED_NOW_SECS: i64 = 2_000_000_000;

struct BenchSink {
    hash: Fnv1a64,
    current_time: u32,
    sock_active: [bool; MAX_USER],
}

impl BenchSink {
    fn new(sock_active: [bool; MAX_USER], current_time: u32) -> Self {
        Self {
            hash: Fnv1a64::new(),
            current_time,
            sock_active,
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
        if conn > 0 && conn < MAX_USER && conn < users.len() && conn < mobs.len() {
            users[conn].req_hp = mobs[conn].mob.current_score.hp / 2 + 17;
        }
    }

    fn on_set_req_mp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        if conn > 0 && conn < MAX_USER && conn < users.len() && conn < mobs.len() {
            users[conn].req_mp = mobs[conn].mob.current_score.mp / 2 + 11;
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

fn run_seed(ws: &mut Slice5Workspace, data: &Slice5GameData, seed: u32, use_soa: bool) -> u64 {
    let flags = setup_seed_world(ws, seed, use_soa);
    let slots = ws.player_slots;
    let mut sink = BenchSink::new(ws.sock_active, FIXED_CURRENT_TIME);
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
        pista4_leaders: flags.pista4_leaders,
        summon_max_hp: &data.summon_max_hp,
        npc_gen_resists: &data.npc_gen_resists,
        current_time: FIXED_CURRENT_TIME,
        now_secs: FIXED_NOW_SECS,
        server_index: flags.server_index,
        server_group: 0,
        br_state: flags.br_state,
        rvr_state: flags.rvr_state,
        castle_state: flags.castle_state,
        g_torre_state: flags.g_torre_state,
        current_weather: flags.current_weather,
        newbie_event_server: flags.newbie_event_server,
    };

    // 1. Hot loop: Spatial AOI GridMulticast, move, SendGridMob, PartyGridMulticast.
    for it in 0..20usize {
        let gx = 2096 + (it % 15) as i32;
        let gy = 2096 + ((it / 15) % 10) as i32;
        let skip = if it.is_multiple_of(3) { slots[it % 60] } else { 0 };
        if it.is_multiple_of(5) {
            let (cm, _) = build_create_mob(world.mobs, slots[it % 60], FIXED_CURRENT_TIME, world.br_state);
            let mut raw = cm.encode(MSG_CREATE_MOB_OPCODE);
            grid_multicast_pos(&mut world, &mut sink, gx, gy, &mut raw, skip);
        } else if it.is_multiple_of(7) {
            let mut raw = encode_cnf_mob_kill(
                MSG_CNF_MOB_KILL_OPCODE,
                0,
                FIXED_CURRENT_TIME,
                0,
                (1000 + (it % 20)) as u16,
                slots[it % 60] as u16,
                0,
            );
            grid_multicast_pos(&mut world, &mut sink, gx, gy, &mut raw, skip);
        } else {
            let mut raw = encode_motion(
                MSG_MOTION_OPCODE,
                slots[it % 60] as i16,
                FIXED_CURRENT_TIME,
                (it % 12) as i16,
                0,
                0,
            );
            grid_multicast_pos(&mut world, &mut sink, gx, gy, &mut raw, skip);
        }
    }

    for it in 0..10usize {
        let conn = slots[it % 60];
        let tx = 2095 + ((it * 3) % 20) as i32;
        let ty = 2095 + ((it * 2) % 14) as i32;
        let act = build_action(&world.mobs[conn], conn, tx as i16, ty as i16, FIXED_CURRENT_TIME);
        let raw = act.encode(MSG_ACTION_OPCODE);
        grid_multicast_move(&mut world, &mut sink, conn, tx, ty, Some(&raw));
    }

    for it in 0..10usize {
        send_grid_mob(&mut world, &mut sink, slots[it % 60]);
    }

    let mut chat_txt = [0u8; 32];
    for it in 0..10usize {
        let leader = slots[(it % 12) * 5];
        let skip = slots[(it % 12) * 5 + (it % 4)];
        let clen = fmt_prefix_u32(&mut chat_txt, b"Party ", it as u32, 1);
        let raw = encode_message_chat(
            MSG_MESSAGE_CHAT_OPCODE,
            leader as i16,
            FIXED_CURRENT_TIME,
            &chat_txt[..clen],
        );
        // Match C++ SendFunc.cpp: SendChat leaves Size=sizeof(MSG_MessageChat); wr_i16 already zeroed unused fields.
        let _ = wr_i16;
        let (lx, ly) = (world.mobs[leader].target_x, world.mobs[leader].target_y);
        party_grid_multicast(&world, &mut sink, lx, ly, &raw, skip, leader);
    }

    // 2. Area / Kingdom / Guild / Notice / Weather broadcasts.
    let mut notice_txt = [0u8; 32];
    for it in 0..4usize {
        let nlen = fmt_prefix_u32(&mut notice_txt, b"Notice #", it as u32, 1);
        send_notice(&mut world, &mut sink, &notice_txt[..nlen]);
        send_notice_chief(&mut world, &mut sink, &notice_txt[..nlen]);
        send_notice_area(&mut world, &mut sink, &notice_txt[..nlen], 2096, 2096, 2110, 2106);
        send_guild_notice(&mut world, &mut sink, 10 + (it % 5) as i32, &notice_txt[..nlen]);
    }
    for it in 0..8usize {
        let conn = slots[it % 60];
        let sig = encode_standard_parm(MSG_PK_INFO_OPCODE, conn as i16, FIXED_CURRENT_TIME, it as i32);
        sync_multicast(&world, &mut sink, conn, &sig, (it & 1) as i32);
        sync_kingdom_multicast(
            &world,
            &mut sink,
            conn,
            if it % 2 != 0 { 7 } else { 8 },
            &sig,
            (it & 1) as i32,
        );
        mapa_multicast(&world, &mut sink, 16, 16, &sig, (it & 1) as i32);
        send_message_area(&world, &mut sink, 2098, 2096, 2120, 2108, &sig, (it & 1) as i32);
        send_weather(&world, &mut sink);
        send_env_effect(&mut world, &mut sink, 2096, 2096, 2108, 2108, 12, it as i16);
        send_env_effect_kingdom(&mut world, &mut sink, 2096, 2096, 2108, 2108, 13, it as i16, 7);
        send_env_effect_leader(&mut world, &mut sink, 2096, 2096, 2108, 2108, 14, it as i16);
        send_signal_parm_area(&world, &mut sink, 2096, 2096, 2108, 2108, conn as i16, 0x3A1, it as i32);
        send_short_signal_parm2_area(
            &world,
            &mut sink,
            2096,
            2096,
            2108,
            2108,
            conn as i16,
            0x3A2,
            it as i16,
            (it + 1) as i16,
        );
    }

    // 3. Unicast builders & MountSystem routines.
    let mut hello_txt = [0u8; 32];
    for k in 0..8usize {
        let conn = slots[k];
        let other = slots[(k + 1) % 60];
        let hlen = fmt_prefix_u32(&mut hello_txt, b"Hello_", k as u32, 1);
        let msg = &hello_txt[..hlen];
        send_client_message(&mut world, &mut sink, conn, msg);
        send_client_message_ok(&world, &mut sink, conn, msg, k as i32, (k + 7) as i32);
        send_client_signal(&world, &mut sink, conn, conn as i16, 0x201);
        send_client_signal_parm(&world, &mut sink, conn, conn as i16, 0x202, (k * 3) as i32);
        send_client_signal_parm2(&world, &mut sink, conn, conn as i16, 0x203, k as i32, (k + 1) as i32);
        send_client_signal_parm3(
            &world,
            &mut sink,
            conn,
            conn as i16,
            0x204,
            k as i32,
            (k + 1) as i32,
            (k + 2) as i32,
        );
        send_client_signal_short_parm2(&world, &mut sink, conn, conn as i16, 0x205, k as i16, (k + 2) as i16);
        send_create_mob(&mut world, &mut sink, conn, other, (k & 1) as i32);
        send_create_item(&world, &mut sink, conn, (k % 30) + 1, (k & 1) as i32);
        send_remove_mob(&world, &mut sink, conn, other, ((k % 2) + 1) as i32, (k & 1) as i32);
        send_remove_item(&world, &mut sink, conn, (k % 30) + 1, (k & 1) as i32);
        send_auto_trade(&world, &mut sink, conn, slots[(k / 4) * 4]);
        send_chat(&mut world, &mut sink, conn, msg);
        send_emotion(&mut world, &mut sink, conn, (k % 15) as i16, (k % 5) as i16);
        let equip14 = world.mobs[conn].mob.equip[14];
        send_item(&world, &mut sink, conn, crate::tables::ITEM_PLACE_EQUIP, 14, &equip14);
        send_equip(&mut world, &mut sink, conn, 0);
        send_score(&mut world, &mut sink, conn);
        send_etc(&world, &mut sink, conn);
        send_cargo_coin(&world, &mut sink, conn);
        send_shop_list(&world, &mut sink, conn, 1000 + (k % 20), (k % 3) as i32);
        let clan = i32::from(world.mobs[conn].mob.clan);
        send_war_info(&mut world, &mut sink, conn, clan);
        send_req_party(&world, &mut sink, conn, other, k as i32);
        send_add_party(&world, &mut sink, other, conn, (k % 12) as i32);
        send_remove_party(&world, &mut sink, conn, other);
        send_carry(&world, &mut sink, conn);
        send_set_hp_mp(&mut world, &mut sink, conn);
        send_hp_mode(&world, &mut sink, conn);
        send_say(&mut world, &mut sink, conn, msg);
        send_pk_info(&mut world, &mut sink, conn, other);
        send_affect(&mut world, &mut sink, conn);

        let mount_copy = world.mobs[conn].mob.equip[14];
        mount_process(&mut world, &data.items, &mut sink, conn, Some(&mount_copy));
        process_adult_mount(&mut world, &mut sink, conn, 10 + (k % 15) as i32);
    }
    for off in 0..40usize {
        link_mount_hp(&mut world, &mut sink, 1000 + off);
    }
    send_summon_chief(&world, &mut sink);
    send_guild_list(&mut world, &mut sink, slots[0]);

    sink.hash.finish()
}

/// Runs deterministic Slice 5 workload over `seeds` × `reps`.
#[must_use]
pub fn run_workload_slice5(seeds: u32, reps: usize, data: &Slice5GameData, use_soa: bool) -> (Vec<u64>, u64) {
    let mut ws = Slice5Workspace::new();
    let mut first_digests = Vec::with_capacity(seeds as usize);
    let mut combined = Fnv1a64::OFFSET;
    for r in 0..reps {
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
