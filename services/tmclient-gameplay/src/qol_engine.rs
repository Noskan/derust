//! Pure Humble-View state machine, eligibility validator, and config codec for `QolHub`
//! (`client/src/ui/QolHub.cpp`).
//!
//! # Examples
//!
//! ```
//! use tmclient_gameplay::qol_catalog::{LOOT_GRADE_D, LOOT_GRADE_E, LOOT_GRADE_F, QolCatalogSoA};
//! use tmclient_gameplay::qol_engine::{LootFilterPacket, PlayerSnapshot, QolEngine};
//!
//! let mut engine = QolEngine::new();
//! engine.load_config_str("enabled=1\ncategory_mask=31\ngrade_mask=56\nquality_mask=12\n");
//! assert!(engine.loot_enabled);
//! assert_eq!(engine.loot_grade_mask, LOOT_GRADE_D | LOOT_GRADE_E | LOOT_GRADE_F);
//!
//! let soa = QolCatalogSoA::new();
//! let player = PlayerSnapshot { char_id: 7, hp: 500, raw_level: 99, equip0_index: 1 };
//! let pkt = engine.try_teleport_id(23, &player, 15_000, Some(&soa));
//! assert!(pkt.is_some());
//! assert!(!engine.visible);
//!
//! let sync = LootFilterPacket {
//!     enabled: 1, grade_mask: 0xFF, quality_mask: 0xFF, flags: 0,
//!     category_mask: 0xFFFF, sold_count: 42, gold_earned: 120_000,
//! };
//! engine.on_packet_loot_filter(&sync);
//! assert_eq!(engine.loot_sold_count, 42);
//! ```

use crate::mix_session::write_u32_ascii;
use crate::qol_catalog::{
    CLIENT_COOLDOWN_MS, DESTINATIONS, LOOT_CAT_ACCESSORIES, LOOT_CAT_ALL, LOOT_CAT_ARMOR, LOOT_CAT_MOUNTS,
    LOOT_CAT_REFINE, LOOT_CAT_WEAPONS, LOOT_GRADE_ALL, LOOT_GRADE_D, LOOT_GRADE_E, LOOT_GRADE_F, LOOT_QUALITY_ALL,
    LOOT_QUALITY_ARCANE, LOOT_QUALITY_LEGEND, QolCatalogSoA, QolTpDestination, find_destination_by_id,
};
use crate::qol_format::{ascii_bloom_mask, matches_search_scalar};
pub use crate::qol_packets::{
    LootFilterPacket, MSG_QOL_LOOT_FILTER_BYTES, MSG_QOL_TELEPORT_BYTES, PlayerSnapshot, TeleportCheck,
    build_loot_filter_packet, build_teleport_packet,
};

/// Pure domain state machine for `QolHub`.
#[derive(Clone, Debug)]
pub struct QolEngine {
    /// Whether `Init` has executed (`m_bInitialized`).
    pub initialized: bool,
    /// Whether the main `[F5]` window is open (`m_bVisible`).
    pub visible: bool,
    /// Category filter (`-1` = All, `0..=3` = `QolTpCategory`).
    pub category_filter: i32,
    /// Currently highlighted destination ID (`m_wSelectedDestId`).
    pub selected_dest_id: u16,
    /// Search input text capped at 63 bytes (`m_szSearch[64]`).
    pub search_query: String,
    /// Active help topic index (`0..10`, `m_nLootFocusIdx`).
    pub loot_focus_idx: usize,
    /// Timestamp (`dwServerTime`) of the last sent teleport request (`m_dwLastTeleportSent`).
    pub last_teleport_sent: u32,
    /// Master loot-filter switch (`m_bLootEnabled`).
    pub loot_enabled: bool,
    /// Active loot category bitmask (`m_wLootCategoryMask`).
    pub loot_category_mask: u16,
    /// Active equipment grade bitmask (`m_cLootGradeMask`).
    pub loot_grade_mask: u8,
    /// Active armor quality bitmask (`m_cLootQualityMask`).
    pub loot_quality_mask: u8,
    /// Session filtered drop counter (`m_dwLootSoldCount`).
    pub loot_sold_count: u32,
    /// Session auto-sold gold counter (`m_dwLootGoldEarned`).
    pub loot_gold_earned: u32,
    /// Whether local config has been synced with `TMSrv` (`m_bLootSynced`).
    pub loot_synced: bool,
    /// Whether `QolLootFilter.cfg` was loaded or saved locally (`m_bLootHasLocalConfig`).
    pub loot_has_local_config: bool,
}

impl Default for QolEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl QolEngine {
    /// Creates a fresh [`QolEngine`] matching `QolHub::QolHub()`.
    pub fn new() -> Self {
        Self {
            initialized: false,
            visible: false,
            category_filter: 0,
            selected_dest_id: 1,
            search_query: String::new(),
            loot_focus_idx: 0,
            last_teleport_sent: 0,
            loot_enabled: false,
            loot_category_mask: LOOT_CAT_ALL,
            loot_grade_mask: LOOT_GRADE_ALL,
            loot_quality_mask: LOOT_QUALITY_ALL,
            loot_sold_count: 0,
            loot_gold_earned: 0,
            loot_synced: false,
            loot_has_local_config: false,
        }
    }

    /// Resets session fields on disconnect/character switch (`QolHub::Reset`).
    pub fn reset(&mut self) {
        self.visible = false;
        self.last_teleport_sent = 0;
        self.loot_sold_count = 0;
        self.loot_gold_earned = 0;
        self.loot_synced = false;
        self.initialized = false;
    }

    /// Initializes the engine from optional `QolLootFilter.cfg` contents (`QolHub::Init`).
    pub fn init_with_config(&mut self, cfg_contents: Option<&str>) {
        if self.initialized {
            return;
        }
        if let Some(txt) = cfg_contents {
            self.load_config_str(txt);
        }
        self.initialized = true;
    }

    /// Updates the search text, truncating cleanly at 63 bytes (`sizeof(m_szSearch) - 1`).
    pub fn set_search(&mut self, text: &str) {
        self.search_query.clear();
        let bytes = text.as_bytes();
        let cap = bytes.len().min(63);
        if let Ok(s) = core::str::from_utf8(&bytes[..cap]) {
            self.search_query.push_str(s);
        } else {
            for ch in text.chars() {
                if self.search_query.len() + ch.len_utf8() <= 63 {
                    self.search_query.push(ch);
                } else {
                    break;
                }
            }
        }
    }

    /// Parses `QolLootFilter.cfg` key-value lines (`QolHub::LoadLootConfigLocal`).
    pub fn load_config_str(&mut self, content: &str) {
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if let Some(rest) = line.strip_prefix("enabled=") {
                if let Ok(v) = rest.trim().parse::<u32>() {
                    self.loot_enabled = v != 0;
                }
            } else if let Some(rest) = line.strip_prefix("category_mask=") {
                if let Ok(v) = rest.trim().parse::<u32>() {
                    self.loot_category_mask = (v as u16) & LOOT_CAT_ALL;
                }
            } else if let Some(rest) = line.strip_prefix("grade_mask=") {
                if let Ok(v) = rest.trim().parse::<u32>() {
                    self.loot_grade_mask = (v as u8) & LOOT_GRADE_ALL;
                }
            } else if let Some(rest) = line.strip_prefix("quality_mask=")
                && let Ok(v) = rest.trim().parse::<u32>()
            {
                self.loot_quality_mask = (v as u8) & LOOT_QUALITY_ALL;
            }
        }
        self.loot_has_local_config = true;
    }

    /// Serializes `QolLootFilter.cfg` contents (`QolHub::SaveLootConfigLocal`).
    pub fn serialize_config_str(&self) -> String {
        format!(
            "enabled={}\ncategory_mask={}\ngrade_mask={}\nquality_mask={}\n",
            u32::from(self.loot_enabled),
            u32::from(self.loot_category_mask & LOOT_CAT_ALL),
            u32::from(self.loot_grade_mask & LOOT_GRADE_ALL),
            u32::from(self.loot_quality_mask & LOOT_QUALITY_ALL),
        )
    }

    /// Encodes a 28-byte `MSG_QolLootFilter` sync packet (`QolHub::SendLootFilterSync`).
    #[inline]
    pub fn build_loot_sync_packet(&self, char_id: u32, flags: u8) -> Option<[u8; MSG_QOL_LOOT_FILTER_BYTES]> {
        build_loot_filter_packet(
            char_id,
            self.loot_enabled,
            self.loot_category_mask,
            self.loot_grade_mask,
            self.loot_quality_mask,
            flags,
        )
    }

    /// Periodic auto-sync when entering `ESCENE_FIELD` (`QolHub::UpdatePeriodic`).
    pub fn update_periodic(
        &mut self,
        char_id: u32,
        in_field_with_human: bool,
    ) -> Option<[u8; MSG_QOL_LOOT_FILTER_BYTES]> {
        if !self.initialized {
            return None;
        }
        if !self.loot_synced && self.loot_has_local_config && char_id != 0 && in_field_with_human {
            self.loot_synced = true;
            return self.build_loot_sync_packet(char_id, 0);
        }
        None
    }

    /// Applies an incoming `MSG_QolLootFilter` packet from `TMSrv` (`QolHub::OnPacketLootFilter`).
    pub fn on_packet_loot_filter(&mut self, pkt: &LootFilterPacket) {
        self.loot_enabled = pkt.enabled != 0;
        self.loot_grade_mask = pkt.grade_mask & LOOT_GRADE_ALL;
        self.loot_quality_mask = pkt.quality_mask & LOOT_QUALITY_ALL;
        self.loot_category_mask = pkt.category_mask & LOOT_CAT_ALL;
        self.loot_sold_count = pkt.sold_count;
        self.loot_gold_earned = pkt.gold_earned;
        self.loot_synced = true;
    }

    /// Applies preset `0..=2` (`QolHub::ApplyLootPreset`), returning `true` if valid.
    pub fn apply_loot_preset(&mut self, preset_index: i32) -> bool {
        let farm_cats = LOOT_CAT_WEAPONS | LOOT_CAT_ARMOR | LOOT_CAT_ACCESSORIES | LOOT_CAT_REFINE | LOOT_CAT_MOUNTS;
        match preset_index {
            0 => {
                self.loot_enabled = false;
                self.loot_category_mask = LOOT_CAT_ALL;
                self.loot_grade_mask = LOOT_GRADE_ALL;
                self.loot_quality_mask = LOOT_QUALITY_ALL;
                self.loot_focus_idx = 0;
            }
            1 => {
                self.loot_enabled = true;
                self.loot_category_mask = farm_cats;
                self.loot_grade_mask = LOOT_GRADE_D | LOOT_GRADE_E | LOOT_GRADE_F;
                self.loot_quality_mask = LOOT_QUALITY_ARCANE | LOOT_QUALITY_LEGEND;
                self.loot_focus_idx = 8;
            }
            2 => {
                self.loot_enabled = true;
                self.loot_category_mask = farm_cats;
                self.loot_grade_mask = LOOT_GRADE_E | LOOT_GRADE_F;
                self.loot_quality_mask = LOOT_QUALITY_ARCANE | LOOT_QUALITY_LEGEND;
                self.loot_focus_idx = 8;
            }
            _ => return false,
        }
        self.loot_has_local_config = true;
        true
    }

    /// Zero-allocation stack-buffer teleport eligibility evaluator (`soa_simd` fast path).
    pub fn can_teleport_to_buf<'a>(
        &self,
        dest: Option<&QolTpDestination>,
        player: &PlayerSnapshot,
        server_time: u32,
        buf: &'a mut [u8; 48],
    ) -> (bool, &'a [u8], i32) {
        let Some(d) = dest else {
            return (false, b"Selecione um destino", -1);
        };
        let mut cooldown_permille = -1i32;
        if self.last_teleport_sent != 0 && server_time >= self.last_teleport_sent {
            let elapsed = server_time - self.last_teleport_sent;
            if elapsed < CLIENT_COOLDOWN_MS {
                let frac = (elapsed as f32) / (CLIENT_COOLDOWN_MS as f32);
                cooldown_permille = (frac * 1000.0 + 0.5) as i32;
            }
        }
        if !player.is_alive() {
            return (false, b"Personagem morto", cooldown_permille);
        }
        let display_lvl = player.display_level();
        if display_lvl < 1001 {
            if !player.is_evolved() && display_lvl < d.min_level {
                let pfx = "Nível mínimo: ".as_bytes();
                buf[..pfx.len()].copy_from_slice(pfx);
                let n = write_u32_ascii(d.min_level.max(0) as u32, &mut buf[pfx.len()..]);
                return (false, &buf[..pfx.len() + n], cooldown_permille);
            }
            if self.last_teleport_sent != 0 && server_time >= self.last_teleport_sent {
                let elapsed = server_time - self.last_teleport_sent;
                if elapsed < CLIENT_COOLDOWN_MS {
                    let rem = (CLIENT_COOLDOWN_MS - elapsed).div_ceil(1000);
                    buf[..8].copy_from_slice(b"Aguarde ");
                    let n = write_u32_ascii(rem, &mut buf[8..]);
                    buf[8 + n..12 + n].copy_from_slice(b"s...");
                    return (false, &buf[..12 + n], cooldown_permille);
                }
            }
        }
        (true, b"Pronto para teleportar", cooldown_permille)
    }

    /// Evaluates teleport eligibility and returns a [`TeleportCheck`].
    pub fn can_teleport_to(
        &self,
        dest: Option<&QolTpDestination>,
        player: &PlayerSnapshot,
        server_time: u32,
    ) -> TeleportCheck {
        let mut buf = [0u8; 48];
        let (allowed, reason_bytes, cooldown_permille) = self.can_teleport_to_buf(dest, player, server_time, &mut buf);
        TeleportCheck {
            allowed,
            reason: String::from_utf8_lossy(reason_bytes).into_owned(),
            cooldown_permille,
        }
    }

    /// Convenience wrapper checking teleport eligibility by destination ID.
    pub fn can_teleport_to_id(&self, id: u16, player: &PlayerSnapshot, server_time: u32) -> TeleportCheck {
        self.can_teleport_to(find_destination_by_id(id), player, server_time)
    }

    /// Attempts to teleport to `dest_id`, updating cooldown and closing the window on success.
    pub fn try_teleport_id(
        &mut self,
        dest_id: u16,
        player: &PlayerSnapshot,
        server_time: u32,
        soa: Option<&QolCatalogSoA>,
    ) -> Option<[u8; MSG_QOL_TELEPORT_BYTES]> {
        let dest = match soa {
            Some(s) => s.destination_by_id(dest_id),
            None => find_destination_by_id(dest_id),
        }?;
        let mut buf = [0u8; 48];
        let (allowed, _, _) = self.can_teleport_to_buf(Some(dest), player, server_time, &mut buf);
        if !allowed {
            return None;
        }
        self.last_teleport_sent = server_time;
        self.visible = false;
        Some(build_teleport_packet(player.char_id, dest.id))
    }

    /// Zero-allocation stack-buffer destination filter & row selector (`soa_simd` fast path).
    pub fn filter_and_select_into(
        &mut self,
        clicked_id: Option<u16>,
        soa: Option<&QolCatalogSoA>,
        out: &mut [(u16, u8); 28],
    ) -> usize {
        let mut count = 0usize;
        let mut first_visible: Option<u16> = None;
        let mut selected_visible = false;

        let mut qbuf = [0u8; 64];
        let qlen = self.search_query.len().min(64);
        for (i, &b) in self.search_query.as_bytes()[..qlen].iter().enumerate() {
            qbuf[i] = b.to_ascii_lowercase();
        }
        let qslice = &qbuf[..qlen];
        let qmask = ascii_bloom_mask(qslice);

        for (idx, dest) in DESTINATIONS.iter().enumerate() {
            if self.category_filter >= 0 && (dest.category as i32) != self.category_filter {
                continue;
            }
            let matches = match soa {
                Some(s) => s.matches_prepared(idx, qslice, qmask),
                None => matches_search_scalar(dest, &self.search_query),
            };
            if !matches {
                continue;
            }
            if first_visible.is_none() {
                first_visible = Some(dest.id);
            }
            if dest.id == self.selected_dest_id {
                selected_visible = true;
            }
            out[count] = (dest.id, u8::from(dest.id == self.selected_dest_id));
            count += 1;
            if clicked_id == Some(dest.id) {
                self.selected_dest_id = dest.id;
            }
        }

        if !selected_visible && let Some(first_id) = first_visible {
            self.selected_dest_id = first_id;
        }
        count
    }

    /// Filters destinations (`AoS` / `SoA`) returning a `Vec<(id, selected)>`.
    pub fn filter_and_select(&mut self, clicked_id: Option<u16>, soa: Option<&QolCatalogSoA>) -> Vec<(u16, u8)> {
        let mut buf = [(0u16, 0u8); 28];
        let n = self.filter_and_select_into(clicked_id, soa, &mut buf);
        buf[..n].to_vec()
    }
}
