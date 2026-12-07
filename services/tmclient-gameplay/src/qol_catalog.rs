//! Static catalog of WYD Global QoL loot categories, contextual help strings,
//! teleport metadata types, and 64-bit ASCII bloom-indexed [`QolCatalogSoA`].
//!
//! # Examples
//!
//! ```
//! use tmclient_gameplay::qol_catalog::{DESTINATIONS, QolCatalogSoA, QolTpCategory, find_destination_by_id};
//!
//! assert_eq!(DESTINATIONS.len(), 28);
//! let armia = find_destination_by_id(1).unwrap();
//! assert_eq!(armia.name, "Armia");
//! assert_eq!(armia.category, QolTpCategory::City);
//!
//! let soa = QolCatalogSoA::new();
//! assert!(soa.matches_search(5, "Odin"));
//! assert!(!soa.matches_search(0, "Kefra"));
//! ```

pub use crate::qol_destinations::DESTINATIONS;
use crate::qol_format::{ascii_bloom_mask, contains_prelowered};

/// Default loot filter configuration file name (`QolLootFilter.cfg`).
pub const LOOT_CONFIG_FILE: &str = "QolLootFilter.cfg";
/// Client-side teleport cooldown in milliseconds (`5,000 ms`).
pub const CLIENT_COOLDOWN_MS: u32 = 5_000;
/// Opcode for `MSG_QolTeleport` (`0x02F0`).
pub const MSG_QOL_TELEPORT_OPCODE: u16 = 0x02F0;
/// Opcode for `MSG_QolLootFilter` (`0x03F1`).
pub const MSG_QOL_LOOT_FILTER_OPCODE: u16 = 0x03F1;

/// Loot category bitmasks (`LOOT_CAT_*`).
pub const LOOT_CAT_WEAPONS: u16 = 1 << 0;
/// Armor loot bit (`1 << 1`).
pub const LOOT_CAT_ARMOR: u16 = 1 << 1;
/// Accessories & capes bit (`1 << 2`).
pub const LOOT_CAT_ACCESSORIES: u16 = 1 << 2;
/// Potions & mount rations bit (`1 << 3`).
pub const LOOT_CAT_POTIONS: u16 = 1 << 3;
/// Dusts & refine ores bit (`1 << 4`).
pub const LOOT_CAT_REFINE: u16 = 1 << 4;
/// Mounts & eggs bit (`1 << 5`).
pub const LOOT_CAT_MOUNTS: u16 = 1 << 5;
/// Skill books & miscellaneous drops bit (`1 << 6`).
pub const LOOT_CAT_MISC: u16 = 1 << 6;
/// Mask of all 7 valid loot categories (`0x007F`).
pub const LOOT_CAT_ALL: u16 = 0x007F;

/// Grade A bit (`1 << 0`).
pub const LOOT_GRADE_A: u8 = 1 << 0;
/// Grade B bit (`1 << 1`).
pub const LOOT_GRADE_B: u8 = 1 << 1;
/// Grade C bit (`1 << 2`).
pub const LOOT_GRADE_C: u8 = 1 << 2;
/// Grade D bit (`1 << 3`).
pub const LOOT_GRADE_D: u8 = 1 << 3;
/// Grade E bit (`1 << 4`).
pub const LOOT_GRADE_E: u8 = 1 << 4;
/// Grade F bit (`1 << 5`).
pub const LOOT_GRADE_F: u8 = 1 << 5;
/// Mask of all 6 equipment grades A..F (`0x3F`).
pub const LOOT_GRADE_ALL: u8 = 0x3F;

/// Normal armor quality bit (`1 << 0`).
pub const LOOT_QUALITY_NORMAL: u8 = 1 << 0;
/// Mystic armor quality bit (`1 << 1`).
pub const LOOT_QUALITY_MYSTIC: u8 = 1 << 1;
/// Arcane armor quality bit (`1 << 2`).
pub const LOOT_QUALITY_ARCANE: u8 = 1 << 2;
/// Legendary armor quality bit (`1 << 3`).
pub const LOOT_QUALITY_LEGEND: u8 = 1 << 3;
/// Mask of all 4 armor qualities (`0x0F`).
pub const LOOT_QUALITY_ALL: u8 = 0x0F;

/// Quick preset button labels (`kLootPresetLabels`).
pub const LOOT_PRESET_LABELS: [&str; 3] = ["Coletar Tudo", "Farm D+ Arc+", "Endgame E/F"];
/// Equipment grade checkbox labels (`kGradeLabels`).
pub const GRADE_LABELS: [&str; 6] = ["A", "B", "C", "D", "E", "F"];
/// Armor quality checkbox labels (`kQualityLabels`).
pub const QUALITY_LABELS: [&str; 4] = ["Normal", "Místico", "Arcano", "Lendário"];
/// Short armor quality summary tokens (`kQualityShortLabels`).
pub const QUALITY_SHORT_LABELS: [&str; 4] = ["Norm", "Míst", "Arc", "Lend"];
/// Short category radio labels (`kCategoryLabels`).
pub const CATEGORY_LABELS: [&str; 4] = ["Cidades", "Quests", "Farm", "Bosses/Evt"];
/// Full category header titles (`kCategoryFullNames`).
pub const CATEGORY_FULL_NAMES: [&str; 4] = ["Cidade", "Quest (NPC / Entrada)", "Área de Farm", "Boss / Evento"];

/// Teleport destination category (`QolTpCategory`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum QolTpCategory {
    /// Major town / hub (`0`).
    City = 0,
    /// Quest NPC / entrance (`1`).
    Quest = 1,
    /// Leveling & gold spot (`2`).
    Farm = 2,
    /// Boss / Kingdom / Endgame event (`3`).
    BossEvent = 3,
}

/// Static display metadata for a QoL teleport destination (`QolTpDestination`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QolTpDestination {
    /// Unique destination ID (`1..34`).
    pub id: u16,
    /// Destination category tab.
    pub category: QolTpCategory,
    /// Display name.
    pub name: &'static str,
    /// Target world X (`0` if dynamic).
    pub x: i32,
    /// Target world Y (`0` if dynamic).
    pub y: i32,
    /// Minimum Mortal level (`1` if unrestricted).
    pub min_level: i32,
    /// `true` when coordinates depend on player Kingdom (`Red`/`Blue`/neutral).
    pub dynamic_kingdom: bool,
    /// Compact requirement badge shown in table column 2.
    pub badge: &'static str,
    /// Description line 1.
    pub desc_line1: &'static str,
    /// Description line 2.
    pub desc_line2: &'static str,
    /// Description line 3.
    pub desc_line3: &'static str,
}

/// Loot filter category row metadata (`QolCategoryRowDef`).
#[derive(Clone, Copy, Debug)]
pub struct QolCategoryRowDef {
    /// Category bit in `LOOT_CAT_ALL`.
    pub bit: u16,
    /// Display label.
    pub label: &'static str,
    /// Index into [`LOOT_HELP`].
    pub help_idx: usize,
}

/// Contextual help title and description (`QolLootHelpInfo`).
#[derive(Clone, Copy, Debug)]
pub struct QolLootHelpInfo {
    /// Section title.
    pub title: &'static str,
    /// Detailed explanation.
    pub desc: &'static str,
}

/// All 7 loot filter category definitions (`kLootCategories`).
pub const LOOT_CATEGORIES: [QolCategoryRowDef; 7] = [
    QolCategoryRowDef {
        bit: LOOT_CAT_WEAPONS,
        label: "Armas & Escudos",
        help_idx: 1,
    },
    QolCategoryRowDef {
        bit: LOOT_CAT_ARMOR,
        label: "Armaduras",
        help_idx: 2,
    },
    QolCategoryRowDef {
        bit: LOOT_CAT_ACCESSORIES,
        label: "Acessórios & Capas",
        help_idx: 3,
    },
    QolCategoryRowDef {
        bit: LOOT_CAT_POTIONS,
        label: "Poções & Rações",
        help_idx: 4,
    },
    QolCategoryRowDef {
        bit: LOOT_CAT_REFINE,
        label: "Poeiras & Minérios",
        help_idx: 5,
    },
    QolCategoryRowDef {
        bit: LOOT_CAT_MOUNTS,
        label: "Montarias & Ovos",
        help_idx: 6,
    },
    QolCategoryRowDef {
        bit: LOOT_CAT_MISC,
        label: "Livros & Outros",
        help_idx: 7,
    },
];

/// All 10 contextual help topics (`kLootHelp`).
pub const LOOT_HELP: [QolLootHelpInfo; 10] = [
    QolLootHelpInfo {
        title: "Filtro de Drop & Auto-Venda",
        desc: "Liga ou desliga o filtro inteligente de drops com auto-venda direta em NPC para todos os monstros derrotados.",
    },
    QolLootHelpInfo {
        title: "Armas & Escudos",
        desc: "Espadas, arcos, cajados, garras, lanças e escudos. Quando marcada, mantém apenas os itens das Grades A-F ativas abaixo e vende o resto.",
    },
    QolLootHelpInfo {
        title: "Armaduras",
        desc: "Elmo, peito, calça, luva e bota. Respeita simultaneamente as Grades A-F e as Qualidades (Normal a Lendário) selecionadas abaixo.",
    },
    QolLootHelpInfo {
        title: "Acessórios & Capas",
        desc: "Anéis, braceletes, amuletos, brincos, orbs e capas. Respeita as Grades A-F selecionadas abaixo.",
    },
    QolLootHelpInfo {
        title: "Poções & Rações",
        desc: "Poções de HP/MP, antídotos e rações de montaria. Quando desmarcada, descarta automaticamente para não lotar o inventário (não gera Gold).",
    },
    QolLootHelpInfo {
        title: "Poeiras & Minérios",
        desc: "Poeira de Oriharucon, Poeira de Lactolerium, restos, safiras, minérios, joias e materiais de refinação/composição.",
    },
    QolLootHelpInfo {
        title: "Montarias & Ovos",
        desc: "Ovos, âmagos, crias e poções de crescimento/vida de montaria dropados em campo.",
    },
    QolLootHelpInfo {
        title: "Livros & Outros",
        desc: "Livros de skill, pergaminhos comuns e demais drops fora das categorias especiais protegidas pelo servidor.",
    },
    QolLootHelpInfo {
        title: "Grades (A - F)",
        desc: "Controla quais Grades de equipamento (A até F) são guardadas no inventário. Grades desmarcadas são vendidas automaticamente.",
    },
    QolLootHelpInfo {
        title: "Qualidades de Armadura",
        desc: "Filtra armaduras Normal, Místico, Arcano e Lendário. Armas e sets E/F seguem a seleção de Grades.",
    },
];

/// Looks up a [`QolTpDestination`] by its ID (`1..34`), returning `None` if absent.
#[inline]
pub fn find_destination_by_id(id: u16) -> Option<&'static QolTpDestination> {
    DESTINATIONS.iter().find(|d| d.id == id)
}

/// SoA search index over [`DESTINATIONS`] using a 64-bit ASCII bloom filter.
#[derive(Clone, Debug)]
pub struct QolCatalogSoA {
    /// 64-bit character-presence bloom mask (`name | desc1 | desc2 | desc3`) per destination.
    pub bloom_masks: [u64; 28],
    /// Pre-lowercased `[name, desc1, desc2, desc3]` byte vectors per destination.
    pub lowered_fields: [[Vec<u8>; 4]; 28],
    /// Direct ID-to-index LUT for destination IDs `0..=34` (`0xFF` when unmapped).
    pub id_to_index: [u8; 35],
}

impl Default for QolCatalogSoA {
    fn default() -> Self {
        Self::new()
    }
}

impl QolCatalogSoA {
    /// Builds the pre-lowercased SoA search index for all 28 destinations.
    pub fn new() -> Self {
        let mut bloom_masks = [0u64; 28];
        let lowered_fields = core::array::from_fn(|i| {
            let d = &DESTINATIONS[i];
            let fields = [d.name, d.desc_line1, d.desc_line2, d.desc_line3];
            let mut mask = 0u64;
            let low: [Vec<u8>; 4] = core::array::from_fn(|k| {
                mask |= ascii_bloom_mask(fields[k].as_bytes());
                fields[k].as_bytes().iter().map(|b| b.to_ascii_lowercase()).collect()
            });
            bloom_masks[i] = mask;
            low
        });

        let mut id_to_index = [0xFFu8; 35];
        for (idx, d) in DESTINATIONS.iter().enumerate() {
            if (d.id as usize) < id_to_index.len() {
                id_to_index[d.id as usize] = idx as u8;
            }
        }

        Self {
            bloom_masks,
            lowered_fields,
            id_to_index,
        }
    }

    /// O(1) lookup of a destination by `id` using the direct `id_to_index` LUT.
    #[inline]
    pub fn destination_by_id(&self, id: u16) -> Option<&'static QolTpDestination> {
        let idx = *self.id_to_index.get(id as usize)?;
        if idx == 0xFF {
            None
        } else {
            Some(&DESTINATIONS[idx as usize])
        }
    }

    /// Evaluates whether destination `idx` (`0..28`) matches `query` using a precomputed
    /// `query_mask` and pre-lowercased `query_lower` slice.
    #[inline]
    pub fn matches_prepared(&self, idx: usize, query_lower: &[u8], query_mask: u64) -> bool {
        if query_lower.is_empty() {
            return true;
        }
        if (self.bloom_masks[idx] & query_mask) != query_mask {
            return false;
        }
        self.lowered_fields[idx]
            .iter()
            .any(|field| contains_prelowered(field, query_lower))
    }

    /// Convenience search check for destination `idx` against raw `query`.
    pub fn matches_search(&self, idx: usize, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        let mut qbuf = [0u8; 64];
        let qlen = query.len().min(64);
        for (i, &b) in query.as_bytes()[..qlen].iter().enumerate() {
            qbuf[i] = b.to_ascii_lowercase();
        }
        let mask = ascii_bloom_mask(&qbuf[..qlen]);
        self.matches_prepared(idx, &qbuf[..qlen], mask)
    }
}
