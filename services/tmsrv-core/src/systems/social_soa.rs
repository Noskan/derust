//! `SocialSoA`: 12-bit party mask, 60-bit carry mask, zone-owner cache, & L1 AOI multicast index.

use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::entities::ServerMob;
use crate::packets::wr_u16;
use crate::tables::world_event_tables::GuildZoneFull;
use crate::tables::{
    HALFGRIDX, HALFGRIDY, MAX_CARRY, MAX_GRIDX, MAX_GRIDY, MAX_GUILDZONE, MAX_PARTY, MAX_USER, MOB_EMPTY,
    MSG_CNF_MOB_KILL_OPCODE, MSG_CREATE_MOB_OPCODE, VIEWGRIDX, VIEWGRIDY,
};
use crate::world::grid::MobGrid;

/// Packed bitset, zone owner, and L1 player AOI accelerator for Slice 18 social handlers.
#[derive(Debug, Clone)]
pub struct SocialSoA {
    /// Bit `i == 1` (`0..12`) iff `mobs[conn].party_list[i] != 0`.
    pub party_mask: Vec<u16>,
    /// Bit `i == 1` (`0..60`) iff `mobs[conn].mob.carry[i].index == 0`.
    pub carry_empty_mask: Vec<u64>,
    /// Cached `guild_zones[z].charge_guild` for L1-resident zone owner lookup.
    pub zone_owner: [i32; MAX_GUILDZONE],
    /// Contiguous active player mob IDs (`1..MAX_USER`) for L1 AOI multicast.
    pub active_mob_ids: Vec<u16>,
    /// Contiguous X coordinates parallel to `active_mob_ids`.
    pub active_pos_x: Vec<i32>,
    /// Contiguous Y coordinates parallel to `active_mob_ids`.
    pub active_pos_y: Vec<i32>,
    /// Dense-index lookup (`slot -> index in active_*`, `u16::MAX` when absent).
    pub slot_to_dense: Vec<u16>,
}

impl Default for SocialSoA {
    fn default() -> Self {
        Self::new()
    }
}

impl SocialSoA {
    /// Allocates packed `SocialSoA` tables for `MAX_USER` player slots.
    #[must_use]
    pub fn new() -> Self {
        Self::with_capacity(MAX_USER)
    }

    /// Allocates packed `SocialSoA` tables sized to `user_cap` (clamped to `MAX_USER`).
    #[must_use]
    pub fn with_capacity(user_cap: usize) -> Self {
        let cap = user_cap.min(MAX_USER);
        Self {
            party_mask: vec![0u16; cap],
            carry_empty_mask: vec![!0u64; cap],
            zone_owner: [0; MAX_GUILDZONE],
            active_mob_ids: Vec::with_capacity(64),
            active_pos_x: Vec::with_capacity(64),
            active_pos_y: Vec::with_capacity(64),
            slot_to_dense: vec![u16::MAX; cap],
        }
    }

    /// Synchronizes all active player masks, L1 AOI positions, and zone owners from world slices.
    pub fn sync_from_world(&mut self, mobs: &[ServerMob], guild_zones: &[GuildZoneFull; MAX_GUILDZONE]) {
        self.active_mob_ids.clear();
        self.active_pos_x.clear();
        self.active_pos_y.clear();
        self.slot_to_dense.fill(u16::MAX);
        let limit = mobs.len().min(self.party_mask.len());
        for (conn, m) in mobs.iter().enumerate().take(limit) {
            self.sync_party_mask(conn, &m.party_list);
            self.sync_carry_mask(conn, &m.mob.carry);
            if conn > 0 && conn < MAX_USER && m.mode != MOB_EMPTY {
                let dense = self.active_mob_ids.len() as u16;
                self.active_mob_ids.push(conn as u16);
                self.active_pos_x.push(m.target_x);
                self.active_pos_y.push(m.target_y);
                self.slot_to_dense[conn] = dense;
            }
        }
        self.sync_guild_zones(guild_zones);
    }

    /// Updates a single player's L1 AOI position or active presence in `O(1)`.
    #[inline]
    pub fn update_mob_pos(&mut self, conn: usize, tx: i32, ty: i32, active: bool) {
        if conn == 0 || conn >= self.slot_to_dense.len() {
            return;
        }
        let d = self.slot_to_dense[conn];
        if d != u16::MAX {
            let idx = usize::from(d);
            if active {
                self.active_pos_x[idx] = tx;
                self.active_pos_y[idx] = ty;
            } else {
                self.active_mob_ids.swap_remove(idx);
                self.active_pos_x.swap_remove(idx);
                self.active_pos_y.swap_remove(idx);
                self.slot_to_dense[conn] = u16::MAX;
                if idx < self.active_mob_ids.len() {
                    let moved = usize::from(self.active_mob_ids[idx]);
                    self.slot_to_dense[moved] = idx as u16;
                }
            }
        } else if active {
            let idx = self.active_mob_ids.len() as u16;
            self.active_mob_ids.push(conn as u16);
            self.active_pos_x.push(tx);
            self.active_pos_y.push(ty);
            self.slot_to_dense[conn] = idx;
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
        let (tx, ty) = center;
        if self.active_mob_ids.len() > 64 {
            return false;
        }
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

    /// Recomputes `party_mask[conn]` from `party_list[0..12]`.
    #[inline]
    pub fn sync_party_mask(&mut self, conn: usize, party_list: &[i16; MAX_PARTY]) {
        if conn >= self.party_mask.len() {
            return;
        }
        let mut mask = 0u16;
        for (i, &p) in party_list.iter().enumerate() {
            if p != 0 {
                mask |= 1u16 << i;
            }
        }
        self.party_mask[conn] = mask;
    }

    /// Recomputes `carry_empty_mask[conn]` from `Carry[0..60]`.
    #[inline]
    pub fn sync_carry_mask(&mut self, conn: usize, carry: &[Item; MAX_CARRY]) {
        if conn >= self.carry_empty_mask.len() {
            return;
        }
        let mut empty = 0u64;
        for (i, it) in carry.iter().take(MAX_CARRY - 4).enumerate() {
            if it.index == 0 {
                empty |= 1u64 << i;
            }
        }
        self.carry_empty_mask[conn] = empty;
    }

    /// Updates `Carry[slot]` occupancy bit in `O(1)`.
    #[inline]
    pub fn update_carry_slot(&mut self, conn: usize, slot: usize, idx: i16) {
        if conn < self.carry_empty_mask.len() && slot < MAX_CARRY - 4 {
            let bit = 1u64 << slot;
            if idx == 0 {
                self.carry_empty_mask[conn] |= bit;
            } else {
                self.carry_empty_mask[conn] &= !bit;
            }
        }
    }

    /// Refreshes `zone_owner` cache from `guild_zones`.
    #[inline]
    pub fn sync_guild_zones(&mut self, guild_zones: &[GuildZoneFull; MAX_GUILDZONE]) {
        for (i, z) in guild_zones.iter().enumerate() {
            self.zone_owner[i] = z.charge_guild;
        }
    }

    /// Returns `true` if `conn` holds any non-zero `party_list` member in `O(1)`.
    #[must_use]
    #[inline]
    pub fn has_party_members(&self, conn: usize) -> bool {
        self.party_mask.get(conn).copied().unwrap_or(0) != 0
    }

    /// Returns count of populated party slots (`popcnt`) for `conn` in `O(1)`.
    #[must_use]
    #[inline]
    pub fn party_count(&self, conn: usize) -> usize {
        self.party_mask.get(conn).copied().unwrap_or(0).count_ones() as usize
    }

    /// Returns index of first empty slot in `0..12`, or `12` if full (`O(1)` via `tzcnt`).
    #[must_use]
    #[inline]
    pub fn first_free_party_slot(&self, conn: usize) -> usize {
        let used = self.party_mask.get(conn).copied().unwrap_or(0x0FFF);
        let free = (!used) & 0x0FFF;
        if free == 0 {
            MAX_PARTY
        } else {
            free.trailing_zeros() as usize
        }
    }

    #[inline]
    fn usable_bag_mask(carry: &[Item; MAX_CARRY]) -> u64 {
        let mut allowed = (1u64 << 30) - 1;
        if carry[60].index == 3467 {
            allowed |= ((1u64 << 15) - 1) << 30;
        }
        if carry[61].index == 3467 {
            allowed |= ((1u64 << 15) - 1) << 45;
        }
        allowed
    }

    /// Returns first usable empty slot in `0..60`, or `60` when full, matching `BASE_NextCarry` in `O(1)`.
    #[must_use]
    #[inline]
    pub fn first_free_carry_usable(&self, conn: usize, carry: &[Item; MAX_CARRY]) -> usize {
        let raw = self.carry_empty_mask.get(conn).copied().unwrap_or(0);
        let m = raw & Self::usable_bag_mask(carry);
        if m == 0 { 60 } else { m.trailing_zeros() as usize }
    }

    /// Finds the first zone index `0..MAX_GUILDZONE` owned by `guild`, if any.
    #[must_use]
    #[inline]
    pub fn find_zone_by_owner(&self, guild: i32) -> Option<usize> {
        self.zone_owner.iter().position(|&owner| owner == guild)
    }
}
