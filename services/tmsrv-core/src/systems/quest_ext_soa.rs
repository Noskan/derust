//! `QuestExtSoA`: O(1)/O(popcount) u64 carry bitmask accelerators for Kingdom & Special quests.

use dbsrv_core::protocol::types::Item;

use crate::systems::world_quest_soa::WorldQuestSoA;
use crate::tables::{MAX_CARRY, MAX_USER};

const USABLE_SLOTS: usize = MAX_CARRY - 4; // 60
const MAP_MASK_3X2: u64 = (1u64 << 0) | (1u64 << 1) | (1u64 << 9) | (1u64 << 10) | (1u64 << 18) | (1u64 << 19);

/// Packed per-connection `u64` item-category masks over `Carry[0..60]`.
#[derive(Debug, Clone)]
pub struct QuestExtSoA {
    pub sapphire_697_mask: Vec<u64>,
    pub sapphire_4131_mask: Vec<u64>,
    pub retorno_3336_mask: Vec<u64>,
}

impl Default for QuestExtSoA {
    fn default() -> Self {
        Self::new()
    }
}

impl QuestExtSoA {
    /// Allocates `QuestExtSoA` sized to `MAX_USER`.
    #[must_use]
    pub fn new() -> Self {
        Self::with_capacity(MAX_USER)
    }

    /// Allocates `QuestExtSoA` sized to `cap` (clamped to `MAX_USER`).
    #[must_use]
    pub fn with_capacity(cap: usize) -> Self {
        let n = cap.min(MAX_USER);
        Self {
            sapphire_697_mask: vec![0u64; n],
            sapphire_4131_mask: vec![0u64; n],
            retorno_3336_mask: vec![0u64; n],
        }
    }

    /// Rebuilds all category masks for `conn` from `carry`.
    #[inline]
    pub fn sync_carry(&mut self, conn: usize, carry: &[Item; MAX_CARRY]) {
        if conn >= self.sapphire_697_mask.len() {
            return;
        }
        let (mut m697, mut m4131, mut mret) = (0u64, 0u64, 0u64);
        for (i, it) in carry.iter().take(USABLE_SLOTS).enumerate() {
            match it.index {
                697 => m697 |= 1u64 << i,
                4131 => m4131 |= 1u64 << i,
                3336 => mret |= 1u64 << i,
                _ => {}
            }
        }
        self.sapphire_697_mask[conn] = m697;
        self.sapphire_4131_mask[conn] = m4131;
        self.retorno_3336_mask[conn] = mret;
    }

    /// Updates a single carry slot `0..60` in O(1).
    #[inline]
    pub fn update_carry_slot(&mut self, conn: usize, slot: usize, idx: i16) {
        if conn >= self.sapphire_697_mask.len() || slot >= USABLE_SLOTS {
            return;
        }
        let bit = 1u64 << slot;
        self.sapphire_697_mask[conn] &= !bit;
        self.sapphire_4131_mask[conn] &= !bit;
        self.retorno_3336_mask[conn] &= !bit;
        match idx {
            697 => self.sapphire_697_mask[conn] |= bit,
            4131 => self.sapphire_4131_mask[conn] |= bit,
            3336 => self.retorno_3336_mask[conn] |= bit,
            _ => {}
        }
    }

    /// Returns `(total_sapphire_value, has_retorno_hab)` in O(1) via popcount.
    #[must_use]
    #[inline]
    pub fn count_sapphires(&self, conn: usize, carry: &[Item; MAX_CARRY]) -> (i32, bool) {
        if conn >= self.sapphire_697_mask.len() {
            return (0, false);
        }
        let um = WorldQuestSoA::usable_mask(carry);
        let c697 = (self.sapphire_697_mask[conn] & um).count_ones() as i32;
        let c4131 = (self.sapphire_4131_mask[conn] & um).count_ones() as i32;
        let has_ret = (self.retorno_3336_mask[conn] & um) != 0;
        (c697 + c4131 * 10, has_ret)
    }

    /// Counts Arzan snow-imp materials `1721..=1725` via O(popcount) scan.
    #[must_use]
    #[inline]
    pub fn count_arzan_materials(&self, wq: &WorldQuestSoA, conn: usize, carry: &[Item; MAX_CARRY]) -> [i32; 5] {
        let mut out = [0i32; 5];
        let mut m = wq.carry_nonempty_mask.get(conn).copied().unwrap_or(0) & WorldQuestSoA::usable_mask(carry);
        if m == 0 {
            return out;
        }
        let ids = &wq.carry_ids[conn];
        while m != 0 {
            let slot = m.trailing_zeros() as usize;
            let idx = ids[slot];
            if (1721..=1725).contains(&idx) {
                out[(idx - 1721) as usize] += 1;
            }
            m &= m - 1;
        }
        out
    }

    /// Counts distinct Sephira stones `1744..=1751` (`0..=8`) via O(popcount) bitmask.
    #[must_use]
    #[inline]
    pub fn count_sephira_stones(&self, wq: &WorldQuestSoA, conn: usize, carry: &[Item; MAX_CARRY]) -> usize {
        let mut m = wq.carry_nonempty_mask.get(conn).copied().unwrap_or(0) & WorldQuestSoA::usable_mask(carry);
        let mut seen = 0u8;
        if m == 0 {
            return 0;
        }
        let ids = &wq.carry_ids[conn];
        while m != 0 {
            let slot = m.trailing_zeros() as usize;
            let idx = ids[slot];
            if (1744..=1751).contains(&idx) {
                seen |= 1u8 << (idx - 1744);
            }
            m &= m - 1;
        }
        seen.count_ones() as usize
    }

    /// Finds first slot of each crystal `421..=427` in `O(popcount)` (`None` if not present).
    #[must_use]
    #[inline]
    pub fn find_7_crystals(&self, wq: &WorldQuestSoA, conn: usize, carry: &[Item; MAX_CARRY]) -> [Option<usize>; 7] {
        let mut out = [None; 7];
        let mut m = wq.carry_nonempty_mask.get(conn).copied().unwrap_or(0) & WorldQuestSoA::usable_mask(carry);
        if m == 0 {
            return out;
        }
        let ids = &wq.carry_ids[conn];
        while m != 0 {
            let slot = m.trailing_zeros() as usize;
            let idx = ids[slot];
            if (421..=427).contains(&idx) {
                let k = (idx - 421) as usize;
                if out[k].is_none() {
                    out[k] = Some(slot);
                }
            }
            m &= m - 1;
        }
        out
    }

    /// Finds first slot of each element stone `5334..=5337` in `O(popcount)`.
    #[must_use]
    #[inline]
    pub fn find_element_stones(
        &self,
        wq: &WorldQuestSoA,
        conn: usize,
        carry: &[Item; MAX_CARRY],
    ) -> [Option<usize>; 4] {
        let mut out = [None; 4];
        let mut m = wq.carry_nonempty_mask.get(conn).copied().unwrap_or(0) & WorldQuestSoA::usable_mask(carry);
        if m == 0 {
            return out;
        }
        let ids = &wq.carry_ids[conn];
        while m != 0 {
            let slot = m.trailing_zeros() as usize;
            let idx = ids[slot];
            if (5334..=5337).contains(&idx) {
                let k = (idx - 5334) as usize;
                if out[k].is_none() {
                    out[k] = Some(slot);
                }
            }
            m &= m - 1;
        }
        out
    }

    /// Finds first `3x2` treasure-map origin `i` (`carry[i..]` matching `788,789 / +9:790,791 / +18:792,793`).
    #[must_use]
    #[inline]
    pub fn find_treasure_map_origin(
        &self,
        wq: &WorldQuestSoA,
        conn: usize,
        carry: &[Item; MAX_CARRY],
    ) -> Option<usize> {
        let mut full_mask = wq.carry_nonempty_mask.get(conn).copied().unwrap_or(0);
        for (bit, it) in carry.iter().enumerate().skip(USABLE_SLOTS) {
            if it.index != 0 {
                full_mask |= 1u64 << bit;
            }
        }
        for i in 0..=44 {
            let need = MAP_MASK_3X2 << i;
            if (full_mask & need) == need
                && carry[i].index == 788
                && carry[i + 1].index == 789
                && carry[i + 9].index == 790
                && carry[i + 10].index == 791
                && carry[i + 18].index == 792
                && carry[i + 19].index == 793
            {
                return Some(i);
            }
        }
        None
    }
}
