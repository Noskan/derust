//! C ABI FFI entrypoints connecting the 22 remaining `client/src/skills/*.cpp` translation
//! units to `#![forbid(unsafe_code)]` [`tmclient_vfx`] (**Wave 13 / Frente 3**).

use std::slice;

use tmclient_vfx::skills_aoe_buffs::{
    Explosion2FireSpec, Explosion2RingInput as Exp2In, Explosion2StepOutput as Exp2Out, HasteConfig, HolyTouchConfig,
    SkillFireStepInput as FireIn, SkillFireStepOutput as FireOut, SpChangeStepInput as SpIn,
    SpChangeStepOutput as SpOut, TownPortalStepInput as TpIn, TownPortalStepOutput as TpOut, resolve_cure_counts,
    resolve_explosion2_fire_spec, resolve_haste_config, resolve_holy_touch_config, resolve_skill_fire_init,
    resolve_speed_up_config, resolve_town_portal_color, step_explosion2_ring, step_skill_fire, step_sp_change,
    step_town_portal,
};
use tmclient_vfx::skills_melee_magic::{
    DoubleSwingConfig, DoubleSwingStepInput as DsIn, DoubleSwingStepOutput as DsOut, FreezeBladeStepInput as FbIn,
    FreezeBladeStepOutput as FbOut, IceSpearStepInput as IsIn, IceSpearStepOutput as IsOut,
    MagicShieldStepInput as MsIn, MagicShieldStepOutput as MsOut, SlowSlashStepInput as SsIn,
    SlowSlashStepOutput as SsOut, resolve_double_swing_config, resolve_magic_shield_spawn_pos,
    resolve_thunder_bolt_colors, step_double_swing, step_freeze_blade, step_ice_spear, step_judgement_expired,
    step_luster_furnish, step_magic_shield, step_skill_bash, step_skill_snow_noop, step_slow_slash,
};

macro_rules! ffi_io {
    ($fn_name:ident, $in_ty:ty, $out_ty:ty, $kernel:expr) => {
        /// Evaluates Wave 13 skill C ABI stepper, returning `1` on success or `0` on null pointers.
        ///
        /// # Safety
        /// `input` and `out_res` must be valid non-null pointers.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $fn_name(input: *const $in_ty, out_res: *mut $out_ty) -> i32 {
            if input.is_null() || out_res.is_null() {
                return 0;
            }
            let f = $kernel;
            unsafe { *out_res = f(&*input) };
            1
        }
    };
}

macro_rules! ffi_cfg {
    ($fn_name:ident, $out_ty:ty, $builder:ident) => {
        /// Resolves Wave 13 skill configuration for `n_type`.
        ///
        /// # Safety
        /// `out_cfg` must reference a writable configuration struct.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $fn_name(n_type: i32, out_cfg: *mut $out_ty) -> i32 {
            if out_cfg.is_null() {
                return 0;
            }
            unsafe { *out_cfg = $builder(n_type) };
            1
        }
    };
}

#[inline]
fn mk_holy(t: i32) -> HolyTouchConfig {
    let (ring_color, shade_color, sound_index, spawn_pillars, spawn_particles) = resolve_holy_touch_config(t);
    HolyTouchConfig {
        ring_color,
        shade_color,
        sound_index,
        spawn_pillars,
        spawn_particles,
        pad: [0; 2],
    }
}
#[inline]
fn mk_haste(t: i32) -> HasteConfig {
    let (particle_color, ray_tex_index, tint_ray) = resolve_haste_config(t);
    HasteConfig {
        particle_color,
        ray_tex_index,
        tint_ray,
        pad: [0; 3],
    }
}
#[inline]
unsafe fn read_f3(p: *const f32) -> [f32; 3] {
    let s = unsafe { slice::from_raw_parts(p, 3) };
    [s[0], s[1], s[2]]
}

ffi_io!(tmclient_vfx13_step_magic_shield, MsIn, MsOut, step_magic_shield);
ffi_io!(tmclient_vfx13_step_double_swing, DsIn, DsOut, step_double_swing);
ffi_io!(tmclient_vfx13_step_freeze_blade, FbIn, FbOut, |i: &FbIn| {
    step_freeze_blade(
        i.server_time,
        i.start_time,
        i.life_time,
        i.n_type,
        i.n_type3,
        i.ground_mask,
    )
});
ffi_io!(tmclient_vfx13_step_ice_spear, IsIn, IsOut, |i: &IsIn| {
    step_ice_spear(
        i.server_time,
        i.start_time,
        i.life_time,
        i.has_owner,
        i.start_pos,
        i.target_pos,
        i.owner_xhy,
    )
});
ffi_io!(tmclient_vfx13_step_slow_slash, SsIn, SsOut, |i: &SsIn| {
    step_slow_slash(
        i.server_time,
        i.start_time,
        i.life_time,
        i.last_time,
        i.n_type,
        i.has_owner,
        i.cur_pos,
        i.start_pos,
        i.target_pos,
        i.owner_pos,
    )
});
ffi_io!(tmclient_vfx13_step_explosion2_ring, Exp2In, Exp2Out, |i: &Exp2In| {
    step_explosion2_ring(
        i.server_time,
        i.start_time,
        i.life_time,
        i.last_time,
        i.term,
        i.range,
        i.center_xz,
    )
});
ffi_io!(tmclient_vfx13_step_skill_fire, FireIn, FireOut, |i: &FireIn| {
    step_skill_fire(i.server_time, i.start_time, i.life_time, i.last_time, i.n_type, i.fps)
});
ffi_io!(tmclient_vfx13_step_sp_change, SpIn, SpOut, |i: &SpIn| {
    step_sp_change(
        i.server_time,
        i.start_time,
        i.life_time,
        i.n_type,
        i.angle,
        i.particle_spawned,
    )
});
ffi_io!(tmclient_vfx13_step_town_portal, TpIn, TpOut, |i: &TpIn| {
    step_town_portal(i.server_time, i.start_time, i.life_time, i.last_time, i.n_type, i.rgb)
});
ffi_cfg!(tmclient_vfx13_resolve_holy_touch, HolyTouchConfig, mk_holy);
ffi_cfg!(tmclient_vfx13_resolve_haste, HasteConfig, mk_haste);

/// Returns `1` when `TMSkillJudgement` integer-ratio expiry triggers.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_vfx13_step_judgement_expired(now: u32, start: u32, life: u32) -> u8 {
    step_judgement_expired(now, start, life)
}

/// Dormant `TMSkillSnow` return status (`0`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_vfx13_step_skill_snow(now: u32) -> i32 {
    step_skill_snow_noop(now)
}

/// Resolves `TMSkillTownPortal` initial color.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_vfx13_resolve_town_portal_color(n_type: i32) -> u32 {
    resolve_town_portal_color(n_type)
}

/// Resolves `TMSkillMagicShield` initial 3D position (`Bug #1` self-referential `m_vecPosition.y` fix).
///
/// # Safety
/// `out` must reference `3` writable `f32` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_resolve_magic_shield_spawn_pos(
    has_owner: i32,
    ox: f32,
    oy: f32,
    oh: f32,
    out: *mut f32,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    unsafe {
        slice::from_raw_parts_mut(out, 3).copy_from_slice(&resolve_magic_shield_spawn_pos(has_owner, [ox, oy], oh));
    }
    1
}

/// Resolves `TMSkillDoubleSwing` constructor config with safe `0..=4` `has_lightmap` guard (`Bug #2a` fix).
///
/// # Safety
/// `s` and `t` (`3` `f32`s each) and `out` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_init_double_swing(
    s: *const f32,
    t: *const f32,
    lv: i32,
    out: *mut DoubleSwingConfig,
) -> i32 {
    if s.is_null() || t.is_null() || out.is_null() {
        return 0;
    }
    unsafe { *out = resolve_double_swing_config(read_f3(s), read_f3(t), lv) };
    1
}

/// Resolves `TMSkillThunderBolt` 3-color palette row with safe `0..=2` clamping.
///
/// # Safety
/// `out3` must reference `3` writable `u32` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_resolve_thunder_bolt_colors(n_type: i32, out3: *mut u32) -> i32 {
    if out3.is_null() {
        return 0;
    }
    unsafe { slice::from_raw_parts_mut(out3, 3).copy_from_slice(&resolve_thunder_bolt_colors(n_type)) };
    1
}

/// Steps `TMSkillBash::FrameMove`, writing `*emit` and `out[0..3]` and returning `expired`.
///
/// # Safety
/// `base` (`3` readable `f32`s), `out` (`3` writable `f32`s), and `emit` must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_step_skill_bash(
    now: u32,
    st: u32,
    lf: u32,
    last: u32,
    base: *const f32,
    rx: i32,
    ry: i32,
    out: *mut f32,
    emit: *mut u8,
) -> u8 {
    if base.is_null() || out.is_null() || emit.is_null() {
        return 0;
    }
    let (pos, em, exp) = step_skill_bash(now, st, lf, last, unsafe { read_f3(base) }, rx, ry);
    unsafe {
        slice::from_raw_parts_mut(out, 3).copy_from_slice(&pos);
        *emit = em;
    }
    exp
}

/// Steps `TMSKillLusterFurnish::FrameMove`, writing `out[0..3]` and returning `expired`.
///
/// # Safety
/// `s`, `e` (`3` readable `f32`s), and `out` (`3` writable `f32`s) must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_step_luster_furnish(
    now: u32,
    st: u32,
    lf: u32,
    s: *const f32,
    e: *const f32,
    out: *mut f32,
) -> u8 {
    if s.is_null() || e.is_null() || out.is_null() {
        return 0;
    }
    let (pos, exp) = step_luster_furnish(now, st, lf, unsafe { read_f3(s) }, unsafe { read_f3(e) });
    unsafe { slice::from_raw_parts_mut(out, 3).copy_from_slice(&pos) };
    exp
}

/// Resolves child `TMSkillFire` spec for `TMSkillExplosion2` (`0..=2` `valid` guard, `Bug #2b` fix).
///
/// # Safety
/// `out` must reference a writable `Explosion2FireSpec`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_resolve_explosion2_fire_spec(
    nt: i32,
    col: u32,
    out: *mut Explosion2FireSpec,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    unsafe { *out = resolve_explosion2_fire_spec(nt, col) };
    1
}

/// Resolves `TMSkillFire` constructor `(life_time, shade_size)` and returns `spawn_shade`.
///
/// # Safety
/// `out_lf` and `out_sh` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_resolve_skill_fire_init(nt: i32, out_lf: *mut u32, out_sh: *mut i32) -> u8 {
    if out_lf.is_null() || out_sh.is_null() {
        return 0;
    }
    let (lt, sz, sp) = resolve_skill_fire_init(nt);
    unsafe {
        *out_lf = lt;
        *out_sh = sz;
    }
    sp
}

/// Resolves `TMSkillSpeedUp` ring/flare scales and returns sound index (`154` or `166`).
///
/// # Safety
/// `out_r` and `out_f` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_resolve_speed_up(nt: i32, out_r: *mut f32, out_f: *mut f32) -> i32 {
    if out_r.is_null() || out_f.is_null() {
        return 166;
    }
    let (rs, fs, snd) = resolve_speed_up_config(nt);
    unsafe {
        *out_r = rs;
        *out_f = fs;
    }
    snd
}

/// Resolves FPS-adaptive `(particle_count, billboard_count)` for `TMSkillCure`.
///
/// # Safety
/// `out_p` and `out_b` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx13_resolve_cure_counts(fps: f32, out_p: *mut i32, out_b: *mut i32) -> i32 {
    if out_p.is_null() || out_b.is_null() {
        return 0;
    }
    let (p, b) = resolve_cure_counts(fps);
    unsafe {
        *out_p = p;
        *out_b = b;
    }
    1
}
