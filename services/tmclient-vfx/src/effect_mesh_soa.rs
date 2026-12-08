//! Pure Safe Rust transform, scale, UV-scroll, charge-alpha, and Struct-of-Arrays (SoA)
//! batch kernels for `TMEffect`, `TMEffectMesh`, `TMEffectMeshRotate`, `TMEffectSkinMesh`,
//! `TMEffectCharge`, `TMEffectStart`, and `TMEffectLevelUp` (**Wave 13**).
//!
//! Re-exports [`crate::effect_charge_start`], [`crate::effect_skin_soa`], and
//! [`crate::effect_mesh_batch_soa`] behind a cohesive public module surface while keeping
//! every source file well below 350 physical lines.

use crate::billboard_soa::{LEGACY_PI, pack_argb_f32};

pub use crate::effect_charge_start::{
    ChargeStepInput, ChargeStepOutput, StartStepInput, StartStepOutput, step_effect_charge, step_effect_start,
    step_effect_start_struct,
};
pub use crate::effect_mesh_batch_soa::EffectMeshBatchSoA;
pub use crate::effect_skin_soa::{
    SkinMeshStepInput, SkinMeshStepOutput, calc_distance_lifetime, resolve_skin_mesh2_mantua,
    resolve_skin_poison_color, step_effect_skin_mesh,
};

/// C ABI input for `TMEffect::IsVisible` (`44` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectFrustumInput {
    pub scene_is_field: i32,
    pub show: i32,
    pub cam_method: i32,
    pub pos_xz: [f32; 2],
    pub cam_cx_cy: [f32; 2],
    pub cam_rect: [f32; 4],
}

/// C ABI input for `TMEffectMesh::Render` (`52` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectMeshRenderInput {
    pub n_type: i32,
    pub server_time: u32,
    pub progress: f32,
    pub scale_h: f32,
    pub scale_v: f32,
    pub base_angle: f32,
    pub rgba: [u32; 4],
    pub base_color: u32,
    pub c_shine: i8,
    pub c_uscroll: i8,
    pub pad: [u8; 2],
}

const _: () = assert!(core::mem::size_of::<EffectFrustumInput>() == 44);
const _: () = assert!(core::mem::size_of::<EffectMeshRenderInput>() == 48);

/// Evaluates `TMEffect::IsVisible()` visibility flag (`1` visible, `0` hidden).
///
/// # Examples
///
/// ```
/// use tmclient_vfx::effect_mesh_soa::eval_effect_frustum_visible;
///
/// assert_eq!(eval_effect_frustum_visible(1, 0, 1, [0.0, 0.0], [0.0, 0.0], [0.0; 4]), 0);
/// assert_eq!(eval_effect_frustum_visible(1, 1, 1, [5.0, 5.0], [0.0, 0.0], [0.0; 4]), 1);
/// ```
#[inline]
pub fn eval_effect_frustum_visible(
    scene_is_field: i32,
    show: i32,
    cam_method: i32,
    pos_xz: [f32; 2],
    cam_cx_cy: [f32; 2],
    cam_rect: [f32; 4],
) -> i32 {
    if scene_is_field == 0 {
        return 1;
    }
    if show == 0 {
        return 0;
    }
    if cam_method != 0 && ((cam_cx_cy[0] - pos_xz[0]).abs() + (cam_cx_cy[1] - pos_xz[1]).abs()) < 18.0 {
        return 1;
    }
    if cam_method == 0
        && pos_xz[0] > cam_rect[0]
        && pos_xz[0] < cam_rect[1]
        && pos_xz[1] > cam_rect[2]
        && pos_xz[1] < cam_rect[3]
    {
        return 1;
    }
    1
}

/// Returns `1` when `life_time > 0` and `(server_time - start_time) / life_time > 1.0`.
#[inline]
pub fn is_lifetime_expired(server_time: u32, start_time: u32, life_time: u32) -> u8 {
    if life_time == 0 {
        return 0;
    }
    u8::from(((server_time.wrapping_sub(start_time) as f32) / (life_time as f32)) > 1.0)
}

/// Steps `TMEffectMesh::FrameMove`, returning `(progress, expired)` with safe `cycle_time.max(1)`.
#[inline]
pub fn step_effect_mesh(server_time: u32, create_time: u32, cycle_time: u32, life_time: u32) -> (f32, u8) {
    let dt = server_time.wrapping_sub(create_time);
    let cyc = cycle_time.max(1);
    let progress = ((dt % cyc) as f32) / (cyc as f32);
    let expired = u8::from(life_time != 0 && dt > life_time);
    (progress, expired)
}

/// Per-frame vertex color, UV scroll delta, scale, and angle parameters for `TMEffectMesh::Render` (`28` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectMeshRenderParams {
    pub diffuse: u32,
    pub delta_tu: f32,
    pub delta_tv: f32,
    pub mesh_scale_h: f32,
    pub mesh_scale_v: f32,
    pub render_angle: f32,
    pub override_texture: u8,
    pub pad: [u8; 3],
}

const _: () = assert!(core::mem::size_of::<EffectMeshRenderParams>() == 28);

/// Computes `TMEffectMesh::Render` vertex color, UV scroll deltas, and type-dependent scales.
#[allow(clippy::too_many_arguments)]
pub fn eval_effect_mesh_render(
    n_type: i32,
    c_shine: i8,
    c_uscroll: i8,
    progress: f32,
    server_time: u32,
    scale_h: f32,
    scale_v: f32,
    base_angle: f32,
    rgba: [u32; 4],
    base_color: u32,
) -> EffectMeshRenderParams {
    let mut diffuse = base_color;
    if c_shine == 1 {
        let w = (progress * LEGACY_PI * 2.0).sin() * 0.2 + 0.8;
        diffuse = pack_argb_f32(
            rgba[0] as f32 * w,
            rgba[1] as f32 * w,
            rgba[2] as f32 * w,
            rgba[3] as f32 * w,
        );
    }
    if n_type == 4 {
        let w = (progress * LEGACY_PI).sin();
        diffuse = pack_argb_f32(
            rgba[0] as f32 * w,
            rgba[1] as f32 * w,
            rgba[2] as f32 * w,
            rgba[3] as f32 * w,
        );
    }
    let delta_tu = if c_uscroll == 1 { progress * 0.001 } else { 0.0 };
    let delta_tv = if c_uscroll == 2 {
        ((server_time % 100) as f32 / 100.0) * 0.1
    } else {
        0.0
    };
    let (mut mesh_scale_h, mut mesh_scale_v, mut render_angle, mut override_texture) =
        (scale_h, scale_v, base_angle, 0_u8);
    match n_type {
        1 | 5 => override_texture = 1,
        2 => {
            mesh_scale_v = scale_h * progress * 3.0;
            render_angle = progress * LEGACY_PI;
        }
        3 => render_angle = progress * LEGACY_PI,
        4 => {
            override_texture = 1;
            let mult = if progress >= 0.2 {
                (((progress - 0.2) * LEGACY_PI) * 0.5).sin() + 1.5
            } else {
                progress * 5.0 + 0.5
            };
            mesh_scale_h = mult * scale_h;
            mesh_scale_v = mult * scale_v;
        }
        _ => {}
    }
    EffectMeshRenderParams {
        diffuse,
        delta_tu,
        delta_tv,
        mesh_scale_h,
        mesh_scale_v,
        render_angle,
        override_texture,
        pad: [0; 3],
    }
}

/// C ABI input for `TMEffectMeshRotate::FrameMove` & bright-diffuse calculation (`84` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MeshRotateStepInput {
    pub server_time: u32,
    pub start_time: u32,
    pub rotate_time: u32,
    pub life_time: u32,
    pub n_type: i32,
    pub center: i32,
    pub pulse_scale: i32,
    pub has_owner: i32,
    pub cur_scale: f32,
    pub cur_angle2: f32,
    pub start_pos: [f32; 3],
    pub owner_xhy_ang: [f32; 4],
    pub rgba: [u32; 4],
}

/// C ABI output from [`step_mesh_rotate`] (`44` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MeshRotateStepOutput {
    pub pos: [f32; 3],
    pub billboard_pos: [f32; 3],
    pub angle: f32,
    pub angle2: f32,
    pub scale: f32,
    pub bright_diffuse: u32,
    pub expired: u8,
    pub pad: [u8; 3],
}

const _: () = assert!(core::mem::size_of::<MeshRotateStepInput>() == 84);
const _: () = assert!(core::mem::size_of::<MeshRotateStepOutput>() == 44);

/// Evaluates `TMEffectMeshRotate::FrameMove` orbit position, scale pulse, and bright vertex color.
pub fn step_mesh_rotate(inp: &MeshRotateStepInput) -> MeshRotateStepOutput {
    let rot = inp.rotate_time.max(1);
    let mut progress = ((inp.start_time.wrapping_sub(inp.server_time) % rot) as f32) / (rot as f32);
    let orb = progress * LEGACY_PI * 2.0;
    let (angle, angle2) = if inp.n_type == 1 && inp.has_owner != 0 {
        (inp.owner_xhy_ang[3], 0.0)
    } else {
        (orb * 2.0, inp.cur_angle2)
    };
    if inp.n_type == 2 {
        progress = (inp.server_time.wrapping_sub(inp.start_time) as f32) / (inp.life_time.max(1) as f32);
    }
    let pos = if inp.has_owner != 0 {
        if inp.center != 0 {
            [inp.owner_xhy_ang[0], inp.owner_xhy_ang[1], inp.owner_xhy_ang[2]]
        } else {
            [
                orb.cos() + inp.owner_xhy_ang[0],
                inp.owner_xhy_ang[1] + 1.0,
                orb.sin() + inp.owner_xhy_ang[2],
            ]
        }
    } else if inp.center != 0 {
        inp.start_pos
    } else {
        [
            orb.cos() + inp.start_pos[0],
            inp.start_pos[1],
            orb.sin() + inp.start_pos[2],
        ]
    };
    let mut billboard_pos = pos;
    if inp.n_type != 1 {
        billboard_pos[1] += 0.2;
    }
    let scale = if inp.pulse_scale == 1 {
        orb.sin() * 0.1 + 0.7
    } else {
        inp.cur_scale
    };
    let w = if inp.n_type == 1 {
        1.0
    } else {
        (scale * LEGACY_PI).sin()
    };
    let bright_diffuse = pack_argb_f32(
        inp.rgba[0] as f32 * w,
        inp.rgba[1] as f32 * w,
        inp.rgba[2] as f32 * w,
        inp.rgba[3] as f32 * w,
    );
    let expired = u8::from((inp.n_type == 2 || inp.n_type == 3) && progress > 1.0);
    MeshRotateStepOutput {
        pos,
        billboard_pos,
        angle,
        angle2,
        scale,
        bright_diffuse,
        expired,
        pad: [0; 3],
    }
}

/// C ABI palette & texture resolution for `TMEffectLevelUp::TMEffectLevelUp` (`24` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LevelUpConfig {
    pub primary_color: u32,
    pub shade_color: u32,
    pub burst_color: u32,
    pub pillar_tex: i32,
    pub ring_tex: i32,
    pub spawn_burst: u8,
    pub pad: [u8; 3],
}

const _: () = assert!(core::mem::size_of::<LevelUpConfig>() == 24);

/// Resolves `TMEffectLevelUp` colors and textures using `rem_euclid(3)` (safe for negative `n_type`).
///
/// # Examples
///
/// ```
/// use tmclient_vfx::effect_mesh_soa::resolve_levelup_config;
///
/// let cfg = resolve_levelup_config(-1);
/// assert_eq!(cfg.primary_color, 0xFF66_5566);
/// assert_eq!(cfg.spawn_burst, 1);
/// ```
pub const fn resolve_levelup_config(n_type: i32) -> LevelUpConfig {
    const COLORS: [[u32; 2]; 3] = [
        [0xFF55_8833, 0xFF33_5511],
        [0xFF66_6600, 0xFF33_3300],
        [0xFF66_5566, 0xFF33_2833],
    ];
    const PILLAR_TEX: [i32; 3] = [54, 122, 122];
    const RING_TEX: [i32; 3] = [55, 56, 56];
    let idx = n_type.rem_euclid(3) as usize;
    LevelUpConfig {
        primary_color: COLORS[idx][0],
        shade_color: COLORS[idx][1],
        burst_color: if idx == 1 { 0xFFFF_FF00 } else { 0xFFFF_EEFF },
        pillar_tex: PILLAR_TEX[idx],
        ring_tex: RING_TEX[idx],
        spawn_burst: if idx == 1 || idx == 2 { 1 } else { 0 },
        pad: [0; 3],
    }
}
