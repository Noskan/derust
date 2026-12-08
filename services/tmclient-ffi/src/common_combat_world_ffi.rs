//! C ABI FFI exports for `BaseCombat.cpp` (12 fns) and `BaseWorld.cpp` (12 pure fns).
//!
//! # Safety Contract
//! Non-null pointers must reference valid `STRUCT_MOB` (`1024`B), `STRUCT_SCORE` (`48`B),
//! `g_pSpell` (`248 * 96`B), `g_pAttribute` (`1024 * 1024`B), `g_pHitRate` (`1024 * 4`B),
//! or heightmap window buffers per `tmclient_common_ffi.h`.

#![allow(clippy::missing_safety_doc, clippy::too_many_arguments)]

use std::slice;

use tmclient_common::assets::{decode_mob_bytes, decode_score_bytes};
use tmclient_common::codecs::SPELL_ENTRY_BYTES;
use tmclient_common::combat::{
    get_skill_damage_pvp, get_skill_index, get_speed, is_skill, is_valid_class_skill, is_valid_skill,
};
use tmclient_common::combat_mob::{get_double_critical, get_max_ability_raw, get_mob_ability_raw};
use tmclient_common::raw_view::{
    decode_guild_zones_raw, get_mana_spent_raw, get_skill_damage_spell_raw, is_passive_skill_raw,
};
use tmclient_common::raycast::{get_hit_position, get_hit_position2};
use tmclient_common::route::get_route;
use tmclient_common::types::{HeightGridInfo, MAX_GUILDZONE, MAX_SPELL_LIST};
use tmclient_common::world::{
    apply_attribute, check_low_zone, define_skin_mesh_type, get_attr, get_attribute, get_distance, get_mount_scale,
    get_village, set_bit, update_item2,
};

use crate::common_item_ffi::item_view;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_speed(score_ptr: *const u8) -> i32 {
    if score_ptr.is_null() {
        return 1;
    }
    let score = decode_score_bytes(unsafe { &*score_ptr.cast::<[u8; 48]>() });
    get_speed(&score)
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_is_skill(skill_index: i32) -> i32 {
    is_skill(skill_index)
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_get_skill_index(skill_index: i32) -> i32 {
    get_skill_index(skill_index)
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_is_valid_skill(skill_index: i32, learned0: u32, learned1: u32) -> i32 {
    is_valid_skill(skill_index, [learned0, learned1])
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_is_valid_class_skill(skill_index: i32, class: u8, learned0: u32) -> i32 {
    is_valid_class_skill(skill_index, class, learned0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_mana_spent(
    spell_bytes: *const u8,
    skill_number: i32,
    save_mana: i32,
    special: i32,
) -> i32 {
    if spell_bytes.is_null() {
        return 0;
    }
    let raw = unsafe { slice::from_raw_parts(spell_bytes, MAX_SPELL_LIST * SPELL_ENTRY_BYTES) };
    get_mana_spent_raw(raw, skill_number, save_mana, special)
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_get_skill_damage_pvp(dam: i32, ac: i32, combat: i32, rand_val: i32) -> i32 {
    get_skill_damage_pvp(dam, ac, combat, rand_val)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_skill_damage_spell(
    spell_bytes: *const u8,
    skillnum: i32,
    mob_ptr: *const u8,
    weather: i32,
    weapon_damage: i32,
    original_face: i32,
) -> i32 {
    if spell_bytes.is_null() || mob_ptr.is_null() {
        return 0;
    }
    let raw_spells = unsafe { slice::from_raw_parts(spell_bytes, MAX_SPELL_LIST * SPELL_ENTRY_BYTES) };
    let mob_slice = unsafe { slice::from_raw_parts(mob_ptr, 1024) };
    let Some(mob) = decode_mob_bytes(mob_slice) else {
        return 0;
    };
    get_skill_damage_spell_raw(raw_spells, skillnum, &mob, weather, weapon_damage, original_face)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_mob_ability(item_list_bytes: *const u8, mob_ptr: *const u8, ty: i8) -> i32 {
    if item_list_bytes.is_null() || mob_ptr.is_null() {
        return 0;
    }
    let Some(mob) = decode_mob_bytes(unsafe { slice::from_raw_parts(mob_ptr, 1024) }) else {
        return 0;
    };
    get_mob_ability_raw(&unsafe { item_view(item_list_bytes) }, &mob, ty)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_max_ability(item_list_bytes: *const u8, mob_ptr: *const u8, ty: i8) -> i32 {
    if item_list_bytes.is_null() || mob_ptr.is_null() {
        return 0;
    }
    let Some(mob) = decode_mob_bytes(unsafe { slice::from_raw_parts(mob_ptr, 1024) }) else {
        return 0;
    };
    get_max_ability_raw(&unsafe { item_view(item_list_bytes) }, &mob, ty)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_double_critical(
    hit_rate_ptr: *const i32,
    mob_ptr: *const u8,
    s_progress: *mut u16,
    c_progress: *mut u16,
    out_dc: *mut i8,
) -> i32 {
    if hit_rate_ptr.is_null() || mob_ptr.is_null() || out_dc.is_null() {
        return 0;
    }
    let hit_rate = unsafe { &*hit_rate_ptr.cast::<[i32; 1024]>() };
    let Some(mob) = decode_mob_bytes(unsafe { slice::from_raw_parts(mob_ptr, 1024) }) else {
        return 0;
    };
    let s_ref = if s_progress.is_null() {
        None
    } else {
        Some(unsafe { &mut *s_progress })
    };
    let c_ref = if c_progress.is_null() {
        None
    } else {
        Some(unsafe { &mut *c_progress })
    };
    get_double_critical(hit_rate, &mob, s_ref, c_ref, unsafe { &mut *out_dc })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_is_passive_skill(spell_bytes: *const u8, skill_index: i32) -> i32 {
    if spell_bytes.is_null() {
        return 0;
    }
    let raw = unsafe { slice::from_raw_parts(spell_bytes, MAX_SPELL_LIST * SPELL_ENTRY_BYTES) };
    is_passive_skill_raw(raw, skill_index)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_apply_attribute(
    attr_ptr: *const i8,
    pos_x: i32,
    pos_y: i32,
    width: i32,
    height: i32,
    height_buf: *mut i8,
    size: i32,
) {
    if attr_ptr.is_null() || height_buf.is_null() || width <= 0 || height <= 0 || size <= 0 {
        return;
    }
    let attr = unsafe { &*attr_ptr.cast::<[[i8; 1024]; 1024]>() };
    let grid = HeightGridInfo {
        pos_x,
        pos_y,
        width,
        height,
    };
    let cap = (width as usize).saturating_mul((height as usize).max(size as usize));
    let buf = unsafe { slice::from_raw_parts_mut(height_buf, cap) };
    apply_attribute(attr, grid, buf, size);
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_define_skin_mesh_type(class: i32) -> i32 {
    define_skin_mesh_type(class)
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_get_mount_scale(skin_mesh_type: i32, mesh_index: i32) -> f32 {
    get_mount_scale(skin_mesh_type, mesh_index)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_route(
    x: i32,
    y: i32,
    target_x: *mut i32,
    target_y: *mut i32,
    route_out24: *mut u8,
    distance: i32,
    pos_x: i32,
    pos_y: i32,
    width: i32,
    height: i32,
    height_buf: *const i8,
    mh: i32,
) -> i32 {
    if target_x.is_null()
        || target_y.is_null()
        || route_out24.is_null()
        || height_buf.is_null()
        || width <= 0
        || height <= 0
    {
        return 0;
    }
    let grid = HeightGridInfo {
        pos_x,
        pos_y,
        width,
        height,
    };
    let hslice = unsafe { slice::from_raw_parts(height_buf, (width * height) as usize) };
    get_route(
        x,
        y,
        unsafe { &mut *target_x },
        unsafe { &mut *target_y },
        unsafe { &mut *route_out24.cast::<[u8; 24]>() },
        distance,
        grid,
        hslice,
        mh,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_get_distance(x1: i32, y1: i32, x2: i32, y2: i32) -> i32 {
    get_distance(x1, y1, x2, y2)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_village(guild_zones_ptr: *const u8, x: i32, y: i32) -> i32 {
    if guild_zones_ptr.is_null() {
        return MAX_GUILDZONE as i32;
    }
    let raw = unsafe { slice::from_raw_parts(guild_zones_ptr, MAX_GUILDZONE * 84) };
    let zones = decode_guild_zones_raw(raw);
    get_village(&zones, x, y)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_attribute(attr_ptr: *const i8, x: i32, y: i32) -> i8 {
    if attr_ptr.is_null() {
        return 0;
    }
    get_attribute(unsafe { &*attr_ptr.cast::<[[i8; 1024]; 1024]>() }, x, y)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_attr(attr_ptr: *const i8, nx: i32, ny: i32) -> i8 {
    if attr_ptr.is_null() {
        return 0;
    }
    get_attr(unsafe { &*attr_ptr.cast::<[[i8; 1024]; 1024]>() }, nx, ny)
}

/// Returns `1` if in low zone, `0` if valid non-low zone, or `-1` if out of `0..1024` bounds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_check_low_zone(attr_ptr: *const i8, nx: i32, ny: i32) -> i32 {
    if attr_ptr.is_null() {
        return -1;
    }
    match check_low_zone(unsafe { &*attr_ptr.cast::<[[i8; 1024]; 1024]>() }, nx, ny) {
        Some(is_low) => is_low as i32,
        None => -1,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_hit_position(
    sx: i32,
    sy: i32,
    tx: *mut i32,
    ty: *mut i32,
    pos_x: i32,
    pos_y: i32,
    width: i32,
    height: i32,
    height_buf: *const i8,
    mh: i32,
) {
    if tx.is_null() || ty.is_null() || height_buf.is_null() || width <= 0 || height <= 0 {
        return;
    }
    let grid = HeightGridInfo {
        pos_x,
        pos_y,
        width,
        height,
    };
    let hslice = unsafe { slice::from_raw_parts(height_buf, (width * height) as usize) };
    get_hit_position(sx, sy, unsafe { &mut *tx }, unsafe { &mut *ty }, grid, hslice, mh);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_hit_position2(
    sx: i32,
    sy: i32,
    tx: *mut i32,
    ty: *mut i32,
    pos_x: i32,
    pos_y: i32,
    width: i32,
    height: i32,
    height_buf: *const i8,
    mh: i32,
) {
    if tx.is_null() || ty.is_null() || height_buf.is_null() || width <= 0 || height <= 0 {
        return;
    }
    let grid = HeightGridInfo {
        pos_x,
        pos_y,
        width,
        height,
    };
    let hslice = unsafe { slice::from_raw_parts(height_buf, (width * height) as usize) };
    get_hit_position2(sx, sy, unsafe { &mut *tx }, unsafe { &mut *ty }, grid, hslice, mh);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_set_bit(byte_ptr: *mut u8, pos: i32) {
    if byte_ptr.is_null() || pos < 0 {
        return;
    }
    let byte_len = (pos as usize) / 8 + 1;
    let slice = unsafe { slice::from_raw_parts_mut(byte_ptr, byte_len) };
    set_bit(slice, pos);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_update_item2(
    mask_idx: i32,
    current_state: i32,
    next_state: i32,
    xx: i32,
    yy: i32,
    pos_x: i32,
    pos_y: i32,
    width: i32,
    height: i32,
    height_buf: *mut i8,
    rotate: i32,
    height_val: i32,
) -> i32 {
    if height_buf.is_null() || width <= 0 || height <= 0 {
        return 0;
    }
    let grid = HeightGridInfo {
        pos_x,
        pos_y,
        width,
        height,
    };
    let hslice = unsafe { slice::from_raw_parts_mut(height_buf, (width * height) as usize) };
    update_item2(
        mask_idx,
        current_state,
        next_state,
        xx,
        yy,
        grid,
        hslice,
        rotate,
        height_val,
    )
}
