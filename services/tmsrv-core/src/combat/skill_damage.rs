//! Full class/weather/evolution skill damage formula (`BaseCombat.cpp::BASE_GetSkillDamage` 5-arg).

use dbsrv_core::protocol::account_types::Mob;

use crate::tables::spell::SpellTable;

/// Computes skill damage across all classes, weather bonuses, TransKnight evolution, and learned
/// mastery multipliers (`BaseCombat.cpp:2247-2422`).
///
/// Safely checks `skill_num` bounds in `spells` (returns `0` when out of bounds).
#[must_use]
pub fn get_skill_damage(
    spells: &SpellTable,
    skill_num: i32,
    mob: &Mob,
    weather: i32,
    weapon_damage: i32,
    original_face: i32,
) -> i32 {
    let Some(spell) = spells.get(skill_num) else {
        return 0;
    };
    let instance_index = spell.instance_type;
    let level = i32::from(mob.current_score.level).clamp(0, 400);
    let spec_slot = ((skill_num % 24) / 8 + 1).clamp(0, 3) as usize;
    let special = i32::from(mob.current_score.special[spec_slot]);
    let base = spell.instance_value;
    let affect_base = spell.affect_value;
    let skill_class = (skill_num / 8) % 3;
    let mob_class = i32::from(mob.class);
    let str_stat = i32::from(mob.current_score.str_stat);
    let int_stat = i32::from(mob.current_score.int_stat);

    if instance_index == 0 {
        return match skill_num {
            11 => affect_base + special / 10,
            13 => affect_base + 3 * special,
            41 => special / 25 + 2,
            43 => affect_base + special / 3 + 15,
            44 => 5 * (special / 3 + 15),
            45 => affect_base + special / 10,
            _ => 0,
        };
    }

    if (1..=5).contains(&instance_index) {
        let skind = skill_num / 8;
        let evolved = original_face % 10 > 5;
        let mut dam = base_instance_damage(
            skill_num,
            mob_class,
            skind,
            evolved,
            level,
            special,
            base,
            weapon_damage,
            str_stat,
            int_stat,
            mob.current_score.damage,
        );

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

        if skill_num != 97 {
            if skill_num == 79 {
                return dam;
            }
            if (mob_class == 0 && skind == 1) || mob_class == 3 {
                dam = 5 * dam / 4;
            } else {
                dam = 5 * (dam * (4 * i32::from(mob.magic) + 100) / 100) / 4;
            }
        }

        dam = apply_class_mastery_bonus(mob_class, skill_class, mob.learned_skill[0], dam);
        return dam;
    }

    if instance_index == 6 {
        let mut dam = base + 3 * special / 2;
        if skill_num == 29 && (mob.learned_skill[0] & 0x80) != 0 {
            dam = 120 * dam / 100;
        }
        return dam;
    }

    if instance_index == 11 {
        return spell.instance_value;
    }

    2 * i32::from(mob.magic)
}

#[allow(clippy::too_many_arguments)]
fn base_instance_damage(
    skill_num: i32,
    mob_class: i32,
    skind: i32,
    evolved: bool,
    level: i32,
    special: i32,
    base: i32,
    weapon_damage: i32,
    str_stat: i32,
    int_stat: i32,
    mob_damage: i32,
) -> i32 {
    if skill_num == 97 {
        return base + 15 * level;
    }
    if mob_class == 0 {
        let lvl_term = if evolved { level } else { level / 2 };
        if skind == 1 {
            return 3 * weapon_damage + 3 * str_stat + lvl_term + special + base;
        }
        return weapon_damage + int_stat / 4 + lvl_term + special + base + int_stat / 40;
    }
    match mob_class {
        1 | 2 => {
            if !evolved {
                int_stat / 30 + int_stat / 3 + level / 2 + special + base
            } else {
                int_stat / 30 + int_stat / 3 + level + base + 2 * special
            }
        }
        3 => {
            if skill_num == 79 {
                mob_damage
            } else {
                3 * weapon_damage + 3 * str_stat + level / 2 + special + base
            }
        }
        _ => 0,
    }
}

fn apply_class_mastery_bonus(mob_class: i32, skill_class: i32, learned_low: u32, dam: i32) -> i32 {
    let shift = 8 * skill_class + 7;
    if !(0..32).contains(&shift) || ((1u32 << (shift as u32)) & learned_low) == 0 {
        return dam;
    }
    let pct = match (mob_class, skill_class) {
        (0, 0) | (0, 2) | (1, 1) | (1, 2) => 115,
        (0, 1) | (3, 2) => 120,
        (1, 0) | (2, 0) | (3, 0) | (3, 1) => 110,
        _ => return dam,
    };
    pct * dam / 100
}
