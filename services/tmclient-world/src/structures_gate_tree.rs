//! Castle/dungeon gate open-close interpolation & ray-collision (`TMGate.cpp`) and tree sway/alpha &
//! falling-leaf cooldown (`TMTree.cpp`), re-exported by [`crate::structures_soa`].
//!
//! ## Latent C++ Bugs Fixed
//! - **`TMGate.cpp:35` wrong member bounds check**: `TMGate::InitGate` validated `m_stItem.sIndex`
//!   (still `0`) instead of incoming `stItem.sIndex < 6500`, allowing OOB reads in `g_pItemList[6500]`.
//! - **`TMTree.cpp:126` inverted unsigned subtraction**: `(m_dwLastTime - dwServerTime > 1000)`
//!   underflowed `u32` every frame; [`evaluate_tree_frame`] uses `server_time.wrapping_sub(last_leaf_time) > 1000`.

use std::f32::consts::{FRAC_PI_2, PI};

use crate::ground_pick_batch::intersect_tri_barycentric;

/// Gate state constants matching `EGATE_STATE` (`TMGate.h:5-13`).
pub const GATE_STATE_OPEN: u8 = 1;
/// Fully closed gate blocking traversal (`EGATE_STATE::GATE_CLOSED`).
pub const GATE_STATE_CLOSED: u8 = 2;
/// Locked gate blocking traversal and attackable (`EGATE_STATE::GATE_LOCKED`).
pub const GATE_STATE_LOCKED: u8 = 3;
/// Opening animation in progress over `1000 ms` (`EGATE_STATE::GATE_OPENING`).
pub const GATE_STATE_OPENING: u8 = 4;
/// Closing animation in progress over `1000 ms` (`EGATE_STATE::GATE_CLOSING`).
pub const GATE_STATE_CLOSING: u8 = 5;
/// Locking animation in progress over `1000 ms` (`EGATE_STATE::GATE_LOCKING`).
pub const GATE_STATE_LOCKING: u8 = 6;

/// Resolved mesh/collision dimensions and magic flame tint for a world gate (`TMGate::InitGate`, `40` bytes `#[repr(C)]`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GateProfile {
    /// Left leaf 3D mesh ID (`137` for dual-door castle gate `136`, else `mesh_index`).
    pub left_index: i32,
    /// Right leaf 3D mesh ID.
    pub right_index: i32,
    /// Gate behavior class (`0` = dual hinged, `1` = barrier/flame, `2` = rising portcullis).
    pub gate_type: i32,
    /// Half-thickness of the gate collision box in meters.
    pub width: f32,
    /// Negative axis extent when aligned along X (`orient == 0`).
    pub std_minus: f32,
    /// Positive axis extent when aligned along X (`orient == 0`).
    pub std_plus: f32,
    /// Negative axis extent when rotated 90 degrees (`orient != 0`).
    pub rot_minus: f32,
    /// Positive axis extent when rotated 90 degrees (`orient != 0`).
    pub rot_plus: f32,
    /// Fine lateral hinge offset in meters.
    pub detail_offset: f32,
    /// Packed `0xAARRGGBB` flame particle tint (`0` if non-flaming gate).
    pub flame_argb: u32,
}

/// Resolves gate geometry and special flame color, validating incoming `item_index` in `0..6500` (`TMGate.cpp:35` fix).
///
/// # Examples
/// ```
/// use tmclient_world::structures_soa::resolve_gate_profile;
///
/// assert!(resolve_gate_profile(6500, 121).is_none());
/// let p = resolve_gate_profile(400, 989).unwrap();
/// assert_eq!((p.gate_type, p.flame_argb), (1, 0xFF00_4488));
/// ```
#[must_use]
pub fn resolve_gate_profile(item_index: i16, mesh_index: i32) -> Option<GateProfile> {
    if !(0..6500).contains(&item_index) {
        return None;
    }
    let mut p = GateProfile {
        left_index: mesh_index,
        right_index: mesh_index,
        width: 1.2,
        std_minus: 1.0,
        std_plus: 3.0,
        rot_minus: 1.0,
        rot_plus: 3.0,
        ..Default::default()
    };
    match mesh_index {
        121 => {}
        136 => {
            p.left_index = 137;
            (p.width, p.std_minus, p.std_plus, p.rot_minus, p.rot_plus) = (1.1, 1.3, 2.4, 1.3, 2.4);
        }
        141 => (p.std_minus, p.std_plus, p.rot_minus, p.rot_plus) = (1.0, 1.0, 1.0, 1.0),
        989..=992 => {
            (p.std_minus, p.std_plus, p.rot_minus, p.rot_plus) = (1.0, 1.0, 1.0, 1.0);
            p.flame_argb = match mesh_index {
                989 => 0xFF00_4488,
                990 => 0xFF66_6600,
                991 => 0xFF00_8800,
                _ => 0xFF88_0000,
            };
        }
        148 => (p.std_minus, p.std_plus, p.rot_minus, p.rot_plus) = (0.0, 0.0, 0.0, 0.0),
        480 => (p.width, p.std_minus, p.std_plus, p.rot_minus, p.rot_plus) = (1.14, 1.3, 2.4, 1.3, 2.4),
        1749 => (p.width, p.std_minus, p.std_plus, p.rot_minus, p.rot_plus) = (1.65, 0.0, 2.0, 0.0, 2.0),
        2784 => (p.width, p.std_minus, p.std_plus, p.rot_minus, p.rot_plus) = (1.0, 10.0, 10.0, 10.0, 10.0),
        _ => {}
    }
    p.gate_type = if p.left_index == 141 {
        2
    } else if matches!(p.left_index, 148 | 150) || (989..=992).contains(&mesh_index) || mesh_index == 2784 {
        1
    } else {
        0
    };
    p.detail_offset = if matches!(item_index, 773 | 800) {
        0.61
    } else if mesh_index == 136 {
        0.2
    } else if mesh_index == 1749 {
        0.75
    } else {
        0.0
    };
    Some(p)
}

/// Evaluates `TMGate::SetState`, filtering redundant transitions and triggering sound `57` on mesh `141`.
#[must_use]
pub const fn transition_gate_state(cur: u8, next: u8, right_idx: i32, now: u32, last_t: u32) -> (u8, u32, bool) {
    if (cur == GATE_STATE_OPEN && next == GATE_STATE_OPENING)
        || (cur == GATE_STATE_CLOSED && next == GATE_STATE_CLOSING)
        || (cur == GATE_STATE_LOCKED && next == GATE_STATE_LOCKING)
    {
        return (cur, last_t, false);
    }
    let snd = right_idx == 141 && (next == GATE_STATE_OPENING || next == GATE_STATE_CLOSING);
    (next, now, snd)
}

/// Output of one per-frame gate open/close interpolation & attribute-mask collision tick (`TMGate::FrameMove`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GateStepOut {
    pub state: u8,
    pub open_angle: f32,
    pub auth: i16,
    pub needs_mask_stamp: bool,
    pub orient_quadrant: i32,
    pub flame_local_height: f32,
    pub out_of_range: bool,
}

/// Interpolates gate swing/drop angle over 1000 ms, distance auto-close (`> 33m`), and collision mask flags.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn step_gate_interpolation(
    mut state: u8,
    last_set_time: u32,
    server_time: u32,
    gate_pos: [f32; 2],
    angle: f32,
    item_index: i16,
    mut auth: i16,
    target_pos: Option<[f32; 2]>,
) -> GateStepOut {
    let mut out_of_range = false;
    if let Some([tx, ty]) = target_pos
        && ((tx - 33.0) > gate_pos[0]
            || gate_pos[0] > (tx + 33.0)
            || (ty - 33.0) > gate_pos[1]
            || gate_pos[1] > (ty + 33.0))
    {
        state = GATE_STATE_CLOSED;
        auth = 0;
        out_of_range = true;
    }
    let dt = server_time.wrapping_sub(last_set_time);
    let open_angle = match state {
        GATE_STATE_OPEN => FRAC_PI_2,
        GATE_STATE_OPENING => {
            if dt > 1000 {
                state = GATE_STATE_OPEN;
                FRAC_PI_2
            } else {
                ((dt as f32 * 0.001) * PI) * 0.5
            }
        }
        GATE_STATE_CLOSING | GATE_STATE_LOCKING => {
            let a = FRAC_PI_2 - (((dt as f32 * 0.001) * PI) * 0.5);
            if dt > 1000 {
                state = if state == GATE_STATE_CLOSING {
                    GATE_STATE_CLOSED
                } else {
                    GATE_STATE_LOCKED
                };
                0.0
            } else {
                a
            }
        }
        _ => 0.0,
    };
    GateStepOut {
        state,
        open_angle,
        auth,
        needs_mask_stamp: auth == 0 && item_index > 0,
        orient_quadrant: (angle / FRAC_PI_2) as i32,
        flame_local_height: -open_angle + 0.2,
        out_of_range,
    }
}

/// Ray-tests a locked/interactive gate's vertical collision quad (`TMGate::IsMouseOver`).
#[must_use]
pub fn hit_test_gate_ray(
    profile: &GateProfile,
    state: u8,
    gate_pos_xyz: [f32; 3],
    angle: f32,
    ray_orig: [f32; 3],
    ray_dir: [f32; 3],
) -> bool {
    if (989..=992).contains(&profile.right_index)
        || profile.right_index == 1749
        || profile.std_plus.abs() < 0.01
        || (state != GATE_STATE_LOCKED && profile.right_index != 2784)
    {
        return false;
    }
    let x_plus = if profile.right_index == 2784 { 1.3 } else { 0.0 };
    let t_angle = (angle / FRAC_PI_2) as i32;
    let [gx, gy, gz] = gate_pos_xyz;
    let (v0, v1, v2, v3) = if t_angle == 0 || t_angle == 2 {
        (
            [gx - profile.std_minus, gy + 2.0, gz],
            [gx + profile.std_plus, gy + 2.0, gz],
            [gx - profile.std_minus, gy, gz],
            [gx + profile.std_plus, gy, gz],
        )
    } else {
        (
            [gx + x_plus, gy + 2.0, gz - profile.rot_minus],
            [gx + x_plus, gy + 2.0, gz + profile.rot_plus],
            [gx + x_plus, gy, gz - profile.rot_minus],
            [gx + x_plus, gy, gz + profile.rot_plus],
        )
    };
    intersect_tri_barycentric(v0, v2, v1, ray_orig, ray_dir).is_some()
        || intersect_tri_barycentric(v2, v3, v1, ray_orig, ray_dir).is_some()
}

/// Tree skin-mesh look resolution `(skin_mesh_type, mesh0, skin0)` (`TMTree::InitLook`).
#[must_use]
pub const fn resolve_tree_look(obj_type: i32, spring_tree: bool) -> (i32, u16, u16) {
    let skin_type = if obj_type >= 331 && obj_type <= 342 {
        (obj_type - 331) / 2 + 63
    } else if obj_type >= 351 && obj_type <= 400 {
        (obj_type - 351) / 2 + 71
    } else {
        0
    };
    if spring_tree && !matches!(obj_type, 81 | 354 | 359 | 369 | 371 | 377 | 378) {
        return (87, 0, 0);
    }
    let (mesh0, skin0) = match obj_type {
        342 | 362 => (1, 0),
        354 | 361 | 373 | 375 | 377 => (0, 1),
        _ => (0, 0),
    };
    (if skin_type < 0 { 0 } else { skin_type }, mesh0, skin0)
}

/// Resolves dynamic war-clan banner tree replacement (`354` / `377` / `378`) in field scenes (`TMTree.cpp:49-75`).
#[must_use]
pub const fn resolve_war_clan_tree_type(is_field_scene: bool, obj_type: u32, war_clan: i8) -> Option<u32> {
    if !is_field_scene || !matches!(obj_type, 354 | 377 | 378) {
        return None;
    }
    let target = match war_clan {
        7 => 378,
        8 => 377,
        _ => 354,
    };
    if target != obj_type { Some(target) } else { None }
}

/// Evaluated tree alpha-test threshold, diffuse/emissive lighting, and falling-leaf trigger (`TMTree::FrameMove`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TreeFrameOut {
    pub alpha_ref: u32,
    pub diffuse_rgb: [f32; 3],
    pub emissive_rgb: [f32; 3],
    pub spawn_leaf: bool,
    pub leaf_height_offset: f32,
    pub leaf_color: u32,
}

/// Evaluates tree lighting, alpha reference, and 1000 ms falling-leaf cooldown (`TMTree.cpp:126` underflow fixed).
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn evaluate_tree_frame(
    obj_type: u32,
    skin_mesh_type: i32,
    bit_count: u32,
    anim_offset: u32,
    server_time: u32,
    last_leaf_time: u32,
    ground_rgb: [f32; 3],
    light_rgb: [f32; 3],
    back_light_rgb: [f32; 3],
) -> TreeFrameOut {
    let diffuse_rgb = [
        ground_rgb[0] * 0.4 + light_rgb[0] * 0.6,
        ground_rgb[1] * 0.4 + light_rgb[1] * 0.6,
        ground_rgb[2] * 0.4 + light_rgb[2] * 0.6,
    ];
    let emissive_rgb = if skin_mesh_type == 87 {
        [1.0, 0.9, 0.9]
    } else {
        [
            back_light_rgb[0] * 0.4 + diffuse_rgb[0] * 0.4,
            back_light_rgb[1] * 0.4 + diffuse_rgb[0] * 0.4,
            back_light_rgb[2] * 0.4 + diffuse_rgb[0] * 0.4,
        ]
    };
    const LEAF_H: [f32; 3] = [1.6, 1.4, 1.4];
    const LEAF_C: [u32; 3] = [0x0000_8822, 0x0088_4400, 0x0077_0000];
    let in_window = (363..=367).contains(&obj_type) && anim_offset > 6 && anim_offset < 12;
    let slot = if (363..=367).contains(&obj_type) {
        ((obj_type - 363) >> 1).min(2) as usize
    } else {
        0
    };
    TreeFrameOut {
        alpha_ref: if bit_count == 32 { 0xAA } else { 0xFF },
        diffuse_rgb,
        emissive_rgb,
        spawn_leaf: in_window && server_time.wrapping_sub(last_leaf_time) > 1000,
        leaf_height_offset: LEAF_H[slot],
        leaf_color: LEAF_C[slot],
    }
}
