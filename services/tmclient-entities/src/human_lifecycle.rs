//! `#![forbid(unsafe_code)]` `TMHuman` pick-box dimension table, chaos/PK/kingdom ARGB
//! name-color interpolator, per-tick `FrameMove` route/angle/height kinematics, dead
//! corpse sink decay, minimap projection, and mount/mantua rules
//! (`TMHuman.cpp` & `TMHuman_FrameMove.cpp`).

pub use crate::human_frame_step::{HumanFrameStepInput, HumanFrameStepOutput, clamp_route_pair, step_human_frame_move};

/// Capacity of `TMHuman::m_vecPickSize[100]`.
pub const MAX_PICK_SKIN_TYPES: usize = 100;

/// Capacity of `TMHuman::m_vecRouteBuffer[48]`.
pub const MAX_ROUTE_NODES: i32 = 48;

/// Immutable `TMHuman::m_vecPickSize[100]` (`[width_x, height_y]`) for `SkinMeshType 0..100`.
pub const PICK_SIZE_TABLE: [[f32; 2]; MAX_PICK_SKIN_TYPES] = [
    [0.4, 2.0],
    [0.4, 2.0],
    [0.5, 2.0],
    [0.4, 2.0],
    [0.5, 2.0],
    [0.4, 2.5],
    [0.7, 1.0],
    [1.0, 2.0],
    [0.7, 2.0],
    [0.7, 3.2],
    [0.7, 2.0],
    [1.0, 2.5],
    [0.4, 2.0],
    [1.0, 1.0],
    [1.0, 1.0],
    [1.0, 1.0],
    [1.0, 1.0],
    [1.0, 1.0],
    [1.0, 1.0],
    [1.0, 1.0],
    [1.2, 2.2],
    [0.45, 0.9],
    [0.4, 1.3],
    [2.5, 1.5],
    [0.4, 1.0],
    [0.7, 1.0],
    [0.6, 2.5],
    [0.8, 1.0],
    [0.7, 1.0],
    [0.7, 1.0],
    [1.4, 1.2],
    [1.8, 1.5],
    [0.5, 0.2],
    [1.0, 2.5],
    [2.0, 2.0],
    [1.8, 1.8],
    [2.0, 1.8],
    [1.0, 1.0],
    [1.0, 1.8],
    [1.2, 2.2],
    [0.8, 1.0],
    [2.9, 2.5],
    [1.4, 3.0],
    [1.4, 3.2],
    [0.4, 3.5],
    [0.4, 3.5],
    [0.4, 2.1],
    [0.4, 2.8],
    [0.4, 2.5],
    [0.4, 2.0],
    [0.4, 2.0],
    [0.4, 2.0],
    [0.4, 1.0],
    [1.0, 1.0],
    [1.0, 1.0],
    [1.0, 1.0],
    [1.0, 1.0],
    [1.0, 1.0],
    [1.0, 1.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
    [0.0, 0.0],
];

/// Canonical 9-stop PK / Chaos alignment color ramp (`TMHuman::m_dwNameColor[9]`).
pub const NAME_CHAOS_COLORS: [u32; 9] = [
    0xFF00_0000,
    0xFFFF_0000,
    0xFFFF_AA66,
    0xFFFF_FF00,
    0xFFFF_FF99,
    0xFF99_FF99,
    0xFF99_FFFF,
    0xFFFF_FFFF,
    0xFFFF_F6FF,
];

/// Resolved name-label ARGB color and border styling for `TMHuman::UpdateScore`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChaosNameStyle {
    /// Interpolated `0xFFRRGGBB` name color.
    pub color_argb: u32,
    /// Clamped chaos level (`5` when `< 10`, `10..=150` otherwise).
    pub clamped_chaos: u8,
    /// `1` if `m_cBorder` should be forced on (`chaos < 10`), `0` if cleared (`char_id in 1..1000`), `2` keep.
    pub border_action: u8,
    /// `1` when active border clears `m_cSummons = 0`.
    pub clear_summons_if_bordered: u8,
    /// Explicit C ABI alignment padding.
    pub reserved: u8,
}

/// Returns bounds-checked `[width_x, height_y]` pick dimensions (`0..100`) without mutating globals.
///
/// # Examples
///
/// ```
/// use tmclient_entities::human_lifecycle::human_pick_size;
/// assert_eq!(human_pick_size(0, false), [0.4, 2.0]);
/// assert_eq!(human_pick_size(55, true), [0.449, 0.449]);
/// assert_eq!(human_pick_size(120, false), [0.0, 0.0]);
/// ```
#[must_use]
pub fn human_pick_size(skin_mesh_type: i32, single_mesh_55_override: bool) -> [f32; 2] {
    if skin_mesh_type == 55 && single_mesh_55_override {
        return [0.449, 0.449];
    }
    if (0..(MAX_PICK_SKIN_TYPES as i32)).contains(&skin_mesh_type) {
        PICK_SIZE_TABLE[skin_mesh_type as usize]
    } else {
        [0.0, 0.0]
    }
}

/// Resolves PK/Chaos name color (`TMHuman::UpdateScore`) across `NAME_CHAOS_COLORS[9]`.
///
/// # Examples
///
/// ```
/// use tmclient_entities::human_lifecycle::resolve_chaos_name_color;
/// let murderer = resolve_chaos_name_color(5, 100);
/// assert_eq!(murderer.color_argb, 0xFF00_0000);
/// assert_eq!(murderer.border_action, 1);
/// assert_eq!(resolve_chaos_name_color(145, 50).color_argb, 0xFFFF_FFFF);
/// ```
#[must_use]
pub fn resolve_chaos_name_color(chaos_level: u8, char_id: u32) -> ChaosNameStyle {
    if chaos_level < 10 {
        return ChaosNameStyle {
            color_argb: 0xFF00_0000,
            clamped_chaos: 5,
            border_action: 1,
            clear_summons_if_bordered: 1,
            reserved: 0,
        };
    }
    let clamped = chaos_level.min(150);
    let idx = usize::from((clamped - 5) / 20).min(7);
    let pos = f32::from(clamped - (20 * (idx as u8) + 5)) / 20.0;
    let c0 = NAME_CHAOS_COLORS[idx];
    let c1 = NAME_CHAOS_COLORS[idx + 1];
    let lerp = |shift: u32| -> u32 {
        let a = ((c0 >> shift) & 0xFF) as f32;
        let b = ((c1 >> shift) & 0xFF) as f32;
        ((a * (1.0 - pos) + b * pos) as u32) << shift
    };
    let border_action = if (1..1000).contains(&char_id) { 0 } else { 2 };
    ChaosNameStyle {
        color_argb: 0xFF00_0000 | lerp(16) | lerp(8) | lerp(0),
        clamped_chaos: clamped,
        border_action,
        clear_summons_if_bordered: 1,
        reserved: 0,
    }
}

/// Splits a summoned mob name `"MobName^Owner"` at `'^'`, returning the bounded prefix.
#[must_use]
pub fn split_summon_name(raw_bytes: &[u8]) -> Option<&[u8]> {
    let nul_end = raw_bytes.iter().position(|&b| b == 0).unwrap_or(raw_bytes.len());
    let active = &raw_bytes[..nul_end];
    let caret = active.iter().position(|&b| b == b'^')?;
    Some(&active[..caret.min(63)])
}

/// Returns `true` iff a human skin mesh supports cape (`m_pMantua`) rendering, fixing
/// the missing-parentheses operator-precedence bug in `TMHuman::RestoreDeviceObjects`.
#[must_use]
pub fn should_enable_mantua(mantua: i8, skin_mesh_type: i32) -> bool {
    mantua > 0 && matches!(skin_mesh_type, 0..=3 | 8)
}

/// Resolves `(grid_num, texture_index)` for `TMHuman::InitObject_Shade`.
#[must_use]
pub fn resolve_human_shade_spec(skin_mesh_type: i32, helm_mesh: i16, mount: i8) -> Option<(i32, i32)> {
    match skin_mesh_type {
        0..=5 => Some((if mount > 0 { 5 } else { 3 }, 4)),
        6 | 8..=10 | 13..=19 | 21..=23 | 25..=28 | 30 | 31 | 33 | 40 | 41 | 43 => Some((3, 4)),
        7 | 29 => Some((4, 4)),
        11 | 35 | 42 | 39 => Some((6, 4)),
        12 | 24 | 32 => Some((2, 4)),
        20 if helm_mesh == 0 => Some((6, 4)),
        34 | 36 | 44 => Some((8, 4)),
        37 => Some((2, 203)),
        38 => Some((5, 4)),
        _ => None,
    }
}

/// Evaluates `TMHuman::IsMerchant` (`Merchant & 0xF in 1..=14` or NPC shop head IDs).
#[must_use]
pub fn is_merchant_entity(merchant_raw: u8, head_index: i16) -> bool {
    (1..=14).contains(&(merchant_raw & 0xF)) || matches!(head_index, 51 | 54..=57 | 67 | 68)
}

/// Computes `TMHuman::SetCharHeight` scale factor from constitution and level.
#[must_use]
pub fn compute_char_height_scale(char_id: u32, is_selchar: bool, con_stat: f32, level: i32) -> f32 {
    let mut con = if con_stat.is_finite() { con_stat } else { 0.0 };
    let ratio = if char_id < 1000 || is_selchar {
        if con > 500.0 && level < 500 {
            con = 500.0;
        }
        4000.0
    } else {
        2000.0
    };
    ((con / ratio) + 1.0) * 0.9
}

/// Computes `45°` isometric minimap marker coordinates (`TMHuman_FrameMove.cpp:105-120`).
#[must_use]
pub fn compute_minimap_pos(focus_pos: [f32; 2], entity_pos: [f32; 2], minimap_scale: f32) -> [f32; 2] {
    const K: f32 = core::f32::consts::FRAC_1_SQRT_2;
    let base = if minimap_scale < 1.0 { 74.0 } else { 86.0 };
    let fx = focus_pos[0] - entity_pos[0];
    let fy = focus_pos[1] - entity_pos[1];
    let shift = minimap_scale * 120.0;
    [
        (-(K * fx - K * fy) * 2.0 + base) + shift,
        ((K * fx + K * fy) * 2.0 + base) + shift,
    ]
}
