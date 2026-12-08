//! C ABI FFI bridge (`tmclient_entities_*`) connecting `TMHuman_Animation.cpp`,
//! `ObjectManager::InitAniSoundTable`, and `TMArrow.cpp` to `#![forbid(unsafe_code)]`
//! [`tmclient_entities`] (**Wave 9 / Frente B**).

use core::mem::size_of;
use std::slice;

pub use tmclient_entities::anisound_table::AniFrameSoundInput as TmAniFrameSoundInput;
use tmclient_entities::anisound_table::{
    AniSoundTable, MAX_ANI_MOTION, MAX_ANI_TYPE, MAX_EXT_CLASSES, MAX_EXT_OBJ_TYPES, lookup_frame_sound,
};
pub use tmclient_entities::motion_fsm::{
    MotionPostInput as TmMotionPostInput, MotionPostOutput as TmMotionPostOutput,
    MotionRemapInput as TmMotionRemapInput, MotionRemapOutput as TmMotionRemapOutput,
};
use tmclient_entities::motion_fsm::{
    compute_dynamic_walk_fps, compute_race_scale, resolve_motion_remap, resolve_post_motion,
};
pub use tmclient_entities::projectile_soa::{ArrowStepInput as TmArrowStepInput, ArrowStepOutput as TmArrowStepOutput};
use tmclient_entities::projectile_soa::{
    ProjectileBatchSoA, arrow_type151_effect_color, compute_arrow_lifetime_ms, step_arrow,
};

const MOB_TABLE_LEN: usize = MAX_ANI_TYPE * MAX_ANI_MOTION;
const EXT_TABLE_LEN: usize = MAX_EXT_CLASSES * MAX_EXT_OBJ_TYPES * MAX_ANI_MOTION;

const _: () = {
    assert!(size_of::<TmMotionRemapInput>() == 44);
    assert!(size_of::<TmMotionRemapOutput>() == 32);
    assert!(size_of::<TmMotionPostInput>() == 60);
    assert!(size_of::<TmMotionPostOutput>() == 28);
    assert!(size_of::<TmAniFrameSoundInput>() == 44);
    assert!(size_of::<TmArrowStepInput>() == 48);
    assert!(size_of::<TmArrowStepOutput>() == 72);
};

/// Computes `TMHuman::SetRace` entity scale (`sIndex == 25` formula with non-finite guards).
///
/// # Safety
/// Pure scalar C ABI entry point; safe for any finite or non-finite inputs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_compute_race_scale(
    race_item_index: i16,
    current_scale: f32,
    special_3: i16,
) -> f32 {
    compute_race_scale(race_item_index, current_scale, special_3)
}

/// Computes guarded dynamic walk FPS `(((34.0 - max_speed) as i32 / 2) * scale).max(1)`.
///
/// # Safety
/// Pure scalar C ABI entry point; clamps negative/zero/non-finite inputs to `>= 1`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_compute_walk_fps(max_speed: f32, scale: f32) -> u32 {
    compute_dynamic_walk_fps(max_speed, scale)
}

/// Resolves pre-clip `TMHuman::SetAnimation` motion remappings (fixing the
/// `*(int*)eMotion += 3` null-page crash on `SkinMeshType == 31`).
///
/// Returns `1` on success and writes `*out`, or `0` on null pointers or invalid motion/skin.
///
/// # Safety
/// `input` must reference a readable [`TmMotionRemapInput`] and `out` a writable [`TmMotionRemapOutput`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_remap_motion(
    input: *const TmMotionRemapInput,
    out: *mut TmMotionRemapOutput,
) -> i32 {
    let (Some(inp_ref), Some(out_ref)) = (unsafe { input.as_ref() }, unsafe { out.as_mut() }) else {
        return 0;
    };
    if let Some(resolved) = resolve_motion_remap(inp_ref) {
        *out_ref = resolved;
        1
    } else {
        0
    }
}

/// Resolves post-clip `TMHuman::SetAnimation` FPS, cape (`Mantua`) clip, sword trail
/// multiplier, and level-up sound IDs.
///
/// Returns `1` on success, or `0` if `input` or `out` is null.
///
/// # Safety
/// `input` must reference a readable [`TmMotionPostInput`] and `out` a writable [`TmMotionPostOutput`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_resolve_post_motion(
    input: *const TmMotionPostInput,
    out: *mut TmMotionPostOutput,
) -> i32 {
    let (Some(inp_ref), Some(out_ref)) = (unsafe { input.as_ref() }, unsafe { out.as_mut() }) else {
        return 0;
    };
    *out_ref = resolve_post_motion(inp_ref);
    1
}

/// Parses `AniSound4.txt` bytes (`raw_bytes[..raw_len]`) into flat `60x56` and `4x2x56`
/// `u32` tables, returning the number of parsed object blocks (`0..=60`) or `-1` on error.
///
/// # Safety
/// `raw_bytes` must reference `raw_len` readable bytes (when `raw_len > 0`); output pointers
/// must reference writable `u32` buffers of lengths `3360` (`60*56`) and `448` (`4*2*56`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_parse_anisound_table(
    raw_bytes: *const u8,
    raw_len: usize,
    out_mob_speed: *mut u32,
    out_mob_ani: *mut u32,
    out_mob_sound: *mut u32,
    out_ext_speed: *mut u32,
    out_ext_ani: *mut u32,
) -> i32 {
    if (raw_len > 0 && raw_bytes.is_null())
        || out_mob_speed.is_null()
        || out_mob_ani.is_null()
        || out_mob_sound.is_null()
        || out_ext_speed.is_null()
        || out_ext_ani.is_null()
    {
        return -1;
    }
    let bytes = if raw_len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(raw_bytes, raw_len) }
    };
    let Ok((tbl, blocks)) = AniSoundTable::parse_bytes(bytes) else {
        return -1;
    };

    let dst_spd = unsafe { slice::from_raw_parts_mut(out_mob_speed, MOB_TABLE_LEN) };
    let dst_ani = unsafe { slice::from_raw_parts_mut(out_mob_ani, MOB_TABLE_LEN) };
    let dst_snd = unsafe { slice::from_raw_parts_mut(out_mob_sound, MOB_TABLE_LEN) };
    dst_spd.copy_from_slice(tbl.mob_speed.as_flattened());
    dst_ani.copy_from_slice(tbl.mob_ani.as_flattened());
    dst_snd.copy_from_slice(tbl.mob_sound.as_flattened());

    let dst_ex_spd = unsafe { slice::from_raw_parts_mut(out_ext_speed, EXT_TABLE_LEN) };
    let dst_ex_ani = unsafe { slice::from_raw_parts_mut(out_ext_ani, EXT_TABLE_LEN) };
    dst_ex_spd.copy_from_slice(tbl.ext_speed.as_flattened().as_flattened());
    dst_ex_ani.copy_from_slice(tbl.ext_ani.as_flattened().as_flattened());

    blocks as i32
}

/// Resolves the animation frame-offset sound ID (`TMHuman::AnimationFrame`), returning
/// `-1` when no sound triggers on `frame_offset` or `input` is null.
///
/// # Safety
/// `input` must reference a readable [`TmAniFrameSoundInput`] when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_lookup_frame_sound(input: *const TmAniFrameSoundInput) -> i32 {
    let Some(inp_ref) = (unsafe { input.as_ref() }) else {
        return -1;
    };
    lookup_frame_sound(inp_ref).unwrap_or(-1)
}

/// Computes `TMArrow::TMArrow` bounded lifetime in milliseconds (`[1, 5000]`).
///
/// # Safety
/// Pure scalar C ABI entry point; safe for any finite or non-finite inputs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_arrow_lifetime_ms(
    dx: f32,
    dy: f32,
    dz: f32,
    proj_type: i32,
    level: i32,
) -> u32 {
    compute_arrow_lifetime_ms(dx, dy, dz, proj_type, level)
}

/// Resolves `TMArrow` `Type 151` `TMEffectMesh` tint color (`nLevel > 0`), fixing the
/// negative `(nLevel % 3) - 1` OOB read on multiples of `3`.
///
/// Returns `1` and writes `*out_color` when `level > 0`, or `0` otherwise.
///
/// # Safety
/// `out_color` must reference a writable `u32` when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_arrow_type151_color(level: i32, out_color: *mut u32) -> i32 {
    let Some(out_ref) = (unsafe { out_color.as_mut() }) else {
        return 0;
    };
    if let Some(col) = arrow_type151_effect_color(level) {
        *out_ref = col;
        1
    } else {
        0
    }
}

/// Steps one `TMArrow` projectile (`TMArrow::FrameMove`) into `*out`.
///
/// Returns `1` on success or `0` if `input` or `out` is null.
///
/// # Safety
/// `input` must reference a readable [`TmArrowStepInput`] and `out` a writable [`TmArrowStepOutput`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_step_arrow(
    input: *const TmArrowStepInput,
    out: *mut TmArrowStepOutput,
) -> i32 {
    let (Some(inp_ref), Some(out_ref)) = (unsafe { input.as_ref() }, unsafe { out.as_mut() }) else {
        return 0;
    };
    *out_ref = step_arrow(inp_ref);
    1
}

/// Steps `count` projectiles in a contiguous [`ProjectileBatchSoA`] at `server_time_ms`,
/// writing results to `outputs[..count]` and returning the active (non-arrived) count.
///
/// # Safety
/// `inputs` must reference `count` readable [`TmArrowStepInput`] elements and `outputs`
/// must reference `count` writable [`TmArrowStepOutput`] elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_entities_step_arrows_batch(
    inputs: *const TmArrowStepInput,
    outputs: *mut TmArrowStepOutput,
    count: usize,
    server_time_ms: u32,
) -> usize {
    if count == 0 || inputs.is_null() || outputs.is_null() {
        return 0;
    }
    let in_slice = unsafe { slice::from_raw_parts(inputs, count) };
    let out_slice = unsafe { slice::from_raw_parts_mut(outputs, count) };
    let mut batch = ProjectileBatchSoA::with_capacity(count);
    for item in in_slice {
        batch.push(item);
    }
    let active = batch.step_all(server_time_ms);
    out_slice.copy_from_slice(&batch.outputs);
    active
}
