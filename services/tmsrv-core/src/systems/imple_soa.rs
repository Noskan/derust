//! Cache-dense Structure-of-Arrays indices for Slice 25 (`server/tmsrv/systems/imple.cpp`).
//!
//! Replaces `O(MAX_MOB)` (`11,800`–`12,799` slots), `O(MAX_ITEM)` (`5,000` slots),
//! and `O(MAX_USER)` (`1,000` slots) sparse linear scans in `+kill`, `+killkefra`,
//! `+gift`, `+set closearmia/openarmia`, and `+saveall` with contiguous packed vectors.

use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::{MAX_ITEM, MAX_MOB, MAX_USER, NAME_LENGTH, USER_PLAY};

/// Computes 64-bit FNV-1a digest over the NUL-terminated prefix of a fixed name buffer.
#[inline]
#[must_use]
pub fn fnv1a_cstr_name(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in cstr_bytes(bytes) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Packed ascending-ID indices for active players, named mobs/NPCs, generated bosses, and ground items.
#[derive(Debug, Clone, Default)]
pub struct ImpleSoA {
    pub active_play_users: Vec<u16>,
    pub named_user_ids: Vec<u16>,
    pub named_user_hashes: Vec<u64>,
    pub named_user_names: Vec<[u8; NAME_LENGTH]>,
    pub named_npc_ids: Vec<u16>,
    pub named_npc_hashes: Vec<u64>,
    pub named_npc_names: Vec<[u8; NAME_LENGTH]>,
    pub gen_npc_ids: Vec<u16>,
    pub gen_npc_idx: Vec<i16>,
    pub active_item_ids: Vec<u16>,
    pub active_item_sindex: Vec<i16>,
}

impl ImpleSoA {
    /// Pre-allocates dense worklist capacity without allocating unused tail slots.
    #[must_use]
    pub fn new() -> Self {
        Self {
            active_play_users: Vec::with_capacity(64),
            named_user_ids: Vec::with_capacity(64),
            named_user_hashes: Vec::with_capacity(64),
            named_user_names: Vec::with_capacity(64),
            named_npc_ids: Vec::with_capacity(256),
            named_npc_hashes: Vec::with_capacity(256),
            named_npc_names: Vec::with_capacity(256),
            gen_npc_ids: Vec::with_capacity(256),
            gen_npc_idx: Vec::with_capacity(256),
            active_item_ids: Vec::with_capacity(128),
            active_item_sindex: Vec::with_capacity(128),
        }
    }

    /// Rebuilds all dense indices in strict ascending slot order from world arrays.
    pub fn sync_from_world(&mut self, users: &[UserSessionView], mobs: &[ServerMob], items: &[GroundItem]) {
        self.active_play_users.clear();
        self.named_user_ids.clear();
        self.named_user_hashes.clear();
        self.named_user_names.clear();
        let user_limit = MAX_USER.min(users.len());
        for (i, u) in users.iter().enumerate().take(user_limit) {
            if u.mode == USER_PLAY {
                self.active_play_users.push(i as u16);
            }
        }

        let mob_user_limit = MAX_USER.min(mobs.len());
        for (i, m) in mobs.iter().enumerate().take(mob_user_limit).skip(1) {
            if m.mob.mob_name[0] != 0 {
                self.named_user_ids.push(i as u16);
                self.named_user_hashes.push(fnv1a_cstr_name(&m.mob.mob_name));
                self.named_user_names.push(m.mob.mob_name);
            }
        }

        self.named_npc_ids.clear();
        self.named_npc_hashes.clear();
        self.named_npc_names.clear();
        self.gen_npc_ids.clear();
        self.gen_npc_idx.clear();
        let npc_limit = MAX_MOB.min(mobs.len());
        for (i, m) in mobs.iter().enumerate().take(npc_limit).skip(MAX_USER) {
            if m.mob.mob_name[0] != 0 {
                self.named_npc_ids.push(i as u16);
                self.named_npc_hashes.push(fnv1a_cstr_name(&m.mob.mob_name));
                self.named_npc_names.push(m.mob.mob_name);
            }
            if m.generate_index != 0 {
                self.gen_npc_ids.push(i as u16);
                self.gen_npc_idx.push(m.generate_index as i16);
            }
        }

        self.active_item_ids.clear();
        self.active_item_sindex.clear();
        let item_limit = MAX_ITEM.min(items.len());
        for (i, it) in items.iter().enumerate().take(item_limit) {
            if it.item.index != 0 {
                self.active_item_ids.push(i as u16);
                self.active_item_sindex.push(it.item.index);
            }
        }
    }

    /// Updates a user mob's name inside the dense user-name index (for `+name` / `+read`).
    pub fn update_user_mob_name(&mut self, conn: usize, name: &[u8; NAME_LENGTH]) {
        if conn == 0 || conn >= MAX_USER {
            return;
        }
        let id = conn as u16;
        let present = name[0] != 0;
        let hash = if present { fnv1a_cstr_name(name) } else { 0 };
        match self.named_user_ids.binary_search(&id) {
            Ok(pos) => {
                if present {
                    self.named_user_hashes[pos] = hash;
                    self.named_user_names[pos] = *name;
                } else {
                    self.named_user_ids.remove(pos);
                    self.named_user_hashes.remove(pos);
                    self.named_user_names.remove(pos);
                }
            }
            Err(pos) if present => {
                self.named_user_ids.insert(pos, id);
                self.named_user_hashes.insert(pos, hash);
                self.named_user_names.insert(pos, *name);
            }
            Err(_) => {}
        }
    }

    /// Updates a single ground-item slot's `sIndex` in `active_item_ids`.
    pub fn update_item_index(&mut self, gate: usize, sindex: i16) {
        if gate >= MAX_ITEM {
            return;
        }
        let id = gate as u16;
        match self.active_item_ids.binary_search(&id) {
            Ok(pos) => {
                if sindex != 0 {
                    self.active_item_sindex[pos] = sindex;
                } else {
                    self.active_item_ids.remove(pos);
                    self.active_item_sindex.remove(pos);
                }
            }
            Err(pos) if sindex != 0 => {
                self.active_item_ids.insert(pos, id);
                self.active_item_sindex.insert(pos, sindex);
            }
            Err(_) => {}
        }
    }

    /// Finds first `i in 1..MAX_MOB` whose NUL-terminated `mob_name` equals `needle` (`+gift`).
    #[must_use]
    pub fn find_first_mob_by_name(&self, needle: &[u8]) -> Option<usize> {
        let target_h = fnv1a_cstr_name(needle);
        for (pos, &h) in self.named_user_hashes.iter().enumerate() {
            if h == target_h && cstr_bytes(&self.named_user_names[pos]) == needle {
                return Some(usize::from(self.named_user_ids[pos]));
            }
        }
        for (pos, &h) in self.named_npc_hashes.iter().enumerate() {
            if h == target_h && cstr_bytes(&self.named_npc_names[pos]) == needle {
                return Some(usize::from(self.named_npc_ids[pos]));
            }
        }
        None
    }

    /// Collects all NPC IDs `>= MAX_USER` matching `strncmp(mob_name, needle, 16) == 0` (`+kill`).
    pub fn collect_npcs_by_name(&self, needle: &[u8], out: &mut Vec<u16>) {
        out.clear();
        let target_h = fnv1a_cstr_name(needle);
        for (pos, &h) in self.named_npc_hashes.iter().enumerate() {
            if h == target_h && cstr_bytes(&self.named_npc_names[pos]) == needle {
                out.push(self.named_npc_ids[pos]);
            }
        }
    }

    /// Collects all NPC IDs `>= MAX_USER` matching `generate_index` (`+killkefra`).
    pub fn collect_npcs_by_gen(&self, gen_idx: i16, out: &mut Vec<u16>) {
        out.clear();
        for (pos, &g) in self.gen_npc_idx.iter().enumerate() {
            if g == gen_idx {
                out.push(self.gen_npc_ids[pos]);
            }
        }
    }

    /// Finds first ground item slot `0..MAX_ITEM` matching `sindex` (`+set closearmia`/`openarmia`).
    #[must_use]
    pub fn find_item_by_sindex(&self, sindex: i16) -> Option<usize> {
        self.active_item_sindex
            .iter()
            .position(|&idx| idx == sindex)
            .map(|pos| usize::from(self.active_item_ids[pos]))
    }
}
