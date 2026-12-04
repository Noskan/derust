//! Contiguous SoA tick worklists, SIMD affect bitmasks, and [`SimTickSink`] boundary traits.

use dbsrv_core::prng::W2Rng;

use crate::dispatch::{DispatchSink, DispatchWorld};
use crate::entities::{MobPosSoA, ServerMob};
use crate::loaders::npc_gen::NpcGenEntry;
use crate::packets::MsgAttack;
use crate::tables::spell::SpellTable;
use crate::tables::{MAX_AFFECT, MAX_USER, MOB_COMBAT, MOB_EMPTY};
use crate::world::terrain::AttributeMap;

/// Simulation boundary sink extending [`DispatchSink`] for `AffectSystem` & `MobAISystem`.
pub trait SimTickSink: DispatchSink {
    fn on_finish_castle_war(&mut self);
    fn on_clear_crown(&mut self, conn: usize);
    fn on_process_client_message(&mut self, conn: usize, msg: &[u8], is_server: bool);
    fn on_set_battle(&mut self, mob: usize, target: usize);
    fn on_mob_killed(&mut self, target: usize, attacker: usize, pos_x: i32, pos_y: i32);
    fn on_mob_attack(&mut self, attacker: usize, msg: &MsgAttack);
    fn on_log(&mut self, msg: &str);
    fn on_debug_attack_in_village(&mut self, _attacker: usize, _target: usize) {}
    fn on_debug_out_of_half(&mut self, _attacker: usize, _target_backup: usize, _target: usize) {}
}

/// Cache-dense tick worklists & SIMD bitmasks eliminating O(MAX_MOB) sparse scans.
#[derive(Debug, Clone, Default)]
pub struct SimTickSoA {
    pub active_npcs_by_mod6: [Vec<u16>; 6],
    pub combat_npcs_by_mod4: [Vec<u16>; 4],
    pub combat_clan4_npcs: Vec<u16>,
    pub affect_active_mask: Vec<u32>,
}

impl SimTickSoA {
    /// Pre-allocates tick worklists sized for `max_mobs` slots.
    #[must_use]
    pub fn with_capacity(max_mobs: usize) -> Self {
        Self {
            active_npcs_by_mod6: std::array::from_fn(|_| Vec::with_capacity(64)),
            combat_npcs_by_mod4: std::array::from_fn(|_| Vec::with_capacity(64)),
            combat_clan4_npcs: Vec::with_capacity(32),
            affect_active_mask: vec![0u32; max_mobs],
        }
    }

    /// Computes active 32-slot affect bitmask for a single mob using chunked scans.
    #[must_use]
    #[inline]
    pub fn compute_affect_mask(mob: &ServerMob) -> u32 {
        let mut mask = 0u32;
        let (chunks, rem) = mob.affect.as_chunks::<8>();
        for (ci, chunk) in chunks.iter().enumerate() {
            let mut any = 0u8;
            for a in chunk {
                any |= a.kind;
            }
            if any == 0 {
                continue;
            }
            let base = ci * 8;
            for (lane, a) in chunk.iter().enumerate() {
                if a.kind > 0 {
                    mask |= 1u32 << (base + lane);
                }
            }
        }
        let base = chunks.len() * 8;
        for (lane, a) in rem.iter().enumerate() {
            if a.kind > 0 && (base + lane) < MAX_AFFECT {
                mask |= 1u32 << (base + lane);
            }
        }
        mask
    }

    /// Rebuilds all dense NPC tick lanes and affect bitmasks from `mobs`.
    pub fn sync_from_world(&mut self, mobs: &[ServerMob]) {
        for v in &mut self.active_npcs_by_mod6 {
            v.clear();
        }
        for v in &mut self.combat_npcs_by_mod4 {
            v.clear();
        }
        self.combat_clan4_npcs.clear();
        if self.affect_active_mask.len() < mobs.len() {
            self.affect_active_mask.resize(mobs.len(), 0);
        } else {
            self.affect_active_mask[..mobs.len()].fill(0);
        }

        for (idx, mob) in mobs.iter().enumerate() {
            self.affect_active_mask[idx] = Self::compute_affect_mask(mob);
            if idx < MAX_USER || mob.mode == MOB_EMPTY {
                continue;
            }
            let id = idx as u16;
            self.active_npcs_by_mod6[idx % 6].push(id);
            if mob.mode == MOB_COMBAT {
                self.combat_npcs_by_mod4[idx % 4].push(id);
                if mob.mob.clan == 4 {
                    self.combat_clan4_npcs.push(id);
                }
            }
        }
    }

    /// Marks affect slot `slot` active for mob `idx`.
    #[inline]
    pub fn set_affect_bit(&mut self, idx: usize, slot: usize) {
        if idx < self.affect_active_mask.len() && slot < MAX_AFFECT {
            self.affect_active_mask[idx] |= 1u32 << slot;
        }
    }

    /// Clears affect slot `slot` for mob `idx`.
    #[inline]
    pub fn clear_affect_bit(&mut self, idx: usize, slot: usize) {
        if idx < self.affect_active_mask.len() && slot < MAX_AFFECT {
            self.affect_active_mask[idx] &= !(1u32 << slot);
        }
    }

    /// Removes NPC `idx` from combat-only SoA lanes when it transitions back to `MOB_PEACE`.
    #[inline]
    pub fn remove_from_combat(&mut self, idx: usize) {
        if idx < MAX_USER {
            return;
        }
        let id = idx as u16;
        self.combat_npcs_by_mod4[idx % 4].retain(|&x| x != id);
        self.combat_clan4_npcs.retain(|&x| x != id);
    }
}

/// Mutable world simulation context shared across Slice 6 tick routines.
pub struct SimContext<'a, 'w> {
    pub world: &'a mut DispatchWorld<'w>,
    pub spells: &'a SpellTable,
    pub attr: &'a AttributeMap,
    pub npc_gen: &'a [NpcGenEntry],
    pub valid_guild: i32,
    pub guild_zone4_charge_guild: &'a mut i32,
    pub guild_zone4_charge_clan: &'a mut i32,
    pub pista6_mob_count: &'a mut i32,
    pub mob_pos_soa: Option<&'a mut MobPosSoA>,
    pub sim_soa: Option<&'a mut SimTickSoA>,
    pub rng: &'a mut W2Rng,
}

impl SimContext<'_, '_> {
    /// Syncs `MobPosSoA` & `BroadcastSoA` after mutating `world.mobs[idx]`.
    #[inline]
    pub fn sync_mob_slot(&mut self, idx: usize) {
        if let Some(m) = self.world.mobs.get(idx) {
            if let Some(ps) = self.mob_pos_soa.as_deref_mut() {
                ps.sync_slot(idx, m);
            }
            if idx < MAX_USER
                && let Some(b) = self.world.soa.as_deref_mut()
            {
                b.set_pos(idx, m.target_x, m.target_y);
                b.set_clan(idx, m.mob.clan);
            }
        }
    }
}
