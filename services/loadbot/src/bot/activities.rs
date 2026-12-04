//! Solo non-combat B4 activities (`Shop`, `Drop`, `Combine`, `Refine`, `Scroll`, `Chat`).

use dbsrv_core::protocol::types::Item;
use tmsrv_core::items::sanc::get_item_sanc;
use tmsrv_core::tables::{ITEM_PLACE_EQUIP, MAX_USER};

use crate::bot::actions::TickEffect;
use crate::bot::{Bot, BotOptions, BuddyInfo};
use crate::protocol::{
    OP_COMBINE_EHRE, OP_COMBINE_ODIN, encode_buy, encode_delete_item, encode_req_shop_list, encode_sell,
};
use crate::world::World;

impl Bot {
    pub(crate) fn act_shop(&mut self, now: i64, world: &World, opt: &BotOptions) -> TickEffect {
        match self.step {
            0 => {
                let Some((s_idx, s_pos)) = world.shop_selling(world.potion, self.x, self.y) else {
                    self.finish(now);
                    return TickEffect::None;
                };
                self.shop_idx = Some(s_idx);
                self.shop_pos = s_pos;
                let shop = &world.shops[s_idx];
                let tx = shop.x + self.rand(5) - 2;
                let ty = shop.y + 2 + self.rand(2);
                self.go_to(world, tx, ty);
                self.step = 1;
                self.step_at = now;
                TickEffect::None
            }
            1 => {
                if self.walking() {
                    if now - self.step_at > 15 * 60_000 {
                        self.stats.inc("shop_too_far");
                        self.halt();
                        self.finish(now);
                    }
                    return TickEffect::None;
                }
                let Some(s_idx) = self.shop_idx else {
                    self.finish(now);
                    return TickEffect::None;
                };
                let shop = &world.shops[s_idx];
                self.shop_npc = self
                    .mobs
                    .iter()
                    .find_map(|(&id, m)| {
                        (id >= MAX_USER as i32 && m.name == shop.name && self.dist(m.x, m.y) <= 8).then_some(id as u16)
                    })
                    .unwrap_or(0);
                if self.shop_npc == 0 {
                    if self.dist(shop.x, shop.y) > 3 && now - self.step_at < 20 * 60_000 {
                        self.go_to(world, shop.x + 1, shop.y + 1);
                        return TickEffect::None;
                    }
                    self.stats.inc("shop_npc_missing");
                    self.stats.note(format!(
                        "{}: não vi {} (loja em {},{}, eu em {},{})",
                        self.plan.account, shop.name, shop.x, shop.y, self.x, self.y
                    ));
                    self.finish(now);
                    return TickEffect::None;
                }
                self.shop_open = false;
                let tick = self.server_tick(now);
                self.send_raw(encode_req_shop_list(self.id as i16, self.shop_npc, tick));
                self.step = 2;
                self.step_at = now;
                TickEffect::None
            }
            2 => {
                if self.shop_open || now - self.step_at > 3_000 {
                    self.sell_slot = None;
                    self.sold_this_visit = 0;
                    self.buys_left = 1 + self.rand(3);
                    self.step = 3;
                    self.step_at = now - 2_000;
                }
                TickEffect::None
            }
            3 => {
                if let Some(slot) = self.sell_slot {
                    if self.carry[slot].index != 0 && now - self.step_at <= 2_500 {
                        return TickEffect::None;
                    }
                    self.sell_slot = None;
                    if now - self.step_at < 300 {
                        return TickEffect::None;
                    }
                }
                if self.sold_this_visit < 15
                    && let Some(slot) = self.pick_loot(world, true)
                {
                    let tick = self.server_tick(now);
                    self.send_raw(encode_sell(self.id as i16, self.shop_npc, slot, tick));
                    self.stats.inc("sells");
                    self.sell_slot = Some(slot);
                    self.sold_this_visit += 1;
                    self.step_at = now;
                    return TickEffect::None;
                }
                if self.free_carry_count() <= 4
                    && let Some(slot) = self.pick_loot(world, false)
                {
                    let item_index = self.carry[slot].index;
                    let tick = self.server_tick(now);
                    self.send_raw(encode_delete_item(self.id as i16, slot, item_index, tick));
                    self.carry[slot] = Item::empty();
                    self.stats.inc("deleted");
                    self.step_at = now;
                    return TickEffect::None;
                }
                self.step = 4;
                self.step_at = now - 2_000;
                TickEffect::None
            }
            4 => {
                if now - self.step_at < 1_200 {
                    return TickEffect::None;
                }
                self.step_at = now;
                let price = world.item_list.get(i32::from(world.potion)).map_or(0, |e| e.price);
                let slot = self.free_carry();
                if self.buys_left <= 0 || slot.is_none() || self.free_carry_count() <= 4 || self.coin < price * 2 {
                    self.step = 5;
                    return TickEffect::None;
                }
                if let Some(carry_slot) = slot {
                    let tick = self.server_tick(now);
                    self.send_raw(encode_buy(
                        self.id as i16,
                        self.shop_npc,
                        self.shop_pos,
                        carry_slot,
                        tick,
                    ));
                    self.stats.inc("buys");
                    self.buys_left -= 1;
                    if opt.races && self.rand(10) == 0 {
                        self.stats.inc_race("buy_disconnect");
                        let delay = 5_000 + i64::from(self.rand(4_000));
                        if let Some(rel) = self.close(now, delay, true) {
                            return TickEffect::ReleasedPartner(rel);
                        }
                    }
                }
                TickEffect::None
            }
            _ => {
                if self.sold_this_visit == 0
                    && let Some(j) = self.find_carry(world.junk)
                    && self.rand(2) == 0
                {
                    let tick = self.server_tick(now);
                    self.send_raw(encode_sell(self.id as i16, self.shop_npc, j, tick));
                    self.stats.inc("sells");
                }
                self.finish(now);
                TickEffect::None
            }
        }
    }

    pub(crate) fn act_drop(&mut self, now: i64, world: &World) {
        match self.step {
            0 => {
                let Some(slot) = self.find_carry(world.junk) else {
                    self.finish(now);
                    return;
                };
                self.halt();
                self.drop_item = world.junk;
                self.ground_id = 0;
                self.send_drop(slot, now);
                self.step = 1;
                self.step_at = now;
            }
            1 => {
                if self.ground_id != 0 {
                    self.step = 2;
                    self.step_at = now;
                } else if now - self.step_at > 5_000 {
                    self.drop_item = 0;
                    self.stats.inc("drop_unseen");
                    self.finish(now);
                }
            }
            _ => {
                if now - self.step_at < 1_200 {
                    return;
                }
                if let Some(slot) = self.free_carry()
                    && self.ground.contains_key(&self.ground_id)
                {
                    self.send_get_item(self.ground_id, self.ground_item, slot, now);
                }
                self.finish(now);
            }
        }
    }

    pub(crate) fn act_combine(&mut self, now: i64, opt: &BotOptions) {
        if self.step == 0 {
            let mut slots = self.find_carry_all(413);
            let opcode = if slots.len() >= 7 {
                slots.truncate(7);
                OP_COMBINE_ODIN
            } else {
                slots = self.find_carry_all(2441);
                if slots.len() < 3 {
                    self.finish(now);
                    return;
                }
                slots.truncate(3);
                OP_COMBINE_EHRE
            };
            self.halt();
            self.combine_result = -1;
            self.send_combine(opcode, &slots, now);
            self.stats.inc(if opcode == OP_COMBINE_ODIN {
                "combine_odin"
            } else {
                "combine_ehre"
            });
            if opt.races && self.rand(3) == 0 {
                self.send_combine(opcode, &slots, now);
                self.stats.inc_race("double_combine");
            }
            self.step = 1;
            self.step_at = now;
            return;
        }
        if now - self.step_at > 2_000 {
            self.finish(now);
        }
    }

    pub(crate) fn act_refine(&mut self, now: i64) {
        if self.step == 0 {
            let Some(slot) = self.find_carry(412) else {
                self.finish(now);
                return;
            };
            if self.equip[6].index <= 0 || get_item_sanc(&self.equip[6]) >= 6 {
                self.finish(now);
                return;
            }
            self.send_use_item(slot, ITEM_PLACE_EQUIP, 6, now);
            self.stats.inc("refines");
            self.step = 1;
            self.step_at = now;
            return;
        }
        if now - self.step_at > 1_500 {
            self.finish(now);
        }
    }

    pub(crate) fn act_scroll(&mut self, now: i64, world: &World) {
        if self.step == 0 {
            let Some(slot) = self.find_carry(world.return_scroll) else {
                self.finish(now);
                return;
            };
            self.halt();
            self.target = 0;
            self.send_use_item(slot, 0, 0, now);
            self.stats.inc("scrolls");
            self.step = 1;
            self.step_at = now;
            return;
        }
        if now - self.step_at > 2_000 {
            self.finish(now);
        }
    }

    pub(crate) fn act_chat(&mut self, now: i64, buddy: Option<&BuddyInfo>) {
        let roll = self.rand(1_000);
        let text = format!("ola de {} ({roll})", self.plan.name);
        if let Some(b) = buddy
            && b.playing
            && self.rand(2) != 0
        {
            self.send_whisper(&b.name, &text, now);
        } else {
            self.send_chat(&text, now);
        }
        self.stats.inc("chats");
        self.finish(now);
    }
}
