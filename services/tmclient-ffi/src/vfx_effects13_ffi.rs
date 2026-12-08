//! C ABI FFI entrypoints connecting the 17 remaining `client/src/effects/*.cpp` translation
//! units to `#![forbid(unsafe_code)]` [`tmclient_vfx`] (**Wave 13 / Frente 3**).

use std::slice;

use tmclient_vfx::effect_mesh_soa::{
    ChargeStepInput as ChgIn, ChargeStepOutput as ChgOut, EffectFrustumInput, EffectMeshRenderInput as MeshIn,
    EffectMeshRenderParams as MeshOut, LevelUpConfig, MeshRotateStepInput as RotIn, MeshRotateStepOutput as RotOut,
    SkinMeshStepInput as SkinIn, SkinMeshStepOutput as SkinOut, StartStepInput as StIn, StartStepOutput as StOut,
    calc_distance_lifetime, eval_effect_frustum_visible, eval_effect_mesh_render, is_lifetime_expired,
    resolve_levelup_config, resolve_skin_mesh2_mantua, step_effect_charge, step_effect_mesh, step_effect_skin_mesh,
    step_effect_start_struct, step_mesh_rotate,
};
use tmclient_vfx::particle_emitters_soa::{
    Billboard2StepInput as Bb2In, Billboard2StepOutput as Bb2Out, Billboard3StepInput as Bb3In,
    Billboard3StepOutput as Bb3Out, Billboard4StepInput as Bb4In, Billboard4StepOutput as Bb4Out,
    DustStepInput as DustIn, DustStepOutput as DustOut, FireEffectConfig, FireEffectStepInput as FireIn,
    FireEffectStepOutput as FireOut, SparkChainOutput, clamp_spark_count, eval_particle_cone_dir, init_fire_effect,
    resolve_particle_palette, safe_spark_lifetime, step_billboard2, step_billboard3, step_billboard4, step_dust_stones,
    step_fire_effect, step_firework_particle, step_gold_arc, step_spark_chain, step_spark2_bone_chain,
};
use tmclient_vfx::skills_aoe_buffs::{resolve_fps_particle_count, resolve_poison_billboard_scale};
use tmclient_vfx::skills_melee_magic::QUAD_PILLAR_XZ;

macro_rules! ffi_io {
    ($fn_name:ident, $in_ty:ty, $out_ty:ty, $kernel:ident) => {
        /// Evaluates Wave 13 VFX C ABI stepper, returning `1` on success or `0` on null pointers.
        ///
        /// # Safety
        /// `input` and `out_res` must be valid non-null pointers.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $fn_name(input: *const $in_ty, out_res: *mut $out_ty) -> i32 {
            if input.is_null() || out_res.is_null() {
                return 0;
            }
            unsafe { *out_res = $kernel(&*input) };
            1
        }
    };
}

#[inline]
fn eval_mesh_s(i: &MeshIn) -> MeshOut {
    eval_effect_mesh_render(
        i.n_type,
        i.c_shine,
        i.c_uscroll,
        i.progress,
        i.server_time,
        i.scale_h,
        i.scale_v,
        i.base_angle,
        i.rgba,
        i.base_color,
    )
}
#[inline]
fn step_dust_s(i: &DustIn) -> DustOut {
    step_dust_stones(i.server_time, i.start_time, i.life_time, i.base_y, i.dropped_in)
}
#[inline]
fn step_fire_s(i: &FireIn) -> FireOut {
    step_fire_effect(i.server_time, i.create_time, i.life_time, i.cur_entity)
}
#[inline]
unsafe fn read_f3(p: *const f32) -> [f32; 3] {
    let s = unsafe { slice::from_raw_parts(p, 3) };
    [s[0], s[1], s[2]]
}
#[inline]
unsafe fn read_j15(p: *const i32) -> [[i32; 3]; 5] {
    let s = unsafe { slice::from_raw_parts(p, 15) };
    let mut out = [[0_i32; 3]; 5];
    out.copy_from_slice(s.as_chunks::<3>().0);
    out
}

ffi_io!(tmclient_vfx13_eval_effect_mesh_render, MeshIn, MeshOut, eval_mesh_s);
ffi_io!(tmclient_vfx13_step_mesh_rotate, RotIn, RotOut, step_mesh_rotate);
ffi_io!(tmclient_vfx13_step_skin_mesh, SkinIn, SkinOut, step_effect_skin_mesh);
ffi_io!(tmclient_vfx13_step_charge, ChgIn, ChgOut, step_effect_charge);
ffi_io!(tmclient_vfx13_step_start, StIn, StOut, step_effect_start_struct);
ffi_io!(tmclient_vfx13_step_dust_stones, DustIn, DustOut, step_dust_s);
ffi_io!(tmclient_vfx13_step_fire_effect, FireIn, FireOut, step_fire_s);
ffi_io!(tmclient_vfx13_step_billboard2, Bb2In, Bb2Out, step_billboard2);
ffi_io!(tmclient_vfx13_step_billboard3, Bb3In, Bb3Out, step_billboard3);
ffi_io!(tmclient_vfx13_step_billboard4, Bb4In, Bb4Out, step_billboard4);

/// Evaluates `TMEffect::IsVisible`.
///
/// # Safety
/// `input` must be a valid non-null `EffectFrustumInput` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_eval_frustum_visible(input: *const EffectFrustumInput) -> i32 {
    if input.is_null() {
        return 0;
    }
    let inp = unsafe { &*input };
    eval_effect_frustum_visible(
        inp.scene_is_field,
        inp.show,
        inp.cam_method,
        inp.pos_xz,
        inp.cam_cx_cy,
        inp.cam_rect,
    )
}

/// Returns `1` when `(server_time - start_time) / life_time > 1.0`.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_vfx13_is_lifetime_expired(now: u32, start: u32, life: u32) -> u8 {
    is_lifetime_expired(now, start, life)
}

/// Resolves `TMEffectSkinMesh::InitObject` secondary `SetVecMantua` slot (`2`, `3`, or `4`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_vfx13_resolve_skin_mantua(skin_type: i32, mesh0: i32) -> i32 {
    resolve_skin_mesh2_mantua(skin_type, mesh0)
}

/// Resolves `TMEffectParticle` 7-color pastel palette entry (`rand_val % 7`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_vfx13_resolve_particle_palette(rand_val: u32) -> u32 {
    resolve_particle_palette(rand_val)
}

/// Clamps `TMEffectSpark` `nSparkCount` to `0..=5`.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_vfx13_clamp_spark_count(req: i32) -> i32 {
    clamp_spark_count(req)
}

/// Subtracts `100` from `TMEffectSpark` lifetime without unsigned underflow.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_vfx13_safe_spark_lifetime(life: u32) -> u32 {
    safe_spark_lifetime(life)
}

/// Resolves FPS-adaptive particle burst count (`TMSkillHeal`, `TMSkillHeavensDust`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_vfx13_resolve_fps_particle_count(fps: f32, hi: i32, u30: i32, u20: i32, u10: i32) -> i32 {
    resolve_fps_particle_count(fps, hi, u30, u20, u10)
}

/// Resolves `TMSkillPoison` billboard uniform scale.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_vfx13_resolve_poison_scale(n_type: i32, rand_mod_5: i32) -> f32 {
    resolve_poison_billboard_scale(n_type, rand_mod_5)
}

/// Writes `[dx, dz]` offset for one of the 4 canonical light pillars (`index in 0..=3`).
///
/// # Safety
/// `out_xz` must reference `2` writable `f32` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_get_quad_pillar_offset(index: i32, out_xz: *mut f32) -> i32 {
    if out_xz.is_null() {
        return 0;
    }
    unsafe {
        slice::from_raw_parts_mut(out_xz, 2).copy_from_slice(&QUAD_PILLAR_XZ[index.clamp(0, 3) as usize]);
    }
    1
}

/// Computes `((|target - start| as u32) * ms).clamp(1, max)`.
///
/// # Safety
/// `s` and `t` must each reference `3` readable `f32` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_calc_distance_lifetime(s: *const f32, t: *const f32, ms: u32, max: u32) -> u32 {
    if s.is_null() || t.is_null() {
        return 1;
    }
    calc_distance_lifetime(unsafe { read_f3(s) }, unsafe { read_f3(t) }, ms, max)
}

/// Steps `TMEffectMesh::FrameMove`, writing `*out_prog` and returning `expired`.
///
/// # Safety
/// `out_prog` must reference a writable `f32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_step_effect_mesh(
    now: u32,
    cr: u32,
    cy: u32,
    lf: u32,
    out_prog: *mut f32,
) -> u8 {
    if out_prog.is_null() {
        return 0;
    }
    let (p, exp) = step_effect_mesh(now, cr, cy, lf);
    unsafe { *out_prog = p };
    exp
}

/// Resolves `TMEffectLevelUp` palette and texture indices (`rem_euclid(3)` safe).
///
/// # Safety
/// `out_cfg` must reference a writable `LevelUpConfig`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_resolve_levelup(n_type: i32, out_cfg: *mut LevelUpConfig) -> i32 {
    if out_cfg.is_null() {
        return 0;
    }
    unsafe { *out_cfg = resolve_levelup_config(n_type) };
    1
}

/// Computes normalized 3D cone-burst direction for `TMEffectParticle` (`nType == 5`).
///
/// # Safety
/// `axis` (`3` readable `f32`s) and `out_dir` (`3` writable `f32`s) must be non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_eval_particle_cone_dir(
    axis: *const f32,
    yaw: f32,
    roll: f32,
    out_dir: *mut f32,
) -> i32 {
    if axis.is_null() || out_dir.is_null() {
        return 0;
    }
    unsafe {
        slice::from_raw_parts_mut(out_dir, 3).copy_from_slice(&eval_particle_cone_dir(read_f3(axis), yaw, roll));
    }
    1
}

/// Evaluates `TMEffectSpark::FrameMove` up to `5` lightning segments.
///
/// # Safety
/// `s` & `e` (`3` `f32`s), `j15` (`15` `i32`s), and `out` must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_step_spark_chain(
    s: *const f32,
    e: *const f32,
    cnt: i32,
    rng: f32,
    j15: *const i32,
    out: *mut SparkChainOutput,
) -> i32 {
    if s.is_null() || e.is_null() || j15.is_null() || out.is_null() {
        return 0;
    }
    unsafe { *out = step_spark_chain(read_f3(s), read_f3(e), cnt, rng, &read_j15(j15)) };
    1
}

/// Transforms bone endpoints by `m16` and steps `TMEffectSpark2::FrameMove` 5-segment chain.
///
/// # Safety
/// `ls` & `le` (`3` `f32`s), `m16` (`16` `f32`s), `j15` (`15` `i32`s), and `out` must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_step_spark2_bone_chain(
    ls: *const f32,
    le: *const f32,
    m16: *const f32,
    rng: f32,
    j15: *const i32,
    out: *mut SparkChainOutput,
) -> i32 {
    if ls.is_null() || le.is_null() || m16.is_null() || j15.is_null() || out.is_null() {
        return 0;
    }
    let mut m = [0.0_f32; 16];
    m.copy_from_slice(unsafe { slice::from_raw_parts(m16, 16) });
    unsafe { *out = step_spark2_bone_chain(read_f3(ls), read_f3(le), &m, rng, &read_j15(j15)) };
    1
}

/// Initializes `TMFireEffect` normalized direction and `[1, 2500]` lifetime.
///
/// # Safety
/// `s` & `t` (`3` `f32`s) and `out_cfg` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_init_fire_effect(
    s: *const f32,
    t: *const f32,
    out_cfg: *mut FireEffectConfig,
) -> i32 {
    if s.is_null() || t.is_null() || out_cfg.is_null() {
        return 0;
    }
    unsafe { *out_cfg = init_fire_effect(read_f3(s), read_f3(t)) };
    1
}

/// Evaluates ballistic firework particle trajectory (`TMEffectFireWork`).
///
/// # Safety
/// `p0`, `v0`, `out_p` (`3` `f32`s each) and `out_m` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_step_firework_particle(
    p0: *const f32,
    v0: *const f32,
    t: f32,
    life: f32,
    out_p: *mut f32,
    out_m: *mut f32,
) -> u8 {
    if p0.is_null() || v0.is_null() || out_p.is_null() || out_m.is_null() {
        return 0;
    }
    let (pos, mat, alive) = step_firework_particle(unsafe { read_f3(p0) }, unsafe { read_f3(v0) }, t, life);
    unsafe {
        slice::from_raw_parts_mut(out_p, 3).copy_from_slice(&pos);
        *out_m = mat;
    }
    alive
}

/// Evaluates parabolic gold-drop arc (`TMEffectGold`).
///
/// # Safety
/// `s`, `e` (`3` readable `f32`s) and `out_p` (`3` writable `f32`s) must be non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_step_gold_arc(
    s: *const f32,
    e: *const f32,
    h: f32,
    p: f32,
    out_p: *mut f32,
) -> u8 {
    if s.is_null() || e.is_null() || out_p.is_null() {
        return 0;
    }
    let (pos, alive) = step_gold_arc(unsafe { read_f3(s) }, unsafe { read_f3(e) }, h, p);
    unsafe { slice::from_raw_parts_mut(out_p, 3).copy_from_slice(&pos) };
    alive
}
