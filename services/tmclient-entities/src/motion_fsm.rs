//! Pure character, mount, and monster animation state resolver (`TMHuman::SetRace`
//! and `TMHuman::SetAnimation` from `client/src/entities/TMHuman_Animation.cpp`).
//!
//! ## Critical Latent Bugs Eliminated
//! - **Null-page Access Violation (`*(int*)eMotion += 3`)**: At
//!   `TMHuman_Animation.cpp:107-108`, decompiled C++ cast enum values `4..=6`
//!   (`0x00000004..0x00000006`) to `int*` and dereferenced them on `SkinMeshType == 31`.
//!   [`resolve_motion_remap`] safely remaps `motion + 3` (`4..=6 -> 7..=9`) by value.
//! - **Negative float-to-`u32` UB & zero-FPS divide-by-zero**: Dynamic walk/run FPS
//!   formulas (`((34.0 - max_speed) as i32 / 2) * scale`) clamp non-finite, negative,
//!   and zero results to `>= 1`.
//! - **`g_MobAniTableEx[4][2]` OOB indexing**: Extended head-class lookup is guarded
//!   against negative `head_index` and `skin_mesh_type >= 2`.

pub use crate::motion_post::{MotionPostInput, MotionPostOutput, resolve_post_motion};

/// Sentinel for `ECHAR_MOTION::ECMOTION_NONE` (`-1`).
pub const MOTION_NONE: i32 = -1;
/// `ECHAR_MOTION::ECMOTION_STAND01` (`0`).
pub const MOTION_STAND01: i32 = 0;
/// `ECHAR_MOTION::ECMOTION_STAND02` (`1`).
pub const MOTION_STAND02: i32 = 1;
/// `ECHAR_MOTION::ECMOTION_WALK` (`2`).
pub const MOTION_WALK: i32 = 2;
/// `ECHAR_MOTION::ECMOTION_RUN` (`3`).
pub const MOTION_RUN: i32 = 3;
/// `ECHAR_MOTION::ECMOTION_ATTACK01` (`4`).
pub const MOTION_ATTACK01: i32 = 4;
/// `ECHAR_MOTION::ECMOTION_ATTACK02` (`5`).
pub const MOTION_ATTACK02: i32 = 5;
/// `ECHAR_MOTION::ECMOTION_ATTACK03` (`6`).
pub const MOTION_ATTACK03: i32 = 6;
/// `ECHAR_MOTION::ECMOTION_ATTACK04` (`7`).
pub const MOTION_ATTACK04: i32 = 7;
/// `ECHAR_MOTION::ECMOTION_ATTACK05` (`8`).
pub const MOTION_ATTACK05: i32 = 8;
/// `ECHAR_MOTION::ECMOTION_ATTACK06` (`9`).
pub const MOTION_ATTACK06: i32 = 9;
/// `ECHAR_MOTION::ECMOTION_STRIKE` (`10`).
pub const MOTION_STRIKE: i32 = 10;
/// `ECHAR_MOTION::ECMOTION_DIE` (`11`).
pub const MOTION_DIE: i32 = 11;
/// `ECHAR_MOTION::ECMOTION_LEVELUP` (`14`).
pub const MOTION_LEVELUP: i32 = 14;
/// `ECHAR_MOTION::ECMOTION_RELAX` (`19`).
pub const MOTION_RELAX: i32 = 19;
/// `ECHAR_MOTION::ECMOTION_HOLYTOUCH` (`23`).
pub const MOTION_HOLYTOUCH: i32 = 23;
/// Total base unmounted motion slots (`0..28`; mounted adds `+28` up to `55`).
pub const MAX_BASE_MOTION: i32 = 28;

/// Computes the `TMHuman::SetRace` entity scale factor, applying the `sIndex == 25`
/// (`Special[3] * 0.003 + 1.0`) multiplier with non-finite and negative guards.
///
/// # Examples
///
/// ```
/// use tmclient_entities::motion_fsm::compute_race_scale;
///
/// assert!((compute_race_scale(25, 1.0, 200) - 1.6).abs() < 1e-6);
/// assert!((compute_race_scale(10, 1.25, 200) - 1.25).abs() < 1e-6);
/// assert_eq!(compute_race_scale(25, -1.0, 100), 0.0);
/// ```
#[inline]
pub fn compute_race_scale(race_item_index: i16, current_scale: f32, special_3: i16) -> f32 {
    if !current_scale.is_finite() || current_scale <= 0.0 {
        return 0.0;
    }
    if race_item_index == 25 {
        let factor = (f32::from(special_3) * 0.003_f32) + 1.0_f32;
        if factor.is_finite() && factor > 0.0 {
            factor * current_scale
        } else {
            0.0
        }
    } else {
        current_scale
    }
}

/// Evaluates `((base - max_speed * speed_mult) as i32 / 2)` scaled by `scale`,
/// clamping zero, negative, or non-finite values to `1` to prevent C++ float-to-`u32`
/// underflow UB and `TMSkinMesh::FrameMove` divide-by-zero crashes.
#[inline]
pub fn scale_fps_formula(base: f32, max_speed: f32, speed_mult: f32, scale: f32) -> u32 {
    if !base.is_finite() || !max_speed.is_finite() || !speed_mult.is_finite() || !scale.is_finite() || scale <= 0.0 {
        return 1;
    }
    let diff = base - (max_speed * speed_mult);
    if !diff.is_finite() {
        return 1;
    }
    let raw_half = (diff as i32) / 2;
    if raw_half <= 0 {
        return 1;
    }
    let scaled = (raw_half as f32) * scale;
    if !scaled.is_finite() || scaled < 1.0 {
        1
    } else {
        scaled as u32
    }
}

/// Computes the `SkinMeshType == 20` (`FaceMesh == 4`) dynamic walk FPS
/// `(((34.0 - max_speed) as i32 / 2) as f32 * scale)` with zero/underflow guards.
///
/// # Examples
///
/// ```
/// use tmclient_entities::motion_fsm::compute_dynamic_walk_fps;
///
/// assert_eq!(compute_dynamic_walk_fps(6.0, 1.0), 14);
/// assert_eq!(compute_dynamic_walk_fps(50.0, 1.0), 1);
/// assert_eq!(compute_dynamic_walk_fps(6.0, 0.0), 1);
/// ```
#[inline]
pub fn compute_dynamic_walk_fps(max_speed: f32, scale: f32) -> u32 {
    scale_fps_formula(34.0, max_speed, 1.0, scale)
}

/// Resolves the cape (`Mantua`) animation clip index on `STAND01`/`STAND02`:
/// `0` when on foot (`mount <= 0`) vs `3` when mounted (`mount > 0`), or `None` if no cape.
///
/// # Examples
///
/// ```
/// use tmclient_entities::motion_fsm::resolve_mantua_stand_anim;
///
/// assert_eq!(resolve_mantua_stand_anim(1, 0), Some(0));
/// assert_eq!(resolve_mantua_stand_anim(1, 1), Some(3));
/// assert_eq!(resolve_mantua_stand_anim(0, 1), None);
/// ```
#[inline]
pub const fn resolve_mantua_stand_anim(mantua: i8, mount: i8) -> Option<i32> {
    if mantua > 0 {
        Some(if mount <= 0 { 0 } else { 3 })
    } else {
        None
    }
}

/// Resolves the extended `g_MobAniTableEx[class][skin]` class row (`0..=3`),
/// guarding against negative `head_index` and `skin_mesh_type >= 2` OOB reads.
#[inline]
pub const fn resolve_head_ext_class(head_index: i16, skin_mesh_type: i32) -> Option<usize> {
    if skin_mesh_type < 0 || skin_mesh_type >= 2 || head_index < 0 || head_index >= 40 {
        return None;
    }
    let rem = head_index % 10;
    if rem == 1 || rem > 5 {
        let cls = if rem == 1 { head_index / 10 } else { rem - 6 };
        let idx = if cls >= 0 && cls <= 3 { cls as usize } else { 0 };
        Some(idx)
    } else {
        None
    }
}

#[inline]
const fn mob_walk_run_base_value(skin_mesh_type: i32, motion: i32) -> i32 {
    match skin_mesh_type {
        31 | 38 => 38,
        39 | 30 => 40,
        21 if motion == MOTION_WALK => 24,
        24 if motion == MOTION_WALK => 20,
        22 | 2 => 26,
        21 | 35 => 28,
        29 if motion == MOTION_RUN => 36,
        7 => 34,
        28 => 31,
        11 | 44 => 50,
        _ => 30,
    }
}

/// C-compatible input snapshot for pre-clip `TMHuman::SetAnimation` motion remapping.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MotionRemapInput {
    pub requested_motion: i32,
    pub requested_loop: i32,
    pub class_id: i32,
    pub skin_mesh_type: i32,
    pub weapon_type_index: i32,
    pub mount_skin_mesh_type: i32,
    pub max_speed: f32,
    pub scale: f32,
    pub head_index: i16,
    pub face_mesh: i16,
    pub helm_mesh: i16,
    pub mount_mesh0: i16,
    pub is_in_town: u8,
    pub is_party: u8,
    pub mantua: i8,
    pub mount: i8,
}

/// C-compatible pre-clip motion remapping decision for `TMHuman::SetAnimation`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MotionRemapOutput {
    pub resolved_motion: i32,
    pub resolved_loop: i32,
    pub pre_mantua_anim: i32,
    pub pre_fps: u32,
    pub ext_class: i32,
    pub skin_ani_slot: i32,
    pub mount_ani_slot: i32,
    pub is_human_branch: u8,
    pub clear_sliding: u8,
    pub has_pre_fps: u8,
    pub use_anim_array: u8,
}

/// Resolves all pre-clip `TMHuman::SetAnimation` remapping rules, fixing the
/// `*(int*)eMotion += 3` null-pointer crash on `SkinMeshType == 31`.
pub fn resolve_motion_remap(input: &MotionRemapInput) -> Option<MotionRemapOutput> {
    let mut motion = input.requested_motion;
    if !(0..MAX_BASE_MOTION).contains(&motion) || !(0..60).contains(&input.skin_mesh_type) {
        return None;
    }
    let mut loop_mode = input.requested_loop;
    let skin = input.skin_mesh_type;

    if motion == MOTION_LEVELUP && (input.class_id == 34 || input.class_id == 38) {
        motion = MOTION_STAND02;
    }
    if (motion == MOTION_HOLYTOUCH || motion == MOTION_RELAX) && matches!(skin, 3 | 7 | 25 | 28) {
        motion = MOTION_LEVELUP;
    }
    if skin == 8 && motion == MOTION_HOLYTOUCH {
        motion = MOTION_ATTACK01;
        loop_mode = 0;
    }
    if input.is_in_town != 0 && motion == MOTION_STAND02 && input.weapon_type_index == 0 {
        motion = MOTION_STAND01;
    }

    let (clear_sliding, pre_mantua_anim) = if motion == MOTION_STAND01 || motion == MOTION_STAND02 {
        (1_u8, resolve_mantua_stand_anim(input.mantua, input.mount).unwrap_or(-1))
    } else {
        (0_u8, -1_i32)
    };

    if skin == 31 && (MOTION_ATTACK01..=MOTION_ATTACK03).contains(&motion) {
        motion += 3;
    }
    if skin == 21 && input.face_mesh > 1 && motion == MOTION_WALK {
        motion = MOTION_RUN;
    }
    if skin == 24 && input.is_party != 0 && motion == MOTION_WALK {
        motion = MOTION_RUN;
    }
    if skin == 20 && input.face_mesh != 0 && input.helm_mesh != 2 && motion == MOTION_RUN {
        motion = MOTION_WALK;
    }

    let (mut has_pre_fps, mut pre_fps) = (0_u8, 0_u32);
    if skin == 20 && input.face_mesh == 4 && motion == MOTION_WALK {
        pre_fps = compute_dynamic_walk_fps(input.max_speed, input.scale);
        has_pre_fps = 1;
    }
    if skin == 20 && (motion == MOTION_WALK || motion == MOTION_RUN) && input.face_mesh == 7 {
        pre_fps = 6;
        has_pre_fps = 1;
    }

    let is_human = (0..=5).contains(&skin);
    if !is_human && (motion == MOTION_RUN || motion == MOTION_WALK) {
        let base = mob_walk_run_base_value(skin, motion) as f32;
        let mut fps = scale_fps_formula(base, input.max_speed, 3.0, 1.0);
        if skin == 40 || ((skin == 20 || skin == 39) && motion == MOTION_RUN) {
            fps = 20;
        }
        pre_fps = if input.scale.is_finite() && input.scale > 0.0 {
            ((fps as f32) * input.scale).max(1.0) as u32
        } else {
            1
        };
        has_pre_fps = 1;
    }

    let mounted = input.mount == 1;
    let skin_ani_slot = (motion + if mounted { 28 } else { 0 }).clamp(0, 55);
    let ext_class = if is_human {
        resolve_head_ext_class(input.head_index, skin).map_or(-1, |c| c as i32)
    } else {
        -1
    };
    let use_anim_array = u8::from(is_human && !(mounted && ext_class < 0 && skin == 3));
    let mount_ani_slot = if !mounted {
        -1
    } else if is_human {
        if input.mount_skin_mesh_type == 20 && (motion == MOTION_WALK || motion == MOTION_RUN) && input.mount_mesh0 == 7
        {
            2
        } else if (MOTION_ATTACK01..=MOTION_ATTACK06).contains(&motion) {
            1
        } else {
            motion
        }
    } else {
        motion
    };

    Some(MotionRemapOutput {
        resolved_motion: motion,
        resolved_loop: loop_mode,
        pre_mantua_anim,
        pre_fps,
        ext_class,
        skin_ani_slot,
        mount_ani_slot,
        is_human_branch: u8::from(is_human),
        clear_sliding,
        has_pre_fps,
        use_anim_array,
    })
}
