//! C ABI FFI bridge (`tmclient_world_*`) for Wave 8 Frente A: `Field*.dat` ground object parser
//! & `cdata.bin` verifier (`TMObjectContainer`) and day/night sky/fog interpolator (`TMSky`).
//! Re-exports sea/rain/snow SoA FFI bindings from [`crate::world_weather_ffi`].

use core::mem::size_of;
use std::slice;

use tmclient_world::{
    ChecksumMatrix, SkyFrameInput, blend_lamp_ground_color, compute_leaf_vattr_coords, compute_star_dome_y,
    evaluate_sky_frame, is_alpha_object, is_null_object, is_tree_object, parse_field_objects,
    resolve_companion_effect_mesh, resolve_house_type, resolve_weather_transition, verify_field_object_checksum,
};

pub use crate::world_weather_ffi::*;

/// C-compatible decoded `Field*.dat` object record (`60` bytes) with precomputed classifications.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TmFieldObjectRecordC {
    pub obj_type: u32,
    pub pos_x: f32,
    pub pos_y: f32,
    pub world_x: f32,
    pub world_y: f32,
    pub height: f32,
    pub angle: f32,
    pub texture_set_index: i32,
    pub mask_index: i32,
    pub scale_h: f32,
    pub scale_v: f32,
    pub spatial_key: u32,
    pub companion_effect_type: u32,
    pub house_type: i8,
    pub is_tree: u8,
    pub is_alpha: u8,
    pub is_null_obj: u8,
    pub vattr_x: [u8; 2],
    pub vattr_y: [u8; 2],
}

/// C-compatible output of `TMSky::SetWeatherState` (`20` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TmSkyWeatherTransitionC {
    pub state: i32,
    pub tex_index: i32,
    pub mesh_tex0: i32,
    pub start_time: u32,
    pub clear_color: u32,
}

/// C-compatible input snapshot for `TMSky::FrameMove` (`112` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TmSkyFrameInputC {
    pub state: i32,
    pub tex_index: i32,
    pub mesh_tex0: i32,
    pub mesh_tex1: i32,
    pub scale: f32,
    pub start_time: u32,
    pub change_time: u32,
    pub server_time: u32,
    pub dungeon: i32,
    pub scene_type: i32,
    pub focus_pos: [f32; 2],
    pub dungeon1_pos: [f32; 2],
    pub cam_vertical_angle: f32,
    pub cam_sight_length: f32,
    pub cam_in_water: i32,
    pub voodoo: i32,
    pub cur_clear_color: u32,
    pub cur_fog_enabled: i32,
    pub cur_light_rgba: [f32; 4],
    pub cur_back_light_rgb: [f32; 3],
    pub cur_sun_def_size: f32,
}

/// C-compatible evaluated output for `TMSky::FrameMove` (`96` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TmSkyFrameOutputC {
    pub state: i32,
    pub tex_index: i32,
    pub mesh_tex0: i32,
    pub start_time: u32,
    pub scale: f32,
    pub clip_far: f32,
    pub clear_color: u32,
    pub fog_start: f32,
    pub fog_end: f32,
    pub fog_enabled: i32,
    pub light_rgba: [f32; 4],
    pub back_light_rgb: [f32; 3],
    pub vertex_diffuse: u32,
    pub sun_hide: i32,
    pub sun_def_size: f32,
    pub has_moon0_color: i32,
    pub moon0_color: u32,
    pub point_lights_enabled: i32,
    pub step_night_billboards: i32,
}

const _: () = {
    assert!(size_of::<TmFieldObjectRecordC>() == 60 && size_of::<TmSkyWeatherTransitionC>() == 20);
    assert!(size_of::<TmSkyFrameInputC>() == 112 && size_of::<TmSkyFrameOutputC>() == 96);
};

/// # Safety
/// Pointer buffers must match their documented capacities (`dat_len`, `max_records`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_parse_field_objects(
    dat_bytes: *const u8,
    dat_len: usize,
    offset_x: f32,
    offset_y: f32,
    out_records: *mut TmFieldObjectRecordC,
    max_records: usize,
    out_raw_checksum: *mut i32,
) -> i32 {
    if (dat_len > 0 && dat_bytes.is_null()) || (max_records > 0 && out_records.is_null()) {
        return -1;
    }
    let raw = if dat_len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(dat_bytes, dat_len) }
    };
    let parsed = parse_field_objects(raw, [offset_x, offset_y]);
    if !out_raw_checksum.is_null() {
        unsafe { *out_raw_checksum = parsed.raw_checksum };
    }
    let write_cnt = parsed.records.len().min(max_records);
    if write_cnt > 0 {
        let dst = unsafe { slice::from_raw_parts_mut(out_records, write_cnt) };
        for (slot, r) in dst.iter_mut().zip(&parsed.records[..write_cnt]) {
            let (vx, vy) = compute_leaf_vattr_coords(r.pos_x, r.pos_y);
            *slot = TmFieldObjectRecordC {
                obj_type: r.obj_type,
                pos_x: r.pos_x,
                pos_y: r.pos_y,
                world_x: r.world_x,
                world_y: r.world_y,
                height: r.height,
                angle: r.angle,
                texture_set_index: r.texture_set_index,
                mask_index: r.mask_index,
                scale_h: r.scale_h,
                scale_v: r.scale_v,
                spatial_key: r.spatial_key,
                companion_effect_type: resolve_companion_effect_mesh(r.obj_type).unwrap_or(0),
                house_type: resolve_house_type(r.obj_type).unwrap_or(-1),
                is_tree: u8::from(is_tree_object(r.obj_type)),
                is_alpha: u8::from(is_alpha_object(r.obj_type)),
                is_null_obj: u8::from(is_null_object(r.obj_type)),
                vattr_x: vx,
                vattr_y: vy,
            };
        }
    }
    write_cnt as i32
}

/// # Safety
/// `checksum_i32_64x32` must reference `64 * 32` `i32`s; `out_computed` may be null or valid `i32*`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_verify_object_checksum(
    checksum_i32_64x32: *const i32,
    chunk_x: i32,
    chunk_y: i32,
    raw_checksum: i32,
    out_computed: *mut i32,
) -> i32 {
    if !out_computed.is_null() {
        unsafe { *out_computed = raw_checksum.wrapping_add(chunk_x.wrapping_mul(chunk_y)) };
    }
    if checksum_i32_64x32.is_null() {
        return -1;
    }
    let flat = unsafe { slice::from_raw_parts(checksum_i32_64x32, 64 * 32) };
    let mut entries = [[0i32; 32]; 64];
    for (row, chunk) in entries.iter_mut().zip(flat.as_chunks::<32>().0) {
        *row = *chunk;
    }
    i32::from(verify_field_object_checksum(&ChecksumMatrix { entries }, chunk_x, chunk_y, raw_checksum).is_ok())
}

/// # Safety
/// `out_ground_col` and `out_shade_col` must be valid `u32` pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_blend_lamp_color(
    obj_type: u32,
    gr: f32,
    gg: f32,
    gb: f32,
    ga: f32,
    out_ground_col: *mut u32,
    out_shade_col: *mut u32,
) -> i32 {
    if out_ground_col.is_null() || out_shade_col.is_null() {
        return 0;
    }
    let Some((gcol, scol)) = blend_lamp_ground_color(obj_type, [gr, gg, gb, ga]) else {
        return 0;
    };
    unsafe { (*out_ground_col, *out_shade_col) = (gcol, scol) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_world_sky_star_dome_y(x: f32, z: f32) -> f32 {
    compute_star_dome_y(x, z)
}

/// # Safety
/// `out_trans` must reference a valid mutable [`TmSkyWeatherTransitionC`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_sky_set_weather(
    cur_state: i32,
    cur_tex: i32,
    cur_mesh0: i32,
    cur_clear: u32,
    new_state: i32,
    server_time: u32,
    out_trans: *mut TmSkyWeatherTransitionC,
) -> i32 {
    let Some(dst) = (unsafe { out_trans.as_mut() }) else {
        return 0;
    };
    let tr = resolve_weather_transition(cur_state, cur_tex, cur_mesh0, cur_clear, new_state, server_time);
    *dst = TmSkyWeatherTransitionC {
        state: tr.state,
        tex_index: tr.tex_index,
        mesh_tex0: tr.mesh_tex0,
        start_time: tr.start_time,
        clear_color: tr.clear_color,
    };
    1
}

/// # Safety
/// `input` and `out_frame` must point to valid [`TmSkyFrameInputC`] and [`TmSkyFrameOutputC`] structs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_sky_evaluate_frame(
    input: *const TmSkyFrameInputC,
    out_frame: *mut TmSkyFrameOutputC,
) -> i32 {
    let (Some(i), Some(dst)) = (unsafe { input.as_ref() }, unsafe { out_frame.as_mut() }) else {
        return 0;
    };
    let o = evaluate_sky_frame(&SkyFrameInput {
        state: i.state,
        tex_index: i.tex_index,
        mesh_tex0: i.mesh_tex0,
        mesh_tex1: i.mesh_tex1,
        scale: i.scale,
        start_time: i.start_time,
        change_time: i.change_time,
        server_time: i.server_time,
        dungeon: i.dungeon,
        scene_type: i.scene_type,
        focus_pos: i.focus_pos,
        dungeon1_pos: i.dungeon1_pos,
        cam_vertical_angle: i.cam_vertical_angle,
        cam_sight_length: i.cam_sight_length,
        cam_in_water: i.cam_in_water != 0,
        voodoo: i.voodoo != 0,
        cur_clear_color: i.cur_clear_color,
        cur_fog_enabled: i.cur_fog_enabled,
        cur_light_rgba: i.cur_light_rgba,
        cur_back_light_rgb: i.cur_back_light_rgb,
        cur_sun_def_size: i.cur_sun_def_size,
    });
    *dst = TmSkyFrameOutputC {
        state: o.state,
        tex_index: o.tex_index,
        mesh_tex0: o.mesh_tex0,
        start_time: o.start_time,
        scale: o.scale,
        clip_far: o.clip_far,
        clear_color: o.clear_color,
        fog_start: o.fog_start,
        fog_end: o.fog_end,
        fog_enabled: o.fog_enabled,
        light_rgba: o.light_rgba,
        back_light_rgb: o.back_light_rgb,
        vertex_diffuse: o.vertex_diffuse,
        sun_hide: o.sun_hide,
        sun_def_size: o.sun_def_size,
        has_moon0_color: i32::from(o.moon0_color.is_some()),
        moon0_color: o.moon0_color.unwrap_or(0),
        point_lights_enabled: i32::from(o.point_lights_enabled),
        step_night_billboards: i32::from(o.step_night_billboards),
    };
    1
}
