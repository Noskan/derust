//! Pure `#![forbid(unsafe_code)]` resolver for `+9..+15`, Anct, Legend, ColorEffect
//! (`116..=125`), and GodCos weapon/armor refine glow textures and colors, plus safe
//! bone-slot clamping (`0..11`), skill cooldown index guards (`0..248`), and monster/boss
//! eye-fire & breath particle emitters (`TMHuman_Effects.cpp` & `TMHuman.cpp`).
//!
//! ## Latent C++ Bugs Eliminated
//!
//! - **Signed negative `sEffectIndex` OOB** (`TMHuman_Effects.cpp:460`): signed `short`
//!   checked only `< 248`, writing negative indices before `m_dwSkillLastTime[248]`.
//! - **Rider motion `+ 24` OOB** (`TMHuman_Effects.cpp:2118`): `(int)m_eMotion + 24`
//!   overflowed `dwAniTable[56]` when `m_eMotion >= 32`.
//! - **Unreachable Ice Golem emitter** (`TMHuman_Effects.cpp:3082-3095`): `FaceSkin == 2`
//!   was nested inside `FaceMesh == 1 && !FaceSkin`, silencing snow particles.

pub use crate::human_emitters::{
    CLASS39_BONE_SLOTS, EyeFireSetupInput, EyeFireSetupOutput, MonsterBreathInput, MonsterBreathOutput,
    SKULL_BONE_SLOTS, resolve_eye_fire_setup, resolve_monster_breath,
};

/// Number of bone attachment slots in `TMObject::m_vecTempPos[11]`.
pub const MAX_BONE_TEMP_POS: usize = 11;

/// Length of `TMFieldScene::m_dwSkillLastTime[248]`.
pub const MAX_SKILL_LAST_TIME: usize = 248;

/// Length of `g_MobAniTable[skin].dwAniTable[56]`.
pub const MAX_MOB_ANI_MOTIONS: usize = 56;

/// Input parameters for `+9..+15`, Anct, Legend, ColorEffect, and GodCos refine glow resolution.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RefineAuraInput {
    /// Raw item/part sanctification level (`0..=15`, covering `+9..+15` celestial tiers).
    pub sanc_level: u8,
    /// Item legend/grade code (`0`, `4`, `5..=8` Anct, `9..=12` TenColor, `116..=125` dye).
    pub legend_type: u8,
    /// Explicit dye color-effect override (`116..=125` from `BASE_GetItemColorEffect`, else `0`).
    pub color_effect: u8,
    /// `1` when resolving a mount skin mesh (`+440` base), `0` for character equipment (`+233` base).
    pub is_mount: u8,
    /// `1` when celestial/god costume (`m_cGodCos`) aura is active.
    pub god_cos: u8,
    /// `1` when entity is stealthed (`m_cHide != 0`) or shadow-form (`m_cShadow == 1`).
    pub is_shadow_or_hidden: u8,
    /// Explicit C ABI alignment padding.
    pub reserved: [u8; 2],
}

/// Resolved multi-texture Stage-1 effect index and ARGB aura tint for an equipment part.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RefineAuraOutput {
    /// Effect texture ID for `GetEffectTexture(..., 10000)`, or `-1` when disabled.
    pub effect_tex_index: i32,
    /// Canonical ARGB aura glow color representing the refine tier (`+9..+15` / Anct / GodCos).
    pub glow_argb: u32,
    /// Effective sanc tier clamped for multi-texture tables (`0` when hidden).
    pub effective_sanc: u8,
    /// Effective legend tier after applying `116..=125` `color_effect` override.
    pub effective_legend: u8,
    /// `1` when Stage-1 multi-texture glow pass is enabled, `0` otherwise.
    pub enable_multi_tex: u8,
    /// `1` when `D3DTOP_MODULATE2X` overbright stage op applies (`+7..+15` or grade `4`).
    pub modulate_2x: u8,
}

/// Clamps any bone index strictly into `0..MAX_BONE_TEMP_POS` (`0..11`).
///
/// # Examples
///
/// ```
/// use tmclient_entities::human_auras::clamp_bone_slot;
/// assert_eq!(clamp_bone_slot(-3), 0);
/// assert_eq!(clamp_bone_slot(9), 9);
/// assert_eq!(clamp_bone_slot(42), 10);
/// ```
#[must_use]
pub fn clamp_bone_slot(index: i32) -> usize {
    index.clamp(0, (MAX_BONE_TEMP_POS - 1) as i32) as usize
}

/// Validates a signed `sEffectIndex` against `0..MAX_SKILL_LAST_TIME` (`0..248`), fixing
/// the negative signed `short` OOB array write in `TMHuman_Effects.cpp:460`.
///
/// # Examples
///
/// ```
/// use tmclient_entities::human_auras::guard_skill_effect_index;
/// assert_eq!(guard_skill_effect_index(-1), None);
/// assert_eq!(guard_skill_effect_index(248), None);
/// assert_eq!(guard_skill_effect_index(37), Some(37));
/// ```
#[must_use]
pub fn guard_skill_effect_index(effect_index: i16) -> Option<usize> {
    if (0..(MAX_SKILL_LAST_TIME as i16)).contains(&effect_index) {
        Some(effect_index as usize)
    } else {
        None
    }
}

/// Computes the mounted rider animation slot `(motion + 24)` safely clamped to `0..56`,
/// fixing the OOB read past `dwAniTable[56]` in `TMHuman_Effects.cpp:2118`.
#[must_use]
pub fn guard_mount_rider_motion(motion: i32) -> usize {
    motion.saturating_add(24).clamp(0, (MAX_MOB_ANI_MOTIONS - 1) as i32) as usize
}

/// Resolves `+9..+15`, Anct (`5..=8`), TenColor (`9..=12`), ColorEffect (`116..=125`), and
/// `GodCos` refine multi-texture IDs and canonical ARGB glow colors.
///
/// # Examples
///
/// ```
/// use tmclient_entities::human_auras::{RefineAuraInput, resolve_refine_aura};
///
/// let out = resolve_refine_aura(&RefineAuraInput {
///     sanc_level: 15,
///     ..RefineAuraInput::default()
/// });
/// assert_eq!(out.effect_tex_index, 456);
/// assert_eq!(out.enable_multi_tex, 1);
/// assert_eq!(out.modulate_2x, 1);
/// ```
#[must_use]
pub fn resolve_refine_aura(inp: &RefineAuraInput) -> RefineAuraOutput {
    if inp.is_shadow_or_hidden != 0 {
        return RefineAuraOutput {
            effect_tex_index: -1,
            ..RefineAuraOutput::default()
        };
    }
    let eff_leg = if (116..=125).contains(&inp.color_effect) {
        inp.color_effect
    } else {
        inp.legend_type
    };
    let sanc = inp.sanc_level.min(15);
    let enable = sanc > 0 || (4..=8).contains(&eff_leg);
    if !enable {
        return RefineAuraOutput {
            effect_tex_index: -1,
            glow_argb: if inp.god_cos != 0 { 0xFFFF_D700 } else { 0 },
            effective_legend: eff_leg,
            ..RefineAuraOutput::default()
        };
    }

    let clamped = i32::from(sanc.min(12));
    let (tex_idx, base_glow) = if eff_leg == 4 {
        (179 + clamped, 0xFFFF_D060_u32)
    } else if (5..=8).contains(&eff_leg) {
        const ANCT_BASE: [i32; 4] = [153, 166, 246, 260];
        const ANCT_COL: [u32; 4] = [0xFF66_DDFF, 0xFF44_FF88, 0xFFFF_6688, 0xFFCC_66FF];
        let idx = usize::from(eff_leg - 5);
        (ANCT_BASE[idx] + clamped, ANCT_COL[idx])
    } else if (116..=125).contains(&eff_leg) && sanc > 0 {
        const DYE_BASE: [i32; 10] = [275, 288, 301, 314, 327, 340, 353, 366, 425, 392];
        const DYE_COL: [u32; 10] = [
            0xFFFF_4444,
            0xFF44_88FF,
            0xFF44_FF66,
            0xFFFF_DD44,
            0xFFCC_66FF,
            0xFF44_FFFF,
            0xFFFF_8844,
            0xFFFF_EEFF,
            0xFF88_FFCC,
            0xFFFF_66AA,
        ];
        let idx = usize::from(eff_leg - 116);
        (DYE_BASE[idx] + clamped - 1, DYE_COL[idx])
    } else if (9..=12).contains(&eff_leg) {
        const TEN_BASE: [i32; 4] = [153, 166, 246, 440];
        const TEN_COL: [u32; 4] = [0xFF88_EEFF, 0xFF66_FFAA, 0xFFFF_88AA, 0xFFFF_EE88];
        let idx = usize::from(eff_leg - 9);
        (TEN_BASE[idx] + clamped, TEN_COL[idx])
    } else {
        let tex = if sanc >= 13 {
            456
        } else if inp.is_mount != 0 {
            440 + i32::from(sanc)
        } else {
            233 + i32::from(sanc)
        };
        let tier_col = match sanc {
            15 => 0xFFFF_F4AA,
            13..=14 => 0xFFFF_AA44,
            11..=12 => 0xFFCC_66FF,
            10 => 0xFF55_CCFF,
            9 => 0xFFAA_DDFF,
            7..=8 => 0xFF88_AAEE,
            _ => 0xFF66_7799,
        };
        (tex, tier_col)
    };

    let mod2x = eff_leg == 4 || (sanc >= 7 && !(5..=8).contains(&eff_leg) && !(116..=125).contains(&eff_leg));
    RefineAuraOutput {
        effect_tex_index: tex_idx,
        glow_argb: if inp.god_cos != 0 { 0xFFFF_D700 } else { base_glow },
        effective_sanc: sanc,
        effective_legend: eff_leg,
        enable_multi_tex: 1,
        modulate_2x: u8::from(mod2x),
    }
}
