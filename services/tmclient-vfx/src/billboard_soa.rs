//! Deterministic single and Struct-of-Arrays (SoA) batch steppers for camera-facing
//! billboards (`TMEffectBillBoard.cpp`).
//!
//! Delegates parametric curves and saturating `0..=255` ARGB packing to
//! [`crate::billboard_trajectory`] while exposing both the per-instance `FrameMove` ABI
//! stepper ([`step_billboard_single`]) and contiguous SIMD-friendly [`BillboardBatchSoA`].

pub use crate::billboard_batch_soa::BillboardBatchSoA;
pub use crate::billboard_trajectory::{
    LEGACY_PI, clamp_u8_from_f32, eval_billboard_fade_diffuse, eval_billboard_trajectory, pack_argb, pack_argb_f32,
};

/// Input state for stepping a single `TMEffectBillBoard::FrameMove` tick.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BillboardStepInput {
    /// Current `TimerManager::GetServerTime()` in milliseconds.
    pub server_time: u32,
    /// Creation timestamp (`m_dwCreateTime`, `0` initializes to `server_time`).
    pub create_time: u32,
    /// Total lifetime in milliseconds (`0` means infinite lifetime).
    pub life_time: u32,
    /// Deterministic instance phase (`reinterpret_cast<uintptr_t>(this) % 100`) for `m_nFade == 2`.
    pub phase_mod_100: u32,
    /// Current progress `m_fProgress` (`[0.0, 1.0]`).
    pub prev_progress: f32,
    /// Pulse baseline alpha (`m_fBaseAlpha`, default `0.7`).
    pub base_alpha: f32,
    /// Texture animation cycle count (`m_nCycleCount`).
    pub cycle_count: i32,
    /// Milliseconds per texture frame (`m_nCycleTime`).
    pub cycle_time: i32,
    /// Fade curve selector (`0`: static, `1`: RGB+A sin, `2`: pulse, `3`: A sin, `4`: ramp).
    pub fade_mode: i32,
    /// Parametric trajectory selector (`0`: none, `1..=17`: trajectory curves).
    pub particle_type: i32,
    /// Billboard animation mode (`0`: standard camera/axis, `1`: small pulse, `2|3`: large pulse).
    pub animation_type: i32,
    /// `1` when billboard faces camera (`m_bLookCam == 1`).
    pub look_cam: i32,
    /// `1` when Y translation adds `effective_scale.y * 0.5` (`m_bStickGround == 1`).
    pub stick_ground: i32,
    /// `1` when an owner `TMObject` target is attached.
    pub has_owner: i32,
    /// Base color channels `[A, R, G, B]` (`0..=255`).
    pub rgba: [u32; 4],
    /// Current packed vertex diffuse color (`m_vertex[0].diffuse`).
    pub current_diffuse: u32,
    /// Current world position `[x, y, z]`.
    pub pos: [f32; 3],
    /// Initial spawn position `[x, y, z]` (`m_vecStartPos`).
    pub start_pos: [f32; 3],
    /// Travel direction `[x, y, z]` (`m_vecDir`).
    pub dir: [f32; 3],
    /// Homing owner target world position `[x, y, z]` for `particle_type == 9`.
    pub owner_target_pos: [f32; 3],
    /// Base billboard scale `[x, y, z]` (`m_vecScale`).
    pub scale: [f32; 3],
    /// Linear scale growth velocity `[vx, vy, vz]` per millisecond.
    pub scale_vel: [f32; 3],
    /// Horizontal oscillation amplitude (`m_fParticleH`).
    pub particle_h: f32,
    /// Vertical velocity / oscillation amplitude (`m_fParticleV`).
    pub particle_v: f32,
    /// Angular frequency multiplier (`m_fCircleSpeed`).
    pub circle_speed: f32,
    /// Current rotation axis angle (`m_fRotAxisAngle`).
    pub rot_axis_angle: f32,
}

/// Deterministic output from [`step_billboard_single`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BillboardStepOutput {
    /// `1` when `life_time > 0 && timespent >= life_time` (caller deletes object).
    pub expired: u8,
    /// Explicit C ABI alignment padding.
    pub pad: [u8; 3],
    /// Resolved `create_time` (initialized to `server_time` if `0`).
    pub create_time: u32,
    /// Active sprite frame offset (`m_nCycleIndex`).
    pub cycle_index: i32,
    /// Clamped normalized lifetime progress (`[0.01, 1.0]` or `[0.0, 1.0]`).
    pub progress: f32,
    /// Packed saturating `0xAARRGGBB` color written to all 4 quad vertices.
    pub diffuse: u32,
    /// Updated `[A, R, G, B]` channels (`m_nAnimationType` `1..=3` updates base channels).
    pub rgba: [u32; 4],
    /// Updated world position `[x, y, z]`.
    pub pos: [f32; 3],
    /// Effective scale `[x, y, z]` for `D3DXMatrixScaling`.
    pub effective_scale: [f32; 3],
    /// Effective world Y translation (includes `+ effective_scale.y * 0.5` when `stick_ground == 1`).
    pub translated_y: f32,
    /// Updated axis rotation angle (`m_fRotAxisAngle`).
    pub rot_axis_angle: f32,
    /// Next `m_nAnimationType` (`2 -> 1` transition at `fTime >= 0.99`).
    pub animation_type: i32,
}

/// Steps a single `TMEffectBillBoard` instance for `FrameMove`.
///
/// # Examples
///
/// ```
/// use tmclient_vfx::billboard_soa::{BillboardStepInput, step_billboard_single};
///
/// let inp = BillboardStepInput {
///     server_time: 1500,
///     create_time: 1000,
///     life_time: 1000,
///     fade_mode: 1,
///     particle_type: 1,
///     particle_v: 2.0,
///     rgba: [255, 255, 128, 64],
///     ..BillboardStepInput::default()
/// };
/// let out = step_billboard_single(&inp);
/// assert_eq!(out.expired, 0);
/// assert!((out.progress - 0.5).abs() < 1e-6);
/// assert!((out.pos[1] - 1.0).abs() < 1e-6);
/// ```
pub fn step_billboard_single(inp: &BillboardStepInput) -> BillboardStepOutput {
    let create_time = if inp.create_time == 0 {
        inp.server_time
    } else {
        inp.create_time
    };
    let timespent = if inp.server_time < create_time {
        inp.life_time as i32
    } else {
        inp.server_time.wrapping_sub(create_time) as i32
    };
    if inp.life_time != 0 && (inp.life_time as i32) <= timespent {
        return BillboardStepOutput {
            expired: 1,
            create_time,
            ..BillboardStepOutput::default()
        };
    }
    let cycle_index = if inp.cycle_time > 0 {
        let span = inp.cycle_time.saturating_mul(inp.cycle_count.max(0)).max(1);
        timespent.rem_euclid(span) / inp.cycle_time
    } else {
        0
    };
    let mut progress = if inp.life_time != 0 {
        (timespent as f32) / (inp.life_time as f32)
    } else {
        inp.prev_progress
    };
    if progress < 0.0 {
        progress = 0.01;
    } else if progress > 1.0 {
        progress = 1.0;
    }

    let mut rgba = [
        inp.rgba[0].min(255),
        inp.rgba[1].min(255),
        inp.rgba[2].min(255),
        inp.rgba[3].min(255),
    ];
    let mut diffuse = eval_billboard_fade_diffuse(
        inp.fade_mode,
        progress,
        inp.base_alpha,
        inp.server_time,
        inp.phase_mod_100,
        rgba,
        inp.current_diffuse,
    );
    let (pos, rot_axis_angle) = eval_billboard_trajectory(
        inp.particle_type,
        progress,
        inp.server_time,
        timespent,
        inp.has_owner,
        inp.pos,
        inp.start_pos,
        inp.dir,
        inp.owner_target_pos,
        inp.particle_h,
        inp.particle_v,
        inp.circle_speed,
        inp.rot_axis_angle,
    );

    let dt_f = inp.server_time.wrapping_sub(create_time) as f32;
    let mut effective_scale = if inp.life_time != 0 {
        [
            dt_f * inp.scale_vel[0] + inp.scale[0],
            dt_f * inp.scale_vel[1] + inp.scale[1],
            dt_f * inp.scale_vel[2] + inp.scale[2],
        ]
    } else {
        inp.scale
    };
    let mut animation_type = inp.animation_type;
    if inp.look_cam == 1 {
        if animation_type == 1 {
            let f_sin = (((inp.server_time % 2000) as f32 / 2000.0) * LEGACY_PI).sin();
            effective_scale[0] += f_sin * 0.2;
            effective_scale[1] += f_sin * 0.2;
            let one = u32::from(clamp_u8_from_f32(255.0 - 155.0 * f_sin));
            rgba = [one, one, one, one];
            diffuse = pack_argb(one as u8, one as u8, one as u8, one as u8);
        } else if animation_type == 2 || animation_type == 3 {
            let f_time = (inp.server_time % 4000) as f32 / 4000.0;
            let f_sin = (f_time * LEGACY_PI).sin();
            effective_scale[0] += f_sin * 3.0;
            effective_scale[1] += f_sin * 3.0;
            let one = u32::from(clamp_u8_from_f32(255.0 - 255.0 * f_sin));
            rgba = [one, one, one, one];
            diffuse = pack_argb(one as u8, one as u8, one as u8, one as u8);
            if f_time >= 0.99 && animation_type == 2 {
                animation_type = 1;
            }
        }
    }
    let translated_y = if inp.stick_ground == 1 {
        pos[1] + effective_scale[1] * 0.5
    } else {
        pos[1]
    };

    BillboardStepOutput {
        expired: 0,
        pad: [0; 3],
        create_time,
        cycle_index,
        progress,
        diffuse,
        rgba,
        pos,
        effective_scale,
        translated_y,
        rot_axis_angle,
        animation_type,
    }
}
