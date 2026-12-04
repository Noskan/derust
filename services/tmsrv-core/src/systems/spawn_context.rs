//! Mutable spawn world context (`SpawnContext`) extracted from `spawn_soa.rs`.

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::account_types::Mob;

use crate::dispatch::DispatchWorld;
use crate::entities::MobPosSoA;
use crate::loaders::runtime_files::MobMercEntry;
use crate::systems::sim_soa::SimTickSoA;
use crate::systems::spawn_soa::{CastleZakumState, NpcGenRuntime, SpawnSoA, WarTowerState};
use crate::tables::spell::SpellTable;
use crate::tables::{MAX_NPCGENERATOR, MAX_USER, MOB_EMPTY};
use crate::world::terrain::AttributeMap;

/// Mutable world context shared across Slice 7/8 spawn, WarTower, and CastleZakum routines.
pub struct SpawnContext<'a, 'w> {
    pub world: &'a mut DispatchWorld<'w>,
    pub attr: &'a AttributeMap,
    pub spells: &'a SpellTable,
    pub summon_table: &'a [Mob],
    pub npc_gen: &'a mut [NpcGenRuntime],
    pub mob_merc: &'a [MobMercEntry],
    pub guild_info: &'a mut [GuildInfo],
    pub guild_imposto_id: &'a mut [usize],
    pub empty_mob_cursor: &'a mut usize,
    pub war_tower: &'a mut WarTowerState,
    pub castle_zakum: &'a mut CastleZakumState,
    pub sec_counter: u32,
    pub br_state: i32,
    pub rvr_state: i32,
    pub mob_pos_soa: Option<&'a mut MobPosSoA>,
    pub sim_soa: Option<&'a mut SimTickSoA>,
    pub spawn_soa: Option<&'a mut SpawnSoA>,
    pub rng: &'a mut W2Rng,
}

impl SpawnContext<'_, '_> {
    /// Syncs SoA mirrors after mutating `world.mobs[idx]`.
    #[inline]
    pub fn sync_mob_slot(&mut self, idx: usize) {
        let gen_val = self.world.mobs.get(idx).map_or(-1, |m| {
            if let Some(ps) = self.mob_pos_soa.as_deref_mut() {
                ps.sync_slot(idx, m);
            }
            if idx < MAX_USER
                && let Some(b) = self.world.soa.as_deref_mut()
            {
                b.set_pos(idx, m.target_x, m.target_y);
                b.set_clan(idx, m.mob.clan);
            }
            if let Some(ss) = self.sim_soa.as_deref_mut()
                && idx < ss.affect_active_mask.len()
            {
                ss.affect_active_mask[idx] = SimTickSoA::compute_affect_mask(m);
            }
            m.generate_index
        });
        if let Some(sp) = self.spawn_soa.as_deref_mut()
            && idx < self.world.mobs.len()
        {
            if self.world.mobs[idx].mode == MOB_EMPTY {
                sp.mark_deleted(idx, gen_val);
            } else {
                sp.mark_spawned(idx, gen_val);
            }
        }
    }

    #[inline]
    pub fn set_gen_count(&mut self, gen_idx: usize, val: i32) {
        if let Some(rt) = self.npc_gen.get_mut(gen_idx) {
            rt.entry.current_num_mob = val;
        }
        if let Some(sp) = self.spawn_soa.as_deref_mut() {
            sp.set_gen_count(gen_idx, val);
        }
    }

    #[inline]
    pub fn max_npc_gen(&self) -> usize {
        self.npc_gen.len().min(MAX_NPCGENERATOR)
    }
}
