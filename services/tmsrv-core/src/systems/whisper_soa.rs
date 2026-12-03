//! `WhisperSoA`: 60-bit trumpet mask, dense online guild index, & L1 AOI multicast for Slice 19.

use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::entities::{ServerMob, UserSessionView};
use crate::packets::wr_u16;
use crate::systems::session_state::UserSessionExt;
use crate::tables::{
    HALFGRIDX, HALFGRIDY, MAX_CARRY, MAX_GRIDX, MAX_GRIDY, MAX_USER, MOB_EMPTY, MSG_CNF_MOB_KILL_OPCODE,
    MSG_CREATE_MOB_OPCODE, USER_PLAY, VIEWGRIDX, VIEWGRIDY,
};
use crate::world::grid::MobGrid;

const ITEM_TRUMPET: i16 = 3330;

/// Packed L1 accelerator for `/spk`, `-`/`--` guild chat, and AOI spawn refreshes.
#[derive(Debug, Clone)]
pub struct WhisperSoA {
    /// Bit `i == 1` (`0..60`) iff `mobs[conn].mob.carry[i].index == 3330`.
    pub carry_trumpet_mask: Vec<u64>,
    /// Contiguous online `USER_PLAY` slot IDs (`1..MAX_USER`) holding `guild != 0`.
    pub guild_play_ids: Vec<u16>,
    /// Guild IDs parallel to `guild_play_ids`.
    pub guild_ids: Vec<u16>,
    /// `ext[conn].guild_chat` flags parallel to `guild_play_ids`.
    pub guild_chat_off: Vec<i32>,
    /// Dense lookup (`conn -> index in guild_play_ids`, `u16::MAX` when absent).
    pub guild_dense: Vec<u16>,
    /// Contiguous active player mob IDs (`1..MAX_USER`) for L1 AOI multicast.
    pub active_mob_ids: Vec<u16>,
    pub active_pos_x: Vec<i32>,
    pub active_pos_y: Vec<i32>,
    pub pos_dense: Vec<u16>,
}

impl Default for WhisperSoA {
    fn default() -> Self {
        Self::new()
    }
}

impl WhisperSoA {
    /// Allocates packed `WhisperSoA` tables for `MAX_USER` player slots.
    #[must_use]
    pub fn new() -> Self {
        Self::with_capacity(MAX_USER)
    }

    /// Allocates packed `WhisperSoA` tables sized to `user_cap` (clamped to `MAX_USER`).
    #[must_use]
    pub fn with_capacity(user_cap: usize) -> Self {
        let cap = user_cap.min(MAX_USER);
        Self {
            carry_trumpet_mask: vec![0u64; cap],
            guild_play_ids: Vec::with_capacity(128),
            guild_ids: Vec::with_capacity(128),
            guild_chat_off: Vec::with_capacity(128),
            guild_dense: vec![u16::MAX; cap],
            active_mob_ids: Vec::with_capacity(64),
            active_pos_x: Vec::with_capacity(64),
            active_pos_y: Vec::with_capacity(64),
            pos_dense: vec![u16::MAX; cap],
        }
    }

    /// Rebuilds all `WhisperSoA` columns from authoritative world slices.
    pub fn sync_from_world(&mut self, users: &[UserSessionView], mobs: &[ServerMob], ext: &[UserSessionExt]) {
        self.guild_play_ids.clear();
        self.guild_ids.clear();
        self.guild_chat_off.clear();
        self.guild_dense.fill(u16::MAX);
        self.active_mob_ids.clear();
        self.active_pos_x.clear();
        self.active_pos_y.clear();
        self.pos_dense.fill(u16::MAX);
        let limit = mobs.len().min(users.len()).min(ext.len()).min(self.guild_dense.len());
        for conn in 1..limit {
            let m = &mobs[conn];
            self.sync_carry_mask(conn, &m.mob.carry);
            if users[conn].mode == USER_PLAY && m.mob.guild != 0 {
                let d = self.guild_play_ids.len() as u16;
                self.guild_play_ids.push(conn as u16);
                self.guild_ids.push(m.mob.guild);
                self.guild_chat_off.push(ext[conn].guild_chat);
                self.guild_dense[conn] = d;
            }
            if m.mode != MOB_EMPTY {
                let d = self.active_mob_ids.len() as u16;
                self.active_mob_ids.push(conn as u16);
                self.active_pos_x.push(m.target_x);
                self.active_pos_y.push(m.target_y);
                self.pos_dense[conn] = d;
            }
        }
    }

    /// Recomputes `carry_trumpet_mask[conn]` from `Carry[0..60]`.
    #[inline]
    pub fn sync_carry_mask(&mut self, conn: usize, carry: &[Item; MAX_CARRY]) {
        if conn >= self.carry_trumpet_mask.len() {
            return;
        }
        let mut m = 0u64;
        for (i, it) in carry.iter().take(MAX_CARRY - 4).enumerate() {
            if it.index == ITEM_TRUMPET {
                m |= 1u64 << i;
            }
        }
        self.carry_trumpet_mask[conn] = m;
    }

    /// Updates `Carry[slot]` trumpet bit in `O(1)`.
    #[inline]
    pub fn update_carry_slot(&mut self, conn: usize, slot: usize, idx: i16) {
        if conn < self.carry_trumpet_mask.len() && slot < MAX_CARRY - 4 {
            let bit = 1u64 << slot;
            if idx == ITEM_TRUMPET {
                self.carry_trumpet_mask[conn] |= bit;
            } else {
                self.carry_trumpet_mask[conn] &= !bit;
            }
        }
    }

    /// Returns first usable slot in `0..60` holding item `3330`, or `60` if absent, matching `BASE_NextCarry`.
    #[must_use]
    #[inline]
    pub fn first_trumpet_usable(&self, conn: usize, carry: &[Item; MAX_CARRY]) -> usize {
        let mut allowed = (1u64 << 30) - 1;
        if carry[60].index == 3467 {
            allowed |= ((1u64 << 15) - 1) << 30;
        }
        if carry[61].index == 3467 {
            allowed |= ((1u64 << 15) - 1) << 45;
        }
        let m = self.carry_trumpet_mask.get(conn).copied().unwrap_or(0) & allowed;
        if m == 0 {
            MAX_CARRY - 4
        } else {
            m.trailing_zeros() as usize
        }
    }

    /// Updates guild membership & `guild_chat` preference keeping ascending `conn` order.
    #[inline]
    pub fn update_guild_slot(&mut self, conn: usize, is_play: bool, guild: u16, chat_off: i32) {
        if conn == 0 || conn >= self.guild_dense.len() {
            return;
        }
        let d = self.guild_dense[conn];
        let want = is_play && guild != 0;
        if d != u16::MAX {
            let idx = usize::from(d);
            if want {
                self.guild_ids[idx] = guild;
                self.guild_chat_off[idx] = chat_off;
            } else {
                self.guild_play_ids.remove(idx);
                self.guild_ids.remove(idx);
                self.guild_chat_off.remove(idx);
                self.guild_dense[conn] = u16::MAX;
                for (pos, &id) in self.guild_play_ids[idx..].iter().enumerate() {
                    self.guild_dense[usize::from(id)] = (idx + pos) as u16;
                }
            }
        } else if want {
            let pos = self.guild_play_ids.partition_point(|&id| usize::from(id) < conn);
            self.guild_play_ids.insert(pos, conn as u16);
            self.guild_ids.insert(pos, guild);
            self.guild_chat_off.insert(pos, chat_off);
            for (k, &id) in self.guild_play_ids[pos..].iter().enumerate() {
                self.guild_dense[usize::from(id)] = (pos + k) as u16;
            }
        }
    }

    /// Updates player position / active state in `O(1)`.
    #[inline]
    pub fn update_mob_pos(&mut self, conn: usize, tx: i32, ty: i32, active: bool) {
        if conn == 0 || conn >= self.pos_dense.len() {
            return;
        }
        let d = self.pos_dense[conn];
        if d != u16::MAX {
            let idx = usize::from(d);
            if active {
                self.active_pos_x[idx] = tx;
                self.active_pos_y[idx] = ty;
            } else {
                self.active_mob_ids.swap_remove(idx);
                self.active_pos_x.swap_remove(idx);
                self.active_pos_y.swap_remove(idx);
                self.pos_dense[conn] = u16::MAX;
                if idx < self.active_mob_ids.len() {
                    let moved = usize::from(self.active_mob_ids[idx]);
                    self.pos_dense[moved] = idx as u16;
                }
            }
        } else if active {
            let idx = self.active_mob_ids.len() as u16;
            self.active_mob_ids.push(conn as u16);
            self.active_pos_x.push(tx);
            self.active_pos_y.push(ty);
            self.pos_dense[conn] = idx;
        }
    }

    /// Delivers `msg` to players inside `center = (tx, ty)`'s 33×33 AOI in exact `(y, x)` order via L1 scan.
    pub fn multicast_aoi_in_order(
        &self,
        mobs: &[ServerMob],
        mob_grid: &MobGrid,
        sink: &mut dyn DispatchSink,
        center: (i32, i32),
        msg: &mut [u8],
        skip: usize,
    ) -> bool {
        if self.active_mob_ids.len() > 64 {
            return false;
        }
        let (tx, ty) = center;
        let msg_type = if msg.len() >= 6 {
            i16::from_le_bytes([msg[4], msg[5]])
        } else {
            0
        };
        if msg_type == MSG_CNF_MOB_KILL_OPCODE {
            return false;
        }
        if msg_type == MSG_CREATE_MOB_OPCODE && msg.len() >= 232 {
            let px = i16::from_le_bytes([msg[12], msg[13]]) as i32;
            let py = i16::from_le_bytes([msg[14], msg[15]]) as i32;
            if (896..=1150).contains(&px) && (1405..=1538).contains(&py) {
                wr_u16(msg, 36, 3505);
                msg[187] = 0;
                wr_u16(msg, 64, 3999);
                msg[201] = 0;
            }
        }
        let sx1 = (tx - HALFGRIDX).max(0);
        let sy1 = (ty - HALFGRIDY).max(0);
        let sx2 = (tx - HALFGRIDX + VIEWGRIDX).min(MAX_GRIDX as i32);
        let sy2 = (ty - HALFGRIDY + VIEWGRIDY).min(MAX_GRIDY as i32);
        let mob_limit = mobs.len().min(MAX_USER);
        let mut hits = [0u64; 64];
        let mut nhits = 0usize;
        for ((&id_u16, &px), &py) in self
            .active_mob_ids
            .iter()
            .zip(&self.active_pos_x)
            .zip(&self.active_pos_y)
        {
            let u = usize::from(id_u16);
            if u != skip
                && u < mob_limit
                && px >= sx1
                && px < sx2
                && py >= sy1
                && py < sy2
                && mobs[u].mode != MOB_EMPTY
                && mob_grid.get(px, py) == id_u16
            {
                hits[nhits] = ((py as u64) << 32) | ((px as u64) << 16) | (u as u64);
                nhits += 1;
            }
        }
        for i in 1..nhits {
            let key = hits[i];
            let mut j = i;
            while j > 0 && hits[j - 1] > key {
                hits[j] = hits[j - 1];
                j -= 1;
            }
            hits[j] = key;
        }
        for &key in &hits[..nhits] {
            let _ = sink.send_message((key & 0xFFFF) as usize, msg, false);
        }
        true
    }
}
