//! C ABI FFI entrypoints for `TMFieldScene::UpdateScoreUI`, 64B-aligned `HudAffectSoA`,
//! `TMFieldScene::UpdateSkillBelt`, and `TMFieldScene::SetCameraView` (`Wave 6 / Frente 2`).
//!
//! Eliminates **Latent Bugs #4, #5, #6, and #7** (`m_pSkillSecGrid2` Sephira heap thrashing,
//! OOB `g_pNextLevel_G2[401]`, `NaN -> int` UB, 32-bit `nLamp` overflow, stale `Class` /
//! unchecked `szClass[4]`, and `-1` `m_cSelectShortSkill` array underflows).

use std::slice;

use tmclient_common::assets::decode_mob_bytes;
use tmclient_ui::camera_preset::compute_camera_cycle;
use tmclient_ui::hud_batch_soa::{HudAffectSoA, HudSkillGrids};
use tmclient_ui::hud_score::{HudEvalInput, evaluate_hud_score};
use tmclient_ui::ui_types::{AffectEntry, HudMobState};

use crate::table_cache::{with_cached_items, with_cached_spells};

/// C-compatible input context for [`tmclient_ui_eval_hud_score`] (`112` bytes, 8B-aligned).
#[repr(C)]
pub struct TmHudEvalInC {
    pub exp: i64,
    pub un_flag: u32,
    pub fake_exp: i32,
    pub rmb_count: i32,
    pub cargo_coin: i32,
    pub bet_coin: i32,
    pub weather: i32,
    pub weapon_damage: i32,
    pub pos_x: i32,
    pub pos_y: i32,
    pub human_class: i32,
    pub mount_skin_mesh_type: i32,
    pub current_max_speed: f32,
    pub total_kill: u16,
    pub orig_face_s_index: i16,
    pub helm_index: i16,
    pub score_bonus: i16,
    pub special_bonus: i16,
    pub skill_bonus: i16,
    pub resist: [i16; 4],
    pub select_short_skill: i8,
    pub short_skills: [i8; 20],
    pub mount_dead: u8,
    pub only_move: u8,
    pub face_mesh: u8,
    pub speed_up: i8,
    pub speed_down: i8,
    pub freeze: i8,
    pub has_mantua: u8,
    pub mantua_skin0: u8,
    pub mounted: u8,
    pub mount_mesh0: u8,
    pub running: u8,
    pub pad0: [u8; 4],
}

/// C-compatible output snapshot of [`tmclient_ui_eval_hud_score`] (`320` bytes, 8B-aligned).
#[repr(C)]
pub struct TmHudEvalOutC {
    pub next_level_exp: i64,
    pub hp_bar_tex: i32,
    pub clamped_hp: i32,
    pub max_hp: i32,
    pub mp: i32,
    pub max_mp: i32,
    pub class_tier: i32,
    pub char_face_tex_idx: i32,
    pub sl_panel_tex_idx: i32,
    pub display_level: i32,
    pub fake_exp_pct: i32,
    pub fake_exp_color: u32,
    pub lamps: [i32; 3],
    pub bars_max: [i32; 10],
    pub bars_cur: [i32; 10],
    pub mastery_caps: [i32; 4],
    pub caption_msg_indices: [i32; 7],
    pub skill_damage: i32,
    pub new_max_speed: f32,
    pub speed_int: i32,
    pub attack_speed_pct: i32,
    pub critical_tenths: i32,
    pub kingdom_flag_tex_idx: i32,
    pub resists_display: [i16; 4],
    pub sec_mortal: [i16; 24],
    pub sec_sephira: [i16; 12],
    pub belt_passive: [i16; 8],
    pub pre_class: u8,
    pub resolved_class: u8,
    pub has_exp_hud: u8,
    pub exp_hold_visible: u8,
    pub sl_panel_visible: u8,
    pub skill_dam_tinted: u8,
    pub kingdom_flag_visible: u8,
    pub mount_run_enabled: u8,
    pub mount_run_selected: u8,
    pub pad0: [u8; 3],
}

/// C-compatible output of 32-slot `HudAffectSoA` evaluation (`332` bytes).
#[repr(C)]
pub struct TmHudAffectsOutC {
    pub active_mask: u32,
    pub has_slot0_color: u32,
    pub slot0_food_color: u32,
    pub icon_tex: [i32; 32],
    pub rental_free_days: [i32; 32],
    pub label_type_idx: [i8; 32],
    pub is_rental: [u8; 32],
}

/// C-compatible camera preset output (`20` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TmCameraPresetC {
    pub new_mode: i32,
    pub vertical_angle: f32,
    pub horizon_angle: f32,
    pub sight_length: f32,
    pub cam_height: f32,
}

/// Evaluates `TMFieldScene::UpdateScoreUI` in 100% Safe Rust (`legacy_compat = false`) using
/// cached `ItemTableSoA` + `SpellEntry` tables and diff-ready Mortal/Sephira/Passive skill grids.
///
/// # Safety
/// `mob_ptr` (`1024`B), `item_list_bytes` (`6500*140`B), `spell_bytes` (`248*92`B), `inp_ptr`,
/// and `out_ptr` must all be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ui_eval_hud_score(
    mob_ptr: *const u8,
    item_list_bytes: *const u8,
    spell_bytes: *const u8,
    inp_ptr: *const TmHudEvalInC,
    out_ptr: *mut TmHudEvalOutC,
) -> i32 {
    if mob_ptr.is_null() || item_list_bytes.is_null() || spell_bytes.is_null() || inp_ptr.is_null() || out_ptr.is_null()
    {
        return 0;
    }
    let inp = unsafe { &*inp_ptr };
    let mob = decode_mob_bytes(unsafe { &*mob_ptr.cast::<[u8; 1024]>() }).unwrap_or_default();
    let mut state = HudMobState {
        mob_name: [0; 16],
        exp: inp.exp,
        coin: 0,
        score_bonus: inp.score_bonus,
        special_bonus: inp.special_bonus,
        skill_bonus: inp.skill_bonus,
        resist: inp.resist,
        mob,
    };

    let snap = unsafe {
        with_cached_items(item_list_bytes, |items, item_soa| {
            with_cached_spells(spell_bytes, |spells| {
                evaluate_hud_score(
                    &mut state,
                    items,
                    Some(item_soa),
                    spells,
                    &HudEvalInput {
                        un_flag: inp.un_flag,
                        fake_exp: inp.fake_exp,
                        rmb_count: inp.rmb_count,
                        cargo_coin: inp.cargo_coin,
                        bet_coin: inp.bet_coin,
                        total_kill: inp.total_kill,
                        select_short_skill: inp.select_short_skill,
                        short_skills: inp.short_skills,
                        orig_face_s_index: inp.orig_face_s_index,
                        weather: inp.weather,
                        weapon_damage: inp.weapon_damage,
                        pos_x: inp.pos_x,
                        pos_y: inp.pos_y,
                        mount_dead: inp.mount_dead != 0,
                        only_move: inp.only_move != 0,
                        current_max_speed: inp.current_max_speed,
                        human_class: inp.human_class,
                        face_mesh: inp.face_mesh,
                        speed_up: inp.speed_up,
                        speed_down: inp.speed_down,
                        freeze: inp.freeze,
                        has_mantua: inp.has_mantua != 0,
                        mantua_skin0: inp.mantua_skin0,
                        helm_index: inp.helm_index,
                        mounted: inp.mounted != 0,
                        mount_skin_mesh_type: inp.mount_skin_mesh_type,
                        mount_mesh0: inp.mount_mesh0,
                        running: inp.running != 0,
                        legacy_compat: false,
                    },
                )
            })
        })
    };

    let mut grids = HudSkillGrids::default();
    if (inp.un_flag & 1) == 0 {
        grids.update_learned(
            snap.resolved_class,
            state.mob.learned_skill[0],
            state.mob.learned_skill[1],
        );
    }

    let out = unsafe { &mut *out_ptr };
    out.hp_bar_tex = snap.hp_bar_tex;
    out.clamped_hp = snap.clamped_hp;
    out.max_hp = snap.max_hp;
    out.mp = snap.mp;
    out.max_mp = snap.max_mp;
    out.class_tier = snap.class_tier;
    out.char_face_tex_idx = snap.char_face_tex_idx;
    out.sl_panel_tex_idx = snap.sl_panel_tex_idx;
    out.mastery_caps = snap.mastery_caps;
    for (dst, &src) in out.caption_msg_indices.iter_mut().zip(snap.caption_msg_indices.iter()) {
        *dst = src as i32;
    }
    out.skill_damage = snap.skill_damage;
    out.new_max_speed = snap.new_max_speed;
    out.speed_int = snap.speed_int;
    out.attack_speed_pct = snap.attack_speed_pct;
    out.critical_tenths = snap.critical_tenths;
    out.kingdom_flag_tex_idx = snap.kingdom_flag_tex_idx;
    out.resists_display = snap.resists_display;
    out.sec_mortal = grids.sec_mortal;
    out.sec_sephira = grids.sec_sephira;
    out.belt_passive = grids.belt_passive;
    out.pre_class = snap.pre_class;
    out.resolved_class = snap.resolved_class;
    out.sl_panel_visible = u8::from(snap.sl_panel_visible);
    out.skill_dam_tinted = u8::from(snap.skill_dam_tinted);
    out.kingdom_flag_visible = u8::from(snap.kingdom_flag_visible);
    out.mount_run_enabled = u8::from(snap.mount_run_enabled);
    out.mount_run_selected = u8::from(snap.mount_run_selected);
    out.pad0 = [0; 3];

    if let Some(eh) = snap.exp_hud {
        out.has_exp_hud = 1;
        out.next_level_exp = eh.next_level_exp;
        out.display_level = eh.display_level;
        out.fake_exp_pct = eh.fake_exp_pct;
        out.fake_exp_color = eh.fake_exp_color;
        out.exp_hold_visible = u8::from(eh.exp_hold_visible);
        out.lamps = eh.lamps;
        out.bars_max = eh.bars_max;
        out.bars_cur = eh.bars_cur;
    } else {
        out.has_exp_hud = 0;
        out.next_level_exp = 0;
        out.display_level = 1;
        out.fake_exp_pct = 0;
        out.fake_exp_color = 0xFFFF_FFFF;
        out.exp_hold_visible = 0;
        out.lamps = [0; 3];
        out.bars_max = [0; 10];
        out.bars_cur = [0; 10];
    }
    1
}

/// Evaluates all 32 affect slots in batch using the 64B-aligned [`HudAffectSoA`] kernel.
///
/// # Safety
/// `us_affect32` must point to `32` `u16`s, `st_affect32_bytes` to `32 * 8 = 256` readable bytes
/// (`STRUCT_AFFECT[32]`), and `out_ptr` to a valid [`TmHudAffectsOutC`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ui_eval_affects_soa(
    us_affect32: *const u16,
    st_affect32_bytes: *const u8,
    cur_year: i32,
    cur_days: i32,
    out_ptr: *mut TmHudAffectsOutC,
) -> i32 {
    if us_affect32.is_null() || st_affect32_bytes.is_null() || out_ptr.is_null() {
        return 0;
    }
    let us_raw = unsafe { slice::from_raw_parts(us_affect32, 32) };
    let st_raw = unsafe { slice::from_raw_parts(st_affect32_bytes, 32 * 8) };
    let mut us = [0_u16; 32];
    us.copy_from_slice(us_raw);
    let mut st = [AffectEntry::default(); 32];
    for (dst, ch) in st.iter_mut().zip(st_raw.as_chunks::<8>().0.iter()) {
        dst.affect_type = ch[0];
        dst.level = ch[1];
        dst.value = u16::from_le_bytes([ch[2], ch[3]]);
        dst.time = u32::from_le_bytes([ch[4], ch[5], ch[6], ch[7]]);
    }

    let mut soa = HudAffectSoA::default();
    soa.load_from_aos(&us, &st);
    soa.evaluate_soa(cur_year, cur_days);

    let out = unsafe { &mut *out_ptr };
    out.active_mask = soa.active_mask;
    if let Some(col0) = soa.slot0_food_color {
        out.has_slot0_color = 1;
        out.slot0_food_color = col0;
    } else {
        out.has_slot0_color = 0;
        out.slot0_food_color = 0xFFFF_FFFF;
    }
    out.icon_tex = soa.icon_tex;
    out.rental_free_days = soa.rental_free_days;
    out.label_type_idx = soa.label_type_idx;
    out.is_rental = soa.is_rental;
    1
}

/// Evaluates `TMFieldScene::UpdateSkillBelt` (`bar1[10]`, `bar2[10]`, and safe highlight slot).
///
/// # Safety
/// `short_skills20` (`20` `i8`s), `out_bar1_10` (`10` `i16`s), `out_bar2_10` (`10` `i16`s), and
/// `out_highlight` (`1` `i8`) must be valid pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ui_eval_skill_belts(
    short_skills20: *const i8,
    select_short_skill: i8,
    out_bar1_10: *mut i16,
    out_bar2_10: *mut i16,
    out_highlight: *mut i8,
) -> i32 {
    if short_skills20.is_null() || out_bar1_10.is_null() || out_bar2_10.is_null() || out_highlight.is_null() {
        return 0;
    }
    let raw = unsafe { slice::from_raw_parts(short_skills20, 20) };
    let mut skills = [-1_i8; 20];
    skills.copy_from_slice(raw);
    let mut grids = HudSkillGrids::default();
    grids.update_belts(&skills, select_short_skill);
    unsafe {
        slice::from_raw_parts_mut(out_bar1_10, 10).copy_from_slice(&grids.belt_bar1);
        slice::from_raw_parts_mut(out_bar2_10, 10).copy_from_slice(&grids.belt_bar2);
        *out_highlight = grids.belt_highlight_slot;
    }
    1
}

/// Evaluates `SetCameraView` cycling (`target_mode < 0`) or direct selection (`target_mode` in `0..=2`).
///
/// # Safety
/// `out_cam` must reference a valid [`TmCameraPresetC`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ui_eval_camera(
    cur_mode: i32,
    target_mode: i32,
    is_dungeon: i32,
    pos_x: i32,
    pos_y: i32,
    max_cam_len: f32,
    out_cam: *mut TmCameraPresetC,
) -> i32 {
    if out_cam.is_null() {
        return 0;
    }
    let prev = if (0..=2).contains(&target_mode) {
        if target_mode == 0 { 2 } else { target_mode - 1 }
    } else {
        cur_mode
    };
    let cam = compute_camera_cycle(prev, is_dungeon == 1, pos_x, pos_y, max_cam_len);
    unsafe {
        *out_cam = TmCameraPresetC {
            new_mode: cam.new_mode,
            vertical_angle: cam.vertical_angle,
            horizon_angle: cam.horizon_angle,
            sight_length: cam.sight_length,
            cam_height: cam.cam_height,
        };
    }
    1
}
