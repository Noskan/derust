//! `EF_*` item effect constants (`server/common/ItemEffect.h`) and safe `EffectNameTable` parser.
//!
//! Fixes both C++ latent bugs in `BaseLoaders.cpp`:
//! - `val == MAX_EFFECTINDEX` (`128`) out-of-bounds write (`val < MAX_EFFECTINDEX` enforced).
//! - Unbounded 24-byte stack `memcpy` and checking `j == MAX_EFFECTINDEX` instead of effect lookup.

use super::MAX_EFFECTINDEX;

pub const EF_LEVEL: u8 = 1;
pub const EF_DAMAGE: u8 = 2;
pub const EF_AC: u8 = 3;
pub const EF_HP: u8 = 4;
pub const EF_MP: u8 = 5;
pub const EF_EXP: u8 = 6;
pub const EF_STR: u8 = 7;
pub const EF_INT: u8 = 8;
pub const EF_DEX: u8 = 9;
pub const EF_CON: u8 = 10;
pub const EF_SPECIAL1: u8 = 11;
pub const EF_SPECIAL2: u8 = 12;
pub const EF_SPECIAL3: u8 = 13;
pub const EF_SPECIAL4: u8 = 14;
pub const EF_POS: u8 = 17;
pub const EF_CLASS: u8 = 18;
pub const EF_WTYPE: u8 = 21;
pub const EF_ATTSPEED: u8 = 26;
pub const EF_REQ_STR: u8 = 22;
pub const EF_REQ_INT: u8 = 23;
pub const EF_REQ_DEX: u8 = 24;
pub const EF_REQ_CON: u8 = 25;
pub const EF_RANGE: u8 = 27;
pub const EF_RUNSPEED: u8 = 29;
pub const EF_GRID: u8 = 33;
pub const EF_VOLATILE: u8 = 38;
pub const EF_KEYID: u8 = 39;
pub const EF_PARRY: u8 = 40;
pub const EF_HITRATE: u8 = 41;
pub const EF_CRITICAL: u8 = 42;
pub const EF_SANC: u8 = 43;
pub const EF_SAVEMANA: u8 = 44;
pub const EF_HPADD: u8 = 45;
pub const EF_MPADD: u8 = 46;
pub const EF_REGENHP: u8 = 47;
pub const EF_REGENMP: u8 = 48;
pub const EF_RESIST1: u8 = 49;
pub const EF_RESIST2: u8 = 50;
pub const EF_RESIST3: u8 = 51;
pub const EF_RESIST4: u8 = 52;
pub const EF_ACADD: u8 = 53;
pub const EF_RESISTALL: u8 = 54;
pub const EF_HWORDGUILD: u8 = 56;
pub const EF_LWORDGUILD: u8 = 57;
pub const EF_QUEST: u8 = 58;
pub const EF_UNIQUE: u8 = 59;
pub const EF_MAGIC: u8 = 60;
pub const EF_AMOUNT: u8 = 61;
pub const EF_HWORDINDEX: u8 = 62;
pub const EF_LWORDINDEX: u8 = 63;
pub const EF_DAMAGEADD: u8 = 67;
pub const EF_MAGICADD: u8 = 68;
pub const EF_HPADD2: u8 = 69;
pub const EF_MPADD2: u8 = 70;
pub const EF_CRITICAL2: u8 = 71;
pub const EF_ACADD2: u8 = 72;
pub const EF_DAMAGE2: u8 = 73;
pub const EF_SPECIALALL: u8 = 74;
pub const EF_INCUBATE: u8 = 78;
pub const EF_MOUNTLIFE: u8 = 79;
pub const EF_MOUNTHP: u8 = 80;
pub const EF_MOUNTSANC: u8 = 81;
pub const EF_MOUNTFEED: u8 = 82;
pub const EF_MOUNTKILL: u8 = 83;
pub const EF_INCUDELAY: u8 = 84;
pub const EF_SUBGUILD: u8 = 85;
pub const EF_PREVBONUS: u8 = 86;
pub const EF_ITEMLEVEL: u8 = 87;
pub const EF_REFLEVEL: u8 = 87;
pub const EF_GAMEROOM: u8 = 88;
pub const EF_GRADE0: u8 = 100;
pub const EF_WDAY: u8 = 106;
pub const EF_HOUR: u8 = 107;
pub const EF_MIN: u8 = 108;
pub const EF_YEAR: u8 = 109;
pub const EF_WMONTH: u8 = 110;
pub const EF_MOBTYPE: u8 = 112;
pub const EF_TRANS: u8 = 112;
pub const EF_ITEMTYPE: u8 = 113;
pub const EF_FAME: u8 = 113;
pub const EF_NOSANC: u8 = 126;
pub const EF_MAXCOL: u8 = 126;

/// Safe 128-entry effect name lookup table parsed from `ItemEffect.h`.
#[derive(Debug, Clone)]
pub struct EffectTable {
    names: Vec<Option<String>>,
}

impl Default for EffectTable {
    fn default() -> Self {
        Self::new()
    }
}

impl EffectTable {
    /// Creates an empty 128-slot effect table.
    #[must_use]
    pub fn new() -> Self {
        Self {
            names: vec![None; MAX_EFFECTINDEX],
        }
    }

    /// Parses `#define EF_* <id>` lines safely (rejects `id >= 128` instead of writing out-of-bounds).
    ///
    /// ```rust
    /// use tmsrv_core::tables::effects::EffectTable;
    /// let tbl = EffectTable::parse_header("#define EF_DAMAGE 2 // phys\n#define EF_OOB 128\n");
    /// assert_eq!(tbl.name_of(2), Some("EF_DAMAGE"));
    /// assert_eq!(tbl.find_index("EF_DAMAGE"), Some(2));
    /// assert_eq!(tbl.find_index("EF_OOB"), None);
    /// ```
    #[must_use]
    pub fn parse_header(header_text: &str) -> Self {
        let mut tbl = Self::new();
        for line in header_text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("//") {
                continue;
            }
            let mut parts = trimmed.split_whitespace();
            if parts.next() != Some("#define") {
                continue;
            }
            let Some(name) = parts.next() else { continue };
            let Some(val_str) = parts.next() else { continue };
            let Ok(val) = val_str.parse::<usize>() else {
                continue;
            };
            if val >= MAX_EFFECTINDEX || tbl.names[val].is_some() {
                continue;
            }
            let capped = &name[..name.len().min(23)];
            tbl.names[val] = Some(capped.to_string());
        }
        tbl
    }

    /// Resolves effect index (`0..127`) to its `#define` symbol name.
    #[must_use]
    pub fn name_of(&self, id: usize) -> Option<&str> {
        self.names.get(id).and_then(Option::as_deref)
    }

    /// Resolves an effect name (e.g. `"EF_DAMAGE"`) to its effect index.
    #[must_use]
    pub fn find_index(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n.as_deref() == Some(name))
    }
}
