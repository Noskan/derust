//! Pure Safe Rust camera view-mode state machine, class/mantle resolvers, HP bar
//! refinement texture selector, and weather sector override (`TMFieldScene_HUD.cpp`).

use tmclient_common::item_sanc::get_item_sanc;
use tmclient_common::types::Item;

/// Determines evolution tier (`0` Mortal, `1` Arch, `2` Celestial/Sub) matching `TMHuman::Is2stClass`.
#[must_use]
#[inline]
pub const fn is_2nd_class(face_ef1_cval: u8, learned0: u32) -> i32 {
    if face_ef1_cval == 0 {
        0
    } else if (learned0 & 0x4000_0000) != 0 {
        2
    } else {
        1
    }
}

/// Maps citizen/kingdom mantle texture index matching `TMHuman::UnSetCitizenMantle`.
#[must_use]
pub const fn unset_citizen_mantle(base_skin: i32) -> i32 {
    match base_skin / 10 {
        4 => 19,
        5 => 3,
        6 => 2,
        7 => 6,
        8 => 1,
        9 => 0,
        10 => 7,
        11 => 25,
        12 => 24,
        13 => 26,
        14 => 28,
        15 => 27,
        16 => 29,
        17 => 32,
        18 => 31,
        19 => 33,
        _ => base_skin,
    }
}

/// Safely resolves character class (`0..=3`) from `Equip[0].sIndex`, clamping out-of-range faces.
///
/// # Examples
///
/// ```
/// use tmclient_ui::camera_preset::resolve_class_from_face;
/// assert_eq!(resolve_class_from_face(1, 0), 0);
/// assert_eq!(resolve_class_from_face(16, 0), 0);
/// assert_eq!(resolve_class_from_face(32, 0), 2);
/// assert_eq!(resolve_class_from_face(31, 0), 3);
/// ```
#[must_use]
pub fn resolve_class_from_face(face_idx: i16, fallback_class: u8) -> u8 {
    if !(0..40).contains(&face_idx) {
        return fallback_class.min(3);
    }
    if face_idx == 32 {
        return 2;
    }
    let m = face_idx % 10;
    let d = face_idx / 10;
    let cls = if !(6..=9).contains(&m) { d } else { m - 6 };
    cls.clamp(0, 3) as u8
}

/// Computes HP progress bar texture set (`538`, `545`, `546`, or `547`) from `Equip[13]`.
#[must_use]
pub fn compute_hp_bar_tex(equip13: &Item) -> i32 {
    if equip13.index == 769 {
        let sanc = get_item_sanc(equip13);
        if sanc > 6 {
            545
        } else if sanc > 3 {
            546
        } else if sanc > 0 {
            547
        } else {
            538
        }
    } else {
        538
    }
}

/// Resolves effective spell weather (`0..=2`), applying desert sector override `(27..=30, 21..=24)`.
#[must_use]
#[inline]
pub const fn compute_effective_weather(weather: i32, pos_x: i32, pos_y: i32) -> i32 {
    let mut w = if weather == 3 { 2 } else { weather };
    let sx = pos_x >> 7;
    let sy = pos_y >> 7;
    if sx > 26 && sx < 31 && sy > 20 && sy < 25 {
        w = 2;
    }
    w
}

/// Output camera parameters produced by [`compute_camera_cycle`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraPreset {
    pub new_mode: i32,
    pub vertical_angle: f32,
    pub horizon_angle: f32,
    pub sight_length: f32,
    pub cam_height: f32,
}

/// Advances `camera_mode` (`0 -> 1 -> 2 -> 0`, skipping `1` in dungeons) and computes
/// exact Direct3D9 view angles (`TMFieldScene::SetCameraView`).
///
/// # Examples
///
/// ```
/// use tmclient_ui::camera_preset::compute_camera_cycle;
/// // In dungeons, camera mode 1 is skipped directly to mode 2:
/// let cam = compute_camera_cycle(0, true, 2100, 2100, 15.0);
/// assert_eq!(cam.new_mode, 2);
/// assert_eq!(cam.sight_length, 3.5);
/// ```
#[must_use]
pub fn compute_camera_cycle(cur_mode: i32, is_dungeon: bool, pos_x: i32, pos_y: i32, max_cam_len: f32) -> CameraPreset {
    let mut mode = cur_mode + 1;
    if mode > 2 {
        mode = 0;
    }
    if is_dungeon && mode == 1 {
        mode = 2;
    }
    let in_sector = (pos_x >> 7) > 26 && (pos_x >> 7) < 31 && (pos_y >> 7) > 20 && (pos_y >> 7) < 25;
    let (v_ang, h_ang) = if in_sector {
        (-0.641_141_36_f32, 1.013_417_f32)
    } else {
        (-0.769_998_25_f32, 0.801_426_7_f32)
    };
    match mode {
        0 => CameraPreset {
            new_mode: 0,
            vertical_angle: v_ang,
            horizon_angle: h_ang,
            sight_length: max_cam_len,
            cam_height: 0.33_f32,
        },
        1 => CameraPreset {
            new_mode: 1,
            vertical_angle: v_ang,
            horizon_angle: h_ang,
            sight_length: 11.0_f32,
            cam_height: 0.33_f32,
        },
        _ => CameraPreset {
            new_mode: 2,
            vertical_angle: 0.1_f32,
            horizon_angle: std::f32::consts::PI,
            sight_length: 3.5_f32,
            cam_height: 0.33_f32,
        },
    }
}
