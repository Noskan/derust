//! Player actions and inbox query helpers on [`ScenarioEnv`] (`Harness.cpp::Player`).

use tmsrv_core::items::inventory::carry_usable;
use tmsrv_core::tables::sec_timer_tables::USER_EMPTY;
use tmsrv_core::tables::{MAX_CARRY, MOB_EMPTY, USER_PLAY};

use crate::harness::{ScenarioEnv, distance};
use crate::packet::{
    OP_CNF_MOB_KILL, OP_MESSAGE_CHAT, OP_MESSAGE_PANEL, OP_QUEST, Packet, encode_action, encode_apply_bonus,
    encode_attack_one, encode_buy, encode_chat, encode_combine_item, encode_open_shop, encode_sell,
    encode_standard_parm, encode_standard_parm2, encode_trading_item, encode_use_item, encode_whisper,
};
use dbsrv_core::protocol::types::Item;

impl ScenarioEnv {
    #[must_use]
    pub fn px(&self, id: usize) -> i32 {
        self.world.mobs[id].target_x
    }

    #[must_use]
    pub fn py(&self, id: usize) -> i32 {
        self.world.mobs[id].target_y
    }

    #[must_use]
    pub fn online(&self, id: usize) -> bool {
        self.world.users[id].mode != USER_EMPTY
    }

    #[must_use]
    pub fn in_play(&self, id: usize) -> bool {
        self.world.users[id].mode == USER_PLAY
    }

    pub fn clear_inbox(&mut self, id: usize) {
        if let Some(inbox) = self.inboxes.get_mut(&id) {
            inbox.packets.clear();
        }
    }

    #[must_use]
    pub fn inbox(&self, id: usize) -> &[Packet] {
        self.inboxes.get(&id).map_or(&[], |i| i.packets.as_slice())
    }

    #[must_use]
    pub fn last_packet<F: Fn(&Packet) -> bool>(&self, id: usize, opcode: i16, filter: F) -> Option<&Packet> {
        self.inbox(id).iter().rev().find(|p| p.opcode() == opcode && filter(p))
    }

    #[must_use]
    pub fn got_packet<F: Fn(&Packet) -> bool>(&self, id: usize, opcode: i16, filter: F) -> bool {
        self.last_packet(id, opcode, filter).is_some()
    }

    #[must_use]
    pub fn all_packets(&self, id: usize, opcode: i16) -> Vec<&Packet> {
        self.inbox(id).iter().filter(|p| p.opcode() == opcode).collect()
    }

    #[must_use]
    pub fn texts(&self, id: usize) -> Vec<String> {
        let mut out = Vec::new();
        for p in self.inbox(id) {
            if p.opcode() == OP_MESSAGE_PANEL || p.opcode() == OP_MESSAGE_CHAT {
                out.push(p.cstr_latin1(12, 96));
            }
        }
        out
    }

    #[must_use]
    pub fn last_text(&self, id: usize) -> String {
        self.texts(id).pop().unwrap_or_else(|| "sem mensagem".to_owned())
    }

    #[must_use]
    pub fn saw_text(&self, id: usize, part: &str) -> bool {
        self.texts(id).iter().any(|t| t.contains(part))
    }

    /// Checks whether any received panel/chat text matches the longest literal chunk of `Language.txt[index]`.
    #[must_use]
    pub fn saw_message(&self, id: usize, index: i32) -> bool {
        let Some(raw) = self.world.lang.get_raw(index) else {
            return false;
        };
        let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
        let bytes = &raw[..end];
        let mut want = String::new();
        let mut piece = String::new();
        let mut i = 0usize;
        while i <= bytes.len() {
            if i < bytes.len() && bytes[i] != b'%' {
                piece.push(char::from(bytes[i]));
                i += 1;
                continue;
            }
            if piece.len() > want.len() {
                want = piece.clone();
            }
            piece.clear();
            if i < bytes.len() {
                i += 1;
                while i < bytes.len() && !bytes[i].is_ascii_alphabetic() && bytes[i] != b'%' {
                    i += 1;
                }
            }
            i += 1;
        }
        !want.is_empty() && self.saw_text(id, &want)
    }

    pub fn send_parm(&mut self, id: usize, opcode: i16, parm: i32) {
        let pkt = encode_standard_parm(opcode, id as i16, self.sink.tick_ms(), parm);
        self.send_raw(id, pkt);
    }

    pub fn send_parm2(&mut self, id: usize, opcode: i16, parm1: i32, parm2: i32) {
        let pkt = encode_standard_parm2(opcode, id as i16, self.sink.tick_ms(), parm1, parm2);
        self.send_raw(id, pkt);
    }

    pub fn walk(&mut self, id: usize, x: i32, y: i32) -> bool {
        for _ in 0..200 {
            if self.px(id) == x && self.py(id) == y {
                break;
            }
            let cx = self.px(id);
            let cy = self.py(id);
            let dx = (x - cx).clamp(-4, 4);
            let dy = (y - cy).clamp(-4, 4);
            self.step(1_000);
            let speed = i32::from(self.world.mobs[id].mob.current_score.attack_run & 0xF);
            let want_x = cx + dx;
            let want_y = cy + dy;
            let pkt = encode_action(
                id as i16,
                self.sink.tick_ms(),
                cx as i16,
                cy as i16,
                want_x as i16,
                want_y as i16,
                speed,
            );
            self.send_raw(id, pkt);
            if self.px(id) != want_x || self.py(id) != want_y {
                return false;
            }
        }
        self.px(id) == x && self.py(id) == y
    }

    pub fn attack(&mut self, id: usize, target: usize, skill: i16, wait: bool) {
        if wait {
            self.step(1_050);
        }
        let pkt = encode_attack_one(
            id as i16,
            self.sink.tick_ms(),
            self.px(id) as u16,
            self.py(id) as u16,
            self.world.mobs[target].target_x as u16,
            self.world.mobs[target].target_y as u16,
            target as u16,
            skill,
        );
        self.send_raw(id, pkt);
    }

    pub fn kill(&mut self, id: usize, target: usize, max_rounds: usize) -> Option<Packet> {
        let check = |env: &Self| -> Option<Packet> {
            env.last_packet(id, OP_CNF_MOB_KILL, |p| usize::from(p.rd_u16(16)) == target)
                .cloned()
        };
        for _ in 0..max_rounds {
            if check(self).is_some() || self.world.mobs[target].mode == MOB_EMPTY {
                break;
            }
            let tx = self.world.mobs[target].target_x;
            let ty = self.world.mobs[target].target_y;
            if distance(self.px(id), self.py(id), tx, ty) > 1 {
                let adj_x = tx + if self.px(id) >= tx { 1 } else { -1 };
                self.walk(id, adj_x, ty);
                continue;
            }
            self.attack(id, target, -1, true);
        }
        self.step(1_000);
        check(self)
    }

    pub fn say(&mut self, id: usize, text: &str) {
        let pkt = encode_chat(id as i16, self.sink.tick_ms(), text);
        self.send_raw(id, pkt);
    }

    pub fn command(&mut self, id: usize, name: &str, arg: &str) {
        let pkt = encode_whisper(id as i16, self.sink.tick_ms(), name, arg);
        self.send_raw(id, pkt);
    }

    pub fn use_item(&mut self, id: usize, slot: i32, dest_type: i32, dest_pos: i32, x: i32, y: i32) {
        let gx = if x != 0 { x } else { self.px(id) } as u16;
        let gy = if y != 0 { y } else { self.py(id) } as u16;
        let pkt = encode_use_item(id as i16, self.sink.tick_ms(), 1, slot, dest_type, dest_pos, gx, gy);
        self.send_raw(id, pkt);
    }

    pub fn move_item(&mut self, id: usize, src_type: u8, src_pos: u8, dst_type: u8, dst_pos: u8) {
        let pkt = encode_trading_item(id as i16, self.sink.tick_ms(), src_type, src_pos, dst_type, dst_pos);
        self.send_raw(id, pkt);
    }

    pub fn click_npc(&mut self, id: usize, npc: usize, parm2: i32) {
        self.send_parm2(id, OP_QUEST, npc as i32, parm2);
    }

    pub fn open_shop(&mut self, id: usize, npc: usize) {
        let pkt = encode_open_shop(id as i16, self.sink.tick_ms(), npc as u16);
        self.send_raw(id, pkt);
    }

    pub fn buy(&mut self, id: usize, npc: usize, shop_slot: i16, carry_pos: i16) {
        let pkt = encode_buy(id as i16, self.sink.tick_ms(), npc as u16, shop_slot, carry_pos);
        self.send_raw(id, pkt);
    }

    pub fn sell(&mut self, id: usize, npc: usize, carry_pos: i16) {
        let pkt = encode_sell(id as i16, self.sink.tick_ms(), npc as u16, 1, carry_pos);
        self.send_raw(id, pkt);
    }

    pub fn apply_bonus(&mut self, id: usize, bonus_type: i16, detail: i16, target_id: u16) {
        let pkt = encode_apply_bonus(id as i16, self.sink.tick_ms(), bonus_type, detail, target_id);
        self.send_raw(id, pkt);
    }

    pub fn combine_item(&mut self, id: usize, opcode: u16, items: &[Item], inven_pos: &[i8; 8]) {
        let pkt = encode_combine_item(id as i16, self.sink.tick_ms(), opcode, items, inven_pos);
        self.send_raw(id, pkt);
    }

    /// Tries concentric rings `0..=8` around `(x, y)` using `DoTeleport` (`Harness.cpp::TryTeleport`).
    pub fn try_teleport(&mut self, id: usize, x: i32, y: i32) -> bool {
        for r in 0i32..=8 {
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx.abs().max(dy.abs()) != r {
                        continue;
                    }
                    self.do_teleport(id, x + dx, y + dy);
                    if distance(self.px(id), self.py(id), x, y) <= r + 2 {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub fn teleport(&mut self, id: usize, x: i32, y: i32) -> Result<(), String> {
        if !self.try_teleport(id, x, y) {
            return Err(format!(
                "slot {id}: teleport to {x},{y} failed (remained at {},{})",
                self.px(id),
                self.py(id)
            ));
        }
        Ok(())
    }

    #[must_use]
    pub fn free_carry(&self, id: usize) -> Option<usize> {
        let carry = &self.world.mobs[id].mob.carry;
        (0..MAX_CARRY - 4).find(|&i| carry_usable(carry, i as i32) && carry[i].index == 0)
    }

    #[must_use]
    pub fn find_carry(&self, id: usize, index: i16) -> Option<usize> {
        self.world.mobs[id].mob.carry.iter().position(|it| it.index == index)
    }
}
