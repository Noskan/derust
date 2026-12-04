//! Inbound network event and server packet state transitions on [`Bot`].

use dbsrv_core::protocol::types::Item;
use tmsrv_core::tables::client_message_tables::MSG_ACTION3_OPCODE;
use tmsrv_core::tables::spawn_tables::ITEM_PLACE_CARRY;
use tmsrv_core::tables::{ITEM_PLACE_EQUIP, MAX_CARRY, MAX_EQUIP};

use crate::bot::{Act, Bot, BotOptions, FinalSnapshot, GroundItem, LOGIN_TIMEOUT_MS, Phase, STEP_TILES};
use crate::net::NetEvent;
use crate::protocol::{
    ServerPacket, decode_server_packet, encode_account_login, encode_account_secure, encode_character_login,
};
use crate::world::World;

impl Bot {
    /// Handles an inbound [`NetEvent`]. Returns any released partner slot when closing.
    pub fn on_net_event(&mut self, ev: NetEvent, now: i64, world: &World, opt: &BotOptions) -> Option<usize> {
        let ev_conn = match &ev {
            NetEvent::Connected { conn_id, .. }
            | NetEvent::ConnectFailed { conn_id, .. }
            | NetEvent::Packet { conn_id, .. }
            | NetEvent::ProtocolError { conn_id, .. }
            | NetEvent::Closed { conn_id, .. } => *conn_id,
        };
        if self.conn.as_ref().is_none_or(|c| c.conn_id != ev_conn) {
            return None;
        }

        match ev {
            NetEvent::Connected { .. } => {
                let tick = self.server_tick(now);
                self.send_raw(encode_account_login(&self.plan.account, &self.plan.password, tick));
                self.phase = Phase::WaitAccount;
                self.phase_deadline = now + LOGIN_TIMEOUT_MS;
                None
            }
            NetEvent::ConnectFailed { bind_failed, .. } => {
                self.stats.inc(if bind_failed { "bind_fail" } else { "connect_fail" });
                let delay = 5_000 + i64::from(self.rand(5_000));
                self.close(now, delay, true)
            }
            NetEvent::ProtocolError { detail, .. } => {
                self.stats.inc(if detail == "send_overflow" {
                    "send_overflow"
                } else {
                    "protocol_error"
                });
                self.stats
                    .note(format!("{}: erro {detail} na leitura", self.plan.account));
                self.close(now, 5_000, false)
            }
            NetEvent::Closed { .. } => {
                if !self.stopping || self.phase != Phase::WaitLogout {
                    self.stats.inc(if self.phase == Phase::Playing {
                        "server_closed_playing"
                    } else {
                        "server_closed"
                    });
                }
                let delay = 5_000 + i64::from(self.rand(5_000));
                self.close(now, delay, false)
            }
            NetEvent::Packet { payload, .. } => {
                self.stats.inc("packets_recv");
                self.handle_packet(&payload, now, world, opt)
            }
        }
    }

    fn handle_packet(&mut self, raw: &[u8], now: i64, world: &World, opt: &BotOptions) -> Option<usize> {
        let pkt = decode_server_packet(raw);
        if let ServerPacket::MessagePanel(text) = pkt {
            if let Some(name) = world.match_refusal(&text) {
                *self.stats.refusals.entry(name.to_owned()).or_insert(0) += 1;
                let msg = format!(
                    "{}: recusa {} depois de 0x{:X} 0x{:X} 0x{:X}",
                    self.plan.account, name, self.last_sent[0], self.last_sent[1], self.last_sent[2]
                );
                if opt.verbose {
                    eprintln!("{msg}");
                }
                self.stats.note(msg);
            }
            return None;
        }

        match self.phase {
            Phase::WaitAccount => {
                if matches!(pkt, ServerPacket::CnfAccountLogin) {
                    let tick = self.server_tick(now);
                    self.send_raw(encode_account_secure(0, &self.plan.numeric, tick));
                    self.phase = Phase::WaitSecure;
                    self.phase_deadline = now + LOGIN_TIMEOUT_MS;
                }
                None
            }
            Phase::WaitSecure => match pkt {
                ServerPacket::AccountSecureOk => {
                    let tick = self.server_tick(now);
                    self.send_raw(encode_character_login(0, 0, tick));
                    self.phase = Phase::WaitChar;
                    self.phase_deadline = now + LOGIN_TIMEOUT_MS;
                    None
                }
                ServerPacket::AccountSecureFail => {
                    self.stats.inc("numeric_fail");
                    self.close(now, 20_000, false)
                }
                _ => None,
            },
            Phase::WaitChar => {
                if let ServerPacket::CnfCharacterLogin {
                    client_id,
                    pos_x,
                    pos_y,
                    mob,
                    client_tick,
                } = pkt
                {
                    self.id = client_id;
                    self.x = pos_x;
                    self.y = pos_y;
                    self.carry = mob.carry;
                    self.equip = mob.equip;
                    self.coin = mob.coin;
                    self.hp = mob.current_score.hp;
                    self.max_hp = mob.current_score.max_hp.max(1);
                    self.level = i32::from(mob.current_score.level);
                    self.speed = i32::from(mob.current_score.attack_run & 0xF).max(1);
                    self.clock_delta = i64::from(client_tick) + 100 - now;
                    self.clock_synced = true;
                    self.mobs.clear();
                    self.ground.clear();
                    self.route.clear();
                    self.target = 0;
                    self.dead = self.hp <= 0;
                    self.party_leader = 0;
                    self.party_invite = 0;
                    self.trade_from = 0;
                    self.phase = Phase::Playing;
                    self.act = Act::None;
                    self.next_choice = now + 1_000 + i64::from(self.rand(2_000));
                    self.next_move = now + 1_000;
                    self.next_attack = now + 1_000;
                    self.stats.inc("logins");
                }
                None
            }
            Phase::Playing => {
                self.handle_play(pkt, now);
                None
            }
            Phase::WaitLogout => {
                if matches!(pkt, ServerPacket::CnfCharacterLogout) {
                    if self.stopping {
                        self.final_snapshot = Some(FinalSnapshot {
                            carry: self.carry,
                            equip: self.equip,
                            coin: self.coin,
                        });
                        let rel = self.close(now, 0, true);
                        self.phase = Phase::Done;
                        return rel;
                    }
                    self.phase = Phase::SelChar;
                    self.phase_deadline = now + 2_000 + i64::from(self.rand(3_000));
                    self.id = 0;
                    return None;
                }
                self.handle_play(pkt, now);
                None
            }
            _ => None,
        }
    }

    fn handle_play(&mut self, pkt: ServerPacket, now: i64) {
        match pkt {
            ServerPacket::CreateMob {
                mob_id,
                pos_x,
                pos_y,
                name,
                score,
            } => {
                if mob_id == self.id {
                    self.x = pos_x;
                    self.y = pos_y;
                    if let Some(sc) = score {
                        self.hp = sc.hp;
                        self.max_hp = sc.max_hp.max(1);
                    }
                    return;
                }
                let entry = self.mobs.entry(mob_id).or_default();
                entry.x = pos_x;
                entry.y = pos_y;
                entry.name = name;
                if let Some(sc) = score {
                    entry.hp = sc.hp;
                    entry.max_hp = sc.max_hp;
                    entry.level = i32::from(sc.level);
                }
            }
            ServerPacket::RemoveMob { mob_id } => {
                self.mobs.remove(&mob_id);
                if mob_id == self.target {
                    self.target = 0;
                }
            }
            ServerPacket::Action {
                opcode,
                mob_id,
                pos_x,
                pos_y,
                target_x,
                target_y,
                speed,
                effect,
            } => {
                if mob_id == self.id {
                    let (from_x, from_y) = (self.x, self.y);
                    self.x = target_x;
                    self.y = target_y;
                    if effect == 1 {
                        self.route.clear();
                        self.target = 0;
                        let fix = opcode == MSG_ACTION3_OPCODE;
                        self.stats.inc(if fix { "position_fixed" } else { "teleported" });
                        self.stats.note(format!(
                            "{}: {} de {},{} para {},{} ({}; tipo 0x{:X} vel {} de {},{}; enviados 0x{:X} 0x{:X} 0x{:X}; hp {})",
                            self.plan.account,
                            if fix { "posição corrigida" } else { "teleporte" },
                            from_x,
                            from_y,
                            self.x,
                            self.y,
                            self.act.label(),
                            opcode as u16,
                            speed,
                            pos_x,
                            pos_y,
                            self.last_sent[0],
                            self.last_sent[1],
                            self.last_sent[2],
                            self.hp,
                        ));
                    } else if let Some(&(fx, fy)) = self.route.front()
                        && self.dist(fx, fy) > STEP_TILES * 2
                    {
                        self.route.clear();
                    }
                } else if let Some(m) = self.mobs.get_mut(&mob_id) {
                    m.x = target_x;
                    m.y = target_y;
                }
            }
            ServerPacket::CreateItem {
                item_id,
                grid_x,
                grid_y,
                item,
            } => {
                let g = GroundItem {
                    x: grid_x,
                    y: grid_y,
                    item,
                };
                self.ground.insert(item_id, g);
                if self.drop_item != 0 && item.index == self.drop_item && self.dist(g.x, g.y) <= 4 {
                    self.ground_id = item_id;
                    self.ground_item = g;
                    self.drop_item = 0;
                }
            }
            ServerPacket::DecayItem { item_id } => {
                self.ground.remove(&item_id);
            }
            ServerPacket::CnfGetItem {
                dest_type,
                dest_pos,
                item,
            } => {
                if dest_type == ITEM_PLACE_CARRY && (0..MAX_CARRY as i32).contains(&dest_pos) {
                    self.carry[dest_pos as usize] = item;
                }
                self.stats.inc("pickups");
            }
            ServerPacket::CnfDropItem { sour_type, sour_pos } => {
                if sour_type == ITEM_PLACE_CARRY && (0..MAX_CARRY as i32).contains(&sour_pos) {
                    self.carry[sour_pos as usize] = Item::empty();
                }
                self.stats.inc("drops");
            }
            ServerPacket::Sell { my_type, my_pos } => {
                if my_type == ITEM_PLACE_CARRY && (0..MAX_CARRY as i32).contains(&my_pos) {
                    self.carry[my_pos as usize] = Item::empty();
                } else if my_type == ITEM_PLACE_EQUIP && (0..MAX_EQUIP as i32).contains(&my_pos) {
                    self.equip[my_pos as usize] = Item::empty();
                }
                self.stats.inc("sold");
            }
            ServerPacket::SendItem {
                dest_type,
                dest_pos,
                item,
            } => {
                if dest_type == ITEM_PLACE_CARRY && (0..MAX_CARRY as i32).contains(&dest_pos) {
                    self.carry[dest_pos as usize] = item;
                } else if dest_type == ITEM_PLACE_EQUIP && (0..MAX_EQUIP as i32).contains(&dest_pos) {
                    self.equip[dest_pos as usize] = item;
                }
            }
            ServerPacket::UpdateCarry { carry, coin } => {
                self.carry = *carry;
                self.coin = coin;
            }
            ServerPacket::UpdateEtc { coin } => self.coin = coin,
            ServerPacket::UpdateScore { mob_id, score } => {
                if mob_id == self.id {
                    self.hp = score.hp;
                    self.max_hp = score.max_hp.max(1);
                    self.level = i32::from(score.level);
                    if self.hp > 0 && self.dead {
                        self.dead = false;
                    }
                } else if let Some(m) = self.mobs.get_mut(&mob_id) {
                    m.hp = score.hp;
                }
            }
            ServerPacket::SetHpMp { hp } => {
                self.hp = hp;
                if self.hp > 0 && self.dead {
                    self.dead = false;
                }
            }
            ServerPacket::SetHpDam { mob_id, hp } => {
                if mob_id == self.id {
                    self.hp = hp;
                } else if let Some(m) = self.mobs.get_mut(&mob_id) {
                    m.hp = hp;
                }
            }
            ServerPacket::Attack { hits } => {
                for (target, dmg) in hits {
                    if target == self.id {
                        self.hp = (self.hp - dmg).max(0);
                    } else if let Some(m) = self.mobs.get_mut(&target) {
                        m.hp = (m.hp - dmg).max(0);
                    }
                }
            }
            ServerPacket::CnfMobKill { killed_mob, killer } => {
                if killed_mob == self.id {
                    if !self.dead {
                        self.stats.inc("deaths");
                    }
                    self.dead = true;
                    self.hp = 0;
                    self.dead_at = now;
                    self.restart_at = now + 3_000 + i64::from(self.rand(3_000));
                    self.route.clear();
                    self.target = 0;
                } else {
                    if killer == self.id {
                        self.stats.inc("kills");
                    }
                    if killed_mob == self.target {
                        self.target = 0;
                    }
                    self.mobs.remove(&killed_mob);
                }
            }
            ServerPacket::Trade { opponent_id } => self.trade_from = opponent_id,
            ServerPacket::CnfCheck => self.trade_check = true,
            ServerPacket::QuitTrade => {
                self.trade_closed = true;
                self.trade_from = 0;
            }
            ServerPacket::SendReqParty { leader_party_id } => self.party_invite = leader_party_id,
            ServerPacket::CnfAddParty => self.party_leader = 1,
            ServerPacket::RemoveParty => self.party_leader = 0,
            ServerPacket::CombineComplete { parm } => self.combine_result = parm,
            ServerPacket::ShopList => self.shop_open = true,
            ServerPacket::CloseShop => self.shop_open = false,
            ServerPacket::ChatRecv => self.stats.inc("chat_recv"),
            _ => {}
        }
    }
}
