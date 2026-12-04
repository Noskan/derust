//! Trait implementations on [`LiveSink`] for dispatch, session, client, timer, attack, trade, and social sinks.

use std::fs;

use dbsrv_core::protocol::types::Item;
use tmsrv_core::dispatch::DispatchSink;
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::systems::client_state::ClientMessageSink;
use tmsrv_core::systems::item_bonus::set_item_bonus;
use tmsrv_core::systems::runtime_state::LogChannel;
use tmsrv_core::systems::sec_timer_state::SecTimerSink;
use tmsrv_core::systems::session_state::SessionSink;
use tmsrv_core::systems::world_event_state::{WorldEventSink, WorldEventTime};
use tmsrv_core::tables::MAX_USER;

use super::{ClientOutMsg, DeferredAction, LiveSink, cstr_slice};

#[inline]
fn clamp_req_hp(users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
    if conn > 0 && conn < users.len() && conn < mobs.len() {
        if users[conn].req_hp < 0 {
            users[conn].req_hp = 0;
        }
        let cur = mobs[conn].mob.current_score.hp.min(mobs[conn].mob.current_score.max_hp);
        if users[conn].req_hp < cur {
            users[conn].req_hp = cur;
        }
    }
}

#[inline]
fn clamp_req_mp(users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
    if conn > 0 && conn < users.len() && conn < mobs.len() {
        if users[conn].req_mp < 0 {
            users[conn].req_mp = 0;
        }
        let cur = mobs[conn].mob.current_score.mp.min(mobs[conn].mob.current_score.max_mp);
        if users[conn].req_mp < cur {
            users[conn].req_mp = cur;
        }
    }
}

impl DispatchSink for LiveSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], flush: bool) -> bool {
        if conn == 0 || conn >= MAX_USER || !self.active_user_socks[conn] || msg.len() < 12 {
            return false;
        }
        self.client_outbox.push(ClientOutMsg {
            conn,
            payload: msg.to_vec(),
            flush,
        });
        true
    }

    fn on_close_user(&mut self, conn: usize) {
        self.actions.push_back(DeferredAction::CloseUser { conn });
    }

    fn on_do_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.actions.push_back(DeferredAction::DoTeleport { mob, x, y });
    }

    fn on_set_req_hp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        clamp_req_hp(users, mobs, conn);
    }

    fn on_set_req_mp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        clamp_req_mp(users, mobs, conn);
    }

    fn on_set_circlet_sub_god(&mut self, conn: usize) {
        self.actions.push_back(DeferredAction::SetCircletSubGod { conn });
    }

    fn on_do_item_level(&mut self, conn: usize) {
        self.actions.push_back(DeferredAction::DoItemLevel { conn });
    }

    fn on_delete_mob(&mut self, mob: usize, reason: i32) {
        self.actions.push_back(DeferredAction::DeleteMob { mob, reason });
    }

    fn on_generate_summon(&mut self, conn: usize, summon_id: i32, item: &Item, num: i32) {
        self.actions.push_back(DeferredAction::GenerateSummon {
            conn,
            summon_id,
            item: Some(*item),
            num,
        });
    }
}

impl WorldEventSink for LiveSink {
    fn on_do_great_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.actions.push_back(DeferredAction::DoGreatTeleport { mob, x, y });
    }

    fn on_generate_mob(&mut self, gen_idx: i32, pos_x: i32, pos_y: i32) {
        self.actions.push_back(DeferredAction::GenerateMob {
            gen_idx,
            x: pos_x,
            y: pos_y,
        });
    }

    fn on_create_mob(&mut self, name: &[u8], pos_x: i32, pos_y: i32, dir: &[u8], kind: i32) {
        self.actions.push_back(DeferredAction::CreateMob {
            name: name.to_vec(),
            x: pos_x,
            y: pos_y,
            dir: dir.to_vec(),
            kind,
        });
    }

    fn on_update_world_item(
        &mut self,
        ground_items: &mut [GroundItem],
        gate: usize,
        state: i32,
        out_height: &mut i32,
    ) -> i32 {
        if gate >= ground_items.len() {
            return 0;
        }
        let cur = ground_items[gate].state;
        let grid_charge = ground_items[gate].grid_charge;
        let rotate = ground_items[gate].rotate;
        let valid_delta = (cur == 1 && (state == 2 || state == 3)) || (state == 1 && (cur == 2 || cur == 3));
        if !valid_delta
            || grid_charge < 0
            || (grid_charge as usize) >= tmsrv_core::tables::MAX_GROUNDMASK
            || !(0..4).contains(&rotate)
        {
            return 0;
        }
        ground_items[gate].state = state;
        ground_items[gate].delay = 0;
        *out_height = ground_items[gate].height;
        self.actions.push_back(DeferredAction::UpdateWorldItem {
            gate,
            prev_state: Some(cur),
            state,
        });
        1
    }

    fn on_create_ground_item(&mut self, x: i32, y: i32, item: &Item, rotate: i32, create: i32) -> i32 {
        self.actions.push_back(DeferredAction::CreateGroundItem {
            x,
            y,
            item: *item,
            rotate,
            create,
        });
        1
    }

    fn on_db_send_packet(&mut self, pkt: &[u8]) {
        self.db_outbox.push(pkt.to_vec());
    }

    fn on_user_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.push_log(LogChannel::General, msg, tag, ip);
    }

    fn on_process_client_message(&mut self, conn: usize, msg: &[u8], is_server: i32) {
        self.actions.push_back(DeferredAction::ProcessClientMessage {
            conn,
            msg: msg.to_vec(),
            is_server,
        });
    }

    fn on_write_challanger(&mut self) {
        self.actions.push_back(DeferredAction::WriteChallenger);
    }

    fn on_write_guild(&mut self) {
        self.actions.push_back(DeferredAction::WriteGuild);
    }

    fn on_initialize_guild_names(&mut self, guild_names: &mut GuildNameTable) {
        let common = self.run_dir.join("../../Common/Guilds.txt");
        if let Ok(raw) = fs::read(common).or_else(|_| fs::read(self.run_dir.join("Guilds.txt"))) {
            guild_names.load_server_guilds_bytes(&raw);
        }
    }

    fn on_war_tower_guild_process(&mut self, time: WorldEventTime) {
        self.actions.push_back(DeferredAction::WarTowerGuildProcess { time });
    }
}

impl SessionSink for LiveSink {
    fn on_crack_log(&mut self, conn: usize, msg: &str) {
        self.actions.push_back(DeferredAction::CrackLog {
            conn,
            msg: msg.to_owned(),
        });
    }

    fn on_send_billing(&mut self, _conn: usize, _account: &[u8], _code: i32, _flag: i32) -> i32 {
        i32::from(self.billing_enabled == 0)
    }

    fn on_put_item(&mut self, conn: usize, item: &Item, b_stack: bool) -> bool {
        self.actions.push_back(DeferredAction::PutItem {
            conn,
            item: *item,
            stack: b_stack,
        });
        true
    }

    fn on_process_imple(&mut self, conn: usize, level: i32, cmd: &str) {
        self.actions.push_back(DeferredAction::ProcessImple {
            conn,
            level,
            cmd: cmd.to_owned(),
        });
    }

    fn on_close_socket(&mut self, conn: usize) {
        self.actions.push_back(DeferredAction::CloseSocket { conn });
    }

    fn on_flush_socket(&mut self, conn: usize) {
        self.actions.push_back(DeferredAction::FlushSocket { conn });
    }
}

impl ClientMessageSink for LiveSink {
    fn on_delegate_opcode(&mut self, opcode: u16, conn: usize, raw: &[u8]) {
        self.actions.push_back(DeferredAction::DelegateOpcode {
            opcode,
            conn,
            raw: raw.to_vec(),
        });
    }
}

impl SecTimerSink for LiveSink {
    fn on_send_billing2(&mut self, _hostlong: i32, _auth_len: i32) -> i32 {
        1
    }

    fn on_connect_bill_server(&mut self, _addr: &str, _port: i32, _local_ip: u32, _channel: i32) -> i32 {
        0
    }

    fn on_loop_quit(&mut self, code: i32) {
        self.quit_requested = Some(code);
        self.actions.push_back(DeferredAction::LoopQuit { code });
    }

    fn on_loop_set_timer(&mut self, _timer_id: i32, _interval_ms: u32) {}

    fn on_read_macblock(&mut self) {
        self.actions.push_back(DeferredAction::ReadMacblock);
    }

    fn on_char_logout(&mut self, _users: &mut [UserSessionView], conn: usize) {
        self.actions.push_back(DeferredAction::CharLogout { conn });
    }

    fn on_save_user(&mut self, conn: usize, export: i32) {
        self.actions.push_back(DeferredAction::SaveUser { conn, export });
    }

    fn on_remove_trade(&mut self, _users: &mut [UserSessionView], conn: usize) {
        self.actions.push_back(DeferredAction::RemoveTrade { conn });
    }

    fn on_flush_socket(&mut self, users: &mut [UserSessionView], conn: usize) -> bool {
        if conn == 0 || conn >= users.len() || !self.active_user_socks[conn] {
            return false;
        }
        users[conn].send_pos = 0;
        self.actions.push_back(DeferredAction::FlushSocket { conn });
        true
    }

    fn on_flush_db_socket(&mut self) {
        self.actions.push_back(DeferredAction::FlushDbSocket);
    }

    fn on_start_log(&mut self, _last_day: &mut i32) {
        self.actions.push_back(DeferredAction::StartLog);
    }

    fn on_start_chat_log(&mut self, _last_day: &mut i32) {
        self.actions.push_back(DeferredAction::StartChatLog);
    }

    fn on_start_item_log(&mut self, _last_day: &mut i32) {
        self.actions.push_back(DeferredAction::StartItemLog);
    }

    fn on_put_item(&mut self, conn: usize, item: &Item, b_stack: bool) -> bool {
        self.actions.push_back(DeferredAction::PutItem {
            conn,
            item: *item,
            stack: b_stack,
        });
        true
    }

    fn on_set_item_bonus(&mut self, item: &mut Item, lv: i32, a: i32, b: i32) {
        set_item_bonus(item, lv, a, b, &self.item_list, &mut self.rng, false);
    }

    fn on_process_decay_item(&mut self) {
        self.actions.push_back(DeferredAction::ProcessDecayItem);
    }

    fn on_castle_zakum_sec_timer(&mut self) {
        self.actions.push_back(DeferredAction::CastleZakumSecTimer);
    }

    fn on_castle_zakum_min_timer(&mut self) {
        self.actions.push_back(DeferredAction::CastleZakumMinTimer);
    }

    fn on_regen_mob(&mut self, conn: usize) {
        self.actions.push_back(DeferredAction::RegenMob { conn });
    }

    fn on_process_affect(&mut self, conn: usize) {
        self.actions.push_back(DeferredAction::ProcessAffect { conn });
    }

    fn on_npc_movement_tick(&mut self, initial: i32) {
        self.actions.push_back(DeferredAction::NpcMovementTick { initial });
    }

    fn on_mob_combat_tick(&mut self, sec4: i32, sec16: i32) {
        self.actions.push_back(DeferredAction::MobCombatTick { sec4, sec16 });
    }

    fn on_save_guild_imposto(&mut self, mob: &ServerMob, normalized_name: &[u8]) -> bool {
        let name = String::from_utf8_lossy(cstr_slice(normalized_name)).into_owned();
        if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
            return false;
        }
        if self.read_only {
            return true;
        }
        let dir = self.run_dir.join("npc");
        let _ = fs::create_dir_all(&dir);
        let mut bytes = [0u8; dbsrv_core::protocol::MOB_SIZE];
        dbsrv_core::protocol::mob_codec::encode_mob(&mob.mob, &mut bytes);
        fs::write(dir.join(name), bytes).is_ok()
    }

    fn on_tick_count(&mut self) -> u32 {
        self.tick_ms()
    }
}
