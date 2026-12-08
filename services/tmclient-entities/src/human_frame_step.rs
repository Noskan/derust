//! Per-tick `TMHuman::FrameMove` route interpolation, turn angle smoothing, dead corpse
//! sink decay, flying/hover elevation damping, and footstep cadence helpers.

use crate::human_lifecycle::{MAX_ROUTE_NODES, human_pick_size};

/// Input snapshot for one tick of `TMHuman::FrameMove` route, angle, height, and corpse-decay math.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HumanFrameStepInput {
    /// Current server timestamp (`ms`).
    pub server_time_ms: u32,
    /// Route start timestamp (`m_dwStartMoveTime`).
    pub start_move_time_ms: u32,
    /// Turn start timestamp (`m_dwMoveToTime`).
    pub move_to_time_ms: u32,
    /// Death timestamp (`m_dwDeadTime`, `0` when alive).
    pub dead_time_ms: u32,
    /// Entity ID (`m_dwID`).
    pub char_id: u32,
    /// Entity class (`m_nClass`).
    pub class_id: i32,
    /// Character `m_nSkinMeshType`.
    pub skin_mesh_type: i32,
    /// Mount `m_nMountSkinMeshType`.
    pub mount_skin_mesh_type: i32,
    /// Current `ECHAR_MOTION` (`m_eMotion`).
    pub motion: i32,
    /// Current `m_nMaxRouteIndex`.
    pub max_route_index: i32,
    /// Corpse state (`m_nWillDie`).
    pub will_die: i32,
    /// Scene type (`2` = `ESCENE_SELCHAR`).
    pub scene_type: i32,
    /// Movement speed (`m_fMaxSpeed`).
    pub max_speed: f32,
    /// Entity scale (`m_fScale`).
    pub scale: f32,
    /// Current yaw angle (`m_fAngle`).
    pub current_angle: f32,
    /// Desired yaw angle (`m_fWantAngle`).
    pub want_angle: f32,
    /// Base turn origin (`m_fMoveToAngle`).
    pub move_to_angle: f32,
    /// Turn delta (`fDAngle`).
    pub turn_delta_angle: f32,
    /// Current world Y (`m_fHeight`).
    pub current_height: f32,
    /// Ground height at `route_curr` (`mask * 0.1`).
    pub ground_curr_h: f32,
    /// Ground height at `route_next` (`mask * 0.1`).
    pub ground_next_h: f32,
    /// `m_vecRouteBuffer[route_index]` (`[x, y]`).
    pub route_curr: [f32; 2],
    /// `m_vecRouteBuffer[next_route_index]` (`[x, y]`).
    pub route_next: [f32; 2],
    /// `m_vecStartPos` (`[x, y]`) for `m_cSameHeight == 1`.
    pub start_tile: [i32; 2],
    /// `m_vecTargetPos` (`[x, y]`) for `m_cSameHeight == 1`.
    pub target_tile: [i32; 2],
    /// `m_stLookInfo.FaceMesh`.
    pub face_mesh: i16,
    /// `m_stLookInfo.HelmMesh`.
    pub helm_mesh: i16,
    /// `m_cDie`.
    pub die_flag: i8,
    /// `m_cSameHeight`.
    pub same_height: i8,
    /// `m_bForcedRotation != 0`.
    pub forced_rotation: u8,
    /// `m_bParty != 0`.
    pub is_party: u8,
    /// `m_cMount`.
    pub mount: i8,
    /// `1` when single-mesh `SkinMeshType == 55` `0.449` pick-box override applies.
    pub single_mesh_55: u8,
    /// Explicit C ABI alignment padding.
    pub reserved: [u8; 2],
}

/// Output kinematics for one tick of `TMHuman::FrameMove`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HumanFrameStepOutput {
    /// Clamped current route slot (`0..=47`).
    pub route_index: i32,
    /// Clamped lookahead route slot (`0..=47`, never `48`!).
    pub next_route_index: i32,
    /// Milliseconds per route step (`0` indicates zero-unit-time fault).
    pub unit_time_ms: u32,
    /// Segment interpolation fraction `[0.0, ..]`.
    pub progress_rate: f32,
    /// Interpolated world `[x, y]` position.
    pub pos_xz: [f32; 2],
    /// Updated `m_fAngle`.
    pub new_angle: f32,
    /// Negative corpse sink vertical offset (`fDieHeight`).
    pub die_sink_height: f32,
    /// Target terrain/hover elevation (`m_fWantHeight`).
    pub want_height: f32,
    /// Damped `GetMyHeight()` world elevation.
    pub smoothed_height: f32,
    /// `1` while advancing along route (`route_index < max_route_index`).
    pub is_moving: u8,
    /// `1` when `|current_angle - want_angle| > 1 deg` triggered an angle update.
    pub angle_changed: u8,
    /// `1` when `progress_rate > 1.0` clears `m_cSameHeight = 0`.
    pub clear_same_height: u8,
    /// `1` when dead corpse timer exceeded `dwWillDieTime` and `DelayDelete()` must run.
    pub corpse_expired: u8,
}

/// Resolves `(route_index, next_route_index)` safely clamped to `0..47`, fixing the
/// `m_vecRouteBuffer[nRouteIndex + 1]` OOB read when `nRouteIndex == 47`.
///
/// # Examples
///
/// ```
/// use tmclient_entities::human_lifecycle::clamp_route_pair;
/// assert_eq!(clamp_route_pair(50, 47), (47, 47, false));
/// assert_eq!(clamp_route_pair(4, 10), (4, 5, true));
/// ```
#[must_use]
pub fn clamp_route_pair(raw_route_index: i32, max_route_index: i32) -> (i32, i32, bool) {
    let clamped_max = max_route_index.clamp(0, MAX_ROUTE_NODES - 1);
    let is_moving = raw_route_index < clamped_max;
    let idx = if is_moving {
        raw_route_index.clamp(0, MAX_ROUTE_NODES - 1)
    } else {
        clamped_max
    };
    let next = (idx + 1).min(MAX_ROUTE_NODES - 1);
    (idx, next, is_moving)
}

/// Steps one tick of `TMHuman::FrameMove` route, angle, corpse decay, and height smoothing.
#[must_use]
pub fn step_human_frame_move(inp: &HumanFrameStepInput) -> HumanFrameStepOutput {
    let will_die_ms = if inp.class_id == 56 && inp.face_mesh == 0 {
        600_000_u32
    } else {
        10_000
    };
    let active_corpse = inp.dead_time_ms != 0 && (inp.will_die == 1 || inp.will_die == 2);
    if active_corpse && inp.server_time_ms > inp.dead_time_ms.saturating_add(will_die_ms) {
        return HumanFrameStepOutput {
            corpse_expired: 1,
            ..HumanFrameStepOutput::default()
        };
    }

    let die_sink =
        if active_corpse && inp.die_flag == 1 && (inp.class_id != 56 || inp.face_mesh != 0) && inp.class_id != 68 {
            let ratio = if inp.class_id == 44 { 4.0 } else { 1.0 };
            let pick_y = human_pick_size(inp.skin_mesh_type, inp.single_mesh_55 != 0)[1];
            let rem = (inp.dead_time_ms.saturating_add(10_000) as f32 - inp.server_time_ms as f32) / 10_000.0;
            ((rem - 1.0) * inp.scale * pick_y) * ratio
        } else {
            0.0
        };

    let unit_ms = if inp.max_speed.is_finite() && inp.max_speed > 0.0 {
        (1000.0 / inp.max_speed) as u32
    } else {
        1000
    };
    if unit_ms == 0 {
        return HumanFrameStepOutput {
            die_sink_height: die_sink,
            ..HumanFrameStepOutput::default()
        };
    }

    let elapsed_move = inp.server_time_ms.wrapping_sub(inp.start_move_time_ms);
    let raw_idx = (elapsed_move / unit_ms) as i32;
    let (route_idx, next_idx, is_moving) = clamp_route_pair(raw_idx, inp.max_route_index);
    let mut progress = if is_moving {
        (elapsed_move.saturating_sub((route_idx as u32) * unit_ms) as f32) / (unit_ms as f32)
    } else {
        1.0
    };

    let mut pos_xz = [
        inp.route_curr[0] * (1.0 - progress) + inp.route_next[0] * progress,
        inp.route_curr[1] * (1.0 - progress) + inp.route_next[1] * progress,
    ];
    if inp.same_height == 1 {
        progress = (elapsed_move as f32) / 2000.0;
        pos_xz = [
            (inp.start_tile[0] as f32) * (1.0 - progress) + (inp.target_tile[0] as f32) * progress + 0.5,
            (inp.start_tile[1] as f32) * (1.0 - progress) + (inp.target_tile[1] as f32) * progress + 0.5,
        ];
    }

    let angle_t = ((inp.server_time_ms.wrapping_sub(inp.move_to_time_ms) as f32) * 0.005).clamp(0.0, 1.0);
    let angle_changed = (inp.current_angle - inp.want_angle).abs() > 0.017_453_292;
    let new_angle = if angle_changed {
        if inp.forced_rotation != 0 {
            angle_t * inp.turn_delta_angle
        } else {
            angle_t * inp.turn_delta_angle + inp.move_to_angle
        }
    } else {
        inp.current_angle
    };

    let mut want_h = (1.0 - progress) * inp.ground_curr_h + inp.ground_next_h * progress;
    if inp.scene_type == 2 {
        want_h = if pos_xz[1] >= 2060.0 { 4.09 } else { 0.1 };
    }
    if inp.char_id > 1000 {
        want_h += die_sink;
    }
    if inp.skin_mesh_type == 20 && inp.motion == 3 {
        if inp.helm_mesh == 0 {
            want_h += 1.2;
        } else if inp.helm_mesh == 2 {
            want_h += 1.0;
        }
    } else if inp.skin_mesh_type == 24 {
        let fast_or_party = inp.max_speed > 2.0 || inp.is_party != 0;
        if inp.motion == 3 || (inp.motion == 2 && inp.is_party != 0) || (matches!(inp.motion, 1 | 15) && fast_or_party)
        {
            want_h += 1.2;
        } else if (4..=9).contains(&inp.motion) && fast_or_party {
            want_h += 1.1;
        }
    }

    let flying = matches!(inp.skin_mesh_type, 8 | 20 | 24 | 39 | 40)
        || (inp.skin_mesh_type == 5 && inp.face_mesh != 1)
        || (inp.mount != 0 && matches!(inp.mount_skin_mesh_type, 20 | 39 | 40 | 45..=47));
    let smoothed = if inp.class_id == 45 {
        want_h
    } else if flying && (inp.current_height - want_h).abs() > 0.1 {
        want_h - (want_h - inp.current_height) * 0.9
    } else {
        want_h
    };

    HumanFrameStepOutput {
        route_index: route_idx,
        next_route_index: next_idx,
        unit_time_ms: unit_ms,
        progress_rate: progress,
        pos_xz,
        new_angle,
        die_sink_height: die_sink,
        want_height: want_h,
        smoothed_height: smoothed,
        is_moving: u8::from(is_moving),
        angle_changed: u8::from(angle_changed),
        clear_same_height: u8::from(progress > 1.0),
        corpse_expired: 0,
    }
}
