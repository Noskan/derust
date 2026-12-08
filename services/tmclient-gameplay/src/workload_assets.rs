//! Deterministic PRNG (`Lcg`), 64-bit FNV-1a hasher, and `GameplayAssets` loader.
//!
//! # Examples
//!
//! ```
//! use tmclient_gameplay::workload_assets::{Fnv1a64, Lcg};
//!
//! let mut rng = Lcg(1);
//! assert_eq!(rng.range(10, 20), 13);
//! let mut h = Fnv1a64::new();
//! h.u32(42);
//! assert_ne!(h.0, Fnv1a64::INIT);
//! ```

use std::fs;
use std::path::Path;

use tmclient_common::codecs::{apply_extra_item_bytes, decode_item_list_bytes, decode_message_bin_in_place};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{Item, ItemListEntry, MAX_STRING};

use crate::mix_soa::MixTableSoA;
use crate::mix_types::{MixNeedRule, MixResultRecipe, decode_mixlist_bytes};
use crate::qol_catalog::QolCatalogSoA;

/// Deterministic Numerical Recipes LCG matching `bench_parity_legacy.cpp`.
pub struct Lcg(pub u32);

impl Lcg {
    /// Advances the 32-bit state and returns `state >> 8`.
    #[inline]
    pub fn next_u24(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0 >> 8
    }

    /// Uniform-modulo draw in `[lo, hi]`.
    #[inline]
    pub fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next_u24() % ((hi - lo + 1) as u32)) as i32
    }
}

/// 64-bit FNV-1a streaming hasher matching `Hash` in `bench_parity_legacy.cpp`.
pub struct Fnv1a64(pub u64);

impl Default for Fnv1a64 {
    fn default() -> Self {
        Self::new()
    }
}

impl Fnv1a64 {
    /// FNV-1a 64-bit offset basis.
    pub const INIT: u64 = 1_469_598_103_934_665_603;
    /// FNV-1a 64-bit prime.
    pub const PRIME: u64 = 1_099_511_628_211;

    /// Creates a new FNV-1a hasher seeded with [`Self::INIT`].
    #[inline]
    pub const fn new() -> Self {
        Self(Self::INIT)
    }

    /// Mixes raw bytes into the digest.
    #[inline]
    pub fn bytes(&mut self, b: &[u8]) {
        for &x in b {
            self.0 ^= u64::from(x);
            self.0 = self.0.wrapping_mul(Self::PRIME);
        }
    }

    /// Mixes a single `u8`.
    #[inline]
    pub fn u8(&mut self, v: u8) {
        self.bytes(&[v]);
    }

    /// Mixes a little-endian `i32`.
    #[inline]
    pub fn i32(&mut self, v: i32) {
        self.bytes(&v.to_le_bytes());
    }

    /// Mixes a little-endian `u32`.
    #[inline]
    pub fn u32(&mut self, v: u32) {
        self.bytes(&v.to_le_bytes());
    }

    /// Mixes a length-prefixed byte slice.
    #[inline]
    pub fn byte_str(&mut self, s: &[u8]) {
        self.u32(s.len() as u32);
        if !s.is_empty() {
            self.bytes(s);
        }
    }

    /// Mixes an 8-byte serialized [`Item`].
    #[inline]
    pub fn item(&mut self, it: &Item) {
        self.bytes(&it.to_le_bytes());
    }
}

/// Loaded client-layer assets shared across benchmark and parity runs.
pub struct GameplayAssets {
    /// Decoded `ItemList.bin` (`6,500` entries).
    pub item_list: Vec<ItemListEntry>,
    /// Prebuilt SoA item table.
    pub item_soa: ItemTableSoA,
    /// Decoded `UI/strdef.bin` (`2,000` 128-byte CP1252 entries).
    pub messages: Vec<[u8; 128]>,
    /// Decoded `Mixlist.bin` recipes (`200`).
    pub recipes: Vec<MixResultRecipe>,
    /// Decoded `Mixlist.bin` need rules (`200`).
    pub needs: Vec<MixNeedRule>,
    /// Prebuilt `MixTableSoA`.
    pub mix_soa: MixTableSoA,
    /// Prebuilt `QolCatalogSoA`.
    pub qol_soa: QolCatalogSoA,
}

impl GameplayAssets {
    /// Loads `ItemList.bin`, optional `ExtraItem.bin`, `UI/strdef.bin`, and `Mixlist.bin`.
    pub fn load(layer_dir: &Path) -> Result<Self, String> {
        let item_bytes = fs::read(layer_dir.join("ItemList.bin")).map_err(|e| format!("ItemList.bin: {e}"))?;
        let mut item_list = decode_item_list_bytes(&item_bytes).ok_or_else(|| "invalid ItemList.bin".to_owned())?;
        if let Ok(extra) = fs::read(layer_dir.join("ExtraItem.bin")) {
            let _ = apply_extra_item_bytes(&mut item_list, &extra);
        }
        item_list[412].price = 4_000_000;
        item_list[413].price = 8_000_000;
        item_list[419].price = 400_000;
        item_list[420].price = 800_000;

        let strdef_bytes = fs::read(layer_dir.join("UI/strdef.bin")).map_err(|e| format!("UI/strdef.bin: {e}"))?;
        if strdef_bytes.len() < 256_004 {
            return Err("UI/strdef.bin too short".to_owned());
        }
        let mut msg_payload = strdef_bytes[..256_000].to_vec();
        let expected_sum = i32::from_le_bytes([
            strdef_bytes[256_000],
            strdef_bytes[256_001],
            strdef_bytes[256_002],
            strdef_bytes[256_003],
        ]);
        if !decode_message_bin_in_place(&mut msg_payload, expected_sum) {
            return Err("UI/strdef.bin checksum mismatch".to_owned());
        }
        let mut messages = Vec::with_capacity(MAX_STRING);
        for chunk in msg_payload.as_chunks::<128>().0 {
            messages.push(*chunk);
        }

        let mix_bytes = fs::read(layer_dir.join("Mixlist.bin")).map_err(|e| format!("Mixlist.bin: {e}"))?;
        let (recipes, needs) = decode_mixlist_bytes(&mix_bytes).ok_or_else(|| "invalid Mixlist.bin".to_owned())?;

        let item_soa = ItemTableSoA::from_aos(&item_list);
        let mix_soa = MixTableSoA::from_aos(&recipes, &needs);
        let qol_soa = QolCatalogSoA::new();

        Ok(Self {
            item_list,
            item_soa,
            messages,
            recipes,
            needs,
            mix_soa,
            qol_soa,
        })
    }
}
