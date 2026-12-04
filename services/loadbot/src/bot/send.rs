//! Outbound wire-sending helpers on [`Bot`].

use dbsrv_core::protocol::types::Item;
use tmsrv_core::items::stack::{get_item_amount, set_item_amount};

use crate::bot::{Bot, GroundItem};
use crate::protocol::{
    encode_attack_one, encode_chat, encode_combine, encode_drop_item, encode_get_item, encode_move, encode_trade,
    encode_use_item, encode_whisper,
};

impl Bot {
    pub(crate) fn send_raw(&mut self, mut pkt: Vec<u8>) {
        let Some(conn) = &self.conn else {
            return;
        };
        if pkt.len() < 12 {
            return;
        }
        if self.id != 0 {
            let id_bytes = (self.id as i16).to_le_bytes();
            pkt[6] = id_bytes[0];
            pkt[7] = id_bytes[1];
        }
        let op = u16::from_le_bytes([pkt[4], pkt[5]]);
        self.last_sent.rotate_right(1);
        self.last_sent[0] = op;
        self.stats.inc("packets_sent");
        if !conn.send(pkt) {
            self.stats.inc("send_overflow");
        }
    }

    pub(crate) fn send_move(&mut self, x: i32, y: i32, now: i64) {
        let tick = self.server_tick(now);
        self.send_raw(encode_move(self.id as i16, self.x, self.y, x, y, self.speed, tick));
        self.x = x;
        self.y = y;
        self.stats.inc("moves");
    }

    pub(crate) fn send_attack(&mut self, target: i32, now: i64) {
        let Some(t) = self.mobs.get(&target) else {
            return;
        };
        let (tx, ty) = (t.x, t.y);
        let tick = self.server_tick(now);
        self.send_raw(encode_attack_one(
            self.id as i16,
            self.x,
            self.y,
            tx,
            ty,
            target as u16,
            tick,
        ));
        self.stats.inc("attacks");
    }

    pub(crate) fn send_use_item(&mut self, slot: usize, dest_type: i32, dest_pos: i32, now: i64) {
        let tick = self.server_tick(now);
        self.send_raw(encode_use_item(
            self.id as i16,
            slot as i32,
            dest_type,
            dest_pos,
            self.x,
            self.y,
            tick,
        ));
        let amount = get_item_amount(&self.carry[slot]);
        if amount > 1 {
            set_item_amount(&mut self.carry[slot], amount - 1);
        } else {
            self.carry[slot] = Item::empty();
        }
    }

    pub(crate) fn send_trade(&mut self, opponent: i32, slots: &[usize], money: i32, check: bool, now: i64) {
        let tick = self.server_tick(now);
        self.send_raw(encode_trade(
            self.id as i16,
            opponent as u16,
            &self.carry,
            slots,
            money,
            check,
            tick,
        ));
    }

    pub(crate) fn send_get_item(&mut self, item_id: u16, g: GroundItem, slot: usize, now: i64) {
        let tick = self.server_tick(now);
        self.send_raw(encode_get_item(self.id as i16, item_id, g.x, g.y, slot, tick));
    }

    pub(crate) fn send_drop(&mut self, slot: usize, now: i64) {
        let tick = self.server_tick(now);
        self.drop_slot = Some(slot);
        self.send_raw(encode_drop_item(self.id as i16, slot, self.x, self.y, tick));
    }

    pub(crate) fn send_combine(&mut self, opcode: i16, slots: &[usize], now: i64) {
        let tick = self.server_tick(now);
        self.send_raw(encode_combine(opcode, self.id as i16, &self.carry, slots, tick));
    }

    pub(crate) fn send_chat(&mut self, text: &str, now: i64) {
        let tick = self.server_tick(now);
        self.send_raw(encode_chat(self.id as i16, text, tick));
    }

    pub(crate) fn send_whisper(&mut self, to: &str, text: &str, now: i64) {
        let tick = self.server_tick(now);
        self.send_raw(encode_whisper(self.id as i16, to, text, tick));
    }
}
