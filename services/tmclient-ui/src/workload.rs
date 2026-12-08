//! Deterministic Wave 6 (`Frente 2`) real-asset loader, PRNG, FNV-1a hasher, reusable
//! zero-churn `Wave6Rig`, Workload 1 (`SText` & `SListBox`), and `run_seed` entrypoint.

use std::fs;
use std::path::Path;

use tmclient_common::basedef_loaders::{
    MESSAGE_TABLE_BYTES, apply_initial_item_reprice_raw, apply_item_name_stream_raw, apply_item_price_stream_raw,
    decode_item_list_raw, decode_message_bin_raw,
};
use tmclient_common::codecs::{ITEMLIST_ENTRY_BYTES, decode_item_list_entry, decode_skill_bin_bytes};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{ItemListEntry, MAX_ITEMLIST, MAX_STRING, MAX_STRING_LENGTH, SpellEntry};

use crate::cc_macro::{CcMacroState, VisualOptionsState};
use crate::chat_router::ChatRouterState;
use crate::hud_batch_soa::{HudAffectSoA, HudSkillGrids};
use crate::listbox_model::ListBoxModel;
use crate::text_format::{STextState, copy_cstr, cstr_slice};
use crate::ui_types::{AffectEntry, HudMobState};
use crate::wire_packets::{AutoTradePacketState, TradePacketState};
use crate::workload_chat::run_workload_3;
use crate::workload_coin::run_workload_4;
use crate::workload_ctrl_msg::run_workload_5;
use crate::workload_hud::run_workload_2;
use crate::workload_text_list::run_workload_1;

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

/// 64-bit FNV-1a state digest matching `bench_parity_legacy.cpp::FnvHash`.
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
    pub fn i32(&mut self, v: i32) {
        self.bytes(&v.to_le_bytes());
    }
    #[inline]
    pub fn u32(&mut self, v: u32) {
        self.bytes(&v.to_le_bytes());
    }
    #[inline]
    pub fn cstr(&mut self, s: &[u8]) {
        let clean = cstr_slice(s);
        self.u32(clean.len() as u32);
        if !clean.is_empty() {
            self.bytes(clean);
        }
    }
}

/// Real WYD Global client tables preloaded for Wave 6 parity & 4-stage benchmarks.
pub struct Wave6Assets {
    pub items: Vec<ItemListEntry>,
    pub item_soa: ItemTableSoA,
    pub spells: Vec<SpellEntry>,
    pub raw_messages: Vec<u8>,
    pub attr_map: Vec<u8>,
    pub valid_weapons: Vec<i16>,
}

impl Wave6Assets {
    /// Loads `ItemList.bin`, `SkillData.bin`, `UI/strdef.bin`, and `Env/AttributeMap.dat`.
    pub fn load(layer_dir: &Path) -> Result<Self, String> {
        let item_file = fs::read(layer_dir.join("ItemList.bin")).map_err(|e| format!("ItemList.bin: {e}"))?;
        let extra_file = fs::read(layer_dir.join("ExtraItem.bin"))
            .or_else(|_| fs::read(layer_dir.join("extraitem.bin")))
            .ok();
        let mut raw_items = vec![0_u8; MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES];
        if !decode_item_list_raw(&item_file, extra_file.as_deref(), &mut raw_items) {
            return Err("decode_item_list_raw failed".into());
        }
        apply_initial_item_reprice_raw(&mut raw_items);
        if let Ok(inames) = fs::read(layer_dir.join("Itemname.bin")) {
            apply_item_name_stream_raw(&inames, &mut raw_items);
        }
        if let Ok(iprices) = fs::read(layer_dir.join("ItemPrice.bin")) {
            apply_item_price_stream_raw(&iprices, &mut raw_items);
        }

        let mut items = Vec::with_capacity(MAX_ITEMLIST);
        for ch in raw_items.as_chunks::<ITEMLIST_ENTRY_BYTES>().0 {
            items.push(decode_item_list_entry(ch));
        }
        let item_soa = ItemTableSoA::from_aos(&items);

        let mut valid_weapons = Vec::new();
        for (idx, it) in items.iter().enumerate().take(MAX_ITEMLIST).skip(1) {
            if matches!(it.pos, 64 | 192) && it.name[0] != 0 {
                valid_weapons.push(idx as i16);
            }
        }
        if valid_weapons.is_empty() {
            valid_weapons.push(1);
        }

        let skill_file = fs::read(layer_dir.join("SkillData.bin")).map_err(|e| format!("SkillData.bin: {e}"))?;
        let spells = decode_skill_bin_bytes(&skill_file).ok_or("decode_skill_bin_bytes failed")?;

        let strdef_file =
            fs::read(layer_dir.join("UI").join("strdef.bin")).map_err(|e| format!("UI/strdef.bin: {e}"))?;
        let mut raw_messages = vec![0_u8; MESSAGE_TABLE_BYTES];
        if !decode_message_bin_raw(&strdef_file, &mut raw_messages) {
            return Err("decode_message_bin_raw failed".into());
        }

        let attr_raw = fs::read(layer_dir.join("Env").join("AttributeMap.dat"))
            .map_err(|e| format!("Env/AttributeMap.dat: {e}"))?;
        if attr_raw.len() < 1024 * 1024 {
            return Err("AttributeMap.dat truncated".into());
        }
        let attr_map = attr_raw[..1024 * 1024].to_vec();

        Ok(Self {
            items,
            item_soa,
            spells,
            raw_messages,
            attr_map,
            valid_weapons,
        })
    }

    #[must_use]
    #[inline]
    pub fn msg(&self, idx: usize) -> &[u8] {
        if idx >= MAX_STRING {
            return b"";
        }
        let start = idx * MAX_STRING_LENGTH;
        &self.raw_messages[start..start + MAX_STRING_LENGTH]
    }
}

/// Pre-allocated workspace arena reused across benchmark seeds (`0` heap allocations in SoA mode).
pub struct Wave6Rig {
    pub work_text: STextState,
    pub work_list: ListBoxModel,
    pub chat_list: ListBoxModel,
    pub chat_general_list: ListBoxModel,
    pub affect_soa: HudAffectSoA,
    pub skill_grids: HudSkillGrids,
    pub mob_state: HudMobState,
    pub us_affect: [u16; 32],
    pub st_affect: [AffectEntry; 32],
    pub chat_router: ChatRouterState,
    pub cc: CcMacroState,
    pub visual: VisualOptionsState,
    pub trade: TradePacketState,
    pub autotrade: AutoTradePacketState,
    pub autotrade_visible: bool,
    pub sent_arena: Vec<u8>,
    pub sent_spans: Vec<(u32, u16)>,
    pub scalar_packets: Vec<Vec<u8>>,
    pub scalar_mode_active: bool,
    pub hud_money1: STextState,
    pub hud_money4: STextState,
    pub hud_cargo_coin: STextState,
    pub hud_ci_exp: STextState,
    pub hud_ci_expe: STextState,
    pub hud_ci_fake_exp: STextState,
    pub hud_ci_class: STextState,
    pub hud_ci_class2: STextState,
}

impl Default for Wave6Rig {
    fn default() -> Self {
        Self::new()
    }
}

impl Wave6Rig {
    #[must_use]
    pub fn new() -> Self {
        Self {
            work_text: STextState::default(),
            work_list: ListBoxModel::new(12, 5, true),
            chat_list: ListBoxModel::new(32, 8, true),
            chat_general_list: ListBoxModel::new(64, 10, false),
            affect_soa: HudAffectSoA::default(),
            skill_grids: HudSkillGrids::default(),
            mob_state: HudMobState::default(),
            us_affect: [0; 32],
            st_affect: [AffectEntry::default(); 32],
            chat_router: ChatRouterState::default(),
            cc: CcMacroState::default(),
            visual: VisualOptionsState::default(),
            trade: TradePacketState::default(),
            autotrade: AutoTradePacketState::default(),
            autotrade_visible: false,
            sent_arena: Vec::with_capacity(8192),
            sent_spans: Vec::with_capacity(48),
            scalar_packets: Vec::with_capacity(48),
            scalar_mode_active: false,
            hud_money1: STextState::default(),
            hud_money4: STextState::default(),
            hud_cargo_coin: STextState::default(),
            hud_ci_exp: STextState::default(),
            hud_ci_expe: STextState::default(),
            hud_ci_fake_exp: STextState::default(),
            hud_ci_class: STextState::default(),
            hud_ci_class2: STextState::default(),
        }
    }

    pub fn reset_for_seed(&mut self, scalar_mode: bool, legacy_compat: bool) {
        self.scalar_mode_active = scalar_mode;
        if !legacy_compat {
            self.autotrade_visible = false;
        }
        self.work_text.reset();
        self.work_list.clear_all();
        self.chat_list.clear_all();
        self.chat_general_list.clear_all();
        self.affect_soa = HudAffectSoA::default();
        self.skill_grids = HudSkillGrids::default();
        self.mob_state = HudMobState::default();
        copy_cstr(&mut self.mob_state.mob_name, b"Hero");
        self.us_affect.fill(0);
        self.st_affect.fill(AffectEntry::default());
        self.chat_router.reset();
        self.cc = CcMacroState::default();
        self.visual = VisualOptionsState::default();
        self.trade = TradePacketState::default();
        self.autotrade = AutoTradePacketState::default();
        self.sent_arena.clear();
        self.sent_spans.clear();
        self.scalar_packets.clear();
        self.hud_money1.reset();
        self.hud_money4.reset();
        self.hud_cargo_coin.reset();
        self.hud_ci_exp.reset();
        self.hud_ci_expe.reset();
        self.hud_ci_fake_exp.reset();
        self.hud_ci_class.reset();
        self.hud_ci_class2.reset();
    }

    #[inline]
    pub fn push_packet(&mut self, bytes: &[u8]) {
        if self.scalar_mode_active {
            self.scalar_packets.push(bytes.to_vec());
        } else {
            let start = self.sent_arena.len() as u32;
            self.sent_arena.extend_from_slice(bytes);
            self.sent_spans.push((start, bytes.len() as u16));
        }
    }

    pub fn hash_packets(&self, h: &mut FnvHash) {
        if self.scalar_mode_active {
            h.u32(self.scalar_packets.len() as u32);
            for pkt in &self.scalar_packets {
                h.u32(pkt.len() as u32);
                if !pkt.is_empty() {
                    h.bytes(pkt);
                }
            }
        } else {
            h.u32(self.sent_spans.len() as u32);
            for &(off, len) in &self.sent_spans {
                let s = off as usize;
                let e = s + usize::from(len);
                h.u32(u32::from(len));
                if len > 0 {
                    h.bytes(&self.sent_arena[s..e]);
                }
            }
        }
    }
}

/// Executes all 5 Frente 2 deterministic workloads for `seed`, returning `(fnv_digest, fsum)`.
pub fn run_seed(
    seed: u32,
    rig: &mut Wave6Rig,
    assets: &Wave6Assets,
    scalar_mode: bool,
    legacy_compat: bool,
) -> (u64, f64) {
    rig.reset_for_seed(scalar_mode, legacy_compat);
    let mut rng = Lcg::new(seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453));
    let mut h = FnvHash::default();
    let mut fsum = 0.0_f64;

    run_workload_1(&mut rng, rig, &mut h);
    let last_pos = run_workload_2(&mut rng, rig, assets, scalar_mode, legacy_compat, &mut h, &mut fsum);
    let server_now = run_workload_3(&mut rng, rig, assets, legacy_compat, &mut h);
    let server_after_4 = run_workload_4(&mut rng, rig, assets, legacy_compat, server_now, &mut h);
    run_workload_5(&mut rng, rig, assets, legacy_compat, last_pos, server_after_4, &mut h);

    (h.h, fsum)
}
