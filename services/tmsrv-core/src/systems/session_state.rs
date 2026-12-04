//! Extended session storage, dense lookup `SessionSoA`, and runtime context for Slice 12.

use dbsrv_core::protocol::account_types::SelChar;
use dbsrv_core::protocol::types::{Item, ItemHandoff};
use dbsrv_core::protocol::{ACCOUNTNAME_LENGTH, MAX_USER, NAME_LENGTH};

use crate::systems::world_event_state::WorldEventContext;
use crate::tables::db_message_tables::{MAX_FAIL_ACCOUNT, MAX_ITEM_HANDOFF, MAX_MAC, SKIPCHECKTICK};
use crate::tables::spell::SpellTable;
use crate::tables::{MAX_AUTOTRADE, MAX_GUILDZONE, MAX_SERVER, MAX_TRADE, USER_PLAY};
use crate::world::terrain::AttributeMap;

/// Extended per-connection `CUser` fields kept separate from lean `UserSessionView`.
#[derive(Debug, Clone)]
pub struct UserSessionExt {
    pub slot: i32,
    pub donate: i32,
    pub admin: i32,
    pub is_bill_connect: i32,
    pub whisper: i32,
    pub guild_chat: i32,
    pub chatting: i32,
    pub unk_2732: u32,
    pub unk_1816: i32,
    pub unk_2628: i32,
    pub unk_2632: i32,
    pub unk_2708: i32,
    pub unk5_0: u8,
    pub unk9: [i8; 400],
    pub c_progress: u16,
    pub mac: [i32; 4],
    pub sel_char: SelChar,
    pub short_skill: [u8; 16],
    pub handoffs: [ItemHandoff; MAX_ITEM_HANDOFF],
    pub handoff_count: usize,
    pub trade_carry_pos: [i8; MAX_TRADE],
    pub trade_opponent_id: i32,
    pub last_move: i32,
    pub last_action: i32,
    pub last_action_tick: i32,
    pub last_attack: i32,
    pub last_attack_tick: i32,
    pub last_illusion_tick: i32,
    pub last_req_party: i32,
    pub last_client_tick: i32,
    pub use_item_time: i32,
    pub potion_time: i32,
    pub message: i32,
    pub ranking_target: i32,
    pub ranking_type: i32,
    pub processor_counter: i32,
    pub test_keep_trade: i32,
    pub bug_reported: i32,
    pub last_bug_tick: u32,
    pub last_qol_tp_tick: Option<u32>,
    pub last_combat_time: Option<u32>,
}

impl Default for UserSessionExt {
    fn default() -> Self {
        Self {
            slot: 0,
            donate: 0,
            admin: 0,
            is_bill_connect: 0,
            whisper: 0,
            guild_chat: 0,
            chatting: 0,
            unk_2732: 0,
            unk_1816: 0,
            unk_2628: 0,
            unk_2632: 0,
            unk_2708: 0,
            unk5_0: 0,
            unk9: [-1; 400],
            c_progress: 0,
            mac: [0; 4],
            sel_char: SelChar::default(),
            short_skill: [0; 16],
            handoffs: [ItemHandoff {
                from_account: [0; 16],
                from_char: 0,
                from_carry: 0,
                item: Item::empty(),
            }; MAX_ITEM_HANDOFF],
            handoff_count: 0,
            trade_carry_pos: [-1; MAX_TRADE],
            trade_opponent_id: 0,
            last_move: 0,
            last_action: 0,
            last_action_tick: SKIPCHECKTICK,
            last_attack: 0,
            last_attack_tick: SKIPCHECKTICK,
            last_illusion_tick: SKIPCHECKTICK,
            last_req_party: 0,
            last_client_tick: 0,
            use_item_time: 0,
            potion_time: 0,
            message: 0,
            ranking_target: 0,
            ranking_type: 0,
            processor_counter: 0,
            test_keep_trade: 0,
            bug_reported: 0,
            last_bug_tick: 0,
            last_qol_tp_tick: None,
            last_combat_time: None,
        }
    }
}

/// Cache-dense Structure-of-Arrays index accelerating `GetUserFromSocket`, `GetEmptyUser`,
/// `GetUserByName`, and `_MSG_DBCheckPrimaryAccount` from `O(MAX_USER)` sparse walks.
#[derive(Debug, Clone)]
pub struct SessionSoA {
    pub active_user_ids: Vec<u16>,
    pub active_sock_fds: Vec<i32>,
    pub active_macs: Vec<[i32; 4]>,
    pub active_play_ids: Vec<u16>,
    pub active_play_acc: Vec<[u8; ACCOUNTNAME_LENGTH]>,
    pub active_play_mob: Vec<[u8; NAME_LENGTH]>,
    pub modes: Vec<i32>,
    pub first_empty_hint: usize,
}

impl Default for SessionSoA {
    fn default() -> Self {
        Self::with_capacity(MAX_USER)
    }
}

impl SessionSoA {
    /// Pre-allocates dense session lookup vectors for `cap` connection slots.
    #[must_use]
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            active_user_ids: Vec::with_capacity(128),
            active_sock_fds: Vec::with_capacity(128),
            active_macs: Vec::with_capacity(128),
            active_play_ids: Vec::with_capacity(128),
            active_play_acc: Vec::with_capacity(128),
            active_play_mob: Vec::with_capacity(128),
            modes: vec![0; cap],
            first_empty_hint: 1,
        }
    }

    /// Rebuilds dense session worklists from authoritative `users`, `mobs`, and `ext`.
    pub fn sync_from_world(
        &mut self,
        users: &[crate::entities::UserSessionView],
        mobs: &[crate::entities::ServerMob],
        ext: &[UserSessionExt],
    ) {
        let n = MAX_USER.min(users.len()).min(mobs.len()).min(ext.len());
        if self.modes.len() < n {
            self.modes.resize(n, 0);
        }
        self.active_user_ids.clear();
        self.active_sock_fds.clear();
        self.active_macs.clear();
        self.active_play_ids.clear();
        self.active_play_acc.clear();
        self.active_play_mob.clear();
        self.first_empty_hint = 0;
        for i in 1..n {
            let mode = users[i].mode;
            let sock = users[i].sock_fd;
            self.modes[i] = mode;
            if mode == 0 && self.first_empty_hint == 0 {
                self.first_empty_hint = i;
            }
            if mode != 0 || sock != 0 {
                self.active_user_ids.push(i as u16);
                self.active_sock_fds.push(sock);
                self.active_macs.push(ext[i].mac);
            }
            if mode == USER_PLAY && mobs[i].mode != 0 {
                self.active_play_ids.push(i as u16);
                self.active_play_acc.push(users[i].account_name);
                self.active_play_mob.push(mobs[i].mob.mob_name);
            }
        }
    }

    /// Updates packed worklists for slot `conn` from authoritative `users`, `mobs`, and `ext`.
    #[inline]
    pub fn update_slot_from_world(
        &mut self,
        conn: usize,
        users: &[crate::entities::UserSessionView],
        mobs: &[crate::entities::ServerMob],
        ext: &[UserSessionExt],
    ) {
        if conn == 0 || conn >= self.modes.len() || conn >= users.len() || conn >= mobs.len() || conn >= ext.len() {
            return;
        }
        let mode = users[conn].mode;
        let sock_fd = users[conn].sock_fd;
        let mob_mode = mobs[conn].mode;
        self.modes[conn] = mode;
        if mode == 0 {
            if self.first_empty_hint == 0 || conn < self.first_empty_hint {
                self.first_empty_hint = conn;
            }
        } else if self.first_empty_hint == conn {
            self.first_empty_hint = (conn + 1..self.modes.len())
                .find(|&idx| self.modes[idx] == 0)
                .unwrap_or(0);
        }
        let id = conn as u16;
        if mode != 0 || sock_fd != 0 {
            match self.active_user_ids.binary_search(&id) {
                Ok(pos) => {
                    self.active_sock_fds[pos] = sock_fd;
                    self.active_macs[pos] = ext[conn].mac;
                }
                Err(pos) => {
                    self.active_user_ids.insert(pos, id);
                    self.active_sock_fds.insert(pos, sock_fd);
                    self.active_macs.insert(pos, ext[conn].mac);
                }
            }
        } else if let Ok(pos) = self.active_user_ids.binary_search(&id) {
            self.active_user_ids.remove(pos);
            self.active_sock_fds.remove(pos);
            self.active_macs.remove(pos);
        }
        if mode == USER_PLAY && mob_mode != 0 {
            match self.active_play_ids.binary_search(&id) {
                Ok(pos) => {
                    self.active_play_acc[pos] = users[conn].account_name;
                    self.active_play_mob[pos] = mobs[conn].mob.mob_name;
                }
                Err(pos) => {
                    self.active_play_ids.insert(pos, id);
                    self.active_play_acc.insert(pos, users[conn].account_name);
                    self.active_play_mob.insert(pos, mobs[conn].mob.mob_name);
                }
            }
        } else if let Ok(pos) = self.active_play_ids.binary_search(&id) {
            self.active_play_ids.remove(pos);
            self.active_play_acc.remove(pos);
            self.active_play_mob.remove(pos);
        }
    }
}

/// Abstract host callback sink extending [`crate::systems::world_event_state::WorldEventSink`].
pub trait SessionSink: crate::systems::world_event_state::WorldEventSink {
    fn on_crack_log(&mut self, conn: usize, msg: &str);
    fn on_send_billing(&mut self, conn: usize, account: &[u8], code: i32, flag: i32) -> i32;
    fn on_put_item(&mut self, conn: usize, item: &Item, b_stack: bool) -> bool;
    fn on_process_imple(&mut self, conn: usize, level: i32, cmd: &str);
    fn on_close_socket(&mut self, conn: usize);
    fn on_flush_socket(&mut self, conn: usize);
}

/// Mutable runtime globals owned by Slice 12 session/DB handlers.
#[derive(Debug, Clone)]
pub struct SessionRuntimeState {
    pub ext: Vec<UserSessionExt>,
    pub blocked_macs: Vec<[i32; 4]>,
    pub fail_account: [[u8; 16]; MAX_FAIL_ACCOUNT],
    pub ev_delete: i32,
    pub transper_character: i32,
    pub billing: i32,
    pub charsel_bill: i32,
    pub sapphire: i32,
    pub sec_counter: u32,
    pub current_weather: i32,
    pub kefra_live: i32,
    pub kefra_killer: [u8; 32],
    pub rvr_bonus: i32,
    pub charged_guild_list: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    pub has_charged_override: bool,
}

impl Default for SessionRuntimeState {
    fn default() -> Self {
        let mut kk = [0u8; 32];
        kk[..11].copy_from_slice(b"LOCALSERVER");
        Self {
            ext: vec![UserSessionExt::default(); MAX_USER],
            blocked_macs: vec![[0; 4]; MAX_MAC],
            fail_account: [[0; 16]; MAX_FAIL_ACCOUNT],
            ev_delete: 0,
            transper_character: 0,
            billing: 0,
            charsel_bill: 0,
            sapphire: 8,
            sec_counter: 0,
            current_weather: 0,
            kefra_live: 0,
            kefra_killer: kk,
            rvr_bonus: 0,
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            has_charged_override: false,
        }
    }
}

/// Combined borrowed context passed into Slice 12 functions.
pub struct SessionContext<'a, 'w> {
    pub world: &'a mut WorldEventContext<'w>,
    pub attr: &'a AttributeMap,
    pub spells: &'a SpellTable,
    pub session: &'a mut SessionRuntimeState,
    pub soa: Option<&'a mut SessionSoA>,
}

pub(crate) const _MAX_AT: usize = MAX_AUTOTRADE;
