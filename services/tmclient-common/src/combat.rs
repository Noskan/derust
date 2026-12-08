//! Combat formulas, skill validation, mana cost, and skill damage (`BaseCombat.cpp`).
//!
//! Implements movement speed, skill index validation, mana cost, and PvP/PvE skill damage.
//! See [`crate::combat_mob`] for equipped mob ability aggregation and double-criticals.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::combat::{get_skill_damage_pvp, get_skill_index, get_speed, is_skill};
//! use tmclient_common::types::Score;
//!
//! let mut score = Score::default();
//! score.attack_run = 0x35;
//! assert_eq!(get_speed(&score), 5);
//! assert_eq!(is_skill(5012), 1);
//! assert_eq!(get_skill_index(5410), 210);
//! assert_eq!(get_skill_damage_pvp(200, 100, 10, 5), 157);
//! ```

use crate::types::{Mob, Score, SpellEntry};

/// Deterministic Microsoft Visual C Runtime (`msvcrt.dll`) 15-bit LCG (`srand` / `rand`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MsvcrtRng {
    state: u32,
}

impl MsvcrtRng {
    /// Seeds a new MSVCRT LCG (`srand(seed)`).
    #[inline]
    pub const fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    /// Advances the LCG and returns the 15-bit non-negative sample (`rand()`).
    #[inline]
    pub fn next_rand(&mut self) -> i32 {
        self.state = self.state.wrapping_mul(214_013).wrapping_add(2_531_011);
        ((self.state >> 16) & 0x7FFF) as i32
    }
}

/// Extracts movement speed (`1..=7`) from `score.attack_run` low nibble (`BASE_GetSpeed`).
#[inline]
pub const fn get_speed(score: &Score) -> i32 {
    let run = (score.attack_run & 0x0F) as i32;
    if run < 1 {
        1
    } else if run > 7 {
        7
    } else {
        run
    }
}

/// Returns `1` if `skill_index` is an item-encoded skill ID (`5000..=5104` or `5400..=5447`, `IsSkill`).
#[inline]
pub const fn is_skill(skill_index: i32) -> i32 {
    if (skill_index >= 5000 && skill_index <= 5104) || (skill_index >= 5400 && skill_index <= 5447) {
        1
    } else {
        0
    }
}

/// Converts an item-encoded skill ID (`5000+` / `5400+`) into its `g_pSpell` index (`GetSkillIndex`).
#[inline]
pub const fn get_skill_index(skill_index: i32) -> i32 {
    if skill_index >= 5400 {
        skill_index - 5200
    } else if skill_index >= 5000 {
        skill_index - 5000
    } else {
        skill_index
    }
}

/// Validates whether `skill_index` is learned in `learned_skill[0..2]` (`IsValidSkill`).
pub const fn is_valid_skill(skill_index: i32, learned_skill: [u32; 2]) -> i32 {
    if skill_index >= 0 && skill_index < 104 {
        let bit = if skill_index >= 96 {
            (skill_index - 72) as u32
        } else {
            (skill_index % 24) as u32
        };
        if ((1u32 << bit) & learned_skill[0]) == 0 {
            return 0;
        }
        1
    } else if (skill_index == 205 && (learned_skill[1] & 0x20) != 0)
        || (skill_index == 233 && (learned_skill[1] & 0x200) != 0)
        || (skill_index == 238 && (learned_skill[1] & 0x04) != 0)
    {
        1
    } else if skill_index < 200 || skill_index >= 247 || skill_index == 205 || skill_index == 233 || skill_index == 238
    {
        0
    } else {
        let shift = (4 * ((skill_index - 200) / 4)) as u32;
        (((1u32 << shift) & learned_skill[1]) != 0) as i32
    }
}

/// Validates whether `skill_index` belongs to `class` and is learned (`IsValidClassSkill`).
pub const fn is_valid_class_skill(skill_index: i32, class: u8, learned_skill_0: u32) -> i32 {
    if skill_index >= 0 && skill_index < 96 {
        if skill_index / 24 != (class as i32) {
            return 0;
        }
        if ((1u32 << ((skill_index % 24) as u32)) & learned_skill_0) == 0 {
            return 0;
        }
        let kind = skill_index % 24 / 8 + 1;
        if kind <= 0 || kind > 3 {
            return 0;
        }
    }
    1
}

/// Returns `1` if `skill_index` resolves to a passive spell (`IsPassiveSkill`).
#[inline]
pub fn is_passive_skill(spells: &[SpellEntry], skill_index: i32) -> i32 {
    let idx = get_skill_index(skill_index);
    if idx < 0 || (idx as usize) >= spells.len() {
        return 0;
    }
    (spells[idx as usize].passive == 1) as i32
}

/// Computes effective mana cost after mastery `special` and `save_mana` (`BASE_GetManaSpent`).
#[inline]
pub fn get_mana_spent(spells: &[SpellEntry], skill_number: i32, save_mana: i32, special: i32) -> i32 {
    if skill_number < 0 || (skill_number as usize) >= spells.len() {
        return 0;
    }
    spells[skill_number as usize].mana_spent * (special / 2 + 100) / 100 * (100 - save_mana) / 100
}

/// Computes physical/PvP randomized damage from `(dam, ac, combat)` and `rand_val` (`BASE_GetSkillDamage(int,int,int)`).
#[inline]
pub const fn get_skill_damage_pvp(dam: i32, ac: i32, mut combat: i32, rand_val: i32) -> i32 {
    if combat > 15 {
        combat = 15;
    }
    let span = 21 - combat;
    let roll = if span > 0 { rand_val % span } else { 0 };
    let mut tdam = (roll + combat + 90).wrapping_mul(dam - ac / 2) / 100;
    if tdam < -50 {
        tdam = 0;
    } else if tdam < 0 {
        tdam = (tdam + 50) / 10;
    } else if tdam <= 45 {
        tdam = 5 * tdam / 4 + 5;
    }
    if tdam <= 0 {
        tdam = 1;
    }
    tdam
}

/// Computes spell skill damage for `(skillnum, mob, weather, weapondamage, original_face)`
/// (`BASE_GetSkillDamage(int, STRUCT_MOB*, int, int, int)`).
pub fn get_skill_damage_by_spell(
    spells: &[SpellEntry],
    skillnum: i32,
    mob: &Mob,
    weather: i32,
    weapon_damage: i32,
    original_face: i32,
) -> i32 {
    if skillnum < 0 || (skillnum as usize) >= spells.len() {
        return 0;
    }
    let spell = &spells[skillnum as usize];
    let instance_index = spell.instance_type;

    let level = (mob.current_score.level as i32).clamp(0, 400);
    let spec_slot = ((skillnum % 24) / 8 + 1).clamp(0, 3) as usize;
    let special = mob.current_score.special[spec_slot] as i32;
    let base = spell.instance_value;
    let affect_base = spell.affect_value;
    let skill_class = (skillnum / 8) % 3;
    let mut dam = 0i32;

    if instance_index == 0 {
        dam = match skillnum {
            11 | 45 => affect_base + special / 10,
            13 => affect_base + 3 * special,
            41 => special / 25 + 2,
            43 => affect_base + special / 3 + 15,
            44 => 5 * (special / 3 + 15),
            _ => 0,
        };
    } else if (1..=5).contains(&instance_index) {
        let skind = skillnum / 8;
        let trans = (original_face % 10 > 5) as i32;
        let int_s = mob.current_score.int_stat as i32;
        let str_s = mob.current_score.str_stat as i32;

        if trans == 0 {
            if skillnum == 97 {
                dam = base + 15 * level;
            } else if mob.class == 0 && skind == 1 {
                dam = 3 * weapon_damage + 3 * str_s + level / 2 + special + base;
            } else if mob.class == 0 && skind != 1 {
                dam = weapon_damage + int_s / 4 + level / 2 + special + base + int_s / 40;
            } else {
                match mob.class {
                    1 | 2 => dam = int_s / 30 + int_s / 3 + level / 2 + special + base,
                    3 => {
                        if skillnum == 79 {
                            dam = mob.current_score.damage;
                        } else {
                            dam = 3 * weapon_damage + 3 * str_s + level / 2 + special + base;
                        }
                    }
                    _ => {}
                }
            }
        } else if skillnum == 97 {
            dam = base + 15 * level;
        } else if mob.class == 0 && skind == 1 {
            dam = 3 * weapon_damage + 3 * str_s + level + special + base;
        } else if mob.class == 0 && skind != 1 {
            dam = weapon_damage + int_s / 4 + level + special + base + int_s / 40;
        } else {
            match mob.class {
                1 | 2 => dam = int_s / 30 + int_s / 3 + level + base + 2 * special,
                3 => {
                    if skillnum == 79 {
                        dam = mob.current_score.damage;
                    } else {
                        dam = 3 * weapon_damage + 3 * str_s + level / 2 + special + base;
                    }
                }
                _ => {}
            }
        }

        if weather == 1 {
            if instance_index == 2 {
                dam = 90 * dam / 100;
            }
            if instance_index == 5 {
                dam = 130 * dam / 100;
            }
        } else if weather == 2 && instance_index == 3 {
            dam = 120 * dam / 100;
        }

        if skillnum != 97 {
            if skillnum == 79 {
                return dam;
            }
            if (mob.class == 0 && skind == 1) || mob.class == 3 {
                dam = 5 * dam / 4;
            } else {
                dam = 5 * (dam * (4 * (mob.magic as i32) + 100) / 100) / 4;
            }
        }

        let mastery_bit = (8 * skill_class + 7).clamp(0, 31) as u32;
        if ((1u32 << mastery_bit) & mob.learned_skill[0]) != 0 {
            let mult = match (mob.class, skill_class) {
                (0, 0) | (0, 2) => 115,
                (0, 1) => 120,
                (1, 0) => 110,
                (1, 1) | (1, 2) => 115,
                (2, 0) => 110,
                (3, 0) | (3, 1) => 110,
                (3, 2) => 120,
                _ => 100,
            };
            if mult != 100 {
                dam = mult * dam / 100;
            }
        }
    } else if instance_index == 6 {
        dam = base + 3 * special / 2;
        if skillnum == 29 && (mob.learned_skill[0] & 0x80) != 0 {
            dam = 120 * dam / 100;
        }
    } else if instance_index == 11 {
        dam = spell.instance_value;
    } else {
        dam = 2 * (mob.magic as i32);
    }

    dam
}
