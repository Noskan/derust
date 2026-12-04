//! Single-bot scheduler tick, activity selection, and `Hunt` behavior.

use tmsrv_core::items::sanc::get_item_sanc;
use tmsrv_core::tables::MAX_USER;

use crate::bot::{ATTACK_GAP_MS, Act, Bot, BotOptions, BuddyInfo, JointKind, LOGIN_TIMEOUT_MS, MOVE_GAP_MS, Phase};
use crate::protocol::{OP_LOGOUT, OP_RESTART, encode_character_login, encode_signal};
use crate::world::World;

/// Outcome emitted by [`Bot::tick_solo`] when the fleet coordinator needs to perform a fleet-wide
/// side effect (start a connection, pair with a buddy, or release a buddy).
#[derive(Debug, Clone, Copy)]
pub enum TickEffect {
    None,
    WantConnect,
    StartJoint { follower_slot: usize, kind: JointKind },
    ReleasedPartner(usize),
}

impl Bot {
    /// Advances non-joint phases and solo gameplay by one scheduler tick.
    pub fn tick_solo(&mut self, now: i64, world: &World, opt: &BotOptions, buddy: Option<&BuddyInfo>) -> TickEffect {
        match self.phase {
            Phase::Offline => {
                if !self.stopping && self.reconnect_at > 0 && now >= self.reconnect_at {
                    return TickEffect::WantConnect;
                }
                TickEffect::None
            }
            Phase::Connecting | Phase::WaitAccount | Phase::WaitSecure | Phase::WaitChar | Phase::WaitLogout => {
                if now > self.phase_deadline {
                    let label = match self.phase {
                        Phase::Connecting => "timeout_connect",
                        Phase::WaitAccount => "timeout_account",
                        Phase::WaitSecure => "timeout_numeric",
                        Phase::WaitChar => "timeout_char",
                        Phase::WaitLogout => "timeout_logout",
                        _ => "timeout",
                    };
                    self.stats.inc(label);
                    self.stats.note(format!("{}: {label}", self.plan.account));
                    let delay = 5_000 + i64::from(self.rand(5_000));
                    if let Some(rel) = self.close(now, delay, true) {
                        return TickEffect::ReleasedPartner(rel);
                    }
                }
                TickEffect::None
            }
            Phase::SelChar => {
                if now >= self.phase_deadline {
                    let tick = self.server_tick(now);
                    self.send_raw(encode_character_login(0, 0, tick));
                    self.phase = Phase::WaitChar;
                    self.phase_deadline = now + LOGIN_TIMEOUT_MS;
                }
                TickEffect::None
            }
            Phase::Playing => self.play_solo(now, world, opt, buddy),
            Phase::Done => TickEffect::None,
        }
    }

    fn play_solo(&mut self, now: i64, world: &World, opt: &BotOptions, buddy: Option<&BuddyInfo>) -> TickEffect {
        if self.dead {
            if now >= self.restart_at {
                let tick = self.server_tick(now);
                self.send_raw(encode_signal(OP_RESTART, self.id as i16, tick));
                self.stats.inc("restarts");
                self.restart_at = now + 10_000;
            }
            return TickEffect::None;
        }

        if let Some((nx, ny)) = self.route.front().copied()
            && now >= self.next_move
        {
            self.route.pop_front();
            self.send_move(nx, ny, now);
            self.next_move = now + MOVE_GAP_MS + i64::from(self.rand(250));
        }

        if self.act != Act::Led
            && self.act != Act::Joint
            && i64::from(self.hp) * 100 < i64::from(self.max_hp) * 45
            && now >= self.next_potion
            && let Some(slot) = self.find_carry(world.potion)
        {
            self.send_use_item(slot, 0, 0, now);
            self.stats.inc("potions");
            self.next_potion = now + 1_500 + i64::from(self.rand(500));
        }

        match self.act {
            Act::None => self.choose_activity(now, world, opt, buddy),
            Act::Hunt => {
                self.act_hunt(now, world);
                TickEffect::None
            }
            Act::Shop => self.act_shop(now, world, opt),
            Act::Drop => {
                self.act_drop(now, world);
                TickEffect::None
            }
            Act::Combine => {
                self.act_combine(now, opt);
                TickEffect::None
            }
            Act::Refine => {
                self.act_refine(now);
                TickEffect::None
            }
            Act::Scroll => {
                self.act_scroll(now, world);
                TickEffect::None
            }
            Act::Chat => {
                self.act_chat(now, buddy);
                TickEffect::None
            }
            Act::Joint | Act::Led => TickEffect::None,
        }
    }

    fn choose_activity(&mut self, now: i64, world: &World, opt: &BotOptions, buddy: Option<&BuddyInfo>) -> TickEffect {
        if now < self.next_choice || self.stopping {
            return TickEffect::None;
        }
        self.step = 0;
        self.step_at = now;

        if (self.count_carry(world.potion) < 10 && self.free_carry().is_some() && self.coin > 2_000)
            || self.free_carry_count() <= 4
        {
            self.act = Act::Shop;
            return TickEffect::None;
        }

        if self.plan.index.is_multiple_of(2)
            && let Some(b) = buddy
            && b.playing
            && !b.dead
            && !b.stopping
            && !b.is_led
            && b.free_carry > 4
            && self.rand(100) < 18
        {
            let r = self.rand(100);
            let kind = if !opt.races || r < 45 {
                if self.rand(2) != 0 {
                    JointKind::Trade
                } else {
                    JointKind::Party
                }
            } else if r < 65 {
                JointKind::PickupRace
            } else if r < 85 {
                JointKind::TradeConfirmCancel
            } else {
                JointKind::TradeDisconnect
            };
            return TickEffect::StartJoint {
                follower_slot: b.slot,
                kind,
            };
        }

        let sanc = if self.equip[6].index > 0 {
            get_item_sanc(&self.equip[6])
        } else {
            99
        };
        let choices = [
            (Act::Hunt, if self.plan.daredevil { 75 } else { 55 }),
            (Act::Shop, 5),
            (Act::Drop, if self.find_carry(world.junk).is_some() { 6 } else { 0 }),
            (
                Act::Combine,
                if self.count_carry(413) >= 7 || self.count_carry(2441) >= 3 {
                    4
                } else {
                    0
                },
            ),
            (
                Act::Refine,
                if self.find_carry(412).is_some() && sanc < 6 {
                    4
                } else {
                    0
                },
            ),
            (
                Act::Scroll,
                if self.find_carry(world.return_scroll).is_some() {
                    2
                } else {
                    0
                },
            ),
            (Act::Chat, 6),
            (Act::None, 4),
        ];
        let total: i32 = choices.iter().map(|&(_, w)| w).sum();
        let mut r = self.rand(total);
        let mut pick = Act::Hunt;
        for (act, w) in choices {
            if r < w {
                pick = act;
                break;
            }
            r -= w;
        }

        if pick == Act::None {
            if self.rand(3) != 0 {
                self.halt();
                let tick = self.server_tick(now);
                self.send_raw(encode_signal(OP_LOGOUT, self.id as i16, tick));
                self.phase = Phase::WaitLogout;
                self.phase_deadline = now + 20_000;
                self.stats.inc("relogs");
                return TickEffect::None;
            }
            self.stats.inc("reconnects");
            let delay = 3_000 + i64::from(self.rand(4_000));
            if let Some(rel) = self.close(now, delay, true) {
                return TickEffect::ReleasedPartner(rel);
            }
            return TickEffect::None;
        }

        self.act = pick;
        if pick == Act::Hunt {
            self.act_until = now + 60_000 + i64::from(self.rand(120_000));
        }
        TickEffect::None
    }

    fn act_hunt(&mut self, now: i64, world: &World) {
        let Some(spot_idx) = self.plan.spot else {
            self.finish(now);
            return;
        };
        if now >= self.act_until {
            self.finish(now);
            return;
        }
        if self.free_carry_count() <= 4 {
            self.halt();
            self.finish(now);
            return;
        }
        let spot = &world.spots[spot_idx];
        if self.target == 0 && self.dist(spot.x, spot.y) > 25 {
            self.act_until = self.act_until.max(now + 60_000);
            if !self.walking() {
                let tx = spot.x + self.rand(9) - 4;
                let ty = spot.y + self.rand(9) - 4;
                self.go_to(world, tx, ty);
                if !self.walking() {
                    self.stats.inc("no_route");
                    self.finish(now);
                }
            }
            return;
        }

        if self.target != 0 && (!self.mobs.contains_key(&self.target) || now - self.target_since > 45_000) {
            self.ignore.insert(self.target, now + 60_000);
            self.target = 0;
            self.halt();
        }
        if self.target == 0 {
            let mut best = 0i32;
            let mut best_dist = i32::MAX;
            for (&mob_id, m) in &self.mobs {
                if mob_id < MAX_USER as i32 || m.hp <= 0 || !world.huntable(&m.name) {
                    continue;
                }
                if self.ignore.get(&mob_id).is_some_and(|&until| until > now) {
                    continue;
                }
                let d = self.dist(m.x, m.y);
                if d <= 14 && d < best_dist {
                    best = mob_id;
                    best_dist = d;
                }
            }
            if best == 0 {
                if !self.walking() && self.rand(40) == 0 {
                    let tx = spot.x + self.rand(21) - 10;
                    let ty = spot.y + self.rand(21) - 10;
                    self.go_to(world, tx, ty);
                }
                return;
            }
            self.target = best;
            self.target_since = now;
            self.halt();
        }

        let Some(t) = self.mobs.get(&self.target).cloned() else {
            self.target = 0;
            return;
        };
        if self.dist(t.x, t.y) > 1 {
            if !self.walking() {
                let dx = (self.x - t.x).signum();
                let dy = (self.y - t.y).signum();
                let gx = t.x + if dx != 0 || dy != 0 { dx } else { 1 };
                self.go_to(world, gx, t.y + dy);
            }
            return;
        }
        self.halt();
        if now >= self.next_attack && now >= self.next_move - MOVE_GAP_MS + 300 {
            self.send_attack(self.target, now);
            self.next_attack = now + ATTACK_GAP_MS + i64::from(self.rand(300));
        }
    }
}
