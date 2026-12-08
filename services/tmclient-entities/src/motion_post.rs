//! Post-clip character/mob animation FPS, cape (`Mantua`), sword-swing trail, and
//! level-up sound resolver (`TMHuman::SetAnimation` post-`SetAnimation` stage).

use crate::motion_fsm::{MOTION_ATTACK01, MOTION_ATTACK06, MOTION_LEVELUP, MOTION_RUN, MOTION_WALK, scale_fps_formula};

/// C-compatible input for post-clip FPS, cape, sword-swing, and sound resolution.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MotionPostInput {
    pub resolved_motion: i32,
    pub class_id: i32,
    pub skin_mesh_type: i32,
    pub weapon_type_index: i32,
    pub weapon_type_l: i32,
    pub mount_skin_mesh_type: i32,
    pub motion_count: i32,
    pub max_speed: f32,
    pub scale: f32,
    pub mount_scale: f32,
    pub base_table_speed: u32,
    pub mount_table_speed: u32,
    pub table_sound_14: i32,
    pub face_mesh: i16,
    pub mantua: i8,
    pub mount: i8,
    pub freeze: i8,
    pub double_attack: u8,
    pub is_focused: u8,
    pub is_human_branch: u8,
}

/// C-compatible post-clip animation timing, cape, swing, and sound output.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MotionPostOutput {
    pub skin_fps: u32,
    pub mount_fps: u32,
    pub post_mantua_anim: i32,
    pub sword_effect_len_mult: f32,
    pub primary_sound_id: i32,
    pub secondary_sound_id: i32,
    pub has_mount_fps: u8,
    pub clear_swing_fire_gold: u8,
    pub update_sword_swing: u8,
    pub reset_motion_count: u8,
}

/// Resolves post-clip `m_dwFPS`, mount FPS, cape (`Mantua`) animation, sword trail
/// scaling (`1.0` on foot vs `1.2` mounted), and level-up sound effects (`279`, `225`,
/// `158`, `294`) for `TMHuman::SetAnimation`.
///
/// # Examples
///
/// ```
/// use tmclient_entities::motion_fsm::{MOTION_RUN, MotionPostInput, resolve_post_motion};
///
/// let mut inp = MotionPostInput::default();
/// inp.is_human_branch = 1;
/// inp.resolved_motion = MOTION_RUN;
/// inp.max_speed = 7.0;
/// inp.scale = 1.0;
/// inp.mantua = 1;
/// inp.mount = 1;
/// inp.mount_skin_mesh_type = 39;
/// let out = resolve_post_motion(&inp);
/// assert_eq!((out.skin_fps, out.mount_fps, out.post_mantua_anim), (10, 20, 3));
/// ```
pub fn resolve_post_motion(inp: &MotionPostInput) -> MotionPostOutput {
    let m = inp.resolved_motion;
    let mounted = inp.mount == 1;
    let is_attack = (MOTION_ATTACK01..=MOTION_ATTACK06).contains(&m);

    if inp.is_human_branch == 0 {
        return MotionPostOutput {
            skin_fps: inp.base_table_speed.max(1),
            mount_fps: if mounted { inp.mount_table_speed.max(1) } else { 0 },
            post_mantua_anim: -1,
            sword_effect_len_mult: 1.0,
            primary_sound_id: if inp.skin_mesh_type == 37 && m == MOTION_LEVELUP {
                294
            } else {
                -1
            },
            secondary_sound_id: -1,
            has_mount_fps: u8::from(mounted),
            clear_swing_fire_gold: 0,
            update_sword_swing: u8::from(is_attack),
            reset_motion_count: 0,
        };
    }

    let mut out = MotionPostOutput {
        skin_fps: inp.base_table_speed.max(1),
        mount_fps: 0,
        post_mantua_anim: -1,
        sword_effect_len_mult: if mounted { 1.2 } else { 1.0 },
        primary_sound_id: -1,
        secondary_sound_id: -1,
        has_mount_fps: 0,
        clear_swing_fire_gold: 0,
        update_sword_swing: u8::from(is_attack),
        reset_motion_count: u8::from(!is_attack),
    };

    if m == MOTION_RUN {
        out.skin_fps = scale_fps_formula(27.0, inp.max_speed, 1.0, inp.scale);
        out.post_mantua_anim = if inp.mantua > 0 {
            if inp.mount <= 0 { 2 } else { 3 }
        } else {
            -1
        };
        if mounted && inp.mount_skin_mesh_type != 40 {
            out.has_mount_fps = 1;
            out.mount_fps = match inp.mount_skin_mesh_type {
                20 | 39 => 20,
                48 => 3,
                49 | 50 | 52 => 6,
                _ => scale_fps_formula(27.0, inp.max_speed, 1.0, 1.0),
            };
        }
        out.clear_swing_fire_gold = 1;
    } else if m == MOTION_WALK {
        out.post_mantua_anim = if inp.mantua > 0 {
            if inp.mount <= 0 { 1 } else { 3 }
        } else {
            -1
        };
        let base = if inp.skin_mesh_type == 2 { 40.0 } else { 36.0 };
        out.skin_fps = scale_fps_formula(base, inp.max_speed, 3.0, inp.scale);
        if mounted {
            out.has_mount_fps = 1;
            let ms = if inp.mount_scale.is_finite() && inp.mount_scale > 0.0 {
                inp.mount_scale
            } else {
                1.0
            };
            out.mount_fps = ((out.skin_fps as f32) * ms).max(1.0) as u32;
        }
        out.clear_swing_fire_gold = 1;
    } else {
        out.post_mantua_anim = if inp.mantua > 0 {
            if inp.mount <= 0 { 1 } else { 3 }
        } else {
            -1
        };
        if mounted {
            out.has_mount_fps = 1;
            out.mount_fps = inp.mount_table_speed.max(1);
        }
    }

    if is_attack {
        let mut fps = inp.base_table_speed.max(1) as f32;
        if inp.freeze == 1 {
            fps = ((fps * 1.15) as u32).max(1) as f32;
        }
        if inp.motion_count > 1 {
            fps /= 1.2;
        } else if inp.double_attack != 0 {
            fps /= if inp.weapon_type_l == 101 { 2.0 } else { 1.7 };
        }
        out.skin_fps = fps.max(1.0) as u32;
    }

    if m == MOTION_LEVELUP {
        if inp.skin_mesh_type == 2 && inp.weapon_type_index == 4 {
            out.skin_fps = ((out.skin_fps as f32) * 1.6).max(1.0) as u32;
        }
        if inp.is_focused != 0 {
            if mounted && inp.mount_skin_mesh_type == 31 {
                out.primary_sound_id = 279;
            }
            out.secondary_sound_id = if inp.skin_mesh_type == 2 && (inp.face_mesh == 5 || inp.face_mesh == 6) {
                225
            } else {
                inp.table_sound_14
            };
        } else {
            out.secondary_sound_id = 158;
        }
    }

    out
}
