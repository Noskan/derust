//! `UseItemSoA`: `u32` affect occupancy masks and dense active-player coordinate slices for Water Scroll scans.

use dbsrv_core::protocol::types::Affect;

use crate::entities::{ServerMob, UserSessionView};
use crate::tables::{MAX_AFFECT, MAX_USER, MOB_EMPTY, NAME_LENGTH, USER_PLAY};

/// Bitmask of affect kinds cleared by `Recovery_Jewel` (`3203`): `{1, 3, 5, 7, 10, 12, 20, 32}`.
pub const RECOVERY_CLEAR_MASK: u64 =
    (1 << 1) | (1 << 3) | (1 << 5) | (1 << 7) | (1 << 10) | (1 << 12) | (1 << 20) | (1 << 32);

/// Bitmask of affect kinds preserved across `PedraMisteriosa` (`4148`): `{4, 8, 29, 30, 34, 35, 39}`.
pub const MYSTERY_KEEP_AFFECT_MASK: u64 =
    (1 << 4) | (1 << 8) | (1 << 29) | (1 << 30) | (1 << 34) | (1 << 35) | (1 << 39);

/// Packed `UseItem` SoA metadata (`affect` masks + dense living `USER_PLAY` & NPC coordinate slices).
#[derive(Debug, Clone)]
pub struct UseItemSoA {
    pub affect_used_mask: Vec<u32>,
    pub affect_dirty_mask: Vec<u32>,
    pub affect_kinds: Vec<[u8; MAX_AFFECT]>,
    pub active_user_ids: Vec<u16>,
    pub active_x: Vec<i32>,
    pub active_y: Vec<i32>,
    pub user_dense: Vec<u16>,
    pub active_npc_ids: Vec<u16>,
    pub active_npc_x: Vec<i32>,
    pub active_npc_y: Vec<i32>,
    pub npc_scratch: Vec<(i32, i32, u16)>,
}

impl Default for UseItemSoA {
    fn default() -> Self {
        Self::new()
    }
}

impl UseItemSoA {
    /// Allocates `UseItemSoA` sized for `MAX_USER` (`1000`) players.
    #[must_use]
    pub fn new() -> Self {
        Self::with_capacity(MAX_USER)
    }

    /// Allocates `UseItemSoA` sized for `cap` (clamped to `MAX_USER`).
    #[must_use]
    pub fn with_capacity(cap: usize) -> Self {
        let n = cap.min(MAX_USER);
        Self {
            affect_used_mask: vec![0u32; n],
            affect_dirty_mask: vec![0u32; n],
            affect_kinds: vec![[0u8; MAX_AFFECT]; n],
            active_user_ids: Vec::with_capacity(64),
            active_x: Vec::with_capacity(64),
            active_y: Vec::with_capacity(64),
            user_dense: vec![u16::MAX; n],
            active_npc_ids: Vec::with_capacity(128),
            active_npc_x: Vec::with_capacity(128),
            active_npc_y: Vec::with_capacity(128),
            npc_scratch: Vec::with_capacity(64),
        }
    }

    /// Rebuilds packed `u32` affect masks + active living player & NPC coordinates from `users` and `mobs`.
    pub fn sync_from_world(&mut self, users: &[UserSessionView], mobs: &[ServerMob]) {
        self.active_user_ids.clear();
        self.active_x.clear();
        self.active_y.clear();
        self.user_dense.fill(u16::MAX);
        let lim = self.affect_used_mask.len().min(users.len()).min(mobs.len());
        for c in 1..lim {
            self.sync_affects(c, &mobs[c].affect);
            if users[c].mode == USER_PLAY && mobs[c].mode != MOB_EMPTY {
                let di = self.active_user_ids.len() as u16;
                self.user_dense[c] = di;
                self.active_user_ids.push(c as u16);
                self.active_x.push(mobs[c].target_x);
                self.active_y.push(mobs[c].target_y);
            }
        }
        self.sync_npcs_from_mobs(mobs);
    }

    /// Rebuilds contiguous active-NPC coordinate vectors (`MAX_USER..mobs.len()`).
    pub fn sync_npcs_from_mobs(&mut self, mobs: &[ServerMob]) {
        self.active_npc_ids.clear();
        self.active_npc_x.clear();
        self.active_npc_y.clear();
        for (idx, m) in mobs.iter().enumerate().skip(MAX_USER) {
            if m.mode != MOB_EMPTY {
                self.active_npc_ids.push(idx as u16);
                self.active_npc_x.push(m.target_x);
                self.active_npc_y.push(m.target_y);
            }
        }
    }

    /// Syncs a single player's 32 affect kinds into `u32` occupancy bitmask + kind byte array.
    #[inline]
    pub fn sync_affects(&mut self, conn: usize, affects: &[Affect; MAX_AFFECT]) {
        if conn >= self.affect_used_mask.len() {
            return;
        }
        let mut mask = 0u32;
        let mut dirty = 0u32;
        let dst = &mut self.affect_kinds[conn];
        for (i, a) in affects.iter().enumerate() {
            dst[i] = a.kind;
            if a.kind != 0 {
                mask |= 1u32 << i;
                dirty |= 1u32 << i;
            } else if a.level != 0 || a.value != 0 || a.time != 0 {
                dirty |= 1u32 << i;
            }
        }
        self.affect_used_mask[conn] = mask;
        self.affect_dirty_mask[conn] = dirty;
    }

    /// Updates one affect slot (`0..32`) in `O(1)`.
    #[inline]
    pub fn update_affect(&mut self, conn: usize, slot: usize, kind: u8) {
        if conn >= self.affect_used_mask.len() || slot >= MAX_AFFECT {
            return;
        }
        self.affect_kinds[conn][slot] = kind;
        let bit = 1u32 << slot;
        if kind == 0 {
            self.affect_used_mask[conn] &= !bit;
        } else {
            self.affect_used_mask[conn] |= bit;
            self.affect_dirty_mask[conn] |= bit;
        }
    }

    /// Updates a player's active position in dense storage (`O(1)` when already active, swap-remove on despawn).
    #[inline]
    pub fn update_user_pos(&mut self, conn: usize, x: i32, y: i32, active: bool) {
        if conn == 0 || conn >= self.user_dense.len() {
            return;
        }
        let dense = self.user_dense[conn];
        if active {
            if dense == u16::MAX {
                let di = self.active_user_ids.len() as u16;
                self.user_dense[conn] = di;
                self.active_user_ids.push(conn as u16);
                self.active_x.push(x);
                self.active_y.push(y);
            } else {
                let idx = usize::from(dense);
                self.active_x[idx] = x;
                self.active_y[idx] = y;
            }
        } else if dense != u16::MAX {
            let idx = usize::from(dense);
            let last = self.active_user_ids.len() - 1;
            self.active_user_ids.swap_remove(idx);
            self.active_x.swap_remove(idx);
            self.active_y.swap_remove(idx);
            if idx < last {
                let moved = usize::from(self.active_user_ids[idx]);
                self.user_dense[moved] = idx as u16;
            }
            self.user_dense[conn] = u16::MAX;
        }
    }

    /// Finds matching `affect_type` slot or first empty slot via `u32` trailing-zero bitscan (`GetEmptyAffect`).
    #[must_use]
    #[inline]
    pub fn find_empty_affect(&self, conn: usize, affect_type: u8) -> i32 {
        if conn >= self.affect_used_mask.len() {
            return -1;
        }
        let used = self.affect_used_mask[conn];
        let mut m = used;
        let kinds = &self.affect_kinds[conn];
        while m != 0 {
            let s = m.trailing_zeros() as usize;
            if kinds[s] == affect_type {
                return s as i32;
            }
            m &= m - 1;
        }
        let free = !used;
        if free != 0 { free.trailing_zeros() as i32 } else { -1 }
    }

    /// Clears affect types in `RECOVERY_CLEAR_MASK` via active-slot bitscan and returns whether any cleared.
    #[inline]
    pub fn clear_recovery_affects(&mut self, conn: usize, affects: &mut [Affect; MAX_AFFECT]) -> bool {
        if conn >= self.affect_used_mask.len() {
            return false;
        }
        let mut m = self.affect_used_mask[conn];
        let mut cleared = false;
        while m != 0 {
            let s = m.trailing_zeros() as usize;
            let kind = self.affect_kinds[conn][s];
            if kind < 64 && ((RECOVERY_CLEAR_MASK >> kind) & 1) != 0 {
                affects[s].kind = 0;
                self.affect_kinds[conn][s] = 0;
                self.affect_used_mask[conn] &= !(1u32 << s);
                cleared = true;
            }
            m &= m - 1;
        }
        cleared
    }

    /// Dense contiguous branchless area count matching `get_user_in_area` (`WaterScroll` room occupancy check).
    #[must_use]
    #[inline]
    pub fn get_user_in_area(
        &self,
        mobs: &[ServerMob],
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        out_name: &mut [u8; NAME_LENGTH],
    ) -> i32 {
        let mut count = 0i32;
        let len = self.active_user_ids.len();
        for idx in 0..len {
            let tx = self.active_x[idx];
            let ty = self.active_y[idx];
            if tx >= x1 && tx <= x2 && ty >= y1 && ty <= y2 {
                let uid = usize::from(self.active_user_ids[idx]);
                out_name.copy_from_slice(&mobs[uid].mob.mob_name[..NAME_LENGTH]);
                count += 1;
            }
        }
        count
    }

    /// Clears all affect slots NOT in `MYSTERY_KEEP_AFFECT_MASK` via active-slot bitscan (`PedraMisteriosa`).
    #[inline]
    pub fn clear_non_mystery_affects(&mut self, conn: usize, affects: &mut [Affect; MAX_AFFECT]) {
        if conn >= self.affect_used_mask.len() {
            return;
        }
        let mut m = self.affect_used_mask[conn] | self.affect_dirty_mask[conn];
        while m != 0 {
            let s = m.trailing_zeros() as usize;
            let kind = self.affect_kinds[conn][s];
            if kind >= 64 || ((MYSTERY_KEEP_AFFECT_MASK >> kind) & 1) == 0 {
                affects[s] = Affect::default();
                self.affect_kinds[conn][s] = 0;
                self.affect_used_mask[conn] &= !(1u32 << s);
                self.affect_dirty_mask[conn] &= !(1u32 << s);
            }
            m &= m - 1;
        }
    }

    /// Collects active NPCs in `[x1, x2) x [y1, y2)` sorted by `(x, y)` to match column-major grid scans.
    #[inline]
    pub fn collect_npcs_in_rect_sorted(&mut self, x1: i32, y1: i32, x2: i32, y2: i32) -> &[(i32, i32, u16)] {
        self.npc_scratch.clear();
        let len = self.active_npc_ids.len();
        for idx in 0..len {
            let nx = self.active_npc_x[idx];
            let ny = self.active_npc_y[idx];
            if nx >= x1 && nx < x2 && ny >= y1 && ny < y2 {
                self.npc_scratch.push((nx, ny, self.active_npc_ids[idx]));
            }
        }
        self.npc_scratch.sort_unstable();
        &self.npc_scratch
    }
}
