//! Pure Struct-of-Arrays (SoA) weapon bone history ring, Catmull-Rom & quaternion-Slerp
//! spline interpolation, refine/element/sanc color tinting, and `24`-byte `FVF-322`
//! (`RDLVERTEX`) triangle-strip builder for `TMEffectSWSwing`.
//!
//! ## Latent C++ Bugs Eliminated
//! - **Stack buffer over-read on `m_cMixEffect == 144`** (`TMEffectSWSwing.cpp:762`):
//!   `dwColMix[(m_cMixEffect >> 4) - 5]` indexed element `4` of `dwColMix[4]`; clamped to `0..=3`.
//! - **Post-pack dead RGB clamp** (`TMEffectSWSwing.cpp:774-783`): channel clamping to `0..=255`
//!   is applied *before* bit-packing `0x00RR_GGBB`.
//! - **Unclamped bone ring indexing**: all history ring and frame window reads clamp to `0..48`.

pub use crate::d3d_math::{FVF_322_RDLVERTEX, Fvf322Vertex};
use crate::d3d_math::{SlerpArc, mat4_from_quat, quat_from_mat4, row4_mul_mat4};
pub use crate::sw_swing_trail::SwSwingTrailSoA;

/// Number of vertices in a sword-swing triangle strip (`16` base/tip pairs = `30` triangles).
pub const SW_SWING_VERTEX_COUNT: usize = 32;
/// Number of `(base, tip)` cross-section pairs in [`SW_SWING_VERTEX_COUNT`].
pub const SW_SWING_PAIR_COUNT: usize = 16;
/// Fixed capacity of the weapon bone rotation/position history ring (`m_matRot[48]`).
pub const SW_SWING_HISTORY_LEN: usize = 48;

/// Input snapshot for one `TMEffectSWSwing::FrameMove` ribbon step.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwSwingStepInput {
    /// Current `TimerManager::GetServerTime()` in milliseconds.
    pub server_time: u32,
    /// Swing start timestamp (`m_dwStartTime`) in milliseconds.
    pub start_time: u32,
    /// Parent skin animation FPS (`m_pParentSkin->m_dwFPS`; `0` defaults to `30`).
    pub parent_fps: u32,
    /// Total animation ticks (`m_nNumTicks`).
    pub num_ticks: i32,
    /// Equipped weapon type (`m_nWeaponType`) matched against `sSwingScale`.
    pub weapon_type: i32,
    /// Base weapon blade effect length (`m_fEffectLength`).
    pub effect_length: f32,
    /// Red tint channel (`0..=255`, default `255`).
    pub tint_r: u32,
    /// Green tint channel (`0..=255`, default `255`).
    pub tint_g: u32,
    /// Blue tint channel (`0..=255`, default `255`).
    pub tint_b: u32,
    /// Current world weapon matrix (`m_matEffect`, row-major `4x4`).
    pub mat_effect: [f32; 16],
    /// Local weapon offset matrix (`m_matEffectMat`, row-major `4x4`).
    pub mat_effect_mat: [f32; 16],
    /// Current combined parent bone matrix (`m_matEffectCombine`, row-major `4x4`).
    pub mat_effect_combine: [f32; 16],
}

/// Deterministic result of [`step_sw_swing_ribbon`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SwSwingStepOutput {
    /// `1` when elapsed time `> 1500` ms and the swing cycle has ended.
    pub expired: u8,
    /// `1` when the triangle strip should be rendered (`m_bDraw = 1`).
    pub draw: u8,
    /// `1` when `m_matCombine[combine_index]` should be updated to `mat_effect_combine`.
    pub write_combine: u8,
    /// `1` when `nIndex > nMaxFrame + 1` and all `48` history matrices reset to identity.
    pub reset_history: u8,
    /// Clamped slot (`0..47`) in `m_matCombine` to update when `write_combine == 1`.
    pub combine_index: u32,
    /// `1` when `out_vertices[0..32]` were regenerated this tick.
    pub vertices_updated: u8,
    /// Explicit C ABI alignment padding.
    pub pad: [u8; 3],
}

const _: () = assert!(core::mem::size_of::<SwSwingStepOutput>() == 12);

/// Resolves weapon trail length multiplier from `sSwingScale[22]` (`TMEffectSWSwing.h:15-39`).
///
/// # Examples
///
/// ```
/// use tmclient_vfx::sw_swing_soa::resolve_swing_weapon_scale;
///
/// assert!((resolve_swing_weapon_scale(33) - 1.3).abs() < 1e-6);
/// assert!((resolve_swing_weapon_scale(1) - 1.0).abs() < 1e-6);
/// assert_eq!(resolve_swing_weapon_scale(999), 0.0);
/// ```
#[inline]
pub const fn resolve_swing_weapon_scale(weapon_type: i32) -> f32 {
    match weapon_type {
        33 => 1.3,
        1..=3 | 11..=13 | 21..=23 | 31 | 32 | 41 | 51 | 61..=63 | 101..=105 => 1.0,
        _ => 0.0,
    }
}

/// Initializes the `32`-vertex `FVF-322` ribbon strip with constructor UVs and grayscale ramp.
pub fn init_sw_swing_strip_vertices(out_vertices: &mut [Fvf322Vertex; SW_SWING_VERTEX_COUNT]) {
    for (pair_idx, pair) in out_vertices.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let t = (pair_idx as f32) / 30.0;
        let u = 1.0 - t;
        let lum = (t * 255.0).clamp(0.0, 255.0) as u32;
        let diffuse = lum | (lum << 8) | (lum << 16);
        pair[0].tu = u;
        pair[0].tv = 1.0;
        pair[0].diffuse = diffuse;
        pair[1].tu = u;
        pair[1].tv = 0.0;
        pair[1].diffuse = diffuse;
    }
}

/// Resolves refine/element/sanc spark color for `m_cMixEffect` in `80..=144`, safely clamping
/// the palette index to `0..=3` so `mix_effect == 144` never over-reads `dwColMix[4]`.
///
/// # Examples
///
/// ```
/// use tmclient_vfx::sw_swing_soa::resolve_sw_mix_color;
///
/// assert_eq!(resolve_sw_mix_color(79), None);
/// assert_eq!(resolve_sw_mix_color(144), Some(0));
/// assert!(resolve_sw_mix_color(95).unwrap() > 0);
/// ```
#[inline]
pub const fn resolve_sw_mix_color(mix_effect: u8) -> Option<u32> {
    const COL_MIX: [u32; 4] = [0x0030_30FF, 0x0000_B6B6, 0x00B6_00B6, 0x00FF_1010];
    if !matches!(mix_effect, 80..=144) {
        return None;
    }
    let raw_bucket = ((mix_effect >> 4) as usize).saturating_sub(5);
    let bucket = if raw_bucket > 3 { 3 } else { raw_bucket };
    let base = COL_MIX[bucket];
    let rate = (mix_effect % 16) as u32;
    let r_raw = ((base >> 16) & 0xFF) * rate / 0x11;
    let g_raw = ((base >> 8) & 0xFF) * rate / 0x11;
    let b_raw = (base & 0xFF) * rate / 0x11;
    let r = if r_raw > 0xFF { 0xFF } else { r_raw };
    let g = if g_raw > 0xFF { 0xFF } else { g_raw };
    let b = if b_raw > 0xFF { 0xFF } else { b_raw };
    Some(b | (g << 8) | (r << 16))
}

/// Computes the `SForce` blade-glow decay factor `1.0 - elapsed / duration` clamped to `>= 0.0`.
#[inline]
pub fn compute_sforce_fade_term(sforce: i8, server_time: u32, start_time: u32) -> f32 {
    let denom = if sforce == 2 { 5000.0 } else { 3000.0 };
    let ratio = (server_time.wrapping_sub(start_time) as f32) / denom;
    (1.0 - ratio).max(0.0)
}

/// Tints a ribbon grayscale luminance value (`0..=255`) by weapon `(r, g, b)` channels.
#[inline]
pub fn tint_ribbon_lum(lum_f32: f32, r: u32, g: u32, b: u32) -> u32 {
    let lum = lum_f32.clamp(0.0, 255.0) as u32;
    let cr = ((lum * r.min(255)) / 255) & 0xFF;
    let cg = ((lum * g.min(255)) / 255) & 0xFF;
    let cb = ((lum * b.min(255)) / 255) & 0xFF;
    cb | (cg << 8) | (cr << 16)
}

/// Steps one `TMEffectSWSwing::FrameMove` tick, interpolating 5 adjacent weapon bone rotations
/// via quaternion Slerp into `out_vertices` (`32` `FVF-322` triangle-strip vertices).
pub fn step_sw_swing_ribbon(
    input: &SwSwingStepInput,
    mat_rot_history: &[[f32; 16]; SW_SWING_HISTORY_LEN],
    out_vertices: &mut [Fvf322Vertex; SW_SWING_VERTEX_COUNT],
) -> SwSwingStepOutput {
    let raw_term = input.server_time.wrapping_sub(input.start_time);
    if raw_term > 1500 {
        return SwSwingStepOutput {
            expired: 1,
            ..SwSwingStepOutput::default()
        };
    }
    let fps = if input.parent_fps != 0 { input.parent_fps } else { 30 };
    let scaled_term = ((raw_term as f32) * (30.0 / (fps as f32))) as u32;
    let n_index = (scaled_term / 100) as i32;
    let idx = (n_index.max(0) as usize).min(SW_SWING_HISTORY_LEN - 1);
    let q: [[f32; 4]; 5] = core::array::from_fn(|k| {
        let hist_idx = (idx + k).saturating_sub(3).min(SW_SWING_HISTORY_LEN - 1);
        quat_from_mat4(&mat_rot_history[hist_idx])
    });
    let arcs: [SlerpArc; 4] = core::array::from_fn(|seg| SlerpArc::new(q[seg], q[seg + 1]));
    step_sw_swing_with_window_arcs(input, &arcs, out_vertices)
}

/// Steps one `TMEffectSWSwing::FrameMove` tick using 4 precomputed adjacent [`SlerpArc`] segments.
#[inline]
pub fn step_sw_swing_with_window_arcs(
    input: &SwSwingStepInput,
    arcs: &[SlerpArc; 4],
    out_vertices: &mut [Fvf322Vertex; SW_SWING_VERTEX_COUNT],
) -> SwSwingStepOutput {
    let raw_term = input.server_time.wrapping_sub(input.start_time);
    if raw_term > 1500 {
        return SwSwingStepOutput {
            expired: 1,
            ..SwSwingStepOutput::default()
        };
    }
    let fps = if input.parent_fps != 0 { input.parent_fps } else { 30 };
    let scaled_term = ((raw_term as f32) * (30.0 / (fps as f32))) as u32;
    let n_index = (scaled_term / 100) as i32;
    let n_max_frame = input.num_ticks - 6;
    let mut out = SwSwingStepOutput::default();

    if (0..47).contains(&n_index) {
        let idx = (n_index as usize).min(SW_SWING_HISTORY_LEN - 1);
        out.write_combine = 1;
        out.combine_index = idx as u32;
        if n_index > 3 && n_index < 24 {
            out.draw = 1;
            out.vertices_updated = 1;
            let dw_t: [u32; 5] = core::array::from_fn(|k| 100 * ((idx + k - 3) as u32));
            let mut dw_start = scaled_term.saturating_sub(250);
            let tip_z = input.effect_length * resolve_swing_weapon_scale(input.weapon_type);

            for (pair_idx, pair) in out_vertices.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let seg = usize::from(dw_start >= dw_t[1])
                    + usize::from(dw_start >= dw_t[2])
                    + usize::from(dw_start >= dw_t[3]);
                let denom = dw_t[seg + 1].saturating_sub(dw_t[seg]);
                let s_t = if denom == 0 {
                    0.0
                } else {
                    (dw_start.saturating_sub(dw_t[seg]).min(denom) as f32) / (denom as f32)
                };
                let m_rot = mat4_from_quat(arcs[seg].eval(s_t));
                let em = &input.mat_effect_mat;
                let row2 = row4_mul_mat4(
                    row4_mul_mat4([em[8], em[9], em[10], em[11]], &m_rot),
                    &input.mat_effect_combine,
                );
                let row3_w = row4_mul_mat4(
                    row4_mul_mat4([em[12], em[13], em[14], em[15]], &m_rot),
                    &input.mat_effect_combine,
                )[3];
                let t_pos = [input.mat_effect[12], input.mat_effect[13], input.mat_effect[14]];
                let p_base = if row3_w.abs() > 1e-12 {
                    [t_pos[0] / row3_w, t_pos[1] / row3_w, t_pos[2] / row3_w]
                } else {
                    [0.0, 0.0, 0.0]
                };
                let tip_w = tip_z * row2[3] + row3_w;
                let p_tip = if tip_w.abs() > 1e-12 {
                    [
                        (tip_z * row2[0] + t_pos[0]) / tip_w,
                        (tip_z * row2[1] + t_pos[1]) / tip_w,
                        (tip_z * row2[2] + t_pos[2]) / tip_w,
                    ]
                } else {
                    [0.0, 0.0, 0.0]
                };
                let uv_t = (((pair_idx * 2) as f32) / 30.0).clamp(0.0, 1.0);
                let diffuse = tint_ribbon_lum(uv_t * 180.0, input.tint_r, input.tint_g, input.tint_b);
                pair[0] = Fvf322Vertex {
                    x: p_base[0],
                    y: p_base[1],
                    z: p_base[2],
                    diffuse,
                    tu: 1.0 - uv_t,
                    tv: 1.0,
                };
                pair[1] = Fvf322Vertex {
                    x: p_tip[0],
                    y: p_tip[1],
                    z: p_tip[2],
                    diffuse,
                    tu: 1.0 - uv_t,
                    tv: 0.20,
                };
                dw_start = dw_start.saturating_add(8);
            }
        }
    }
    if n_index < 5 || n_index > n_max_frame {
        out.draw = 0;
    }
    if n_index > n_max_frame + 1 {
        out.reset_history = 1;
    }
    out
}
