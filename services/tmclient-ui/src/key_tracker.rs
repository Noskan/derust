//! Bounds-checked 256-key `EventTranslator` state tracker, DirectInput mouse-sample
//! normalization, `Ctrl` accelerator mapper, and 3D camera orbit/zoom/earthquake kinematics
//! (`client/src/core/EventTranslator.cpp` & `NewApp.cpp:1017-1044`, **Wave 11**).
//!
//! Eliminates out-of-bounds reads/writes on `m_bKey[256]` when `iKeyCode >= 256`
//! (`EventTranslator.cpp:382, 394`).

use core::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

/// Exact capacity of `EventTranslator::m_bKey[256]`.
pub const KEY_STATE_LEN: usize = 256;

/// Legacy `ESCENE_TYPE` values allowing camera orbit/zoom (`client/src/scene/TMScene.h`).
pub const ESCENE_FIELD: i32 = 0x7530;
pub const ESCENE_SELCHAR: i32 = 0x7531;
pub const ESCENE_SELECT_SERVER: i32 = 0x7534;
pub const ESCENE_DEMO: i32 = 0x7535;

/// Bounds-checked 256-key keyboard state table mirroring `EventTranslator::m_bKey[256]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyStateTracker {
    pub keys: [u8; KEY_STATE_LEN],
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
}

impl Default for KeyStateTracker {
    fn default() -> Self {
        Self {
            keys: [0; KEY_STATE_LEN],
            alt: false,
            ctrl: false,
            shift: false,
        }
    }
}

impl KeyStateTracker {
    /// Marks `key_code` pressed if `< 256`, unpressed, and `has_object_manager` is true.
    ///
    /// Returns `true` iff the caller should dispatch `ObjectManager::OnKeyDownEvent(key_code)`.
    ///
    /// ```
    /// use tmclient_ui::key_tracker::KeyStateTracker;
    /// let mut kt = KeyStateTracker::default();
    /// assert!(!kt.on_key_down(256, true));
    /// assert!(!kt.on_key_down(u32::MAX, true));
    /// assert!(kt.on_key_down(65, true));
    /// assert!(!kt.on_key_down(65, true));
    /// assert!(kt.on_key_up(65, true));
    /// assert!(!kt.on_key_up(256, true));
    /// ```
    pub fn on_key_down(&mut self, key_code: u32, has_object_manager: bool) -> bool {
        let idx = key_code as usize;
        if idx >= KEY_STATE_LEN || !has_object_manager || self.keys[idx] != 0 {
            return false;
        }
        self.keys[idx] = 1;
        true
    }

    /// Marks `key_code` released if `< 256`, currently pressed, and `has_object_manager` is true.
    pub fn on_key_up(&mut self, key_code: u32, has_object_manager: bool) -> bool {
        let idx = key_code as usize;
        if idx >= KEY_STATE_LEN || !has_object_manager || self.keys[idx] == 0 {
            return false;
        }
        self.keys[idx] = 0;
        true
    }
}

/// Stateless bounds-checked transition on an external `m_bKey[256]` slice (FFI entry point).
pub fn apply_key_transition(keys: &mut [i32; KEY_STATE_LEN], key_code: u32, is_down: bool, has_obj_mgr: bool) -> bool {
    let idx = key_code as usize;
    if idx >= KEY_STATE_LEN || !has_obj_mgr {
        return false;
    }
    if is_down {
        if keys[idx] == 0 {
            keys[idx] = 1;
            return true;
        }
    } else if keys[idx] != 0 {
        keys[idx] = 0;
        return true;
    }
    false
}

/// Maps `Ctrl + (-/+/[/]/')` virtual keys to `OnAccel` command IDs (`NewApp.cpp:1017-1044`).
#[must_use]
pub const fn resolve_ctrl_keydown_accel(vk: u32, ctrl_down: bool) -> Option<i32> {
    if !ctrl_down || vk == 0x11 {
        return None;
    }
    match vk {
        0xBD | 0x6D => Some(40048),
        0xBB | 0x6B => Some(40047),
        0xDB => Some(40027),
        0xDD => Some(40028),
        0xDE => Some(40029),
        _ => None,
    }
}

/// Normalized DirectInput mouse frame produced by `EventTranslator::ReadInputEventData`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MouseSampleOutput {
    pub dx: i32,
    pub dy: i32,
    pub wheel: i32,
    pub viewchange: i32,
    pub buttons: [i32; 3],
    pub l_pressed: u8,
    pub l_released: u8,
    pub r_pressed: u8,
    pub r_released: u8,
}

/// Raw DirectInput `DIMOUSESTATE2` sample and modal flags for [`normalize_mouse_sample`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MouseSampleInput {
    pub raw_lx: i32,
    pub raw_ly: i32,
    pub raw_lz: i32,
    pub last_buttons: [i32; 3],
    pub raw_rgb_buttons: [u8; 3],
    pub camera_rot: u8,
    pub imgui_capture_mouse: u8,
    pub alt_down: u8,
    pub active_wb: u8,
    pub pad: u8,
}

/// Normalizes raw DirectInput `DIMOUSESTATE2` deltas & button masks (`EventTranslator.cpp:212-258`).
#[must_use]
pub const fn normalize_mouse_sample(inp: &MouseSampleInput) -> MouseSampleOutput {
    let dx = if inp.camera_rot != 0 { -inp.raw_lx } else { inp.raw_lx };
    let mut wheel = if inp.camera_rot != 0 { -inp.raw_lz } else { inp.raw_lz };
    let mut viewchange = inp.raw_lz;
    let dy = inp.raw_ly;
    let mut buttons = [
        (inp.raw_rgb_buttons[0] & 0x80) as i32,
        (inp.raw_rgb_buttons[1] & 0x80) as i32,
        (inp.raw_rgb_buttons[2] & 0x80) as i32,
    ];
    if inp.imgui_capture_mouse != 0 {
        buttons = [0, 0, 0];
        wheel = 0;
        viewchange = 0;
    }
    let l_pressed = (buttons[0] != 0) as u8;
    let l_released = (buttons[0] == 0 && inp.last_buttons[0] != 0) as u8;
    let r_pressed = (buttons[1] != 0) as u8;
    let r_released = (buttons[1] == 0 && inp.last_buttons[1] != 0) as u8;
    if inp.alt_down != 0 && buttons[1] == 0 {
        wheel = 3 * dy;
        viewchange = 3 * dy;
    }
    if inp.active_wb != 0 {
        wheel = 0;
        viewchange = 0;
    }
    MouseSampleOutput {
        dx,
        dy,
        wheel,
        viewchange,
        buttons,
        l_pressed,
        l_released,
        r_pressed,
        r_released,
    }
}

/// Input snapshot for `EventTranslator::CameraEventData` (`EventTranslator.cpp:261-378`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraStepInput {
    pub scene_type: i32,
    pub play_demo: i16,
    pub mount: i8,
    pub has_my_human: u8,
    pub has_ground: u8,
    pub alt_down: u8,
    pub btn1_down: u8,
    pub btn2_down: u8,
    pub con_stat: i32,
    pub mount_skin_mesh_type: i32,
    pub mount_index: i16,
    pub pad: i16,
    pub quater_view: i32,
    pub earth_level: i32,
    pub dx: i32,
    pub dy: i32,
    pub wheel: i32,
    pub server_time: u32,
    pub set_time: u32,
    pub vertical_angle: f32,
    pub horizon_angle: f32,
    pub back_vertical_angle: f32,
    pub back_horizon_angle: f32,
    pub sight_length: f32,
    pub want_length: f32,
    pub max_cam_len: f32,
}

/// Updated camera angles and zoom distances returned by [`step_camera_orbit_and_zoom`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraStepOutput {
    pub vertical_angle: f32,
    pub horizon_angle: f32,
    pub back_vertical_angle: f32,
    pub back_horizon_angle: f32,
    pub sight_length: f32,
    pub want_length: f32,
    pub min_close: f32,
}

/// Evaluates `EventTranslator::CameraEventData` orbit, mount angle ceiling, wheel zoom, and tremor.
///
/// ```
/// use tmclient_ui::key_tracker::{CameraStepInput, ESCENE_FIELD, step_camera_orbit_and_zoom};
/// let inp = CameraStepInput {
///     scene_type: ESCENE_FIELD,
///     play_demo: -1,
///     mount: 1,
///     has_my_human: 1,
///     has_ground: 1,
///     btn2_down: 1,
///     mount_skin_mesh_type: 38,
///     dy: -500,
///     wheel: -960,
///     sight_length: 8.0,
///     want_length: 8.0,
///     max_cam_len: 18.0,
///     ..CameraStepInput::default()
/// };
/// let out = step_camera_orbit_and_zoom(&inp);
/// assert!((out.vertical_angle - 0.22).abs() < 1e-6);
/// assert!(out.sight_length >= out.min_close);
/// ```
#[must_use]
pub fn step_camera_orbit_and_zoom(inp: &CameraStepInput) -> CameraStepOutput {
    let mut min_close = 1.2_f32;
    if inp.has_my_human != 0 {
        if inp.mount == 1 {
            min_close = 2.5;
        }
        min_close += (inp.con_stat as f32) * 0.00019;
    }

    let mut vert = inp.vertical_angle;
    let mut horiz = inp.horizon_angle;
    let mut back_vert = inp.back_vertical_angle;
    let mut back_horiz = inp.back_horizon_angle;
    let mut sight = inp.sight_length;
    let mut want = inp.want_length;

    let active_scene = matches!(
        inp.scene_type,
        ESCENE_FIELD | ESCENE_SELECT_SERVER | ESCENE_DEMO | ESCENE_SELCHAR
    ) && inp.play_demo < 0;
    if !active_scene {
        return CameraStepOutput {
            vertical_angle: vert,
            horizon_angle: horiz,
            back_vertical_angle: back_vert,
            back_horizon_angle: back_horiz,
            sight_length: sight,
            want_length: want,
            min_close,
        };
    }

    if inp.set_time == 0 {
        let orbit_drag = inp.btn2_down != 0 || (inp.alt_down == 1 && inp.btn1_down != 0);
        if inp.quater_view == 0 && orbit_drag && inp.has_ground != 0 {
            vert = (vert - (inp.dy as f32) * 0.002).clamp(-0.985_398_2, 0.75);
            horiz += (inp.dx as f32) * 0.0049;
            if horiz > TAU {
                horiz -= TAU;
            }
            if horiz < 0.0 {
                horiz += TAU;
            }
            if inp.has_my_human != 0 && inp.mount != 0 {
                let max_vert = match inp.mount_skin_mesh_type {
                    39 | 40 => 0.23,
                    20 if inp.mount_index != 3 => 0.23,
                    38 => 0.22,
                    _ => 0.449,
                };
                vert = vert.min(max_vert);
            }
        }
        if inp.quater_view == 0 || inp.quater_view == 1 {
            if (sight > min_close && inp.wheel < 0) || (inp.wheel > 0 && inp.max_cam_len > sight) {
                sight += (inp.wheel as f32) / 240.0;
                want = sight;
            }
            if sight < min_close || sight > inp.max_cam_len {
                sight = sight.clamp(min_close, inp.max_cam_len);
                want = sight;
            }
        }
        back_horiz = horiz;
        back_vert = vert;
    } else if inp.earth_level == 10 {
        let dt = inp.server_time.wrapping_sub(inp.set_time) as f32;
        let phase = (((dt / 3000.0) * PI) * 0.5) + (3.0 * FRAC_PI_2);
        let prog = (phase.sin() + 1.0).min(1.0);
        let one_minus = 1.0 - prog;
        vert = one_minus * 0.1 - FRAC_PI_4 * prog;
        back_vert = vert;
        horiz = one_minus * PI + FRAC_PI_4 * prog;
        back_horiz = horiz;
        sight = one_minus * 3.5 + inp.max_cam_len * prog;
        want = sight;
    } else {
        let prog = ((inp.server_time.wrapping_sub(inp.set_time) as f32) / 1000.0).min(1.0);
        let damp = (inp.earth_level as f32) * (1.0 - prog);
        vert = (((prog * PI).sin() * 12.0) * 0.01) * damp + back_vert;
        horiz = ((prog * PI * 12.0).sin() * 0.01) * damp + back_horiz;
    }

    CameraStepOutput {
        vertical_angle: vert,
        horizon_angle: horiz,
        back_vertical_angle: back_vert,
        back_horizon_angle: back_horiz,
        sight_length: sight,
        want_length: want,
        min_close,
    }
}
