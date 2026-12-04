//! `WorldQuestSoA`: 60-bit carry occupancy mask, packed item IDs, and L1 AOI multicast for Slice 20.

use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::entities::ServerMob;
use crate::packets::wr_u16;
use crate::tables::{
    HALFGRIDX, HALFGRIDY, MAX_CARRY, MAX_GRIDX, MAX_GRIDY, MAX_MOB, MAX_USER, MOB_EMPTY, MSG_CNF_MOB_KILL_OPCODE,
    MSG_CREATE_MOB_OPCODE, VIEWGRIDX, VIEWGRIDY,
};
use crate::world::grid::MobGrid;

const USABLE_SLOTS: usize = MAX_CARRY - 4; // 60

/// Packed L1 accelerator for quest inventory queries (`BASE_NextCarry`) and AOI `SendSay`/`SendEmotion`.
#[derive(Debug, Clone)]
pub struct WorldQuestSoA {
    /// Bit `i == 1` (`0..60`) iff `mobs[conn].mob.carry[i].index != 0`.
    pub carry_nonempty_mask: Vec<u64>,
    /// Packed `carry[0..60].index` per connection (`1..user_cap`).
    pub carry_ids: Vec<[i16; USABLE_SLOTS]>,
    /// Contiguous active player mob IDs (`1..MAX_USER`) for L1 AOI multicast.
    pub active_mob_ids: Vec<u16>,
    pub active_pos_x: Vec<i32>,
    pub active_pos_y: Vec<i32>,
    pub pos_dense: Vec<u16>,
}

impl Default for WorldQuestSoA {
    fn default() -> Self {
        Self::new()
    }
}

impl WorldQuestSoA {
    /// Allocates `WorldQuestSoA` sized to `MAX_USER`.
    #[must_use]
    pub fn new() -> Self {
        Self::with_capacity(MAX_USER)
    }

    /// Allocates `WorldQuestSoA` sized to `user_cap` (clamped to `MAX_USER`).
    #[must_use]
    pub fn with_capacity(user_cap: usize) -> Self {
        let cap = user_cap.min(MAX_USER);
        Self {
            carry_nonempty_mask: vec![0u64; cap],
            carry_ids: vec![[0i16; USABLE_SLOTS]; cap],
            active_mob_ids: Vec::with_capacity(64),
            active_pos_x: Vec::with_capacity(64),
            active_pos_y: Vec::with_capacity(64),
            pos_dense: vec![u16::MAX; cap],
        }
    }

    /// Rebuilds all `WorldQuestSoA` columns from authoritative `mobs`.
    pub fn sync_from_world(&mut self, mobs: &[ServerMob]) {
        self.active_mob_ids.clear();
        self.active_pos_x.clear();
        self.active_pos_y.clear();
        self.pos_dense.fill(u16::MAX);
        let limit = mobs.len().min(self.carry_nonempty_mask.len());
        for (conn, m) in mobs.iter().enumerate().take(limit).skip(1) {
            self.sync_carry(conn, &m.mob.carry);
            if m.mode != MOB_EMPTY {
                let d = self.active_mob_ids.len() as u16;
                self.active_mob_ids.push(conn as u16);
                self.active_pos_x.push(m.target_x);
                self.active_pos_y.push(m.target_y);
                self.pos_dense[conn] = d;
            }
        }
    }

    /// Synchronizes `carry_nonempty_mask[conn]` and `carry_ids[conn]` from `Carry[0..60]`.
    #[inline]
    pub fn sync_carry(&mut self, conn: usize, carry: &[Item; MAX_CARRY]) {
        if conn >= self.carry_nonempty_mask.len() {
            return;
        }
        let mut mask = 0u64;
        let dst = &mut self.carry_ids[conn];
        for (i, it) in carry.iter().take(USABLE_SLOTS).enumerate() {
            dst[i] = it.index;
            if it.index != 0 {
                mask |= 1u64 << i;
            }
        }
        self.carry_nonempty_mask[conn] = mask;
    }

    /// Updates a single carry slot `0..60` in `O(1)`.
    #[inline]
    pub fn update_carry_slot(&mut self, conn: usize, slot: usize, idx: i16) {
        if conn < self.carry_nonempty_mask.len() && slot < USABLE_SLOTS {
            self.carry_ids[conn][slot] = idx;
            let bit = 1u64 << slot;
            if idx != 0 {
                self.carry_nonempty_mask[conn] |= bit;
            } else {
                self.carry_nonempty_mask[conn] &= !bit;
            }
        }
    }

    /// Bitmask of carry slots `0..60` unlocked by bag items at `Carry[60]/Carry[61] == 3467`.
    #[must_use]
    #[inline]
    pub fn usable_mask(carry: &[Item; MAX_CARRY]) -> u64 {
        let mut allowed = (1u64 << 30) - 1;
        if carry[60].index == 3467 {
            allowed |= ((1u64 << 15) - 1) << 30;
        }
        if carry[61].index == 3467 {
            allowed |= ((1u64 << 15) - 1) << 45;
        }
        allowed
    }

    /// Finds first usable carry slot matching `target_id` (or `60` if absent) in `O(popcount)`.
    #[must_use]
    #[inline]
    pub fn find_first_item(&self, conn: usize, carry: &[Item; MAX_CARRY], target_id: i16) -> usize {
        let mut m = self.carry_nonempty_mask.get(conn).copied().unwrap_or(0) & Self::usable_mask(carry);
        if m == 0 {
            return USABLE_SLOTS;
        }
        let ids = &self.carry_ids[conn];
        while m != 0 {
            let slot = m.trailing_zeros() as usize;
            if ids[slot] == target_id {
                return slot;
            }
            m &= m - 1;
        }
        USABLE_SLOTS
    }

    /// Finds first usable empty carry slot (or `60` if full) matching `BASE_NextCarry`.
    #[must_use]
    #[inline]
    pub fn find_first_empty_usable(&self, conn: usize, carry: &[Item; MAX_CARRY]) -> usize {
        let allowed = Self::usable_mask(carry);
        let occupied = self.carry_nonempty_mask.get(conn).copied().unwrap_or(0);
        let empty = (!occupied) & allowed;
        if empty == 0 {
            USABLE_SLOTS
        } else {
            empty.trailing_zeros() as usize
        }
    }

    /// Computes Jeffi `(ori_count, lac_count)` for items `419`/`420` across usable carry slots via `O(popcount)`.
    #[must_use]
    #[inline]
    pub fn count_jeffi_particles(&self, conn: usize, carry: &[Item; MAX_CARRY]) -> (i32, i32) {
        let mut m = self.carry_nonempty_mask.get(conn).copied().unwrap_or(0) & Self::usable_mask(carry);
        let ids = &self.carry_ids[conn];
        let (mut ori, mut lac) = (0i32, 0i32);
        while m != 0 {
            let slot = m.trailing_zeros() as usize;
            let idx = ids[slot];
            if idx == 419 {
                ori += if carry[slot].effects[0].effect == 61 {
                    i32::from(carry[slot].effects[0].value)
                } else {
                    1
                };
            } else if idx == 420 {
                lac += if carry[slot].effects[0].effect == 61 {
                    i32::from(carry[slot].effects[0].value)
                } else {
                    1
                };
            }
            m &= m - 1;
        }
        (ori, lac)
    }

    /// Updates active position for player slot `1..MAX_USER`.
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
        let mob_limit = mobs.len().min(MAX_USER).min(MAX_MOB);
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
