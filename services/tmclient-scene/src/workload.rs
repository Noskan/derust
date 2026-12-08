//! Deterministic Wave 5 (`Frente 1`) asset loader, PRNG, FNV-1a hasher, and `run_seed`
//! entrypoint driving Workloads 1–5 against `bench_parity_legacy.cpp`.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use tmclient_common::basedef_loaders::{
    MESSAGE_TABLE_BYTES, apply_initial_item_reprice_raw, apply_item_name_stream_raw, apply_item_price_stream_raw,
    decode_item_list_raw, decode_message_bin_raw,
};
use tmclient_common::codecs::{ITEMLIST_ENTRY_BYTES, decode_item_list_entry, decode_skill_bin_bytes};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{HeightGridInfo, ItemListEntry, MAX_ITEMLIST, SpellEntry};

use crate::auto_hunt_soa::VisibleArenaSoA;
use crate::human_route::IVec2;
use crate::item_look_soa::{LookTableView, SceneItemLookSoA};
use crate::workload_combat::run_workload5_gameauto;
use crate::workload_look::run_workload_1;
use crate::workload_route_atk::{run_workload4_attacks, run_workloads_2_and_3};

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
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        self.s = self.s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.s >> 8
    }
    #[inline]
    pub fn range(&mut self, lo: i32, hi: i32) -> i32 {
        let span = (hi - lo + 1) as u32;
        lo + (self.next_u32() % span) as i32
    }
}

/// 64-bit FNV-1a state digest matching `bench_parity_legacy.cpp::Hash`.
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
    pub fn i8(&mut self, v: i8) {
        self.bytes(&[v as u8]);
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
}

/// Preloaded real WYD Global client assets for Wave 5 parity and 4-stage benchmarks.
pub struct Wave5Assets {
    pub items: Vec<ItemListEntry>,
    pub look_soa: SceneItemLookSoA,
    pub item_soa: ItemTableSoA,
    pub spells: Vec<SpellEntry>,
    pub raw_messages: Vec<u8>,
    pub attr_map: Vec<u8>,
    pub height_patch: Vec<i8>,
    pub weapon_items: Vec<i16>,
    pub armor_items: Vec<i16>,
}

impl Wave5Assets {
    pub fn load(layer_dir: &Path, heightmap_path: &Path) -> Result<Self, String> {
        let item_file = fs::read(layer_dir.join("ItemList.bin")).map_err(|e| format!("ItemList.bin: {e}"))?;
        let extra_file = fs::read(layer_dir.join("ExtraItem.bin"))
            .or_else(|_| fs::read(layer_dir.join("extraitem.bin")))
            .ok();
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
        for ch in raw_items.as_chunks::<ITEMLIST_ENTRY_BYTES>().0 {
            items.push(decode_item_list_entry(ch));
        }
        let look_soa = SceneItemLookSoA::from_aos(&items);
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

        let attr_raw = fs::read(layer_dir.join("Env").join("AttributeMap.dat"))
            .map_err(|e| format!("Env/AttributeMap.dat: {e}"))?;
        if attr_raw.len() < 1024 * 1024 {
            return Err("AttributeMap.dat truncated".into());
        }
        let attr_map = attr_raw[..1024 * 1024].to_vec();

        let mut hm_file = File::open(heightmap_path).map_err(|e| format!("HeightMap.dat: {e}"))?;
        let mut height_patch = vec![0i8; 256 * 256];
        let mut row_buf = [0u8; 256];
        for y in 0..256usize {
            let off = ((2000 + y) * 4096 + 2000) as u64;
            hm_file
                .seek(SeekFrom::Start(off))
                .map_err(|e| format!("HeightMap seek: {e}"))?;
            hm_file
                .read_exact(&mut row_buf)
                .map_err(|e| format!("HeightMap read: {e}"))?;
            for x in 0..256 {
                height_patch[y * 256 + x] = row_buf[x] as i8;
            }
        }

        Ok(Self {
            items,
            look_soa,
            item_soa,
            spells,
            raw_messages,
            attr_map,
            height_patch,
            weapon_items,
            armor_items,
        })
    }
}

/// Reusable scratch state across deterministic benchmark seeds (`0` hot-loop heap churn).
pub struct Wave5Rig {
    pub arena_soa: VisibleArenaSoA,
    pub motion_index: u8,
    pub vec_my_next: IVec2,
    pub my_human_speed: i32,
    pub last_stop_opcode: u16,
    pub sent_packets: Vec<Vec<u8>>,
    pub local_events: Vec<u32>,
}

impl Default for Wave5Rig {
    fn default() -> Self {
        Self {
            arena_soa: VisibleArenaSoA::default(),
            motion_index: 0,
            vec_my_next: IVec2::default(),
            my_human_speed: 4,
            last_stop_opcode: 0,
            sent_packets: Vec::new(),
            local_events: Vec::new(),
        }
    }
}

/// Executes all 5 Frente 1 workloads for `seed`, returning `(fnv1a_digest, float_sum)`.
pub fn run_seed(
    seed: u32,
    rig: &mut Wave5Rig,
    assets: &mut Wave5Assets,
    scalar_mode: bool,
    legacy_compat: bool,
) -> (u64, f64) {
    let mut rng = Lcg::new(seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453));
    let mut h = FnvHash::default();
    let mut fsum = 0.0f64;

    let table = if scalar_mode {
        LookTableView::Aos(&assets.items)
    } else {
        LookTableView::Soa(&assets.look_soa, &assets.item_soa)
    };
    let grid = HeightGridInfo {
        pos_x: 2000,
        pos_y: 2000,
        width: 256,
        height: 256,
    };

    run_workload_1(&mut rng, &mut h, &mut fsum, assets, table, legacy_compat);
    run_workloads_2_and_3(&mut rng, &mut h, &mut fsum, assets, grid, legacy_compat);
    run_workload4_attacks(&mut rng, &mut h, legacy_compat);
    run_workload5_gameauto(seed, &mut rng, &mut h, rig, assets, grid, scalar_mode, legacy_compat);

    (h.h, fsum)
}
