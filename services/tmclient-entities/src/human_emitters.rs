//! Pure `#![forbid(unsafe_code)]` monster/boss/class eye-fire, skull-wing bone attachment,
//! and periodic breath/dust/aura emitter resolvers (`TMHuman_Effects.cpp` & `TMHuman.cpp`).

/// Canonical bone indices used by skull wings (`Class 36/37`) and `Class 38` cape flames.
pub const SKULL_BONE_SLOTS: [u8; 7] = [8, 9, 1, 6, 7, 2, 3];

/// Canonical bone indices used by `Class 39` 4-point fire emitters.
pub const CLASS39_BONE_SLOTS: [u8; 4] = [6, 7, 2, 3];

/// Input descriptor for monster/class eye-fire & bone-wing billboard initialization.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EyeFireSetupInput {
    /// Entity class ID (`m_nClass`).
    pub class_id: i32,
    /// Entity uniform scale (`m_fScale`).
    pub scale: f32,
    /// Current `RenderDevice::m_bDungeon` mode (`2` activates `Class 33` dungeon fire).
    pub dungeon_mode: i32,
    /// `m_stLookInfo.FaceMesh`.
    pub face_mesh: i16,
    /// `m_stLookInfo.FaceSkin`.
    pub face_skin: i16,
    /// `m_stLookInfo.HelmMesh`.
    pub helm_mesh: i16,
    /// `m_stLookInfo.LeftMesh` (`930` switches `Class 38` color and disables `Class 36` rotate bones).
    pub left_mesh: i16,
    /// `m_cMantua` (`> 0` enables `Class 38` cape flames).
    pub mantua: i8,
    /// `m_cLegend` (`4` suppresses Emerald Dragon eye fire).
    pub legend: i8,
    /// Explicit C ABI alignment padding.
    pub reserved: [u8; 2],
}

/// Resolved 7-slot eye-fire / bone-wing emitter configuration.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EyeFireSetupOutput {
    /// Per-slot billboard horizontal/depth scale (`0..7`).
    pub size_x: [f32; 7],
    /// Per-slot billboard vertical scale (`0..7`).
    pub size_y: [f32; 7],
    /// Shared ARGB billboard tint.
    pub color_argb: u32,
    /// Per-slot effect texture ID (`0..7`).
    pub tex_index: [i16; 7],
    /// Per-slot animated flipbook frame count (`1` or `8`).
    pub tex_count: [u8; 7],
    /// Per-slot bone attachment index in `m_vecTempPos[0..11]`.
    pub bone_slot: [u8; 7],
    /// Bitmask (`bit i`) of active emitter slots in `0..7`.
    pub active_mask: u8,
    /// `1` when emitters belong to `m_pEyeFire2` (`Class 16` Emerald Dragon slots `1..=2`), else `0`.
    pub use_secondary_bank: u8,
    /// `-1` unchanged, `0` clear `m_cDodge`, `1` set `m_cDodge = 1`, `2` also spawn 7 `RotateBone`s.
    pub dodge_flag: i8,
    /// Billboard `m_nFade` mode (`0` or `2`).
    pub fade_mode: u8,
}

/// Input state for periodic monster/boss/costume breath, dust, and aura emitters (`RenderEffect_*`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MonsterBreathInput {
    /// Entity class ID (`m_nClass`).
    pub class_id: i32,
    /// Current animation motion (`m_eMotion`).
    pub motion: i32,
    /// Entity uniform scale (`m_fScale`).
    pub scale: f32,
    /// Current renderer FPS (`g_pDevice->m_fFPS`) for Hydra adaptive throttling.
    pub device_fps: f32,
    /// `m_stLookInfo.FaceMesh`.
    pub face_mesh: i16,
    /// `m_stLookInfo.FaceSkin`.
    pub face_skin: i16,
    /// `m_stLookInfo.CoatMesh`.
    pub coat_mesh: i16,
    /// Equipped costume item ID (`4161`/`4162` Rudolph red nose).
    pub costume: i16,
    /// `m_cMantua`.
    pub mantua: i8,
    /// `m_cShadow`.
    pub shadow: i8,
    /// Explicit C ABI alignment padding.
    pub reserved: [u8; 2],
}

/// Resolved periodic particle emission specification (`particle_count == 0` when inactive).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MonsterBreathOutput {
    /// Minimum interval in milliseconds (`0` = emit every frame).
    pub interval_ms: u32,
    /// Base particle lifetime in milliseconds.
    pub lifetime_ms: u32,
    /// Per-particle lifetime increment (`lifetime_ms + i * lifetime_step_ms`).
    pub lifetime_step_ms: u32,
    /// ARGB particle tint.
    pub color_argb: u32,
    /// Base particle scale multiplier.
    pub base_scale: f32,
    /// Vertical world offset added to the bone/entity origin.
    pub y_offset: f32,
    /// Vertical particle drift (`m_fParticleV`).
    pub vel_y: f32,
    /// Effect texture ID (`GetEffectTexture`).
    pub tex_index: i32,
    /// Number of particles to emit per burst (`0` when no emitter matches).
    pub particle_count: u8,
    /// Starting bone index in `m_vecTempPos[0..11]` (`255` = use entity world root).
    pub bone_base_slot: u8,
    /// `1` for `EF_BRIGHT`, `0` for `EF_DEFAULT`.
    pub alpha_bright: u8,
    /// `1` when a ground crater `TMShade` also spawns (`Class 25` ZombieTroll).
    pub spawn_crater: u8,
}

/// Resolves eye-fire and skull/wing bone billboard setup for `TMHuman::InitObject`.
///
/// # Examples
///
/// ```
/// use tmclient_entities::human_auras::{EyeFireSetupInput, resolve_eye_fire_setup};
///
/// let out = resolve_eye_fire_setup(&EyeFireSetupInput {
///     class_id: 16,
///     scale: 1.0,
///     face_mesh: 0,
///     face_skin: 1,
///     ..EyeFireSetupInput::default()
/// });
/// assert_eq!(out.use_secondary_bank, 1);
/// assert_eq!(out.active_mask, 0b0000_0110);
/// ```
#[must_use]
pub fn resolve_eye_fire_setup(inp: &EyeFireSetupInput) -> EyeFireSetupOutput {
    let s = if inp.scale.is_finite() && inp.scale > 0.0 {
        inp.scale
    } else {
        1.0
    };
    let mut out = EyeFireSetupOutput {
        dodge_flag: -1,
        ..EyeFireSetupOutput::default()
    };

    if inp.class_id == 36 || inp.class_id == 37 {
        let skel = match inp.helm_mesh {
            10 => 2_usize,
            11 => 1,
            _ if inp.class_id == 37 => 3,
            _ => 0,
        };
        const COLS: [u32; 4] = [0xFF00_5555, 0xFF88_5500, 0xFF55_0000, 0xFF00_5500];
        const SX: [f32; 7] = [0.2, 0.8, 0.2, 0.6, 0.8, 0.6, 0.8];
        const SY: [f32; 7] = [0.3, 1.0, 0.3, 0.8, 1.0, 0.8, 1.0];
        out.color_argb = COLS[skel];
        if skel == 2 && inp.left_mesh != 930 {
            out.dodge_flag = 2;
        }
        for (k, &bone) in SKULL_BONE_SLOTS.iter().enumerate() {
            if !(k == 2 && (skel == 1 || skel == 2) || k >= 5 && skel != 2) {
                out.active_mask |= 1 << k;
                out.tex_index[k] = 101;
                out.tex_count[k] = 8;
                out.bone_slot[k] = bone;
                out.size_x[k] = SX[k] * s;
                out.size_y[k] = SY[k] * s;
            }
        }
        return out;
    }

    if inp.class_id == 38 && inp.mantua > 0 {
        const SX: [f32; 7] = [0.2, 0.2, 0.8, 0.6, 0.6, 0.8, 0.8];
        const SY: [f32; 7] = [0.3, 0.3, 1.0, 0.8, 0.8, 1.0, 1.0];
        out.color_argb = if inp.left_mesh == 930 { 0xFF00_8855 } else { 0xFF00_5588 };
        out.fade_mode = 2;
        for (k, &bone) in SKULL_BONE_SLOTS.iter().enumerate().skip(1) {
            out.active_mask |= 1 << k;
            out.tex_index[k] = 123;
            out.tex_count[k] = 1;
            out.bone_slot[k] = bone;
            out.size_x[k] = SX[k] * s;
            out.size_y[k] = SY[k] * s;
        }
    } else if inp.class_id == 16 && inp.face_mesh == 0 && inp.face_skin == 1 && inp.legend != 4 {
        out.use_secondary_bank = 1;
        out.color_argb = 0xFF88_FFAA;
        for (slot, bone) in [(1_usize, 8_u8), (2_usize, 9_u8)] {
            out.active_mask |= 1 << slot;
            out.tex_index[slot] = 101;
            out.tex_count[slot] = 8;
            out.bone_slot[slot] = bone;
            out.size_x[slot] = 0.4 * s;
            out.size_y[slot] = 0.4 * s;
        }
    } else if inp.class_id == 39 {
        out.color_argb = 0xFFFF_5500;
        for (k, &bone) in CLASS39_BONE_SLOTS.iter().enumerate() {
            out.active_mask |= 1 << k;
            out.tex_index[k] = if k < 2 { 56 } else { 101 };
            out.tex_count[k] = if k < 2 { 1 } else { 8 };
            out.bone_slot[k] = bone;
            out.size_x[k] = s;
            out.size_y[k] = s;
        }
    } else if inp.class_id == 32 && inp.face_mesh == 2 {
        out.color_argb = 0xFFAA_8800;
        for k in 0..6_usize {
            out.active_mask |= 1 << k;
            out.tex_index[k] = 11;
            out.tex_count[k] = 8;
            out.bone_slot[k] = k as u8;
            out.size_x[k] = 1.2 * s;
            out.size_y[k] = 1.8 * s;
        }
    } else if inp.class_id == 33 && inp.face_mesh == 1 && inp.dungeon_mode == 2 {
        out.color_argb = 0xFFFF_5500;
        out.fade_mode = 2;
        for k in 0..7_usize {
            out.active_mask |= 1 << k;
            out.tex_index[k] = 101;
            out.tex_count[k] = 8;
            out.bone_slot[k] = k as u8;
            out.size_x[k] = 2.0 * s;
            out.size_y[k] = 3.0 * s;
        }
    } else if inp.class_id == 34 || inp.class_id == 23 || (inp.class_id == 21 && inp.face_mesh == 10) {
        let (cnt, tex, col, dodge) = if inp.class_id == 23 {
            (2_usize, 71_i16, 0xFF33_FF66_u32, 0_i8)
        } else if inp.class_id == 21 {
            (1, 60, 0xFFEE_8800, 1)
        } else {
            (1, 71, 0xFFFF_AAFF, 1)
        };
        out.color_argb = col;
        out.dodge_flag = dodge;
        for k in 0..cnt {
            out.active_mask |= 1 << k;
            out.tex_index[k] = tex;
            out.tex_count[k] = 1;
            out.bone_slot[k] = k as u8;
            out.size_x[k] = 1.0;
            out.size_y[k] = 1.0;
        }
    } else if inp.class_id == 29 && inp.face_mesh == 1 {
        out.active_mask = 1;
        out.color_argb = 0xFFFF_00FF;
        out.tex_index[0] = 71;
        out.tex_count[0] = 1;
        out.size_x[0] = 1.0;
        out.size_y[0] = 1.0;
    }
    out
}

/// Resolves periodic monster/boss/costume breath and aura emission parameters (`RenderEffect_*`),
/// fixing the unreachable Ice Golem (`Class 32, FaceMesh == 1, FaceSkin == 2`) snow emitter.
#[must_use]
pub fn resolve_monster_breath(inp: &MonsterBreathInput) -> MonsterBreathOutput {
    let s = if inp.scale.is_finite() && inp.scale > 0.0 {
        inp.scale
    } else {
        1.0
    };
    if inp.class_id == 32 && inp.face_mesh == 1 && (inp.face_skin == 0 || inp.face_skin == 2) {
        let is_ice = inp.face_skin == 2;
        return MonsterBreathOutput {
            interval_ms: if is_ice { 600 } else { 500 },
            lifetime_ms: 3000,
            color_argb: if is_ice { 0xAAFF_FFFF } else { 0xFFFF_FFFF },
            base_scale: if is_ice { 0.3 * s + 0.1 } else { s + 0.1 },
            vel_y: if is_ice { -1.0 } else { 0.0 },
            tex_index: if is_ice { 152 } else { 119 },
            particle_count: 6,
            ..MonsterBreathOutput::default()
        };
    }
    if inp.class_id == 16 && (inp.face_mesh == 6 || (inp.face_mesh == 0 && inp.face_skin == 1)) {
        let bone_dragon = inp.face_mesh == 6;
        return MonsterBreathOutput {
            interval_ms: 300,
            lifetime_ms: 2500,
            color_argb: if bone_dragon { 0xFF00_AA66 } else { 0xFFAA_AAAA },
            base_scale: (if bone_dragon { 1.5 } else { 0.1 }) * s,
            particle_count: if bone_dragon { 7 } else { 1 },
            bone_base_slot: u8::from(bone_dragon),
            alpha_bright: 1,
            ..MonsterBreathOutput::default()
        };
    }
    if inp.class_id == 23 {
        let interval = match inp.device_fps {
            f if f < 10.0 => 1000,
            f if f < 20.0 => 600,
            f if f < 30.0 => 300,
            _ => 100,
        };
        return MonsterBreathOutput {
            interval_ms: interval,
            lifetime_ms: 1500,
            lifetime_step_ms: 400,
            color_argb: 0xFF33_FF66,
            base_scale: 0.1,
            particle_count: 2,
            alpha_bright: 1,
            ..MonsterBreathOutput::default()
        };
    }
    if inp.class_id == 25 && ((inp.face_mesh == 3 && inp.face_skin == 8) || inp.face_mesh == 12) {
        return MonsterBreathOutput {
            interval_ms: 1000,
            lifetime_ms: 2400,
            lifetime_step_ms: 600,
            color_argb: 0xFFFF_FFFF,
            base_scale: 1.2 * s,
            y_offset: 1.6 * s,
            vel_y: -2.0,
            tex_index: 89,
            particle_count: 2,
            bone_base_slot: 255,
            spawn_crater: 1,
            ..MonsterBreathOutput::default()
        };
    }
    if inp.costume == 4161 || inp.costume == 4162 {
        return MonsterBreathOutput {
            interval_ms: 800,
            lifetime_ms: 200,
            color_argb: 0xFFFF_5500,
            base_scale: 0.1,
            tex_index: 56,
            particle_count: 1,
            bone_base_slot: 10,
            alpha_bright: 1,
            ..MonsterBreathOutput::default()
        };
    }
    MonsterBreathOutput::default()
}
