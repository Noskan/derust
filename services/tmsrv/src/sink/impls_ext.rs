//! Remaining `LiveSink` trait implementations (combine, item handlers, spawn, quest, imple, mob killed, sim tick).

use std::fs;
use std::io::Write as _;

use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::Item;
use tmsrv_core::loaders::config::GameConfig;
use tmsrv_core::loaders::read_mob_file;
use tmsrv_core::systems::combine_state::CombineHandlerSink;
use tmsrv_core::systems::imple_state::ImpleSink;
use tmsrv_core::systems::item_handlers_state::ItemHandlerSink;
use tmsrv_core::systems::item_spawn_soa::ItemSpawnSink;
use tmsrv_core::systems::quest_ext_state::QuestExtSink;
use tmsrv_core::systems::runtime_state::LogChannel;
use tmsrv_core::systems::spawn_soa::SpawnSink;
use tmsrv_core::systems::use_item_state::UseItemSink;
use tmsrv_core::systems::world_quest_state::WorldQuestSink;
use tmsrv_core::tables::MAX_ADMIN;

use super::{DeferredAction, LiveSink, cstr_slice};

fn clean_safe_rel_name(raw: &[u8]) -> Option<String> {
    let s = String::from_utf8_lossy(cstr_slice(raw)).into_owned();
    if s.is_empty() || s.contains('/') || s.contains('\\') || s.contains("..") {
        return None;
    }
    Some(s)
}

impl CombineHandlerSink for LiveSink {
    fn on_item_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.push_log(LogChannel::Item, msg, tag, ip);
    }
}

impl ItemHandlerSink for LiveSink {
    fn on_item_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.push_log(LogChannel::Item, msg, tag, ip);
    }

    fn on_tm_reject(&mut self, reason: &str) {
        self.actions.push_back(DeferredAction::TmReject {
            motivo: reason.to_owned(),
        });
    }

    fn on_open_castle_gate(&mut self, _conn: usize, _gate_id: usize, _raw: &[u8]) -> bool {
        // Castle gate unlocking is checked before falling through to `exec_msg_update_item`.
        false
    }

    fn on_item_delete_mob(&mut self, mob: usize, reason: i32) {
        self.actions.push_back(DeferredAction::DeleteMob { mob, reason });
    }
}

impl ItemSpawnSink for LiveSink {
    fn on_save_user(&mut self, conn: usize, export: i32) {
        self.actions.push_back(DeferredAction::SaveUser { conn, export });
    }

    fn on_db_send_packet(&mut self, pkt: &[u8]) {
        self.db_outbox.push(pkt.to_vec());
    }

    fn on_user_log(&mut self, msg: &str, user_tag: &str, ip: u32) {
        self.push_log(LogChannel::General, msg, user_tag, ip);
    }
}

impl UseItemSink for LiveSink {
    fn on_item_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.push_log(LogChannel::Item, msg, tag, ip);
    }

    fn on_add_crack_error(&mut self, conn: usize, val: i32, err_type: i32) {
        self.actions.push_back(DeferredAction::AddCrackError {
            conn,
            val,
            kind: err_type,
        });
    }

    fn on_remove_trade(&mut self, conn: usize) {
        self.actions.push_back(DeferredAction::RemoveTrade { conn });
    }

    fn on_rebuild_generator(&mut self) {
        self.actions.push_back(DeferredAction::RebuildGenerator);
    }

    fn on_use_item_quests_dungeons(&mut self, _conn: usize, _vol: i32, _amount: i32) -> bool {
        false
    }

    fn on_use_item_gems_mithril(&mut self, _conn: usize, _vol: i32, _amount: i32) -> bool {
        false
    }

    fn on_use_item_extractions_specials(&mut self, _conn: usize, _vol: i32, _amount: i32) -> bool {
        false
    }
}

impl WorldQuestSink for LiveSink {
    fn on_remove_trade(&mut self, conn: usize) {
        self.actions.push_back(DeferredAction::RemoveTrade { conn });
    }

    fn on_quest_kingdom(
        &mut self,
        _conn: usize,
        _npc_index: usize,
        _confirm: i32,
        _npc_mode: i32,
        _npc_merc: i32,
        _npc_grade: i32,
    ) -> bool {
        false
    }

    fn on_quest_special(
        &mut self,
        _conn: usize,
        _npc_index: usize,
        _confirm: i32,
        _npc_mode: i32,
        _npc_merc: i32,
        _npc_grade: i32,
    ) -> bool {
        false
    }
}

impl QuestExtSink for LiveSink {
    fn on_char_logout(&mut self, conn: usize) {
        self.actions.push_back(DeferredAction::CharLogout { conn });
    }
}

impl ImpleSink for LiveSink {
    fn on_char_log_out(&mut self, conn: usize) {
        self.actions.push_back(DeferredAction::CharLogout { conn });
    }

    fn on_build_list(&mut self) {}

    fn on_reload_files(&mut self) {
        self.actions.push_back(DeferredAction::ReloadFiles);
    }

    fn on_save_npc_mob(&mut self, filename: &[u8], mob: &Mob) -> bool {
        let Some(name) = clean_safe_rel_name(filename) else {
            return false;
        };
        if self.read_only {
            self.npc_template_cache.insert(name, mob.clone());
            return true;
        }
        let dir = self.run_dir.join("npc");
        let _ = fs::create_dir_all(&dir);
        let mut bytes = [0u8; dbsrv_core::protocol::MOB_SIZE];
        dbsrv_core::protocol::mob_codec::encode_mob(mob, &mut bytes);
        if fs::write(dir.join(&name), bytes).is_ok() {
            self.npc_template_cache.insert(name, mob.clone());
            true
        } else {
            false
        }
    }

    fn on_read_npc_mob(&mut self, filename: &[u8]) -> Option<Mob> {
        let name = clean_safe_rel_name(filename)?;
        if let Some(m) = self.npc_template_cache.get(&name) {
            return Some(m.clone());
        }
        let mob = read_mob_file(&self.run_dir.join("npc"), &name, None)?;
        self.npc_template_cache.insert(name, mob.clone());
        Some(mob)
    }

    fn on_set_timer(&mut self, _timer: i32, _val: u32) {}

    fn on_write_game_config(&mut self, _cfg: &GameConfig) {
        self.actions.push_back(DeferredAction::WriteGameConfig);
    }

    fn on_create_mob(&mut self, name: &[u8], x: i32, y: i32, dir: &[u8], kind: i32) -> i32 {
        self.actions.push_back(DeferredAction::CreateMob {
            name: name.to_vec(),
            x,
            y,
            dir: dir.to_vec(),
            kind,
        });
        1
    }

    fn on_restart_logs(&mut self) {
        self.actions.push_back(DeferredAction::RestartLogs);
    }

    fn on_read_npc_generator(&mut self) {
        self.actions.push_back(DeferredAction::ReadNpcGenerator);
    }

    fn on_read_guild(&mut self) {
        self.actions.push_back(DeferredAction::ReadGuild);
    }

    fn on_read_biserver(&mut self) -> Option<([u8; 32], i32)> {
        let raw = fs::read(self.run_dir.join("biserver.txt")).ok()?;
        let txt = String::from_utf8_lossy(&raw);
        let mut toks = txt.split_whitespace();
        let host = toks.next()?;
        let port: i32 = toks.next()?.parse().ok()?;
        let mut buf = [0u8; 32];
        let n = host.len().min(31);
        buf[..n].copy_from_slice(&host.as_bytes()[..n]);
        Some((buf, port))
    }

    fn on_connect_bill_server(&mut self, _addr: &[u8], _port: i32, _local_ip: i32, _msg: i32) -> i32 {
        0
    }

    fn on_rebuild_generator(&mut self) {
        self.actions.push_back(DeferredAction::RebuildGenerator);
    }

    fn on_read_admin(&mut self) {
        self.actions.push_back(DeferredAction::ReadAdmin);
    }

    fn on_write_admin_ips(&mut self, ips: &[u32; MAX_ADMIN]) {
        if self.read_only {
            return;
        }
        if let Ok(mut fp) = fs::File::create(self.run_dir.join("Admin.txt")) {
            for (i, &ip) in ips.iter().enumerate() {
                if ip != 0 {
                    let [a, b, c, d] = ip.to_le_bytes();
                    let _ = writeln!(fp, "{i} {a}.{b}.{c}.{d}");
                }
            }
        }
    }

    fn on_mob_killed(&mut self, target: usize, killer: usize, px: i32, py: i32) {
        self.actions.push_back(DeferredAction::MobKilled {
            target,
            killer,
            pos_x: px,
            pos_y: py,
        });
    }
}

impl SpawnSink for LiveSink {
    fn on_remove_party(&mut self, conn: usize) {
        self.actions.push_back(DeferredAction::RemoveParty { conn });
    }

    fn on_clear_area(&mut self, x1: i32, y1: i32, x2: i32, y2: i32) {
        self.actions.push_back(DeferredAction::ClearArea { x1, y1, x2, y2 });
    }

    fn on_put_item(&mut self, conn: usize, item: &Item, stack: bool) -> bool {
        self.actions.push_back(DeferredAction::PutItem {
            conn,
            item: *item,
            stack,
        });
        true
    }

    fn on_update_item(&mut self, gate_id: usize, state: i32, height: &mut i32) -> i32 {
        *height = 0;
        self.actions.push_back(DeferredAction::UpdateWorldItem {
            gate: gate_id,
            prev_state: None,
            state,
        });
        1
    }

    fn on_mob_killed(&mut self, target: usize, attacker: usize, pos_x: i32, pos_y: i32) {
        self.actions.push_back(DeferredAction::MobKilled {
            target,
            killer: attacker,
            pos_x,
            pos_y,
        });
    }

    fn on_tm_reject(&mut self, reason: &str) {
        self.actions.push_back(DeferredAction::TmReject {
            motivo: reason.to_owned(),
        });
    }

    fn on_db_send_guild_info(&mut self, pkt: &[u8]) {
        self.db_outbox.push(pkt.to_vec());
    }

    fn on_log(&mut self, msg: &str) {
        self.push_log(LogChannel::General, msg, "-system", 0);
    }

    fn on_read_mob_template(&mut self, mob_name: &[u8], dir: &[u8]) -> Option<Mob> {
        let name = clean_safe_rel_name(mob_name)?;
        let dir_s = clean_safe_rel_name(dir).unwrap_or_else(|| "npc".to_owned());
        let key = format!("{dir_s}/{name}");
        if let Some(m) = self.npc_template_cache.get(&key) {
            return Some(m.clone());
        }
        let mob = read_mob_file(&self.run_dir.join(dir_s), &name, None)?;
        self.npc_template_cache.insert(key, mob.clone());
        Some(mob)
    }
}
