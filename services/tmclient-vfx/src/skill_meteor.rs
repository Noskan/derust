//! Deterministic multi-meteor staggered spawn schedules, fall vectors, parabolic/spiral
//! offsets, impact trigger timestamps, and trail cadence for `TMSkillMeteorStorm`.
//!
//! ## Latent C++ Bugs Eliminated
//! - **Uninitialized `m_fDestLength`** (`TMSkillMeteorStorm.cpp:19, 576`): initialized to `0.0`
//!   so `m_nLevel == 2` cannon fast-forward (`+ 0.80`) never reads heap garbage.
//! - **Zero `m_dwLifeTime` division guard**: `life_time.max(1)` prevents `NaN` progress.

use core::f32::consts::{FRAC_PI_2, PI};

/// Resolved constructor configuration for `TMSkillMeteorStorm::TMSkillMeteorStorm`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MeteorStormConfig {
    /// Resolved spawn start position `[x, y, z]` (applies `(+3, +5, -3)` fallback when `(0,0,0)`).
    pub start_pos: [f32; 3],
    /// Euclidean travel distance `|target - start|`.
    pub length: f32,
    /// Clamped flight duration in milliseconds (`1..=5000`).
    pub life_time: u32,
    /// `1` when constructor sound `160` plays (`level` in `{0, 4, 6}`).
    pub play_spawn_sound_160: u8,
    /// `1` when `level == 6` center light/flare billboards and `TMShade` spawn.
    pub spawn_level6_flares: u8,
    /// Explicit C ABI alignment padding.
    pub pad: [u8; 2],
}

/// One meteor specification in a staggered multi-meteor volley (e.g., Skill 39 / Skill 110).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MeteorVolleyEntry {
    /// Resolved sky start position `[x, y, z]`.
    pub start_pos: [f32; 3],
    /// Resolved ground impact position `[x, y, z]`.
    pub target_pos: [f32; 3],
    /// Meteor visual level (`4` or `10`).
    pub level: i32,
    /// Staggered activation timestamp (`base_time + delay_ms`).
    pub spawn_time: u32,
    /// Exact impact trigger timestamp (`spawn_time + life_time`).
    pub impact_time: u32,
}

/// Input snapshot for one `TMSkillMeteorStorm::FrameMove` tick.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MeteorStormStepInput {
    /// Current `TimerManager::GetServerTime()` in milliseconds.
    pub server_time: u32,
    /// Staggered start timestamp (`m_dwStartTime`; may exceed `server_time` during delay).
    pub start_time: u32,
    /// Clamped lifetime (`m_dwLifeTime`, `>= 1` ms).
    pub life_time: u32,
    /// Previous trail emission timestamp (`dwOldTime_1`).
    pub prev_trail_time: u32,
    /// Meteor visual level (`m_nLevel`).
    pub level: i32,
    /// `1` when an owner `TMObject` target is attached.
    pub has_owner: i32,
    /// `1` when `level == 1` mid-flight sound `161` has already played (`m_bPlaySound`).
    pub played_sound_161: i32,
    /// Initial travel distance `m_fLength`.
    pub length: f32,
    /// Distance from local player (`m_fDestLength`, `0.0` by default).
    pub dest_length: f32,
    /// Initial sky position `[x, y, z]`.
    pub start_pos: [f32; 3],
    /// Current ground/homing target position `[x, y, z]`.
    pub target_pos: [f32; 3],
    /// Owner `[x_2d, y_2d]` ground coordinates (`TMObject::m_vecPosition.x/y`).
    pub owner_xy: [f32; 2],
    /// Owner terrain/model height (`TMObject::m_fHeight`).
    pub owner_height: f32,
}

/// Deterministic output from [`step_meteor_storm`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MeteorStormStepOutput {
    /// `1` when `server_time < start_time` (staggered meteor waiting to spawn).
    pub waiting_delay: u8,
    /// `1` when `level` is `9` or `10` (immediate impact deletion).
    pub immediate_delete: u8,
    /// `1` when `progress >= 1.0` (meteor reached impact timestamp).
    pub expired: u8,
    /// `1` when `level == 1` crosses `progress > 0.1` for the first time (play sound `161`).
    pub trigger_sound_161: u8,
    /// `1` when center lights/lightmap should sync to `linear_pos` (`level` in `{0, 4, 6}`).
    pub sync_center_lights: u8,
    /// Number of smoke/fire trail billboards to emit this tick (`1`, `2`, or `4`).
    pub trail_billboard_count: u8,
    /// Explicit C ABI alignment padding.
    pub pad: [u8; 2],
    /// Normalized fall progress (`[0.0, 1.0]`, or `+ 0.80` cannon fast-forward).
    pub progress: f32,
    /// Updated yaw/spin angle in radians (`m_fAngle`).
    pub angle: f32,
    /// Updated target position `[x, y, z]` (tracks owner if attached).
    pub target_pos: [f32; 3],
    /// Linearly interpolated position `[x, y, z]` (used for center lights before spiral wobble).
    pub linear_pos: [f32; 3],
    /// Final meteor mesh position `[x, y, z]` (includes parabolic arc or spiral wobble).
    pub pos: [f32; 3],
    /// Primary trail billboard `0xAARRGGBB` color for `level`.
    pub trail_color: u32,
}

/// Resolves `TMSkillMeteorStorm` constructor fall vector, length, and clamped lifetime.
///
/// # Examples
///
/// ```
/// use tmclient_vfx::skill_meteor::resolve_meteor_storm_config;
///
/// let cfg = resolve_meteor_storm_config([0.0, 0.0, 0.0], [10.0, 2.0, 20.0], 0);
/// assert_eq!(cfg.start_pos, [13.0, 7.0, 17.0]);
/// assert!(cfg.life_time >= 1 && cfg.life_time <= 5000);
/// assert_eq!(cfg.play_spawn_sound_160, 1);
/// ```
pub fn resolve_meteor_storm_config(raw_start: [f32; 3], target: [f32; 3], level: i32) -> MeteorStormConfig {
    let mut start_pos = if raw_start[0] == 0.0 && raw_start[1] == 0.0 && raw_start[2] == 0.0 {
        [target[0] + 3.0, target[1] + 5.0, target[2] - 3.0]
    } else {
        raw_start
    };
    if level == 9 {
        start_pos = target;
    }
    let dx = target[0] - start_pos[0];
    let dy = target[1] - start_pos[1];
    let dz = target[2] - start_pos[2];
    let length = (dx * dx + dy * dy + dz * dz).sqrt();
    let len_u32 = if length.is_finite() && length > 0.0 { length as u32 } else { 0 };
    let raw_life = match level {
        0 | 2 | 4..=6 => 100_u32.saturating_mul(len_u32),
        1 => 30_u32.saturating_mul(len_u32),
        3 => 50_u32.saturating_mul(len_u32),
        _ => 0,
    };
    MeteorStormConfig {
        start_pos,
        length,
        life_time: raw_life.clamp(1, 5000),
        play_spawn_sound_160: u8::from(matches!(level, 0 | 4 | 6)),
        spawn_level6_flares: u8::from(level == 6),
        pad: [0; 2],
    }
}

/// Builds the 5-meteor Skill 39 staggered volley schedule (`TMFieldScene_PacketAttack.cpp:2455-2494`).
pub fn compute_meteor_volley_schedule(
    base_target: [f32; 3],
    base_time: u32,
    bomb: bool,
) -> [MeteorVolleyEntry; 5] {
    let y_base = base_target[1] + if bomb { 2.0 } else { 1.0 };
    let (offset, step) = if bomb { (0.899_999_98_f32, 1.8_f32) } else { (1.8_f32, 3.599_999_9_f32) };
    core::array::from_fn(|idx| {
        if idx < 4 {
            let tx = (base_target[0] - offset) + ((idx % 2) as f32) * step;
            let tz = (base_target[2] - offset) + ((idx / 2) as f32) * step;
            let target_pos = [tx, y_base, tz];
            let cfg = resolve_meteor_storm_config([0.0; 3], target_pos, 4);
            let delay = if bomb { 0 } else { (200 * idx) as u32 };
            let spawn_time = base_time.wrapping_add(delay);
            MeteorVolleyEntry {
                start_pos: cfg.start_pos,
                target_pos,
                level: 4,
                spawn_time,
                impact_time: spawn_time.wrapping_add(cfg.life_time),
            }
        } else {
            let cy = if bomb { y_base + 0.300_000_01 } else { y_base };
            let level = if bomb { 10 } else { 4 };
            let target_pos = [base_target[0], cy, base_target[2]];
            let cfg = resolve_meteor_storm_config([0.0; 3], target_pos, level);
            let delay = if bomb { 0 } else { 270 };
            let spawn_time = base_time.wrapping_add(delay);
            MeteorVolleyEntry {
                start_pos: cfg.start_pos,
                target_pos,
                level,
                spawn_time,
                impact_time: spawn_time.wrapping_add(cfg.life_time),
            }
        }
    })
}

/// Steps one `TMSkillMeteorStorm::FrameMove` tick.
pub fn step_meteor_storm(inp: &MeteorStormStepInput) -> MeteorStormStepOutput {
    let elapsed_ms = inp.server_time.wrapping_sub(inp.start_time) as i32;
    if (elapsed_ms as f32) < 0.0 {
        return MeteorStormStepOutput {
            waiting_delay: 1,
            target_pos: inp.target_pos,
            ..MeteorStormStepOutput::default()
        };
    }
    let immediate_delete = u8::from(inp.level == 9 || inp.level == 10);
    let target_pos = if inp.has_owner != 0 {
        [inp.owner_xy[0], inp.owner_height + 1.0, inp.owner_xy[1]]
    } else {
        inp.target_pos
    };
    let dx = target_pos[0] - inp.start_pos[0];
    let dz = target_pos[2] - inp.start_pos[2];
    let mut angle = dx.atan2(dz) - FRAC_PI_2;

    let safe_life = inp.life_time.max(1) as f32;
    let base_progress = (elapsed_ms as f32) / safe_life;
    let progress = if inp.level == 2 && inp.length > 33.0 && inp.dest_length < 33.0 {
        base_progress + 0.80
    } else {
        base_progress
    };
    if progress >= 1.0 {
        return MeteorStormStepOutput {
            immediate_delete,
            expired: 1,
            progress,
            angle,
            target_pos,
            ..MeteorStormStepOutput::default()
        };
    }

    let inv = 1.0 - progress;
    let linear_pos = [
        inp.start_pos[0] * inv + target_pos[0] * progress,
        inp.start_pos[1] * inv + target_pos[1] * progress,
        inp.start_pos[2] * inv + target_pos[2] * progress,
    ];
    let mut pos = linear_pos;
    let trigger_sound_161 = u8::from(inp.level == 1 && inp.played_sound_161 == 0 && progress > 0.1);
    let sync_center_lights = u8::from(matches!(inp.level, 0 | 4 | 6));

    match inp.level {
        2 => pos[1] += (progress * PI).sin() * inp.length * 0.2,
        3 => angle = ((inp.server_time % 250) as f32 * PI) / 125.0,
        6 => {
            angle = ((inp.server_time % 250) as f32 * PI) / 85.0;
            let wobble = (progress * PI * 16.0).sin();
            pos[0] += wobble;
            pos[2] += wobble;
        }
        _ => {}
    }

    let dt_trail = inp.server_time.wrapping_sub(inp.prev_trail_time);
    let trail_billboard_count = if dt_trail < 20 {
        1
    } else if dt_trail < 30 {
        2
    } else {
        4
    };
    let trail_color = match inp.level {
        0 | 4 => 0xFFFF_7711,
        1 => 0xFF33_33FF,
        2 => 0xFFFF_EE55,
        3 => 0xFF55_5555,
        5 => 0xFF66_77FF,
        _ => 0xFFFF_FFFF,
    };

    MeteorStormStepOutput {
        waiting_delay: 0,
        immediate_delete,
        expired: 0,
        trigger_sound_161,
        sync_center_lights,
        trail_billboard_count,
        pad: [0; 2],
        progress,
        angle,
        target_pos,
        linear_pos,
        pos,
        trail_color,
    }
}
