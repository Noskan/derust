//! Contiguous SoA spawn/timer worklists, `u64` free-NPC bitsets, and [`SpawnSink`] boundaries.

use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::entities::ServerMob;
use crate::loaders::npc_gen::NpcGenEntry;
pub use crate::systems::spawn_context::SpawnContext;
use crate::tables::mob_killed_tables::{RVRTORRE_1, RVRTORRE_2};
use crate::tables::spawn_tables::{GTORRE, MAX_CASTLE_QUEST};
use crate::tables::{MAX_CARRY, MAX_MOB, MAX_NPCGENERATOR, MAX_PARTY, MAX_USER, MOB_EMPTY, NAME_LENGTH};
use crate::world::grid::MobGrid;

/// Simulation boundary sink extending [`DispatchSink`] for Slice 7 subsystems.
pub trait SpawnSink: DispatchSink {
    fn on_remove_party(&mut self, conn: usize);
    fn on_clear_area(&mut self, x1: i32, y1: i32, x2: i32, y2: i32);
    fn on_put_item(&mut self, conn: usize, item: &Item, stack: bool) -> bool;
    fn on_update_item(&mut self, gate_id: usize, state: i32, height: &mut i32) -> i32;
    fn on_mob_killed(&mut self, target: usize, attacker: usize, pos_x: i32, pos_y: i32);
    fn on_tm_reject(&mut self, reason: &str);
    fn on_db_send_guild_info(&mut self, pkt: &[u8]);
    fn on_log(&mut self, msg: &str);
    fn on_read_mob_template(&mut self, mob_name: &[u8], dir: &[u8]) -> Option<Mob>;
}

/// Runtime generator entry bundling `NPCGener` config and cached leader/follower templates.
#[derive(Debug, Clone)]
pub struct NpcGenRuntime {
    pub entry: NpcGenEntry,
    pub leader: Mob,
    pub follower: Mob,
}

/// Guild War Tower global state (`CWarTower.cpp`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WarTowerState {
    pub newbie_event_server: i32,
    pub gtorre_hour: i32,
    pub gtorre_state: i32,
    pub gtorre_guild: i32,
}

/// Single parsed entry from `CastleQuest.txt` (`STRUCT_CASTLEQUEST`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastleQuestEntry {
    pub mob_initial: i32,
    pub mob_end: i32,
    pub boss: [i32; 2],
    pub prize: [Item; MAX_CARRY],
    pub coin_prize: i32,
    pub exp_prize: [i32; 6],
    pub party_prize: bool,
    pub quest_time: i32,
}

impl Default for CastleQuestEntry {
    fn default() -> Self {
        Self {
            mob_initial: 0,
            mob_end: 0,
            boss: [0; 2],
            prize: [Item::empty(); MAX_CARRY],
            coin_prize: 0,
            exp_prize: [0; 6],
            party_prize: false,
            quest_time: 0,
        }
    }
}

/// Runtime state of the Castle Zakum dungeon quest (`CCastleZakum.cpp`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastleZakumState {
    pub quests: Vec<CastleQuestEntry>,
    pub clear: i32,
    pub time: i32,
    pub level: i32,
    pub party: [i32; MAX_PARTY + 1],
    pub leader_name: [u8; NAME_LENGTH],
}

impl Default for CastleZakumState {
    fn default() -> Self {
        Self {
            quests: Vec::with_capacity(MAX_CASTLE_QUEST),
            clear: 0,
            time: -1,
            level: -1,
            party: [0; MAX_PARTY + 1],
            leader_name: [0; NAME_LENGTH],
        }
    }
}

/// L1-cache-dense free-slot bitset and active NPC list eliminating 29K sparse slot scans.
#[derive(Debug, Clone, Default)]
pub struct SpawnSoA {
    pub free_npc_mask: Vec<u64>,
    pub active_npcs: Vec<u16>,
    pub gtorre_slots: Vec<u16>,
    pub rvr_tower_slots: Vec<u16>,
    pub gen_index: Vec<i32>,
    pub gen_current_num: Vec<i32>,
}

impl SpawnSoA {
    /// Allocates SoA spawn tables for `max_mobs` slots.
    #[must_use]
    pub fn with_capacity(max_mobs: usize) -> Self {
        let words = max_mobs.div_ceil(64);
        Self {
            free_npc_mask: vec![0u64; words],
            active_npcs: Vec::with_capacity(256),
            gtorre_slots: Vec::with_capacity(4),
            rvr_tower_slots: Vec::with_capacity(4),
            gen_index: vec![-1; max_mobs],
            gen_current_num: vec![0; MAX_NPCGENERATOR],
        }
    }

    #[inline]
    pub fn set_gen_count(&mut self, gen_idx: usize, val: i32) {
        if let Some(slot) = self.gen_current_num.get_mut(gen_idx) {
            *slot = val;
        }
    }

    /// Resets `SpawnSoA` to all-empty NPC slots (`MAX_USER..MAX_MOB`) in O(words) without scanning `mobs`.
    pub fn reset_empty(&mut self, max_mobs: usize) {
        let limit = MAX_MOB.min(max_mobs);
        let words = max_mobs.div_ceil(64);
        if self.free_npc_mask.len() < words {
            self.free_npc_mask.resize(words, 0);
        }
        self.free_npc_mask.fill(0);
        for (idx_word, slot) in self
            .free_npc_mask
            .iter_mut()
            .enumerate()
            .take(limit.div_ceil(64))
            .skip(MAX_USER >> 6)
        {
            let base = idx_word << 6;
            let mut mask = !0u64;
            if base < MAX_USER {
                mask &= !0u64 << (MAX_USER - base);
            }
            if base + 64 > limit {
                mask &= (1u64 << (limit - base)) - 1;
            }
            *slot = mask;
        }
        self.gen_index.clear();
        self.gen_index.resize(max_mobs, 0);
        self.gen_current_num.clear();
        self.gen_current_num.resize(MAX_NPCGENERATOR, 0);
        self.active_npcs.clear();
        self.gtorre_slots.clear();
        self.rvr_tower_slots.clear();
    }

    #[inline]
    fn update_tracked_vec(vec: &mut Vec<u16>, id: u16, active: bool) {
        if active {
            if !vec.contains(&id) {
                vec.push(id);
            }
        } else if let Some(pos) = vec.iter().position(|&x| x == id) {
            vec.swap_remove(pos);
        }
    }

    #[inline]
    fn sync_tracked_slots(&mut self, idx: usize, gen_idx: i32) {
        if idx < MAX_USER {
            return;
        }
        let id = idx as u16;
        Self::update_tracked_vec(&mut self.gtorre_slots, id, gen_idx == GTORRE as i32);
        Self::update_tracked_vec(
            &mut self.rvr_tower_slots,
            id,
            gen_idx == RVRTORRE_1 || gen_idx == RVRTORRE_2,
        );
    }

    /// Rebuilds bitset & active list from `mobs`.
    pub fn sync_from_world(&mut self, mobs: &[ServerMob]) {
        let words = mobs.len().div_ceil(64);
        self.free_npc_mask.clear();
        self.free_npc_mask.resize(words, 0);
        self.gen_index.clear();
        self.gen_index.resize(mobs.len(), -1);
        self.active_npcs.clear();
        self.gtorre_slots.clear();
        self.rvr_tower_slots.clear();

        for (idx, mob) in mobs.iter().enumerate() {
            self.gen_index[idx] = mob.generate_index;
            if idx < MAX_USER {
                continue;
            }
            if mob.generate_index == GTORRE as i32 {
                self.gtorre_slots.push(idx as u16);
            }
            if mob.generate_index == RVRTORRE_1 || mob.generate_index == RVRTORRE_2 {
                self.rvr_tower_slots.push(idx as u16);
            }
            if mob.mode == MOB_EMPTY {
                self.free_npc_mask[idx >> 6] |= 1u64 << (idx & 63);
            } else {
                self.active_npcs.push(idx as u16);
            }
        }
    }

    #[inline]
    pub fn mark_spawned(&mut self, idx: usize, gen_idx: i32) {
        if idx < self.gen_index.len() {
            self.gen_index[idx] = gen_idx;
        }
        if idx >= MAX_USER {
            self.sync_tracked_slots(idx, gen_idx);
            let w = idx >> 6;
            if w < self.free_npc_mask.len() {
                self.free_npc_mask[w] &= !(1u64 << (idx & 63));
            }
            let id = idx as u16;
            if !self.active_npcs.contains(&id) {
                self.active_npcs.push(id);
            }
        }
    }

    #[inline]
    pub fn mark_deleted(&mut self, idx: usize, new_gen: i32) {
        if idx < self.gen_index.len() {
            self.gen_index[idx] = new_gen;
        }
        if idx >= MAX_USER {
            self.sync_tracked_slots(idx, new_gen);
            let w = idx >> 6;
            if w < self.free_npc_mask.len() {
                self.free_npc_mask[w] |= 1u64 << (idx & 63);
            }
            let id = idx as u16;
            if let Some(pos) = self.active_npcs.iter().position(|&x| x == id) {
                self.active_npcs.swap_remove(pos);
            }
        }
    }

    #[inline]
    fn find_first_set_in_range(&self, start: usize, end: usize) -> Option<usize> {
        if start >= end {
            return None;
        }
        let w_start = start >> 6;
        let w_end = (end - 1) >> 6;
        if w_start >= self.free_npc_mask.len() {
            return None;
        }
        let max_w = w_end.min(self.free_npc_mask.len() - 1);
        for (w, &mask_word) in self.free_npc_mask.iter().enumerate().take(max_w + 1).skip(w_start) {
            let mut word = mask_word;
            if w == w_start {
                word &= !0u64 << (start & 63);
            }
            if w == w_end && (end & 63) != 0 {
                word &= (1u64 << (end & 63)) - 1;
            }
            if word != 0 {
                return Some((w << 6) + word.trailing_zeros() as usize);
            }
        }
        None
    }

    /// Finds the next free NPC slot matching `Server.cpp::GetEmptyNPCMob` wraparound semantics.
    pub fn find_empty_npc(&self, mobs_len: usize, cursor: &mut usize) -> usize {
        let limit = MAX_MOB.min(mobs_len);
        if limit <= MAX_USER {
            return 0;
        }
        if *cursor >= limit {
            *cursor = MAX_USER;
        }
        let cur = (*cursor).max(MAX_USER);
        if let Some(found) = self.find_first_set_in_range(cur, limit) {
            *cursor = found;
            return found;
        }
        if cur > MAX_USER
            && let Some(found) = self.find_first_set_in_range(MAX_USER + 1, cur)
        {
            *cursor = found;
            return found;
        }
        0
    }

    /// Scans a rectangle on `grid` row-major with 8-wide zero-skip SIMD, returning `(x, y, mob)` sorted by `(x, y)`.
    pub fn scan_rect_npcs(
        grid: &MobGrid,
        mobs_len: usize,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        out: &mut Vec<(i32, i32, usize)>,
    ) {
        out.clear();
        for y in y0..=y1 {
            if let Some(row) = grid.row_slice(y, x0, x1 + 1) {
                let (chunks, rem) = row.as_chunks::<8>();
                for (ci, c) in chunks.iter().enumerate() {
                    if (c[0] | c[1] | c[2] | c[3] | c[4] | c[5] | c[6] | c[7]) == 0 {
                        continue;
                    }
                    let base = x0 + (ci as i32) * 8;
                    for (lane, &cell) in c.iter().enumerate() {
                        let mob = usize::from(cell);
                        if mob >= MAX_USER && mob < mobs_len {
                            out.push((base + lane as i32, y, mob));
                        }
                    }
                }
                let base = x0 + (chunks.len() as i32) * 8;
                for (lane, &cell) in rem.iter().enumerate() {
                    let mob = usize::from(cell);
                    if mob >= MAX_USER && mob < mobs_len {
                        out.push((base + lane as i32, y, mob));
                    }
                }
            }
        }
        out.sort_unstable_by_key(|&(x, y, _)| (x, y));
    }
}
