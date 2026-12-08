//! Pure `#![forbid(unsafe_code)]` dropped ground item mesh pose, Stage-1 multi-texture
//! glow index, crystal mesh color, ray-pick bounds, and material emissive resolver (`TMItem.cpp`).

use core::f32::consts::FRAC_PI_2;

/// Input parameters for `TMItem::Render`, `TMItem::FrameMove` material emissive, and `IsMouseOver`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GroundItemRenderInput {
    /// `m_dwObjType` (`BASE_GetMeshIndex`).
    pub obj_type: u32,
    /// `g_pItemList[sIndex].nIndexMesh`.
    pub mesh_index: i32,
    /// `g_pItemList[sIndex].nIndexTexture`.
    pub texture_index: i32,
    /// Terrain `GroundGetColor` RGB (`[r, g, b]`).
    pub ground_rgb: [f32; 3],
    /// `m_stItem.sIndex`.
    pub item_index: i16,
    /// `m_nItemType`.
    pub item_type: i16,
    /// `m_sMultiTexture`.
    pub multi_texture: i16,
    /// `m_sLegendType`.
    pub legend_type: i16,
    /// `BASE_GetItemAbility(&m_stItem, 38)`.
    pub ability_38: i16,
    /// `1` when mouse cursor currently intersects this ground item.
    pub mouse_over: u8,
    /// Explicit C ABI alignment padding.
    pub reserved: u8,
}

/// Resolved mesh pose, Stage-1 glow texture, pick-box radii, and material emissive RGB.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GroundItemRenderOutput {
    /// Pitch/roll axis tilt angle in radians (`+pi/2`, `0.0`, or `-pi/2`).
    pub axis_angle_rad: f32,
    /// Vertical world Y offset added to `m_fHeight`.
    pub height_offset: f32,
    /// Horizontal pick-box half-extent (`fRadius`).
    pub pick_radius_xz: f32,
    /// Vertical pick-box height (`fRadius2`).
    pub pick_radius_y: f32,
    /// Computed `m_Materials.Emissive` `[r, g, b]`.
    pub emissive_rgb: [f32; 3],
    /// Remapped model texture index (handling `nMeshIndex == 27` & `sIndex == 169`).
    pub resolved_tex_index: i32,
    /// Stage-1 effect texture index (`GetEffectTexture(..., 5000)`), or `-1` when disabled.
    pub effect_tex_index: i32,
    /// Vertex diffuse override for crystal meshes `737..=739` (`0` otherwise).
    pub special_mesh_color: u32,
    /// `1` when multi-texture render pass is active.
    pub use_multi_tex: u8,
    /// `1` when `mesh_index` is in `737..=739` (unlit additive crystal mesh branch).
    pub is_special_737_mesh: u8,
    /// Explicit C ABI alignment padding.
    pub reserved: [u8; 2],
}

/// Resolves ground item mesh tilt angle, height offset, Stage-1 glow texture, pick box, and emissive color.
///
/// # Examples
///
/// ```
/// use tmclient_entities::ground_item::{GroundItemRenderInput, resolve_ground_item_render};
///
/// let crystal = resolve_ground_item_render(&GroundItemRenderInput {
///     mesh_index: 738,
///     ..GroundItemRenderInput::default()
/// });
/// assert_eq!(crystal.is_special_737_mesh, 1);
/// assert_eq!(crystal.special_mesh_color, 0xFF33_66FF);
/// ```
#[must_use]
pub fn resolve_ground_item_render(inp: &GroundItemRenderInput) -> GroundItemRenderOutput {
    let idx = inp.item_index;
    if (737..=739).contains(&inp.mesh_index) {
        const CRYSTAL_COL: [u32; 3] = [0xFFFF_4400, 0xFF33_66FF, 0xFF00_FF00];
        return GroundItemRenderOutput {
            pick_radius_xz: 0.6,
            pick_radius_y: 0.7,
            resolved_tex_index: 204,
            effect_tex_index: -1,
            special_mesh_color: CRYSTAL_COL[(inp.mesh_index - 737) as usize],
            is_special_737_mesh: 1,
            ..GroundItemRenderOutput::default()
        };
    }

    let mut axis = FRAC_PI_2;
    let mut h_off = 0.0_f32;
    if matches!(inp.item_type, 4 | 5) || matches!(inp.ability_38, 1 | 2) {
        axis = 0.0;
    }
    if inp.mesh_index == 45
        || matches!(
            idx,
            419 | 420 | 747 | 1727 | 1733..=1736 | 2330..=2449 | 2960..=2999 | 3500..=3502 | 3980..=3999 | 4106..=4109
        )
    {
        axis = 0.0;
    } else if matches!(idx, 1701..=1712 | 5110..=5133 | 3197..=3199 | 4013 | 5137) {
        axis = -FRAC_PI_2;
    } else if idx == 1752 || (1760..=1763).contains(&idx) {
        axis = 0.0;
        h_off = 0.1;
    } else if (1744..=1751).contains(&idx) || (2300..=2329).contains(&idx) {
        axis = 0.0;
        h_off = 0.3;
    } else if matches!(idx, 3443 | 3444 | 5135) {
        axis = 0.0;
        h_off = -0.13;
    } else if idx == 5338 {
        axis = 0.0;
        h_off = -0.15;
    } else if idx == 5134 {
        axis = 0.0;
        h_off = -0.1;
    } else if idx == 3447 || idx == 3448 {
        h_off = -0.1;
    } else if (3140..=3550).contains(&idx) {
        axis = 0.0;
    }
    if inp.obj_type == 405 || inp.obj_type == 1607 {
        axis = 0.0;
    }

    let mut tex = inp.texture_index;
    if inp.mesh_index == 27 {
        if (6..=9).contains(&tex) {
            tex -= 1;
        } else if (11..=17).contains(&tex) {
            tex -= 2;
        } else if tex == 19 {
            tex -= 3;
        } else if tex == 21 || tex == 22 {
            tex -= 4;
        }
    }

    let multi = i32::from(inp.multi_texture.clamp(0, 12));
    let leg = inp.legend_type;
    let use_multi = multi > 0 || (4..=8).contains(&leg);
    let eff_tex = if !use_multi {
        if idx == 169 {
            tex = -4;
        }
        -1
    } else if leg == 4 {
        179 + multi
    } else if (5..=8).contains(&leg) {
        [153, 166, 246, 260][(leg - 5) as usize] + multi
    } else if (9..=12).contains(&leg) {
        [153, 166, 246, 260][(leg - 9) as usize] + multi
    } else if (116..=125).contains(&leg) && multi > 0 {
        [275, 288, 301, 314, 327, 340, 353, 366, 425, 392][(leg - 116) as usize] + multi - 1
    } else {
        233 + multi
    };

    let (rxz, ry) = if (3145..=3149).contains(&idx) {
        (3.0, 3.0)
    } else if inp.obj_type == 1607 {
        (1.0, 0.7)
    } else {
        (0.6, 0.7)
    };

    let emissive = if inp.mouse_over == 1 && !(3145..=3149).contains(&idx) {
        [1.0, 1.0, 1.0]
    } else if idx == 1727 {
        inp.ground_rgb.map(|c| c * 0.4 + 0.6)
    } else if matches!(inp.item_type, 1..=3) {
        inp.ground_rgb.map(|c| c * 0.2 + 0.7)
    } else {
        inp.ground_rgb.map(|c| c * 0.3 + 0.3)
    };

    GroundItemRenderOutput {
        axis_angle_rad: axis,
        height_offset: h_off,
        pick_radius_xz: rxz,
        pick_radius_y: ry,
        emissive_rgb: emissive,
        resolved_tex_index: tex,
        effect_tex_index: eff_tex,
        special_mesh_color: 0,
        use_multi_tex: u8::from(use_multi),
        is_special_737_mesh: 0,
        reserved: [0; 2],
    }
}
