//! Benchmark instrumentation sink for `workload_slice11`.

use dbsrv_core::prng::Fnv1a64;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::systems::sec_timer_state::SecTimerSink;
use crate::systems::world_event_state::{WorldEventSink, WorldEventTime};
use crate::tables::MAX_USER;
use crate::workload_slice10_sink::Slice10BenchSink;

pub(crate) struct Slice11BenchSink {
    pub inner: Slice10BenchSink,
    pub tick_now: u32,
}

impl Slice11BenchSink {
    pub fn new(sock_active: [bool; MAX_USER], tick_now: u32) -> Self {
        Self {
            inner: Slice10BenchSink::new(sock_active, tick_now),
            tick_now,
        }
    }

    pub fn hash(&mut self) -> &mut Fnv1a64 {
        &mut self.inner.hash
    }
}

impl DispatchSink for Slice11BenchSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], flush: bool) -> bool {
        self.inner.set_time(self.tick_now);
        self.inner.send_message(conn, msg, flush)
    }
    fn send_one_message(&mut self, conn: usize, msg: &[u8]) -> bool {
        self.inner.set_time(self.tick_now);
        self.inner.send_one_message(conn, msg)
    }
    fn on_close_user(&mut self, conn: usize) {
        self.inner.on_close_user(conn);
    }
    fn on_do_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.inner.on_do_teleport(mob, x, y);
    }
    fn on_set_req_hp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        self.inner.on_set_req_hp(users, mobs, conn);
    }
    fn on_set_req_mp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        self.inner.on_set_req_mp(users, mobs, conn);
    }
    fn on_set_circlet_sub_god(&mut self, conn: usize) {
        self.inner.on_set_circlet_sub_god(conn);
    }
    fn on_do_item_level(&mut self, conn: usize) {
        self.inner.on_do_item_level(conn);
    }
    fn on_delete_mob(&mut self, mob: usize, reason: i32) {
        self.inner.on_delete_mob(mob, reason);
    }
    fn on_generate_summon(&mut self, conn: usize, summon_id: i32, item: &Item, num: i32) {
        self.inner.on_generate_summon(conn, summon_id, item, num);
    }
}

impl WorldEventSink for Slice11BenchSink {
    fn on_do_great_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.inner.on_do_great_teleport(mob, x, y);
    }
    fn on_generate_mob(&mut self, gen_idx: i32, pos_x: i32, pos_y: i32) {
        self.inner.on_generate_mob(gen_idx, pos_x, pos_y);
    }
    fn on_create_mob(&mut self, name: &[u8], pos_x: i32, pos_y: i32, dir: &[u8], kind: i32) {
        self.inner.on_create_mob(name, pos_x, pos_y, dir, kind);
    }
    fn on_update_world_item(&mut self, gi: &mut [GroundItem], gate: usize, state: i32, out_h: &mut i32) -> i32 {
        self.inner.on_update_world_item(gi, gate, state, out_h)
    }
    fn on_create_ground_item(&mut self, x: i32, y: i32, item: &Item, rotate: i32, create: i32) -> i32 {
        self.inner.on_create_ground_item(x, y, item, rotate, create)
    }
    fn on_db_send_packet(&mut self, pkt: &[u8]) {
        self.inner.set_time(self.tick_now);
        self.inner.on_db_send_packet(pkt);
    }
    fn on_user_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.inner.on_user_log(msg, tag, ip);
    }
    fn on_user_log_bytes(&mut self, msg: &[u8], tag: &str, ip: u32) {
        self.inner.on_user_log_bytes(msg, tag, ip);
    }
    fn on_process_client_message(&mut self, conn: usize, msg: &[u8], is_server: i32) {
        self.inner.on_process_client_message(conn, msg, is_server);
    }
    fn on_write_challanger(&mut self) {
        self.inner.on_write_challanger();
    }
    fn on_write_guild(&mut self) {
        self.inner.on_write_guild();
    }
    fn on_initialize_guild_names(&mut self, guild_names: &mut GuildNameTable) {
        self.inner.on_initialize_guild_names(guild_names);
    }
    fn on_war_tower_guild_process(&mut self, time: WorldEventTime) {
        self.inner.on_war_tower_guild_process(time);
    }
}

impl SecTimerSink for Slice11BenchSink {
    fn on_send_billing2(&mut self, hostlong: i32, auth_len: i32) -> i32 {
        self.hash().write_u8(0xD2);
        self.hash().write_i32(hostlong);
        self.hash().write_i32(auth_len);
        1
    }
    fn on_connect_bill_server(&mut self, addr: &str, port: i32, local_ip: u32, channel: i32) -> i32 {
        self.hash().write_u8(0xD1);
        self.hash().write_bytes(addr.as_bytes());
        self.hash().write_i32(port);
        self.hash().write_i32(local_ip as i32);
        self.hash().write_i32(channel);
        i32::from(port > 0)
    }
    fn on_loop_quit(&mut self, code: i32) {
        self.hash().write_u8(0xD3);
        self.hash().write_i32(code);
    }
    fn on_loop_set_timer(&mut self, timer_id: i32, interval_ms: u32) {
        self.hash().write_u8(0xD4);
        self.hash().write_i32(timer_id);
        self.hash().write_i32(interval_ms as i32);
    }
    fn on_read_macblock(&mut self) {
        self.hash().write_u8(0xCC);
    }
    fn on_char_logout(&mut self, users: &mut [UserSessionView], conn: usize) {
        self.hash().write_u8(0xD5);
        self.hash().write_i32(conn as i32);
        users[conn].mode = 0;
    }
    fn on_save_user(&mut self, conn: usize, export: i32) {
        self.hash().write_u8(0xD6);
        self.hash().write_i32(conn as i32);
        self.hash().write_i32(export);
    }
    fn on_remove_trade(&mut self, users: &mut [UserSessionView], conn: usize) {
        self.hash().write_u8(0xD7);
        self.hash().write_i32(conn as i32);
        users[conn].trade_mode = 0;
    }
    fn on_flush_socket(&mut self, users: &mut [UserSessionView], conn: usize) -> bool {
        self.hash().write_u8(0xA2);
        self.hash().write_i32(conn as i32);
        if conn.is_multiple_of(13) && users[conn].send_pos > 10 {
            return false;
        }
        users[conn].send_pos = 0;
        users[conn].sent_pos = 0;
        true
    }
    fn on_flush_db_socket(&mut self) {
        self.hash().write_u8(0xA2);
        self.hash().write_i32(-1);
    }
    fn on_start_log(&mut self, last_day: &mut i32) {
        self.hash().write_u8(0xD8);
        *last_day = 99;
    }
    fn on_start_chat_log(&mut self, last_day: &mut i32) {
        self.hash().write_u8(0xD9);
        *last_day = 99;
    }
    fn on_start_item_log(&mut self, last_day: &mut i32) {
        self.hash().write_u8(0xDA);
        *last_day = 99;
    }
    fn on_put_item(&mut self, conn: usize, item: &Item, b_stack: bool) -> bool {
        self.hash().write_u8(0xDB);
        self.hash().write_i32(conn as i32);
        self.hash().write_i32(i32::from(item.index));
        self.hash().write_i32(i32::from(b_stack));
        true
    }
    fn on_set_item_bonus(&mut self, item: &mut Item, lv: i32, a: i32, b: i32) {
        self.hash().write_u8(0xDC);
        item.effects[0].effect = 2;
        item.effects[0].value = (10 + lv + a + b) as u8;
    }
    fn on_process_decay_item(&mut self) {
        self.hash().write_u8(0xDD);
    }
    fn on_castle_zakum_sec_timer(&mut self) {
        self.hash().write_u8(0xDE);
    }
    fn on_castle_zakum_min_timer(&mut self) {
        self.hash().write_u8(0xDF);
    }
    fn on_regen_mob(&mut self, conn: usize) {
        self.hash().write_u8(0xE1);
        self.hash().write_i32(conn as i32);
    }
    fn on_process_affect(&mut self, conn: usize) {
        self.hash().write_u8(0xE2);
        self.hash().write_i32(conn as i32);
    }
    fn on_npc_movement_tick(&mut self, initial: i32) {
        self.hash().write_u8(0xE3);
        self.hash().write_i32(initial);
    }
    fn on_mob_combat_tick(&mut self, sec4: i32, sec16: i32) {
        self.hash().write_u8(0xE4);
        self.hash().write_i32(sec4);
        self.hash().write_i32(sec16);
    }
    fn on_save_guild_imposto(&mut self, _mob: &ServerMob, _normalized_name: &[u8]) -> bool {
        true
    }
    fn on_tick_count(&mut self) -> u32 {
        self.tick_now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bench_sink_covers_slice11_callbacks() {
        let mut sa = [false; MAX_USER];
        sa[1] = true;
        let mut sink = Slice11BenchSink::new(sa, 500);
        let mut users = vec![UserSessionView::default(); 4];
        let mobs = vec![ServerMob::default(); 4];
        let mut gi = vec![GroundItem::default(); 4];
        let mut it = Item::new(401, Default::default());
        let mut gn = GuildNameTable::new();
        let pkt = [0u8; 16];

        assert!(!sink.send_one_message(0, &pkt));
        sink.on_close_user(1);
        sink.on_set_req_hp(&mut users, &mobs, 1);
        sink.on_set_req_mp(&mut users, &mobs, 1);
        sink.on_set_circlet_sub_god(1);
        sink.on_do_item_level(1);
        sink.on_generate_summon(1, 0, &it, 1);
        sink.on_do_great_teleport(1, 2100, 2100);
        sink.on_create_mob(b"Npc", 2100, 2100, b"npc", 0);
        let mut h = 0;
        assert_eq!(sink.on_update_world_item(&mut gi, 1, 3, &mut h), 1);
        assert_eq!(sink.on_create_ground_item(2100, 2100, &it, 0, 1), 1);
        sink.on_user_log_bytes(b"log", "-sys", 0);
        sink.on_process_client_message(1, &[0u8; 32], 0);
        sink.on_write_challanger();
        sink.on_write_guild();
        sink.on_initialize_guild_names(&mut gn);
        sink.on_war_tower_guild_process(WorldEventTime {
            mday: 1,
            wday: 3,
            hour: 20,
            min: 0,
        });
        assert_eq!(sink.on_connect_bill_server("127.0.0.1", 0, 1, 104), 0);
        assert_eq!(sink.on_send_billing2(4, 196), 1);
        sink.on_loop_quit(0);
        sink.on_loop_set_timer(0, 200);
        let mut day = 1;
        sink.on_start_log(&mut day);
        sink.on_start_chat_log(&mut day);
        sink.on_start_item_log(&mut day);
        sink.on_set_item_bonus(&mut it, 2, 1, 0);
        assert!(sink.on_put_item(1, &it, true));
        assert!(sink.on_save_guild_imposto(&mobs[0], b"Npc"));
        assert_eq!(sink.on_tick_count(), 500);
        let _ = sink.hash().finish();
    }
}
