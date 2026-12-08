//! Frame-offset sound event resolver (`TMHuman::AnimationFrame` in
//! `client/src/entities/TMHuman_Animation.cpp:784-1095`).

use crate::motion_fsm::{MOTION_ATTACK01, MOTION_ATTACK06, MOTION_DIE, MOTION_RUN, MOTION_STRIKE, MOTION_WALK};

/// C-compatible input snapshot for `TMHuman::AnimationFrame` sound trigger lookup.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AniFrameSoundInput {
    pub motion: i32,
    pub frame_offset: u32,
    pub skin_mesh_type: i32,
    pub class_id: i32,
    pub walk_snd_index: i32,
    pub pos_x: f32,
    pub pos_y: f32,
    pub scale: f32,
    pub table_base_sound: i32,
    pub face_mesh: i16,
    pub head_mesh: i16,
    pub is_focused: u8,
    pub hide: u8,
    pub in_water: u8,
    pub reserved: u8,
}

/// Resolves the effective terrain footstep surface index (`4` in water, `83`/`82` in
/// Noatun/castle bridge tiles `x >> 7 in 27..31, y >> 7 in 21..25`).
///
/// # Examples
///
/// ```
/// use tmclient_entities::anisound_table::resolve_zone_walk_sound;
///
/// assert_eq!(resolve_zone_walk_sound(8, 3600.0, 2800.0, false), 83);
/// assert_eq!(resolve_zone_walk_sound(8, 3600.0, 2800.0, true), 4);
/// ```
#[inline]
pub fn resolve_zone_walk_sound(walk_snd_index: i32, pos_x: f32, pos_y: f32, in_water: bool) -> i32 {
    if in_water {
        return 4;
    }
    let tx = if pos_x.is_finite() { (pos_x as i32) >> 7 } else { 0 };
    let ty = if pos_y.is_finite() { (pos_y as i32) >> 7 } else { 0 };
    if tx > 26 && tx < 31 && ty > 20 && ty < 25 {
        if walk_snd_index == 8 {
            return 83;
        }
        if walk_snd_index == 9 {
            return 82;
        }
    }
    walk_snd_index
}

fn skin31_gallop_sound(frame_offset: u32, walk_idx: i32) -> Option<i32> {
    if frame_offset < 2 {
        Some(match walk_idx {
            1 => 184,
            8 => 198,
            82 => 354,
            83 => 350,
            _ => 192,
        })
    } else if (5..7).contains(&frame_offset) {
        Some(match walk_idx {
            1 => 185,
            8 => 199,
            82 => 355,
            83 => 351,
            _ => 193,
        })
    } else if (11..13).contains(&frame_offset) {
        Some(match walk_idx {
            1 => 196,
            8 => 180,
            82 => 356,
            83 => 352,
            _ => 194,
        })
    } else if (13..15).contains(&frame_offset) {
        Some(match walk_idx {
            1 => 197,
            8 => 181,
            82 => 357,
            83 => 353,
            _ => 195,
        })
    } else {
        None
    }
}

/// Resolves the sound effect ID triggered on `inp.frame_offset` (`m_dwOffset`) during
/// footsteps, `STRIKE`, `DIE`, or monster `ATTACK01..=ATTACK06`.
///
/// # Examples
///
/// ```
/// use tmclient_entities::anisound_table::{AniFrameSoundInput, lookup_frame_sound};
/// use tmclient_entities::motion_fsm::{MOTION_DIE, MOTION_RUN};
///
/// let mut walk = AniFrameSoundInput::default();
/// walk.motion = MOTION_RUN;
/// walk.frame_offset = 1;
/// walk.skin_mesh_type = 31;
/// walk.walk_snd_index = 8;
/// walk.is_focused = 1;
/// assert_eq!(lookup_frame_sound(&walk), Some(198));
///
/// let mut die = AniFrameSoundInput::default();
/// die.motion = MOTION_DIE;
/// die.frame_offset = 6;
/// die.skin_mesh_type = 2;
/// die.face_mesh = 8;
/// die.table_base_sound = 150;
/// assert_eq!(lookup_frame_sound(&die), Some(263));
/// ```
pub fn lookup_frame_sound(inp: &AniFrameSoundInput) -> Option<i32> {
    if inp.motion == MOTION_WALK || inp.motion == MOTION_RUN {
        if inp.class_id == 45 || inp.hide != 0 {
            return None;
        }
        let walk_idx = resolve_zone_walk_sound(inp.walk_snd_index, inp.pos_x, inp.pos_y, inp.in_water != 0);
        if walk_idx != 4 && inp.skin_mesh_type == 31 && inp.is_focused != 0 {
            return skin31_gallop_sound(inp.frame_offset, walk_idx);
        }
        let step = if inp.frame_offset < 2 {
            0
        } else if (7..9).contains(&inp.frame_offset) {
            1
        } else {
            return None;
        };
        if inp.skin_mesh_type == 20 && (inp.head_mesh == 0 || inp.head_mesh == 2) && inp.motion == MOTION_RUN {
            return Some(inp.table_base_sound);
        }
        if inp.skin_mesh_type == 39 && inp.motion == MOTION_RUN {
            return Some(inp.table_base_sound);
        }
        if inp.class_id == 33 {
            return Some(148);
        }
        if inp.skin_mesh_type == 40 {
            return Some(inp.table_base_sound);
        }
        if inp.is_focused != 0 {
            return Some(2 * walk_idx + 182 + step);
        }
        return None;
    }

    let skin = inp.skin_mesh_type;
    let cls = inp.class_id;
    let face = inp.face_mesh;
    let small_mount = inp.scale.is_finite() && inp.scale < 0.6;

    if inp.motion == MOTION_STRIKE && inp.frame_offset < 2 {
        let mut snd = inp.table_base_sound;
        if skin == 2 && cls == 25 {
            snd += 10;
        } else if skin == 2 && (face == 5 || face == 6) {
            snd = 223;
        } else if (skin == 4 && face == 3) || (skin == 3 && face == 1) {
            snd += 4;
        } else if skin == 21 && face >= 2 {
            snd += 171;
        } else if skin == 20 && (face == 4 || face == 7) && small_mount {
            snd = 208;
        } else if skin == 2 && (7..=9).contains(&face) {
            snd = 261;
        } else if cls == 35 {
            snd -= 89;
        } else if cls == 34 {
            snd = 258;
        } else if (cls == 30 && face == 4) || (cls == 33 && face == 1) {
            snd = 265;
        } else if cls == 60 {
            snd = 364;
        }
        if cls == 4 && face == 15 {
            snd = 312;
        }
        return Some(snd);
    }

    if inp.motion == MOTION_DIE && (5..7).contains(&inp.frame_offset) {
        let mut snd = inp.table_base_sound;
        if skin == 2 && cls == 25 {
            snd += 10;
        } else if skin == 2 && (face == 5 || face == 6) {
            snd = 224;
        } else if (skin == 4 && face == 3) || (skin == 3 && face == 1) {
            snd += 4;
        } else if skin == 21 && face >= 2 {
            snd += 171;
        } else if skin == 20 && (face == 4 || face == 7) && small_mount {
            snd = 209;
        } else if skin == 2 && (face == 7 || face == 9) {
            snd = 262;
        } else if skin == 2 && face == 8 {
            snd = 263;
        } else if cls == 34 {
            snd = 259;
        } else if cls == 35 {
            snd -= 89;
        } else if cls == 36 || cls == 37 {
            snd = 264;
        } else if cls == 39 || (cls == 30 && face == 4) || (cls == 33 && face == 1) {
            snd = 268;
        } else if cls == 60 {
            snd = 365;
        }
        if cls == 4 && face == 15 {
            snd = 299;
        }
        return Some(snd);
    }

    if (MOTION_ATTACK01..=MOTION_ATTACK06).contains(&inp.motion) && (6..8).contains(&inp.frame_offset) {
        if skin == 0 || skin == 1 {
            return if cls == 60 { Some(363) } else { None };
        }
        let mut snd = inp.table_base_sound;
        if skin == 2 && cls == 25 {
            snd += 10;
        } else if skin == 2 && face == 4 {
            snd = 226;
        } else if skin == 2 && (face == 5 || face == 6) {
            snd = 222;
        } else if (skin == 4 && face == 3) || (skin == 3 && face == 1) {
            snd += 4;
        } else if skin == 21 && face >= 2 {
            snd += 171;
        } else if skin == 20 && (face == 4 || face == 7) && small_mount {
            snd = 208;
        } else if skin == 2 && (7..=9).contains(&face) {
            snd = 201;
        } else if cls == 35 {
            snd -= 89;
        } else if (cls == 30 && face == 4) || (cls == 33 && face == 1) {
            snd = 265;
        }
        return Some(snd);
    }

    None
}
