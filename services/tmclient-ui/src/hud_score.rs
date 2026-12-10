//! Pure Safe Rust HUD character stats, mastery caps, skill damage, attack speed,
//! mantle flag, and mount run button evaluator (`TMFieldScene_HUD.cpp::UpdateScoreUI`).
//!
//! Fixes **Latent Bugs #6 & #7** (stale `pMobData->Class` / unchecked `szClass[4]` OOB
//! and signed-char `-1` underflow on `m_cSelectShortSkill` / `m_cCharacterSlot`).

use tmclient_common::combat::{get_skill_damage_by_spell, is_valid_skill};
use tmclient_common::combat_mob::{get_mob_ability, get_mob_ability_soa};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{ItemListEntry, SpellEntry};

use crate::camera_preset::{
    compute_effective_weather, compute_hp_bar_tex, is_2nd_class, resolve_class_from_face, unset_citizen_mantle,
};
use crate::exp_tables::{ExpHudSnapshot, compute_exp_hud};
use crate::ui_types::HudMobState;

/// Computes the 4 mastery caps (`Special[0..4]`) displayed in `UpdateScoreUI`.
#[must_use]
pub fn compute_mastery_caps(class: u8, cur_level: i32, class_tier: i32, learned: [u32; 2]) -> [i32; 4] {
    let base_cap = if class_tier == 2 {
        200
    } else {
        (3 * (cur_level + 1) / 2).min(200)
    };

    let mut max0 = base_cap;
    let mut max1 = base_cap;
    let mut max2 = base_cap;
    let mut max3 = base_cap;

    if class == 0 && is_valid_skill(205, learned) == 1 {
        max0 = 280;
    } else if class == 2 && is_valid_skill(233, learned) == 1 {
        max0 = 230;
    }

    if class == 3 && is_valid_skill(238, learned) == 1 {
        max1 = 400;
    } else if is_valid_skill(200, learned) == 1 {
        max1 = 320;
    } else if is_valid_skill(31, learned) == 1 {
        max1 = 255;
    }

    if is_valid_skill(204, learned) == 1 {
        max2 = 320;
    } else if is_valid_skill(39, learned) == 1 {
        max2 = 255;
    }

    if is_valid_skill(208, learned) == 1 {
        max3 = 320;
    } else if is_valid_skill(47, learned) == 1 {
        max3 = 255;
    }

    [max0, max1, max2, max3]
}

/// Input context for a single `UpdateScoreUI` evaluation.
#[derive(Clone, Copy, Debug)]
pub struct HudEvalInput {
    pub un_flag: u32,
    pub fake_exp: i32,
    pub rmb_count: i32,
    pub cargo_coin: i32,
    pub bet_coin: i32,
    pub total_kill: u16,
    pub select_short_skill: i8,
    pub short_skills: [i8; 20],
    pub orig_face_s_index: i16,
    pub weather: i32,
    pub weapon_damage: i32,
    pub pos_x: i32,
    pub pos_y: i32,
    pub mount_dead: bool,
    pub only_move: bool,
    pub current_max_speed: f32,
    pub human_class: i32,
    pub face_mesh: u8,
    pub speed_up: i8,
    pub speed_down: i8,
    pub freeze: i8,
    pub has_mantua: bool,
    pub mantua_skin0: u8,
    pub helm_index: i16,
    pub mounted: bool,
    pub mount_skin_mesh_type: i32,
    pub mount_mesh0: u8,
    pub running: bool,
    pub legacy_compat: bool,
}

/// Computed scalar HUD outputs from [`evaluate_hud_score`].
#[derive(Clone, Copy, Debug)]
pub struct HudScoreSnapshot {
    pub hp_bar_tex: i32,
    pub clamped_hp: i32,
    pub max_hp: i32,
    pub mp: i32,
    pub max_mp: i32,
    pub class_tier: i32,
    pub pre_class: u8,
    pub resolved_class: u8,
    pub char_face_tex_idx: i32,
    pub exp_hud: Option<ExpHudSnapshot>,
    pub mastery_caps: [i32; 4],
    pub sl_panel_visible: bool,
    pub sl_panel_tex_idx: i32,
    pub caption_msg_indices: [usize; 7],
    pub skill_damage: i32,
    pub skill_dam_tinted: bool,
    pub new_max_speed: f32,
    pub speed_int: i32,
    pub attack_speed_pct: i32,
    pub critical_tenths: i32,
    pub resists_display: [i16; 4],
    pub kingdom_flag_visible: bool,
    pub kingdom_flag_tex_idx: i32,
    pub mount_run_enabled: bool,
    pub mount_run_selected: bool,
}

/// Evaluates all pure arithmetic and state transitions of `TMFieldScene::UpdateScoreUI`.
///
/// Accepts `item_soa: Option<&ItemTableSoA>` so Stage 3/4 (`soa_simd` / `pgo_lto`) evaluates
/// `u128`-bitmask SoA item abilities while Stage 2 (`--scalar`) evaluates AoS `&[ItemListEntry]`.
#[must_use]
pub fn evaluate_hud_score(
    state: &mut HudMobState,
    items: &[ItemListEntry],
    item_soa: Option<&ItemTableSoA>,
    spells: &[SpellEntry],
    inp: &HudEvalInput,
) -> HudScoreSnapshot {
    let mob = &mut state.mob;
    let hp_bar_tex = compute_hp_bar_tex(&mob.equip[13]);
    if mob.current_score.hp > mob.current_score.max_hp {
        mob.current_score.hp = mob.current_score.max_hp;
    }
    let clamped_hp = mob.current_score.hp;
    let max_hp = mob.current_score.max_hp;
    let mp = mob.current_score.mp;
    let max_mp = mob.current_score.max_mp;

    let class_tier = is_2nd_class(mob.equip[0].effects[1].value, mob.learned_skill[0]);
    let resolved_class = resolve_class_from_face(mob.equip[0].index, mob.class);
    let pre_class = if inp.legacy_compat {
        mob.class.min(3)
    } else {
        mob.class = resolved_class;
        resolved_class
    };

    if (inp.un_flag & 0x10) != 0 {
        return HudScoreSnapshot {
            hp_bar_tex,
            clamped_hp,
            max_hp,
            mp,
            max_mp,
            class_tier,
            pre_class,
            resolved_class,
            char_face_tex_idx: 0,
            exp_hud: None,
            mastery_caps: [0; 4],
            sl_panel_visible: false,
            sl_panel_tex_idx: 0,
            caption_msg_indices: [242, 243, 244, 245, 107, 108, 109],
            skill_damage: 0,
            skill_dam_tinted: false,
            new_max_speed: inp.current_max_speed,
            speed_int: inp.current_max_speed as i32,
            attack_speed_pct: 100,
            critical_tenths: 0,
            resists_display: [0; 4],
            kingdom_flag_visible: false,
            kingdom_flag_tex_idx: 0,
            mount_run_enabled: false,
            mount_run_selected: false,
        };
    }

    let cur_level = i32::from(mob.current_score.level);
    let exp_hud = compute_exp_hud(cur_level, class_tier, state.exp, inp.fake_exp, inp.legacy_compat);
    let char_face_tex_idx = class_tier + 3 * i32::from(pre_class);
    let mastery_caps = compute_mastery_caps(pre_class, cur_level, class_tier, mob.learned_skill);

    if mob.equip[0].index < 40 {
        mob.class = resolved_class;
    }
    let post_class = mob.class.min(3);
    let sl_panel_visible = post_class != 0;
    let sl_panel_tex_idx = match post_class {
        1 => 0,
        2 => 1,
        3 => 2,
        _ => 0,
    };
    let caption_msg_indices = match post_class {
        0 => [242, 243, 244, 245, 107, 108, 109],
        1 => [246, 247, 248, 249, 110, 111, 112],
        2 => [250, 251, 252, 253, 113, 114, 115],
        _ => [254, 255, 256, 257, 133, 134, 135],
    };

    let selected_skill = if (0..20).contains(&inp.select_short_skill) {
        let u = inp.short_skills[inp.select_short_skill as usize] as u8;
        if u < 248 {
            i32::from(if u > 104 { u.wrapping_add(95) } else { u })
        } else {
            -1
        }
    } else {
        -1
    };
    let (skill_damage, skill_dam_tinted) = if (0..248).contains(&selected_skill) {
        let eff_w = compute_effective_weather(inp.weather, inp.pos_x, inp.pos_y);
        let raw_dam = get_skill_damage_by_spell(
            spells,
            selected_skill,
            mob,
            eff_w,
            inp.weapon_damage,
            i32::from(inp.orig_face_s_index),
        );
        (raw_dam.abs(), true)
    } else {
        (0, false)
    };

    let new_max_speed = if !inp.only_move {
        if inp.mount_dead { 3.0_f32 } else { 6.0_f32 }
    } else {
        inp.current_max_speed
    };

    let speed_class = match inp.human_class {
        26 if inp.face_mesh == 0 => {
            if (mob.learned_skill[0] & 0x2_0000) != 0 {
                20
            } else {
                10
            }
        }
        26 if inp.face_mesh == 1 => 0,
        33 => {
            if (mob.learned_skill[0] & 0x20_0000) != 0 {
                40
            } else {
                20
            }
        }
        40 => 20,
        63 => 30,
        _ => 0,
    };

    let item_atk_spd = if let Some(soa) = item_soa {
        get_mob_ability_soa(soa, mob, 26)
    } else {
        get_mob_ability(items, mob, 26)
    };
    let mut attack_speed_pct = (i32::from(mob.current_score.special[2]) / 10 + 10)
        * (i32::from(inp.speed_up) - i32::from(inp.speed_down))
        + i32::from(mob.current_score.dex_stat) / 5
        + speed_class
        + item_atk_spd
        + 100;
    if inp.freeze == 1 {
        attack_speed_pct -= 30;
    }

    let critical_tenths = i32::from(mob.critical) * 4;
    let resists_display = [state.resist[2], state.resist[3], state.resist[0], state.resist[1]];

    let (kingdom_flag_visible, kingdom_flag_tex_idx) = if !inp.has_mantua || inp.mantua_skin0 == 19 {
        (false, 0)
    } else {
        let mut tex = i32::from(inp.mantua_skin0);
        if (3503..=3506).contains(&inp.helm_index) && inp.mantua_skin0 == 2 {
            tex = 33;
        }
        (true, unset_citizen_mantle(tex))
    };

    let mount_run_enabled = inp.mounted
        && (inp.mount_skin_mesh_type == 31
            || inp.mount_skin_mesh_type == 40
            || (inp.mount_skin_mesh_type == 20 && inp.mount_mesh0 != 7)
            || inp.mount_skin_mesh_type == 39);

    HudScoreSnapshot {
        hp_bar_tex,
        clamped_hp,
        max_hp,
        mp,
        max_mp,
        class_tier,
        pre_class,
        resolved_class: post_class,
        char_face_tex_idx,
        exp_hud: Some(exp_hud),
        mastery_caps,
        sl_panel_visible,
        sl_panel_tex_idx,
        caption_msg_indices,
        skill_damage,
        skill_dam_tinted,
        new_max_speed,
        speed_int: new_max_speed as i32,
        attack_speed_pct,
        critical_tenths,
        resists_display,
        kingdom_flag_visible,
        kingdom_flag_tex_idx,
        mount_run_enabled,
        mount_run_selected: mount_run_enabled && inp.running,
    }
}
