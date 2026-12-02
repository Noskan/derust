//! Spell table definition (`STRUCT_SPELL`) and safe `SkillData.csv` loader (`BASE_InitializeSkill`).

use std::fs;
use std::path::Path;

use super::MAX_SPELL_LIST;

/// Spell definition matching `shared/protocol/GameStructs.h::STRUCT_SPELL` (96 bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Spell {
    pub skill_point: i32,
    pub target_type: i32,
    pub mana_spent: i32,
    pub delay: i32,
    pub range: i32,
    pub instance_type: i32,
    pub instance_value: i32,
    pub tick_type: i32,
    pub tick_value: i32,
    pub affect_type: i32,
    pub affect_value: i32,
    pub affect_time: i32,
    pub act1: [i8; 8],
    pub act2: [i8; 8],
    pub instance_attribute: i32,
    pub tick_attribute: i32,
    pub aggressive: i32,
    pub max_target: i32,
    pub b_party: i32,
    pub affect_resist: i32,
    pub passive: i32,
    pub force_damage: i32,
}

/// Complete `[Spell; MAX_SPELL_LIST]` table (`g_pSpell`).
#[derive(Debug, Clone)]
pub struct SpellTable {
    entries: Box<[Spell; MAX_SPELL_LIST]>,
}

impl Default for SpellTable {
    fn default() -> Self {
        Self {
            entries: Box::new([Spell::default(); MAX_SPELL_LIST]),
        }
    }
}

impl SpellTable {
    /// Returns a slice of all [`MAX_SPELL_LIST`] spell entries.
    #[must_use]
    pub fn as_slice(&self) -> &[Spell; MAX_SPELL_LIST] {
        &self.entries
    }

    /// Mutable access to all [`MAX_SPELL_LIST`] spell entries.
    pub fn as_mut_slice(&mut self) -> &mut [Spell; MAX_SPELL_LIST] {
        &mut self.entries
    }

    /// Bounds-checked lookup fixing unchecked `g_pSpell[skill]` reads in `BaseCombat.cpp`.
    #[must_use]
    #[inline]
    pub fn get(&self, skill_num: i32) -> Option<&Spell> {
        if skill_num < 0 {
            return None;
        }
        self.entries.get(skill_num as usize)
    }
}

fn parse_act_bytes(token: &str) -> [i8; 8] {
    let mut out = [0i8; 8];
    let mut parts = token.split('.');
    for slot in out.iter_mut().take(6) {
        let Some(p) = parts.next() else {
            break;
        };
        if let Ok(v) = p.parse::<i8>() {
            *slot = v;
        } else {
            break;
        }
    }
    out
}

/// Parses `SkillData.csv` text into a [`SpellTable`] matching `BaseLoaders.cpp::BASE_InitializeSkill`.
///
/// ```rust
/// use tmsrv_core::tables::spell::load_skill_data_csv;
/// let tbl = load_skill_data_csv("11,0,1,20,2,5,0,0,0,0,0,50,12,1.2.3.4.5.6,0.0.0.0.0.0,0,0,1,1,0,0,0\n");
/// let s = tbl.get(11).unwrap();
/// assert_eq!(s.mana_spent, 20);
/// assert_eq!(s.affect_value, 50);
/// assert_eq!(s.affect_time, 3);
/// assert_eq!(s.act1[..6], [1, 2, 3, 4, 5, 6]);
/// ```
#[must_use]
pub fn load_skill_data_csv(text: &str) -> SpellTable {
    let mut tbl = SpellTable::default();
    let parse_i32 = |opt: Option<&str>| -> i32 { opt.and_then(|s| s.parse::<i32>().ok()).unwrap_or(0) };
    for raw_line in text.lines() {
        let mut tokens = raw_line
            .split(|c: char| c == ',' || c.is_ascii_whitespace())
            .filter(|t| !t.is_empty());
        let Some(idx_str) = tokens.next() else {
            continue;
        };
        let Ok(index) = idx_str.parse::<i32>() else {
            continue;
        };
        if index < 0 || index as usize >= MAX_SPELL_LIST {
            continue;
        }
        let mut s = Spell {
            skill_point: parse_i32(tokens.next()),
            target_type: parse_i32(tokens.next()),
            mana_spent: parse_i32(tokens.next()),
            delay: parse_i32(tokens.next()),
            range: parse_i32(tokens.next()),
            instance_type: parse_i32(tokens.next()),
            instance_value: parse_i32(tokens.next()),
            tick_type: parse_i32(tokens.next()),
            tick_value: parse_i32(tokens.next()),
            affect_type: parse_i32(tokens.next()),
            affect_value: parse_i32(tokens.next()),
            affect_time: parse_i32(tokens.next()) / 4,
            act1: parse_act_bytes(tokens.next().unwrap_or("")),
            act2: parse_act_bytes(tokens.next().unwrap_or("")),
            instance_attribute: parse_i32(tokens.next()),
            tick_attribute: parse_i32(tokens.next()),
            aggressive: parse_i32(tokens.next()),
            max_target: parse_i32(tokens.next()),
            b_party: parse_i32(tokens.next()),
            affect_resist: parse_i32(tokens.next()),
            passive: parse_i32(tokens.next()),
            force_damage: 0,
        };
        let _ = &mut s;
        tbl.entries[index as usize] = s;
    }
    tbl
}

/// Loads `SkillData.csv` from `path` (lossy ASCII/UTF-8 read matching CSV digits).
pub fn load_skill_data_file(path: &Path) -> std::io::Result<SpellTable> {
    let bytes = fs::read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(load_skill_data_csv(&text))
}
