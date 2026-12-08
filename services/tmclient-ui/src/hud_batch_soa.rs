//! Data-Oriented Struct-of-Arrays (`HudAffectSoA`) 32-slot buff/food/rental kernel
//! and zero-churn Mortal + Sephira skill grid diffing engine (`TMFieldScene_HUD.cpp`).
//!
//! Fixes **Latent Bug #4** (`m_pSkillSecGrid2` unassigned `ItemIndex` heap-thrashing all
//! 12 Sephira skill slots on every `UpdateScoreUI(0)`) and **Latent Bug #7** (`m_cShortSkill[-1]`).

use crate::ui_types::AffectEntry;

/// Food saturation countdown thresholds (`TMGlobal.h::g_sTimeTable`).
pub const FOOD_TIME_TABLE: [i32; 7] = [120, 240, 360, 3360, 3656, 5936, 7375];

/// Food timer ARGB colors corresponding to [`FOOD_TIME_TABLE`] (`TMGlobal.h::g_dwFoodColor`).
pub const FOOD_COLORS: [u32; 7] = [
    0xFF00_0000,
    0xFFFF_00FF,
    0xFFFF_AA00,
    0xFFFF_FF00,
    0xFF00_FFFF,
    0xFFAA_AAFF,
    0xFFFF_FFFF,
];

/// Skill icon texture lookup table for active affects (`TMGlobal.h::g_AffectSkillType`).
pub const AFFECT_SKILL_TYPE: [i32; 50] = [
    -1, 1, 41, 16, 165, 119, 105, 19, 161, 44, 51, 43, 84, 11, 3, 45, 71, 5, 46, 76, 40, 77, 37, 54, 13, 53, 89, 75,
    95, 102, 163, 85, 47, 96, 164, 125, 92, 81, 87, 162, 96, 26, 121, 129, 99, 114, 130, 147, 140, 165,
];

/// Cache-line-aligned (`64`-byte) Struct-of-Arrays arena for evaluating all 32 HUD affect
/// labels, skill icons, food saturation colors, and leap-year rental expirations in batch.
#[repr(align(64))]
#[derive(Clone, Debug)]
pub struct HudAffectSoA {
    pub us_affect: [u16; 32],
    pub types: [u8; 32],
    pub levels: [u8; 32],
    pub values: [u16; 32],
    pub times: [u32; 32],
    /// Index into `g_pAffectTable` (`0..50`), or `-1` for blank `" "`.
    pub label_type_idx: [i8; 32],
    /// Bitmask of active slots where `types[slot] > 0`.
    pub active_mask: u32,
    /// Icon texture index (`AFFECT_SKILL_TYPE[type]`, or `0` when `>= 50`).
    pub icon_tex: [i32; 32],
    /// `1` when `times[slot] >= 1_000_000` and `add > 0` (rental days format), `0` otherwise.
    pub is_rental: [u8; 32],
    /// Remaining rental days (`freeDay`) when `is_rental[slot] == 1`.
    pub rental_free_days: [i32; 32],
    /// Optional color update for `m_pAffect[0]` when slot 0 is active.
    pub slot0_food_color: Option<u32>,
}

impl Default for HudAffectSoA {
    fn default() -> Self {
        Self {
            us_affect: [0; 32],
            types: [0; 32],
            levels: [0; 32],
            values: [0; 32],
            times: [0; 32],
            label_type_idx: [-1; 32],
            active_mask: 0,
            icon_tex: [0; 32],
            is_rental: [0; 32],
            rental_free_days: [0; 32],
            slot0_food_color: None,
        }
    }
}

impl HudAffectSoA {
    /// Loads AoS `m_usAffect[32]` and `m_stAffect[32]` arrays into contiguous SoA lanes.
    pub fn load_from_aos(&mut self, us_affect: &[u16; 32], st_affect: &[AffectEntry; 32]) {
        self.us_affect = *us_affect;
        for ((((ty, lv), vl), tm), src) in self
            .types
            .iter_mut()
            .zip(self.levels.iter_mut())
            .zip(self.values.iter_mut())
            .zip(self.times.iter_mut())
            .zip(st_affect.iter())
        {
            *ty = src.affect_type;
            *lv = src.level;
            *vl = src.value;
            *tm = src.time;
        }
    }

    /// Vectorizable SoA batch evaluation across all 32 affect slots.
    ///
    /// # Examples
    ///
    /// ```
    /// use tmclient_ui::hud_batch_soa::HudAffectSoA;
    /// let mut soa = HudAffectSoA::default();
    /// soa.us_affect[0] = 4 << 8;
    /// soa.types[0] = 4;
    /// soa.times[0] = 200;
    /// soa.evaluate_soa(26, 100);
    /// assert_eq!(soa.label_type_idx[0], 4);
    /// assert_eq!(soa.slot0_food_color, Some(0xFFFF_00FF));
    /// ```
    pub fn evaluate_soa(&mut self, cur_year: i32, cur_days: i32) {
        // Lane pass 1: label indices (32 contiguous u16 -> i8 shifts)
        for (dst, &us) in self.label_type_idx.iter_mut().zip(self.us_affect.iter()) {
            let t = i32::from(us) >> 8;
            *dst = if (0..50).contains(&t) { t as i8 } else { -1 };
        }

        // Lane pass 2: active mask, icon textures, and leap-year rental days
        let mut mask = 0_u32;
        for (idx, ((((&ty, &tm), icon), is_rent), rent_days)) in self
            .types
            .iter()
            .zip(self.times.iter())
            .zip(self.icon_tex.iter_mut())
            .zip(self.is_rental.iter_mut())
            .zip(self.rental_free_days.iter_mut())
            .enumerate()
        {
            if ty > 0 {
                mask |= 1_u32 << idx;
                let ty_usize = ty as usize;
                *icon = if ty_usize < AFFECT_SKILL_TYPE.len() {
                    AFFECT_SKILL_TYPE[ty_usize]
                } else {
                    0
                };
                if tm >= 1_000_000 {
                    let (has_add, free_day) = compute_rental_free_days(tm, cur_year, cur_days);
                    *is_rent = u8::from(has_add);
                    *rent_days = free_day;
                } else {
                    *is_rent = 0;
                    *rent_days = 0;
                }
            } else {
                *icon = 0;
                *is_rent = 0;
                *rent_days = 0;
            }
        }
        self.active_mask = mask;

        // Lane pass 3: slot-0 food saturation color
        self.slot0_food_color = if self.types[0] > 0 {
            Some(resolve_food_color(self.times[0] as i32))
        } else {
            None
        };
    }

    /// Reference AoS scalar evaluation used for Stage 2 (`safe_rust`, `--scalar`) benchmarking.
    pub fn evaluate_scalar(
        &mut self,
        us_affect: &[u16; 32],
        st_affect: &[AffectEntry; 32],
        cur_year: i32,
        cur_days: i32,
    ) {
        self.active_mask = 0;
        self.slot0_food_color = None;
        for (idx, (&us, aff)) in us_affect.iter().zip(st_affect.iter()).enumerate() {
            let t = i32::from(us) >> 8;
            self.label_type_idx[idx] = if (0..50).contains(&t) { t as i8 } else { -1 };
            self.types[idx] = aff.affect_type;
            self.levels[idx] = aff.level;
            self.values[idx] = aff.value;
            self.times[idx] = aff.time;

            if aff.affect_type > 0 {
                self.active_mask |= 1_u32 << idx;
                let ty_usize = aff.affect_type as usize;
                self.icon_tex[idx] = if ty_usize < AFFECT_SKILL_TYPE.len() {
                    AFFECT_SKILL_TYPE[ty_usize]
                } else {
                    0
                };
                if aff.time >= 1_000_000 {
                    let (has_add, free_day) = compute_rental_free_days(aff.time, cur_year, cur_days);
                    self.is_rental[idx] = u8::from(has_add);
                    self.rental_free_days[idx] = free_day;
                } else {
                    self.is_rental[idx] = 0;
                    self.rental_free_days[idx] = 0;
                }
                if idx == 0 {
                    self.slot0_food_color = Some(resolve_food_color(aff.time as i32));
                }
            } else {
                self.icon_tex[idx] = 0;
                self.is_rental[idx] = 0;
                self.rental_free_days[idx] = 0;
            }
        }
    }
}

/// Computes `(has_add, free_days)` for rental buff timestamps (`Time >= 1_000_000`).
#[must_use]
#[inline]
pub const fn compute_rental_free_days(raw_time: u32, cur_year: i32, cur_days: i32) -> (bool, i32) {
    let add = (raw_time / 1_000_000) as i32;
    if add == 0 {
        return (false, 0);
    }
    let year = ((raw_time % 1_000_000) / 10_000) as i32;
    let day = (raw_time % 10_000) as i32;
    let year_days = if year % 4 == 0 { 366 } else { 365 };
    let default_days = match add {
        4 => 7,
        5 => 15,
        6 => 30,
        _ => 0,
    };
    let free = default_days - year_days * (cur_year - year) - (cur_days - day);
    (true, free)
}

/// Resolves the ARGB font color for `m_pAffect[0]` given `s_time`.
#[must_use]
#[inline]
pub fn resolve_food_color(s_time: i32) -> u32 {
    if s_time >= 7375 {
        return 0xFFFF_FFFF;
    }
    for (&thresh, &col) in FOOD_TIME_TABLE.iter().zip(FOOD_COLORS.iter()) {
        if s_time < thresh {
            return col;
        }
    }
    0xFFFF_FFFF
}

/// Target skill-icon item indices (`-1` = empty) for Mortal (`24`), Sephira (`12`),
/// passive belt (`8`), and active quick-skill belts (`10 + 10`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HudSkillGrids {
    pub sec_mortal: [i16; 24],
    pub sec_sephira: [i16; 12],
    pub belt_passive: [i16; 8],
    pub belt_bar1: [i16; 10],
    pub belt_bar2: [i16; 10],
    pub belt_highlight_slot: i8,
}

impl Default for HudSkillGrids {
    fn default() -> Self {
        Self {
            sec_mortal: [-1; 24],
            sec_sephira: [-1; 12],
            belt_passive: [-1; 8],
            belt_bar1: [-1; 10],
            belt_bar2: [-1; 10],
            belt_highlight_slot: -1,
        }
    }
}

impl HudSkillGrids {
    /// Updates Mortal (`24`), Sephira (`12`), and Passive (`8`) skill slots from `LearnedSkill[0..2]`.
    ///
    /// Returns `(mortal_reallocs, sephira_reallocs)` counting ONLY slots whose `s_index` actually
    /// changed (eliminating **Latent Bug #4** where legacy C++ reallocated all 12 Sephira grids
    /// on every HUD update!).
    pub fn update_learned(&mut self, class: u8, learned0: u32, learned1: u32) -> (u32, u32) {
        let cls = i16::from(class.min(3));
        let mut mortal_changes = 0_u32;
        for (idx, slot) in self.sec_mortal.iter_mut().enumerate() {
            let next = if (learned0 & (1_u32 << idx)) != 0 {
                24 * cls + (idx as i16) + 5000
            } else {
                -1
            };
            if *slot != next {
                *slot = next;
                if next > 0 {
                    mortal_changes += 1;
                }
            }
        }

        let mut sephira_changes = 0_u32;
        for (idx, slot) in self.sec_sephira.iter_mut().enumerate() {
            let next = if (learned1 & (1_u32 << idx)) != 0 {
                12 * cls + (idx as i16) + 5400
            } else {
                -1
            };
            if *slot != next {
                *slot = next;
                if next > 0 {
                    sephira_changes += 1;
                }
            }
        }

        for (idx, slot) in self.belt_passive.iter_mut().enumerate() {
            let bit = 1_u32 << (idx + 24);
            *slot = if (learned0 & bit) != 0 { (idx as i16) + 5096 } else { -1 };
        }

        (mortal_changes, sephira_changes)
    }

    /// Recomputes `m_pGridSkillBelt2` (`0..10`) and `m_pGridSkillBelt3` (`10..20`) item indices
    /// matching `TMFieldScene::UpdateSkillBelt`, with safe bounds on `select_short_skill`.
    pub fn update_belts(&mut self, short_skills: &[i8; 20], select_short_skill: i8) {
        for (dst, &raw) in self.belt_bar1.iter_mut().zip(short_skills[..10].iter()) {
            *dst = map_short_skill_item(raw);
        }
        for (dst, &raw) in self.belt_bar2.iter_mut().zip(short_skills[10..].iter()) {
            *dst = map_short_skill_item(raw);
        }
        self.belt_highlight_slot = if (0..20).contains(&select_short_skill) {
            select_short_skill
        } else {
            -1
        };
    }
}

#[must_use]
#[inline]
const fn map_short_skill_item(raw: i8) -> i16 {
    let u = raw as u8;
    if u < 248 {
        if u < 105 { (u as i16) + 5000 } else { (u as i16) + 5295 }
    } else {
        -1
    }
}
