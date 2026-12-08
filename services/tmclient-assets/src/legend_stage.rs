//! Pure multi-texture stage state resolver for sanc/legend/dye sheen effects
//! (`TMMesh::RenderForUI` and `CMesh::RenderMesh`).
//!
//! Unifies 300+ lines of duplicated effect texture base index and Direct3D9
//! `D3DTSS_COLOROP` / `D3DTSS_ALPHAOP` stage calculations into one deterministic kernel.

/// Computed Direct3D9 stage-0 and stage-1 multi-texture configuration for equipment sheen.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegendStageDecision {
    /// Whether multi-texture sheen rendering is active on stage 1.
    pub enabled: bool,
    /// Effect texture slot index in `EffectTextureList.bin` (`-1` if disabled).
    pub effect_texture_index: i32,
    /// `D3DTSS_COLOROP` for texture stage `0`.
    pub stage0_color_op: u32,
    /// `D3DTSS_COLOROP` for texture stage `1`.
    pub stage1_color_op: u32,
    /// Whether `D3DRS_ALPHATESTENABLE` should be forced off (`true` on dye/celestial coats).
    pub disable_alpha_test: bool,
}

#[inline]
const fn dye_base_index(legend_type: i16) -> Option<i32> {
    match legend_type {
        116 => Some(275),
        117 => Some(288),
        118 => Some(301),
        119 => Some(314),
        120 => Some(327),
        121 => Some(340),
        122 => Some(353),
        123 => Some(366),
        124 => Some(425),
        125 => Some(392),
        _ => None,
    }
}

/// Evaluates the secondary sheen effect texture index and Direct3D9 stage color ops
/// for a mesh with `multi_type` (`0..=15` sanc tier), `legend_type` (`0..=12` or `116..=125` dye),
/// `alpha_tag` (`'A'`, `'C'`, `'N'`), `is_mount`, `is_head_or_shield`, and `legacy_low_gpu`.
///
/// # Examples
///
/// ```
/// use tmclient_assets::legend_stage::evaluate_legend_multitex_stage;
///
/// // +9 Celestial armor (multi_type = 9, legend_type = 7) on modern GPU:
/// let st = evaluate_legend_multitex_stage(9, 7, b'A', false, false, false);
/// assert!(st.enabled);
/// assert_eq!(st.effect_texture_index, 246 + 9);
/// assert_eq!((st.stage0_color_op, st.stage1_color_op), (4, 11));
/// ```
pub const fn evaluate_legend_multitex_stage(
    multi_type: i16,
    legend_type: i16,
    alpha_tag: u8,
    is_mount: bool,
    is_head_or_shield: bool,
    legacy_low_gpu: bool,
) -> LegendStageDecision {
    let active = multi_type > 0 || (legend_type >= 4 && legend_type <= 8);
    if !active {
        return LegendStageDecision {
            enabled: false,
            effect_texture_index: -1,
            stage0_color_op: 4, // D3DTOP_MODULATE
            stage1_color_op: 1, // D3DTOP_DISABLE
            disable_alpha_test: false,
        };
    }

    let clamped_multi = if multi_type > 12 {
        12
    } else if multi_type < 0 {
        0
    } else {
        multi_type as i32
    };

    if legend_type == 4 {
        return LegendStageDecision {
            enabled: true,
            effect_texture_index: 179 + clamped_multi,
            stage0_color_op: if legacy_low_gpu { 4 } else { 5 }, // MODULATE vs MODULATE2X
            stage1_color_op: 4,
            disable_alpha_test: false,
        };
    }

    if legend_type > 4 && legend_type <= 8 {
        let base = match legend_type {
            6 => 166,
            7 => 246,
            8 => 260,
            _ => 153,
        };
        let s1 = if legacy_low_gpu {
            7 // D3DTOP_ADD
        } else if alpha_tag == b'C' {
            18 // D3DTOP_MODULATEALPHA_ADDCOLOR
        } else {
            11 // D3DTOP_ADDSMOOTH
        };
        return LegendStageDecision {
            enabled: true,
            effect_texture_index: base + clamped_multi,
            stage0_color_op: 4,
            stage1_color_op: s1,
            disable_alpha_test: false,
        };
    }

    if let Some(base) = dye_base_index(legend_type)
        && clamped_multi > 0
    {
        let (s0, s1) = if legacy_low_gpu {
            (4, 7)
        } else if is_head_or_shield {
            (2, 8) // SELECTARG1 + ADDSIGNED
        } else {
            (24, 4) // DOTPRODUCT3/LERP + MODULATE
        };
        return LegendStageDecision {
            enabled: true,
            effect_texture_index: base + clamped_multi - 1,
            stage0_color_op: s0,
            stage1_color_op: s1,
            disable_alpha_test: true,
        };
    }

    if legend_type >= 9 && legend_type <= 12 {
        let base = match legend_type {
            10 => 166,
            11 => 246,
            12 => 440,
            _ => 153,
        };
        let s0 = if legacy_low_gpu || clamped_multi < 7 { 4 } else { 5 };
        let s1 = if legacy_low_gpu {
            7
        } else if alpha_tag == b'C' {
            18
        } else {
            11
        };
        return LegendStageDecision {
            enabled: true,
            effect_texture_index: base + clamped_multi,
            stage0_color_op: s0,
            stage1_color_op: s1,
            disable_alpha_test: false,
        };
    }

    // Standard sanc (+1..+15) sheen
    let raw_multi = if multi_type < 0 { 0 } else { multi_type as i32 };
    let eff_idx = if legacy_low_gpu {
        233 + raw_multi
    } else if raw_multi >= 13 {
        456
    } else if is_mount {
        440 + raw_multi
    } else {
        233 + raw_multi
    };
    let s0 = if legacy_low_gpu || raw_multi < 7 { 4 } else { 5 };
    let s1 = if legacy_low_gpu {
        7
    } else if alpha_tag == b'C' {
        18
    } else {
        11
    };
    LegendStageDecision {
        enabled: true,
        effect_texture_index: eff_idx,
        stage0_color_op: s0,
        stage1_color_op: s1,
        disable_alpha_test: false,
    }
}
