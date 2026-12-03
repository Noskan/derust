//! Safe Rust outgoing network dispatch, AOI multicast, and `BroadcastSoA` (`SendFunc.cpp`).

pub mod broadcast;
pub mod grid_multicast;
pub mod unicast;

use dbsrv_core::protocol::types::Item;

use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::loaders::language::LanguageTable;
use crate::metrics::rejects::TmRejects;
use crate::tables::item_list::ItemList;
use crate::tables::{MAX_GUILDZONE, MAX_SERVER, MAX_USER, USER_PLAY};
use crate::world::grid::{ItemGrid, MobGrid};
use crate::world::terrain::HeightMap;

/// Abstract packet/lifecycle sink decoupling pure dispatch logic from OS sockets.
pub trait DispatchSink {
    /// Queues an outgoing wire frame on `conn` (matching `CPSock::AddMessage` + optional flush).
    /// Returns `false` if the socket is closed or buffer rejected it (`SendFunc` then closes user).
    fn send_message(&mut self, conn: usize, msg: &[u8], flush: bool) -> bool;

    /// Queues and immediately flushes a priority wire frame (`CPSock::SendOneMessage`).
    fn send_one_message(&mut self, conn: usize, msg: &[u8]) -> bool {
        self.send_message(conn, msg, true)
    }

    fn on_close_user(&mut self, conn: usize);
    fn on_do_teleport(&mut self, mob: usize, x: i32, y: i32);
    fn on_set_req_hp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize);
    fn on_set_req_mp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize);
    fn on_set_circlet_sub_god(&mut self, conn: usize);
    fn on_do_item_level(&mut self, conn: usize);
    fn on_delete_mob(&mut self, mob: usize, reason: i32);
    fn on_generate_summon(&mut self, conn: usize, summon_id: i32, item: &Item, num: i32);
}

/// Cache-dense Structure-of-Arrays index of active player slots for O(N_active) broadcasts.
#[derive(Debug, Clone, Default)]
pub struct BroadcastSoA {
    pub active_play_ids: Vec<u16>,
    pub user_mode: Vec<i32>,
    pub sock_active: Vec<bool>,
    pub king_chat: Vec<i32>,
    pub party_chat: Vec<i32>,
    pub pos_x: Vec<i32>,
    pub pos_y: Vec<i32>,
    pub guild: Vec<u16>,
    pub guild_level: Vec<i8>,
    pub clan: Vec<i8>,
    pub leader: Vec<i32>,
}

impl BroadcastSoA {
    /// Allocates pre-sized buffers covering `max_users` slots.
    #[must_use]
    pub fn with_capacity(max_users: usize) -> Self {
        Self {
            active_play_ids: Vec::with_capacity(128),
            user_mode: vec![0; max_users],
            sock_active: vec![false; max_users],
            king_chat: vec![0; max_users],
            party_chat: vec![0; max_users],
            pos_x: vec![0; max_users],
            pos_y: vec![0; max_users],
            guild: vec![0; max_users],
            guild_level: vec![0; max_users],
            clan: vec![0; max_users],
            leader: vec![0; max_users],
        }
    }

    /// Rebuilds contiguous `BroadcastSoA` and dense `active_play_ids` from `users` & `mobs`.
    pub fn sync_from_world(&mut self, users: &[UserSessionView], mobs: &[ServerMob]) {
        let n = MAX_USER.min(users.len()).min(mobs.len());
        if self.user_mode.len() < n {
            self.user_mode.resize(n, 0);
            self.sock_active.resize(n, false);
            self.king_chat.resize(n, 0);
            self.party_chat.resize(n, 0);
            self.pos_x.resize(n, 0);
            self.pos_y.resize(n, 0);
            self.guild.resize(n, 0);
            self.guild_level.resize(n, 0);
            self.clan.resize(n, 0);
            self.leader.resize(n, 0);
        }
        self.active_play_ids.clear();
        for (i, (u, m)) in users[..n].iter().zip(&mobs[..n]).enumerate() {
            self.user_mode[i] = u.mode;
            self.sock_active[i] = u.sock_active;
            self.king_chat[i] = u.king_chat;
            self.party_chat[i] = u.party_chat;
            self.pos_x[i] = m.target_x;
            self.pos_y[i] = m.target_y;
            self.guild[i] = m.mob.guild;
            self.guild_level[i] = m.mob.guild_level as i8;
            self.clan[i] = m.mob.clan;
            self.leader[i] = m.leader;
            if u.mode == USER_PLAY {
                self.active_play_ids.push(i as u16);
            }
        }
    }

    /// Updates `(pos_x, pos_y)` for player `conn` after grid movement.
    #[inline]
    pub fn set_pos(&mut self, conn: usize, x: i32, y: i32) {
        if conn < self.pos_x.len() {
            self.pos_x[conn] = x;
            self.pos_y[conn] = y;
        }
    }

    /// Updates cached `clan` for player `conn` when progression recomputes scores.
    #[inline]
    pub fn set_clan(&mut self, conn: usize, clan: i8) {
        if conn < self.clan.len() {
            self.clan[conn] = clan;
        }
    }

    /// Removes a disconnected user slot from the live `active_play_ids` worklist in place.
    #[inline]
    pub fn mark_disconnected(&mut self, conn: usize) {
        if conn < self.user_mode.len() {
            self.user_mode[conn] = 0;
        }
        if let Ok(pos) = self.active_play_ids.binary_search(&(conn as u16)) {
            self.active_play_ids.remove(pos);
        }
    }

    /// Updates a single user slot in packed `BroadcastSoA` in O(log N_active) without a full scan.
    #[inline]
    pub fn update_slot(&mut self, conn: usize, u: &UserSessionView, m: &ServerMob) {
        if conn >= self.user_mode.len() {
            return;
        }
        self.user_mode[conn] = u.mode;
        self.sock_active[conn] = u.sock_active;
        self.king_chat[conn] = u.king_chat;
        self.party_chat[conn] = u.party_chat;
        self.pos_x[conn] = m.target_x;
        self.pos_y[conn] = m.target_y;
        self.guild[conn] = m.mob.guild;
        self.guild_level[conn] = m.mob.guild_level as i8;
        self.clan[conn] = m.mob.clan;
        self.leader[conn] = m.leader;
        let id = conn as u16;
        if u.mode == USER_PLAY {
            if let Err(pos) = self.active_play_ids.binary_search(&id) {
                self.active_play_ids.insert(pos, id);
            }
        } else if let Ok(pos) = self.active_play_ids.binary_search(&id) {
            self.active_play_ids.remove(pos);
        }
    }
}

/// Borrowed mutable/immutable world context required by `SendFunc` and `MountSystem`.
pub struct DispatchWorld<'a> {
    pub mobs: &'a mut [ServerMob],
    pub users: &'a mut [UserSessionView],
    pub ground_items: &'a mut [GroundItem],
    pub mob_grid: &'a mut MobGrid,
    pub item_grid: &'a mut ItemGrid,
    pub heights: &'a HeightMap,
    pub soa: Option<&'a mut BroadcastSoA>,
    pub item_list: &'a ItemList,
    pub lang: &'a LanguageTable,
    pub guild_names: &'a GuildNameTable,
    pub rejects: &'a mut TmRejects,
    pub guild_zones_tax_charge: &'a [(i32, i32, i32); MAX_GUILDZONE],
    pub charged_guild_list: &'a [[i32; MAX_GUILDZONE]; MAX_SERVER],
    pub guild_war: &'a [u16],
    pub guild_ally: &'a [u16],
    pub pista4_leaders: [i32; 3],
    pub summon_max_hp: &'a [i32],
    pub npc_gen_resists: &'a [[u8; 4]],
    pub current_time: u32,
    pub now_secs: i64,
    pub server_index: i32,
    pub server_group: i32,
    pub br_state: i32,
    pub rvr_state: i32,
    pub castle_state: i32,
    pub g_torre_state: i32,
    pub current_weather: i32,
    pub newbie_event_server: i32,
}

#[inline]
pub(crate) fn user_play_ok(users: &[UserSessionView], conn: usize) -> bool {
    conn > 0 && conn < MAX_USER && users.get(conn).is_some_and(|u| u.mode == USER_PLAY)
}

#[inline]
pub(crate) fn user_play_sock_ok(users: &[UserSessionView], conn: usize) -> bool {
    conn > 0 && conn < MAX_USER && users.get(conn).is_some_and(|u| u.mode == USER_PLAY && u.sock_active)
}
