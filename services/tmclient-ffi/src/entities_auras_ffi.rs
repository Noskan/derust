//! C ABI FFI bridge (`tmclient_entities_*`) connecting `TMHuman_Effects.cpp`,
//! `TMHuman.cpp`, `TMHuman_FrameMove.cpp`, and `TMItem.cpp` to `#![forbid(unsafe_code)]`
//! [`tmclient_entities`] (**Wave 12 / Frente 2**).

use core::mem::size_of;
use std::slice;

pub use tmclient_entities::ground_item::{
    GroundItemClassifyInput as TmGroundItemClassifyInput, GroundItemClassifyOutput as TmGroundItemClassifyOutput,
    GroundItemRenderInput as TmGroundItemRenderInput, GroundItemRenderOutput as TmGroundItemRenderOutput,
};
use tmclient_entities::ground_item::{
    classify_ground_item, format_ground_coin_label, is_valid_item_index, resolve_ground_item_render,
};
pub use tmclient_entities::human_auras::{
    EyeFireSetupInput as TmEyeFireSetupInput, EyeFireSetupOutput as TmEyeFireSetupOutput,
    MonsterBreathInput as TmMonsterBreathInput, MonsterBreathOutput as TmMonsterBreathOutput,
    RefineAuraInput as TmRefineAuraInput, RefineAuraOutput as TmRefineAuraOutput,
};
use tmclient_entities::human_auras::{
    clamp_bone_slot, guard_mount_rider_motion, guard_skill_effect_index, resolve_eye_fire_setup,
    resolve_monster_breath, resolve_refine_aura,
};
pub use tmclient_entities::human_lifecycle::{
    ChaosNameStyle as TmChaosNameStyle, HumanFrameStepInput as TmHumanFrameStepInput,
    HumanFrameStepOutput as TmHumanFrameStepOutput,
};
use tmclient_entities::human_lifecycle::{
    clamp_route_pair, compute_char_height_scale, compute_minimap_pos, human_pick_size, is_merchant_entity,
    resolve_chaos_name_color, resolve_human_shade_spec, should_enable_mantua, step_human_frame_move,
};

const _: () = {
    assert!(size_of::<TmRefineAuraInput>() == 8);
    assert!(size_of::<TmRefineAuraOutput>() == 12);
    assert!(size_of::<TmEyeFireSetupInput>() == 24);
    assert!(size_of::<TmEyeFireSetupOutput>() == 92);
    assert!(size_of::<TmMonsterBreathInput>() == 28);
    assert!(size_of::<TmMonsterBreathOutput>() == 36);
    assert!(size_of::<TmChaosNameStyle>() == 8);
    assert!(size_of::<TmHumanFrameStepInput>() == 128);
    assert!(size_of::<TmHumanFrameStepOutput>() == 44);
    assert!(size_of::<TmGroundItemClassifyInput>() == 24);
    assert!(size_of::<TmGroundItemClassifyOutput>() == 32);
    assert!(size_of::<TmGroundItemRenderInput>() == 36);
    assert!(size_of::<TmGroundItemRenderOutput>() == 44);
};

/// Resolves `+9..+15`, Anct, Legend, ColorEffect, and GodCos weapon/armor refine glow.
///
/// # Safety
/// `input` and `out` must reference valid [`TmRefineAuraInput`] / [`TmRefineAuraOutput`] structs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_resolve_refine_aura(
    input: *const TmRefineAuraInput,
    out: *mut TmRefineAuraOutput,
) -> i32 {
    let (Some(inp), Some(dst)) = (unsafe { input.as_ref() }, unsafe { out.as_mut() }) else {
        return 0;
    };
    *dst = resolve_refine_aura(inp);
    1
}

/// Clamps a bone attachment slot strictly into `0..11` (`TMObject::m_vecTempPos[11]`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_entities_clamp_bone_slot(index: i32) -> i32 {
    clamp_bone_slot(index) as i32
}

/// Validates signed `sEffectIndex` against `0..248` (`m_dwSkillLastTime[248]`), returning `-1` on OOB.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_entities_guard_skill_effect_index(effect_index: i16) -> i32 {
    guard_skill_effect_index(effect_index).map_or(-1, |idx| idx as i32)
}

/// Clamps `(motion + 24)` strictly into `0..56` (`dwAniTable[56]`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_entities_guard_mount_rider_motion(motion: i32) -> i32 {
    guard_mount_rider_motion(motion) as i32
}

/// Resolves monster/class eye-fire & skull wing bone billboard setup (`TMHuman::InitObject`).
///
/// # Safety
/// `input` and `out` must reference valid [`TmEyeFireSetupInput`] / [`TmEyeFireSetupOutput`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_resolve_eye_fire_setup(
    input: *const TmEyeFireSetupInput,
    out: *mut TmEyeFireSetupOutput,
) -> i32 {
    let (Some(inp), Some(dst)) = (unsafe { input.as_ref() }, unsafe { out.as_mut() }) else {
        return 0;
    };
    *dst = resolve_eye_fire_setup(inp);
    1
}

/// Resolves periodic monster/boss/costume breath & aura emission parameters (`RenderEffect_*`).
///
/// # Safety
/// `input` and `out` must reference valid [`TmMonsterBreathInput`] / [`TmMonsterBreathOutput`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_resolve_monster_breath(
    input: *const TmMonsterBreathInput,
    out: *mut TmMonsterBreathOutput,
) -> i32 {
    let (Some(inp), Some(dst)) = (unsafe { input.as_ref() }, unsafe { out.as_mut() }) else {
        return 0;
    };
    *dst = resolve_monster_breath(inp);
    1
}

/// Writes bounds-checked `[width_x, height_y]` pick dimensions (`0..100`) into `out_xy[0..2]`.
///
/// # Safety
/// `out_xy` must reference at least `2` writable `f32` values when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_human_pick_size(
    skin_mesh_type: i32,
    single_mesh_55: u8,
    out_xy: *mut f32,
) -> i32 {
    if out_xy.is_null() {
        return 0;
    }
    let xy = human_pick_size(skin_mesh_type, single_mesh_55 != 0);
    let dst = unsafe { slice::from_raw_parts_mut(out_xy, 2) };
    dst.copy_from_slice(&xy);
    1
}

/// Clamps `(route_index, next_route_index)` strictly into `0..47` (`m_vecRouteBuffer[48]`),
/// returning `1` while moving or `0` on arrival / null pointers.
///
/// # Safety
/// `out_idx` and `out_next` must reference writable `i32` slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_clamp_route_pair(
    raw_route_index: i32,
    max_route_index: i32,
    out_idx: *mut i32,
    out_next: *mut i32,
) -> i32 {
    let (Some(idx_ref), Some(next_ref)) = (unsafe { out_idx.as_mut() }, unsafe { out_next.as_mut() }) else {
        return 0;
    };
    let (idx, next, moving) = clamp_route_pair(raw_route_index, max_route_index);
    *idx_ref = idx;
    *next_ref = next;
    i32::from(moving)
}

/// Resolves PK/Chaos name color and border styling (`TMHuman::UpdateScore`).
///
/// # Safety
/// `out` must reference a writable [`TmChaosNameStyle`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_resolve_chaos_name_color(
    chaos_level: u8,
    char_id: u32,
    out: *mut TmChaosNameStyle,
) -> i32 {
    let Some(dst) = (unsafe { out.as_mut() }) else {
        return 0;
    };
    *dst = resolve_chaos_name_color(chaos_level, char_id);
    1
}

/// Returns `1` iff cape (`m_pMantua`) mesh creation/restoration applies.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_entities_should_enable_mantua(mantua: i8, skin_mesh_type: i32) -> i32 {
    i32::from(should_enable_mantua(mantua, skin_mesh_type))
}

/// Resolves `(grid_num, tex_index)` for `TMHuman::InitObject_Shade`, returning `1` when active.
///
/// # Safety
/// `out_grid` and `out_tex` must reference writable `i32` slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_resolve_human_shade_spec(
    skin_mesh_type: i32,
    helm_mesh: i16,
    mount: i8,
    out_grid: *mut i32,
    out_tex: *mut i32,
) -> i32 {
    let (Some(g_ref), Some(t_ref)) = (unsafe { out_grid.as_mut() }, unsafe { out_tex.as_mut() }) else {
        return 0;
    };
    if let Some((g, t)) = resolve_human_shade_spec(skin_mesh_type, helm_mesh, mount) {
        *g_ref = g;
        *t_ref = t;
        1
    } else {
        0
    }
}

/// Evaluates `TMHuman::IsMerchant` (`1` or `0`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_entities_is_merchant(merchant_raw: u8, head_index: i16) -> i32 {
    i32::from(is_merchant_entity(merchant_raw, head_index))
}

/// Computes `TMHuman::SetCharHeight` scale factor.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_entities_compute_char_height_scale(
    char_id: u32,
    is_selchar: u8,
    con_stat: f32,
    level: i32,
) -> f32 {
    compute_char_height_scale(char_id, is_selchar != 0, con_stat, level)
}

/// Computes `45°` isometric minimap marker coordinates into `out_xy[0..2]`.
///
/// # Safety
/// `out_xy` must reference `2` writable `f32` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_compute_minimap_pos(
    focus_x: f32,
    focus_y: f32,
    ent_x: f32,
    ent_y: f32,
    scale: f32,
    out_xy: *mut f32,
) -> i32 {
    if out_xy.is_null() {
        return 0;
    }
    let xy = compute_minimap_pos([focus_x, focus_y], [ent_x, ent_y], scale);
    unsafe { slice::from_raw_parts_mut(out_xy, 2) }.copy_from_slice(&xy);
    1
}

/// Steps one tick of `TMHuman::FrameMove` route, angle, corpse sink, and height damping.
///
/// # Safety
/// `input` and `out` must reference valid [`TmHumanFrameStepInput`] / [`TmHumanFrameStepOutput`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_step_human_frame_move(
    input: *const TmHumanFrameStepInput,
    out: *mut TmHumanFrameStepOutput,
) -> i32 {
    let (Some(inp), Some(dst)) = (unsafe { input.as_ref() }, unsafe { out.as_mut() }) else {
        return 0;
    };
    *dst = step_human_frame_move(inp);
    1
}

/// Returns `1` iff `0 <= item_index < 6500` (`MAX_ITEMLIST`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_entities_is_valid_item_index(item_index: i16) -> i32 {
    i32::from(is_valid_item_index(item_index))
}

/// Classifies a dropped ground item (`TMItem::InitItem` + `TMItem::InitObject`).
///
/// # Safety
/// `input` and `out` must reference valid [`TmGroundItemClassifyInput`] / [`TmGroundItemClassifyOutput`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_classify_ground_item(
    input: *const TmGroundItemClassifyInput,
    out: *mut TmGroundItemClassifyOutput,
) -> i32 {
    let (Some(inp), Some(dst)) = (unsafe { input.as_ref() }, unsafe { out.as_mut() }) else {
        return 0;
    };
    *dst = classify_ground_item(inp);
    1
}

/// Resolves ground item mesh pose, Stage-1 glow texture, pick box, and emissive color.
///
/// # Safety
/// `input` and `out` must reference valid [`TmGroundItemRenderInput`] / [`TmGroundItemRenderOutput`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_resolve_ground_item_render(
    input: *const TmGroundItemRenderInput,
    out: *mut TmGroundItemRenderOutput,
) -> i32 {
    let (Some(inp), Some(dst)) = (unsafe { input.as_ref() }, unsafe { out.as_mut() }) else {
        return 0;
    };
    *dst = resolve_ground_item_render(inp);
    1
}

/// Safely formats a dropped gold coin label into NUL-terminated `out_buf[0..out_cap]`.
///
/// # Safety
/// `template_cstr` may be null or a NUL-terminated C string (up to 64 bytes); `out_buf`
/// must reference `out_cap` writable bytes (`out_cap >= 2`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_format_ground_coin_label(
    coin_amount: u32,
    template_cstr: *const u8,
    out_buf: *mut u8,
    out_cap: usize,
) -> i32 {
    if out_buf.is_null() || out_cap < 2 {
        return 0;
    }
    let tmpl = if template_cstr.is_null() {
        String::new()
    } else {
        let mut len = 0_usize;
        while len < 63 && unsafe { *template_cstr.add(len) } != 0 {
            len += 1;
        }
        String::from_utf8_lossy(unsafe { slice::from_raw_parts(template_cstr, len) }).into_owned()
    };
    let formatted = format_ground_coin_label(coin_amount, &tmpl);
    let bytes = formatted.as_bytes();
    let copy_len = bytes.len().min(out_cap - 1);
    let dst = unsafe { slice::from_raw_parts_mut(out_buf, out_cap) };
    dst[..copy_len].copy_from_slice(&bytes[..copy_len]);
    dst[copy_len] = 0;
    copy_len as i32
}
