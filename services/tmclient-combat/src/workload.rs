//! Deterministic Wave 4 parity & benchmark rig driving Fronts 4, 2, 1, and 3 (`bench_parity_legacy.cpp`).

use std::fs;
use std::path::Path;

use tmclient_common::basedef_help::{ITEMHELP_ENTRY_BYTES, MIXHELP_ENTRY_BYTES};
use tmclient_common::basedef_loaders::{
    MESSAGE_TABLE_BYTES, apply_initial_item_reprice_raw, apply_item_name_stream_raw, apply_item_price_stream_raw,
    decode_item_list_raw, decode_message_bin_raw,
};
use tmclient_common::codecs::{ITEMLIST_ENTRY_BYTES, decode_item_list_entry, decode_skill_bin_bytes};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{ItemListEntry, MAX_ITEMLIST, Mob, SpellEntry};
use tmclient_inventory::grid_bits::{GridItemType, GridKind, InventoryGrid};
use tmclient_inventory::tooltip_special::{CapsuleInfo, TooltipPanel};
use tmclient_world::{ChecksumMatrix, GroundChunkScalar, GroundChunkSoA};

use crate::arena_soa::{CasterState, CombatArenaSoA, CombatSceneState};
use crate::workload_combat::run_front3_combat;
use crate::workload_inv::run_front1_inventory;
use crate::workload_world::{run_front2_terrain, run_front4_basedef};

/// The 8 `.trn` map files benchmarked in Wave 4.
pub const MAP_FILES: [&str; 8] = [
    "Field0101.trn",
    "Field0202.trn",
    "Field0329.trn",
    "Field0815.trn",
    "Field1331.trn",
    "Field1616.trn",
    "Field1916.trn",
    "Field2824.trn",
];

/// Deterministic 32-bit LCG matching `bench_parity_legacy.cpp::Lcg`.
#[derive(Clone, Copy, Debug)]
pub struct Lcg {
    pub s: u32,
}

impl Lcg {
    #[must_use]
    pub const fn new(seed: u32) -> Self {
        Self { s: seed }
    }
    pub fn next_u32(&mut self) -> u32 {
        self.s = self.s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.s >> 8
    }
    pub fn range(&mut self, lo: i32, hi: i32) -> i32 {
        let span = (hi - lo + 1) as u32;
        lo + (self.next_u32() % span) as i32
    }
}

/// 64-bit FNV-1a accumulator matching `bench_parity_legacy.cpp::Hash`.
#[derive(Clone, Copy, Debug)]
pub struct FnvHash {
    pub h: u64,
}

impl Default for FnvHash {
    fn default() -> Self {
        Self {
            h: 1_469_598_103_934_665_603,
        }
    }
}

impl FnvHash {
    #[inline]
    pub fn bytes(&mut self, b: &[u8]) {
        for &x in b {
            self.h ^= u64::from(x);
            self.h = self.h.wrapping_mul(1_099_511_628_211);
        }
    }
    #[inline]
    pub fn u8(&mut self, v: u8) {
        self.bytes(&[v]);
    }
    #[inline]
    pub fn i16(&mut self, v: i16) {
        self.bytes(&v.to_le_bytes());
    }
    #[inline]
    pub fn u16(&mut self, v: u16) {
        self.bytes(&v.to_le_bytes());
    }
    #[inline]
    pub fn i32(&mut self, v: i32) {
        self.bytes(&v.to_le_bytes());
    }
    #[inline]
    pub fn u32(&mut self, v: u32) {
        self.bytes(&v.to_le_bytes());
    }
    #[inline]
    pub fn cstr(&mut self, s: &[u8]) {
        let len = s.iter().position(|&b| b == 0).unwrap_or(s.len());
        self.u32(len as u32);
        if len > 0 {
            self.bytes(&s[..len]);
        }
    }
    #[inline]
    pub fn str_bytes(&mut self, s: &[u8]) {
        self.u32(s.len() as u32);
        if !s.is_empty() {
            self.bytes(s);
        }
    }
    pub fn hash_packets(&mut self, pkts: &mut Vec<Vec<u8>>) {
        self.u32(pkts.len() as u32);
        for p in pkts.iter() {
            self.u32(p.len() as u32);
            if !p.is_empty() {
                self.bytes(p);
            }
        }
        pkts.clear();
    }
}

/// Preloaded binary tables from `build/derust-cliente/Derust`.
pub struct Wave4Assets {
    pub raw_items: Vec<u8>,
    pub items: Vec<ItemListEntry>,
    pub item_soa: ItemTableSoA,
    pub spells: Vec<SpellEntry>,
    pub raw_messages: Vec<u8>,
    pub item_icons: Vec<i32>,
    pub checksums: ChecksumMatrix,
    pub weapon_items: Vec<i16>,
    pub armor_items: Vec<i16>,
    pub raw_item_help: Vec<u8>,
    pub raw_mix_help: Vec<u8>,
}

impl Wave4Assets {
    /// Loads all Wave 4 client assets and stages `.trn` chunks into `trn_tmp_dir`.
    pub fn load(layer_dir: &Path, trn_tmp_dir: &Path) -> Result<Self, String> {
        let item_file = fs::read(layer_dir.join("ItemList.bin")).map_err(|e| format!("ItemList.bin: {e}"))?;
        let extra_file = fs::read(layer_dir.join("ExtraItem.bin")).ok();
        let mut raw_items = vec![0u8; MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES];
        if !decode_item_list_raw(&item_file, extra_file.as_deref(), &mut raw_items) {
            return Err("decode_item_list_raw failed".into());
        }
        if let Ok(inames) = fs::read(layer_dir.join("Itemname.bin")) {
            apply_item_name_stream_raw(&inames, &mut raw_items);
        }
        if let Ok(iprices) = fs::read(layer_dir.join("ItemPrice.bin")) {
            apply_item_price_stream_raw(&iprices, &mut raw_items);
        }
        apply_initial_item_reprice_raw(&mut raw_items);

        let mut items = Vec::with_capacity(MAX_ITEMLIST);
        for chunk in raw_items.as_chunks::<ITEMLIST_ENTRY_BYTES>().0 {
            items.push(decode_item_list_entry(chunk));
        }
        let item_soa = ItemTableSoA::from_aos(&items);

        let mut weapon_items = Vec::new();
        let mut armor_items = Vec::new();
        for (i, it) in items.iter().enumerate().take(MAX_ITEMLIST).skip(1) {
            if it.name[0] == 0 {
                continue;
            }
            if matches!(it.pos, 64 | 128 | 192) {
                weapon_items.push(i as i16);
            } else if matches!(it.pos, 2 | 4 | 8 | 16 | 32) {
                armor_items.push(i as i16);
            }
        }

        let skill_file = fs::read(layer_dir.join("SkillData.bin")).map_err(|e| format!("SkillData.bin: {e}"))?;
        let spells = decode_skill_bin_bytes(&skill_file).ok_or("decode_skill_bin_bytes failed")?;

        let strdef_file =
            fs::read(layer_dir.join("UI").join("strdef.bin")).map_err(|e| format!("UI/strdef.bin: {e}"))?;
        let mut raw_messages = vec![0u8; MESSAGE_TABLE_BYTES];
        if !decode_message_bin_raw(&strdef_file, &mut raw_messages) {
            return Err("decode_message_bin_raw failed".into());
        }

        let mut item_icons = vec![0i32; MAX_ITEMLIST];
        if let Ok(ic_bytes) = fs::read(layer_dir.join("itemicon.bin")) {
            for (dst, ch) in item_icons.iter_mut().zip(ic_bytes.as_chunks::<4>().0.iter()) {
                *dst = i32::from_le_bytes(*ch);
            }
        }

        let cdata = fs::read(layer_dir.join("cdata.bin")).map_err(|e| format!("cdata.bin: {e}"))?;
        let checksums = ChecksumMatrix::from_cdata_bytes(&cdata).map_err(|e| format!("cdata: {e}"))?;

        fs::create_dir_all(trn_tmp_dir).map_err(|e| format!("mkdir trn_tmp: {e}"))?;
        for mf in MAP_FILES {
            fs::copy(layer_dir.join("Env").join(mf), trn_tmp_dir.join(mf)).map_err(|e| format!("copy {mf}: {e}"))?;
        }

        let raw_item_help = vec![0u8; 6500 * ITEMHELP_ENTRY_BYTES];
        let mut raw_mix_help = vec![0u8; 11500 * MIXHELP_ENTRY_BYTES];
        let base_10005 = 10005 * MIXHELP_ENTRY_BYTES;
        raw_mix_help[base_10005..base_10005 + 4].copy_from_slice(&0xFF88_AAFFu32.to_le_bytes());
        raw_mix_help[base_10005 + 36..base_10005 + 40].copy_from_slice(&12i32.to_le_bytes());
        raw_mix_help[base_10005 + 40..base_10005 + 58].copy_from_slice(b"Composicao_Sagrada");
        let nm_off = base_10005 + 40 + 9 * 128;
        raw_mix_help[nm_off..nm_off + 17].copy_from_slice(b"Receita_Celestial");

        Ok(Self {
            raw_items,
            items,
            item_soa,
            spells,
            raw_messages,
            item_icons,
            checksums,
            weapon_items,
            armor_items,
            raw_item_help,
            raw_mix_help,
        })
    }
}

/// Persistent cross-seed state matching `bench_parity_legacy.cpp::Wave4Rig`.
pub struct Wave4Rig {
    pub ground_soa: GroundChunkSoA,
    pub ground_scalar: GroundChunkScalar,
    pub inv_grids: [InventoryGrid; 4],
    pub cargo_grids: [InventoryGrid; 3],
    pub shop_grid: InventoryGrid,
    pub sell_grid: InventoryGrid,
    pub auto_sell_grid: InventoryGrid,
    pub skill_belt2: InventoryGrid,
    pub equip_coat_grid: InventoryGrid,
    pub tooltip_panel: TooltipPanel,
    pub capsules: [CapsuleInfo; 12],
    pub arena: CombatArenaSoA,
    pub caster: CasterState,
    pub scene: CombatSceneState,
    pub mob: Mob,
    pub height_map: Vec<i8>,
    pub attr_map: Box<[[u8; 1024]; 1024]>,
}

impl Default for Wave4Rig {
    fn default() -> Self {
        let mut shop_grid = InventoryGrid::new(0, 8, 5, GridItemType::None, GridKind::Shop);
        shop_grid.merchant_id = 1050;
        let caster = CasterState {
            id: 0,
            pos: [2100.0, 2100.0],
            ..CasterState::default()
        };
        Self {
            ground_soa: GroundChunkSoA::default(),
            ground_scalar: GroundChunkScalar::default(),
            inv_grids: [
                InventoryGrid::new(67072, 3, 5, GridItemType::None, GridKind::Default),
                InventoryGrid::new(67073, 3, 5, GridItemType::None, GridKind::Default),
                InventoryGrid::new(67074, 3, 5, GridItemType::None, GridKind::Default),
                InventoryGrid::new(67075, 3, 5, GridItemType::None, GridKind::Default),
            ],
            cargo_grids: [
                InventoryGrid::new(67328, 5, 8, GridItemType::None, GridKind::Cargo),
                InventoryGrid::new(67329, 5, 8, GridItemType::None, GridKind::Cargo),
                InventoryGrid::new(67330, 5, 8, GridItemType::None, GridKind::Cargo),
            ],
            shop_grid,
            sell_grid: InventoryGrid::new(0, 3, 5, GridItemType::None, GridKind::Sell),
            auto_sell_grid: InventoryGrid::new(0, 1, 1, GridItemType::None, GridKind::TradeMy2),
            skill_belt2: InventoryGrid::new(65644, 1, 10, GridItemType::None, GridKind::SkillBelt),
            equip_coat_grid: InventoryGrid::new(0, 1, 1, GridItemType::Coat, GridKind::Default),
            tooltip_panel: TooltipPanel::default(),
            capsules: [CapsuleInfo::default(); 12],
            arena: CombatArenaSoA::default(),
            caster,
            scene: CombatSceneState::default(),
            mob: Mob::default(),
            height_map: vec![10i8; 256 * 256],
            attr_map: Box::new([[0u8; 1024]; 1024]),
        }
    }
}

/// Executes one deterministic seed across Fronts 4, 2, 1, and 3, returning `(digest, fsum)`.
pub fn run_seed(
    seed: u32,
    rig: &mut Wave4Rig,
    assets: &mut Wave4Assets,
    trn_dir: &Path,
    scalar_mode: bool,
    legacy_compat: bool,
) -> (u64, f64) {
    let mut rng = Lcg::new(seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453));
    let mut h = FnvHash::default();
    let mut fsum = 0.0f64;
    rig.scene.sent_packets.clear();
    rig.scene.local_packet_events.clear();
    rig.scene.chat_messages.clear();

    run_front4_basedef(seed, &mut rng, assets, &mut h, &mut fsum);
    run_front2_terrain(
        seed,
        &mut rng,
        rig,
        assets,
        trn_dir,
        scalar_mode,
        legacy_compat,
        &mut h,
        &mut fsum,
    );
    run_front1_inventory(seed, &mut rng, rig, assets, scalar_mode, &mut h);
    run_front3_combat(seed, &mut rng, rig, assets, scalar_mode, legacy_compat, &mut h);

    (h.h, fsum)
}
