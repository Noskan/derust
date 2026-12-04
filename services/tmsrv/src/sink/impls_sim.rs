//! Combat, trade, social, whisper, mob-killed, and simulation tick `LiveSink` implementations.

use std::fs::{self, OpenOptions};
use std::io::Write as _;

use dbsrv_core::protocol::types::Item;
use tmsrv_core::packets::MsgAttack;
use tmsrv_core::systems::attack_state::AttackSink;
use tmsrv_core::systems::item_bonus::set_item_bonus;
use tmsrv_core::systems::mob_killed_state::MobKilledSink;
use tmsrv_core::systems::runtime_state::LogChannel;
use tmsrv_core::systems::sim_soa::SimTickSink;
use tmsrv_core::systems::social_state::SocialHandlerSink;
use tmsrv_core::systems::trade_state::TradeHandlerSink;
use tmsrv_core::systems::whisper_state::WhisperSink;

use super::{DeferredAction, LiveSink, cstr_slice};

impl AttackSink for LiveSink {
    fn on_set_battle(&mut self, mob: usize, target: usize) {
        self.actions.push_back(DeferredAction::SetBattle { mob, target });
    }

    fn on_attack_generate_summon(&mut self, conn: usize, face: i32, max_num: i32) -> i32 {
        self.actions
            .push_back(DeferredAction::AttackGenerateSummon { conn, face, max_num });
        1
    }

    fn on_mob_killed(&mut self, target: usize, conn: usize, pos_x: i32, pos_y: i32) {
        self.actions.push_back(DeferredAction::MobKilled {
            target,
            killer: conn,
            pos_x,
            pos_y,
        });
    }
}

impl TradeHandlerSink for LiveSink {
    fn on_item_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.push_log(LogChannel::Item, msg, tag, ip);
    }
}

impl SocialHandlerSink for LiveSink {
    fn on_chat_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.push_log(LogChannel::Chat, msg, tag, ip);
    }
}

impl WhisperSink for LiveSink {
    fn on_append_guild_file(&mut self, group: i32, server: i32, counter: i32, name: &[u8]) -> bool {
        if self.read_only {
            return true;
        }
        let gname = String::from_utf8_lossy(cstr_slice(name)).into_owned();
        let path = self.run_dir.join("../../Common/Guilds.txt");
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let Ok(mut fp) = OpenOptions::new().create(true).append(true).open(path) else {
            return false;
        };
        writeln!(fp, "{group} {server} {counter} {gname}").is_ok()
    }

    fn on_metric_add(&mut self, id: usize, val: f64) {
        self.metric_deltas.push((id, val));
    }

    fn on_do_summon(&mut self, target: usize, x: i32, y: i32) {
        self.actions.push_back(DeferredAction::DoSummon { target, x, y });
    }

    fn on_db_sock_connected(&self) -> bool {
        self.db_connected
    }
}

impl MobKilledSink for LiveSink {
    fn on_set_item_bonus(&mut self, item: &mut Item, level: i32, a3: i32, drop_bonus: i32) {
        set_item_bonus(item, level, a3, drop_bonus, &self.item_list, &mut self.rng, false);
    }

    fn on_create_item(&mut self, x: i32, y: i32, item: &Item, rotate: i32, create: i32) -> i32 {
        self.actions.push_back(DeferredAction::CreateGroundItem {
            x,
            y,
            item: *item,
            rotate,
            create,
        });
        1
    }

    fn on_do_recall(&mut self, conn: usize) {
        self.actions.push_back(DeferredAction::DoRecall { conn });
    }

    fn on_clear_area_teleport(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, tx: i32, ty: i32) {
        self.actions
            .push_back(DeferredAction::ClearAreaTeleport { x1, y1, x2, y2, tx, ty });
    }

    fn on_write_game_config(&mut self) {
        self.actions.push_back(DeferredAction::WriteGameConfig);
    }

    fn on_db_send_packet(&mut self, pkt: &[u8]) {
        self.db_outbox.push(pkt.to_vec());
    }

    fn on_user_log(&mut self, msg: &str, user_tag: &str, ip: u32) {
        self.push_log(LogChannel::General, msg, user_tag, ip);
    }
}

impl SimTickSink for LiveSink {
    fn on_finish_castle_war(&mut self) {
        self.actions.push_back(DeferredAction::FinishCastleWar);
    }

    fn on_clear_crown(&mut self, conn: usize) {
        self.actions.push_back(DeferredAction::ClearCrown { conn });
    }

    fn on_process_client_message(&mut self, conn: usize, msg: &[u8], is_server: bool) {
        self.actions.push_back(DeferredAction::ProcessClientMessage {
            conn,
            msg: msg.to_vec(),
            is_server: i32::from(is_server),
        });
    }

    fn on_set_battle(&mut self, mob: usize, target: usize) {
        self.actions.push_back(DeferredAction::SetBattle { mob, target });
    }

    fn on_mob_killed(&mut self, target: usize, attacker: usize, pos_x: i32, pos_y: i32) {
        self.actions.push_back(DeferredAction::MobKilled {
            target,
            killer: attacker,
            pos_x,
            pos_y,
        });
    }

    fn on_mob_attack(&mut self, attacker: usize, msg: &MsgAttack) {
        self.actions.push_back(DeferredAction::MobAttack {
            attacker,
            msg: msg.clone(),
        });
    }

    fn on_log(&mut self, msg: &str) {
        self.push_log(LogChannel::General, msg, "-system", 0);
    }
}
