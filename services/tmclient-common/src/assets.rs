//! Binary game-data loader for differential parity and benchmarking (`WorkloadAssets`).
//!
//! Loads real WYD Global client-layer and server-tree binary assets (`ItemList.bin`,
//! `ExtraItem.bin`, `SkillData.bin`, `Env/AttributeMap.dat`, `HeightMap.dat`,
//! `BaseMob/*`, and `TMSRV/Run/npc/*`) into safe Rust structures and [`ItemTableSoA`].

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::checksum::{DEFAULT_HIT_RATE, initialize_hit_rate};
use crate::codecs::{
    SPELL_ENTRY_BYTES, apply_extra_item_bytes, decode_item_list_bytes, decode_skill_bin_bytes,
    verify_attribute_map_bytes, xor_5a_in_place,
};
use crate::item_soa::ItemTableSoA;
use crate::types::{Item, ItemListEntry, MAX_CARRY, MAX_EQUIP, MAX_ITEMLIST, MAX_SPELL_LIST, Mob, Score, SpellEntry};

/// Origin coordinate of the Armia `256x256` heightmap benchmark window (`2000`).
pub const ARMIA_HEIGHT_POS: i32 = 2000;
/// Dimension of the Armia heightmap window (`256`).
pub const ARMIA_HEIGHT_SIZE: usize = 256;

/// Real WYD Global assets preloaded for deterministic benchmarking and A/B parity.
pub struct WorkloadAssets {
    /// Non-empty item indices (`1..6500` with `Name[0] != 0`).
    pub item_indices: Vec<i16>,
    /// Player base classes (`TK, FM, BM, HT`) + sorted server NPCs.
    pub mobs: Vec<Mob>,
    /// AoS item table (`6500` entries).
    pub item_list: Vec<ItemListEntry>,
    /// SoA item table (`6500` entries).
    pub item_soa: ItemTableSoA,
    /// Decoded spell definitions (`248` entries).
    pub spells: Vec<SpellEntry>,
    /// Raw XOR-decoded `SkillData.bin` bytes (`23,808` bytes) for `BASE_GetSum2` parity.
    pub raw_spell_decoded: Vec<u8>,
    /// Raw `AttributeMap.dat` bytes (`1,048,576` bytes) for `BASE_GetSum` parity.
    pub raw_attribute: Vec<u8>,
    /// Typed `1024x1024` signed attribute grid.
    pub attribute: Box<[[i8; 1024]; 1024]>,
    /// Armia `256x256` heightmap window (`65,536` signed height bytes).
    pub height_window: Vec<i8>,
    /// Precomputed 1024-entry hit-rate table.
    pub hit_rate: [i32; 1024],
}

#[inline]
fn read_i16(b: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([b[off], b[off + 1]])
}

#[inline]
fn read_i32(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[inline]
fn read_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// Decodes a 48-byte little-endian `STRUCT_SCORE` slice.
pub fn decode_score_bytes(b: &[u8; 48]) -> Score {
    Score {
        level: read_i16(b, 0),
        ac: read_i32(b, 4),
        damage: read_i32(b, 8),
        merchant: b[12],
        attack_run: b[13],
        direction: b[14],
        chaos_rate: b[15],
        max_hp: read_i32(b, 16),
        max_mp: read_i32(b, 20),
        hp: read_i32(b, 24),
        mp: read_i32(b, 28),
        str_stat: read_i16(b, 32),
        int_stat: read_i16(b, 34),
        dex_stat: read_i16(b, 36),
        con_stat: read_i16(b, 38),
        special: [read_i16(b, 40), read_i16(b, 42), read_i16(b, 44), read_i16(b, 46)],
    }
}

/// Decodes a `STRUCT_MOB` binary buffer (up to `1024` bytes, zero-padded if shorter).
pub fn decode_mob_bytes(file_bytes: &[u8]) -> Option<Mob> {
    if file_bytes.is_empty() {
        return None;
    }
    let mut raw = [0u8; 1024];
    let n = file_bytes.len().min(1024);
    raw[..n].copy_from_slice(&file_bytes[..n]);
    raw[15] = 0;

    let score_arr: &[u8; 48] = raw[92..140].try_into().ok()?;
    let current_score = decode_score_bytes(score_arr);

    let mut equip = [Item::empty(); MAX_EQUIP];
    for (i, slot) in equip.iter_mut().enumerate() {
        let base = 140 + i * 8;
        let arr: [u8; 8] = raw[base..(base + 8)].try_into().ok()?;
        *slot = Item::from_le_bytes(arr);
    }

    let mut carry = [Item::empty(); MAX_CARRY];
    for (i, slot) in carry.iter_mut().enumerate() {
        let base = 268 + i * 8;
        let arr: [u8; 8] = raw[base..(base + 8)].try_into().ok()?;
        *slot = Item::from_le_bytes(arr);
    }

    Some(Mob {
        class: raw[20],
        current_score,
        equip,
        carry,
        learned_skill: [read_u32(&raw, 780), read_u32(&raw, 784)],
        critical: raw[794],
        save_mana: raw[795],
        magic: raw[801],
    })
}

impl WorkloadAssets {
    /// Loads all client-layer, global `HeightMap.dat`, and server-tree mob assets.
    pub fn load(layer_dir: &Path, global_dir: &Path, tree_dir: &Path) -> Result<Self, String> {
        let item_bytes = fs::read(layer_dir.join("ItemList.bin")).map_err(|e| format!("ItemList.bin: {e}"))?;
        let mut item_list = decode_item_list_bytes(&item_bytes).ok_or("ItemList.bin short or invalid")?;
        if let Ok(extra_bytes) = fs::read(layer_dir.join("ExtraItem.bin")) {
            let _ = apply_extra_item_bytes(&mut item_list, &extra_bytes);
        }
        let item_soa = ItemTableSoA::from_aos(&item_list);

        let mut item_indices = Vec::new();
        for (i, entry) in item_list.iter().enumerate().take(MAX_ITEMLIST).skip(1) {
            if entry.name[0] != 0 {
                item_indices.push(i as i16);
            }
        }

        let skill_bytes = fs::read(layer_dir.join("SkillData.bin")).map_err(|e| format!("SkillData.bin: {e}"))?;
        let spells = decode_skill_bin_bytes(&skill_bytes).ok_or("SkillData.bin short or invalid")?;
        let mut raw_spell_decoded = skill_bytes[..(MAX_SPELL_LIST * SPELL_ENTRY_BYTES)].to_vec();
        xor_5a_in_place(&mut raw_spell_decoded);

        let attr_file =
            fs::read(layer_dir.join("Env").join("AttributeMap.dat")).map_err(|e| format!("AttributeMap.dat: {e}"))?;
        let verified = verify_attribute_map_bytes(&attr_file).ok_or("AttributeMap.dat checksum mismatch")?;
        let raw_attribute = verified.to_vec();
        let mut attribute = Box::new([[0i8; 1024]; 1024]);
        for (y, row) in attribute.iter_mut().enumerate() {
            let src = &verified[(y * 1024)..((y + 1) * 1024)];
            for (x, &b) in src.iter().enumerate() {
                row[x] = b as i8;
            }
        }

        let mut hm = File::open(global_dir.join("HeightMap.dat")).map_err(|e| format!("HeightMap: {e}"))?;
        let mut height_window = vec![0i8; ARMIA_HEIGHT_SIZE * ARMIA_HEIGHT_SIZE];
        let mut row_u8 = [0u8; ARMIA_HEIGHT_SIZE];
        for y in 0..ARMIA_HEIGHT_SIZE {
            let off = (((ARMIA_HEIGHT_POS as usize) + y) * 4096 + (ARMIA_HEIGHT_POS as usize)) as u64;
            hm.seek(SeekFrom::Start(off))
                .map_err(|e| format!("HeightMap seek: {e}"))?;
            hm.read_exact(&mut row_u8).map_err(|e| format!("HeightMap read: {e}"))?;
            let dst = &mut height_window[(y * ARMIA_HEIGHT_SIZE)..((y + 1) * ARMIA_HEIGHT_SIZE)];
            for (d, &b) in dst.iter_mut().zip(row_u8.iter()) {
                *d = b as i8;
            }
        }

        let mut mobs = Vec::new();
        for cls in ["TK", "FM", "BM", "HT"] {
            let p = tree_dir.join("DBSRV").join("Run").join("BaseMob").join(cls);
            let bytes = fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            mobs.push(decode_mob_bytes(&bytes).ok_or("empty BaseMob")?);
        }
        let mut npc_paths = Vec::new();
        for entry in
            fs::read_dir(tree_dir.join("TMSRV").join("Run").join("npc")).map_err(|e| format!("npc dir: {e}"))?
        {
            let entry = entry.map_err(|e| format!("npc entry: {e}"))?;
            if entry.path().is_file() {
                npc_paths.push(entry.path());
            }
        }
        npc_paths.sort();
        for p in npc_paths {
            let bytes = fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            mobs.push(decode_mob_bytes(&bytes).ok_or("empty npc")?);
        }

        let _ = DEFAULT_HIT_RATE;
        Ok(Self {
            item_indices,
            mobs,
            item_list,
            item_soa,
            spells,
            raw_spell_decoded,
            raw_attribute,
            attribute,
            height_window,
            hit_rate: initialize_hit_rate(),
        })
    }
}
