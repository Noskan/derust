//! Pure ground object classifiers, house type resolvers, lamp terrain color blenders, and bounds-safe
//! `m_pVAttrData` footprint helpers extracted from `TMObjectContainer::Load`.

/// Returns `true` when `obj_type` carries the trailing 8-byte `(scale_h, scale_v)` extension on disk.
///
/// Matches both `TMObjectContainer::Load` and `tools/global_client_data.py:ground_object_sum`.
///
/// # Examples
/// ```
/// use tmclient_world::has_scale_extension;
///
/// assert!(!has_scale_extension(2));
/// assert!(has_scale_extension(501) && has_scale_extension(506));
/// assert!(!has_scale_extension(507) && !has_scale_extension(519));
/// assert!(has_scale_extension(515) && has_scale_extension(532));
/// ```
#[inline]
#[must_use]
pub const fn has_scale_extension(obj_type: u32) -> bool {
    matches!(obj_type, 501..=506 | 511..=518 | 520..=599)
}

/// Computes the 32-unit grid spatial hash key `((intx >> 5) + ((inty >> 5) << 16))` without UB.
///
/// # Examples
/// ```
/// use tmclient_world::compute_spatial_key;
///
/// assert_eq!(compute_spatial_key(64.5, 96.25), 2 + (3 << 16));
/// ```
#[inline]
#[must_use]
pub fn compute_spatial_key(world_x: f32, world_y: f32) -> u32 {
    let intx = world_x as i32;
    let inty = world_y as i32;
    ((intx >> 5).wrapping_add((inty >> 5).wrapping_shl(16))) as u32
}

/// Returns `true` if `obj_type` instantiates a `TMTree` node (`331..=342 | 351..=378`).
#[inline]
#[must_use]
pub const fn is_tree_object(obj_type: u32) -> bool {
    matches!(obj_type, 331..=342 | 351..=378)
}

/// Maps house `dwObjType` IDs to their `TMHouse(cHouseType)` variant (`0..=11`), or `None`.
#[inline]
#[must_use]
pub const fn resolve_house_type(obj_type: u32) -> Option<i8> {
    match obj_type {
        251..=254 | 1696 => Some(0),
        474 => Some(1),
        195 | 273 | 274 | 697 | 699 | 1520 | 1535 | 1695 | 1993 => Some(2),
        292 | 490 | 1526 | 1665 | 2005 => Some(3),
        607 => Some(4),
        610 => Some(5),
        614 => Some(6),
        1750 => Some(7),
        1739 => Some(8),
        1711 => Some(9),
        1855 => Some(11),
        _ => None,
    }
}

/// Returns `true` when `TMObject::m_bAlphaObj` is enabled for `obj_type`.
#[inline]
#[must_use]
pub const fn is_alpha_object(obj_type: u32) -> bool {
    matches!(
        obj_type,
        0x74E..=0x753 | 0x755..=0x760 | 0x763..=0x767 | 0x775..=0x779 | 0x77C..=0x77F | 1901 | 1931 | 0x78F..=0x790
    )
}

/// Returns `true` when `TMObject::m_bNullObj` is enabled (`657 | 658`).
#[inline]
#[must_use]
pub const fn is_null_object(obj_type: u32) -> bool {
    matches!(obj_type, 657 | 658)
}

/// Resolves companion `TMEffectMesh` IDs spawned alongside static `TMObject` meshes (`1528..=1597`).
#[inline]
#[must_use]
pub const fn resolve_companion_effect_mesh(obj_type: u32) -> Option<u32> {
    match obj_type {
        1528 => Some(1555),
        1540 => Some(1556),
        1541 => Some(1557),
        1542 => Some(1558),
        1543 => Some(1559),
        1597 => Some(1598),
        _ => None,
    }
}

/// Blends lamp illumination (`501..=503`) with terrain `[r, g, b, a]`, returning `(ground_argb, shade_argb)`.
#[inline]
#[must_use]
pub fn blend_lamp_ground_color(obj_type: u32, ground_rgba: [f32; 4]) -> Option<(u32, u32)> {
    let (lamp_col, shade_col) = match obj_type {
        501 | 502 => (0x00FF_AA00_u32, 0x3333_1100_u32),
        503 => (0x00AA_00FF_u32, 0x0001_1033_u32),
        _ => return None,
    };
    let gr = ((ground_rgba[0] * 256.0) as i32 as u32) & 0xFF;
    let gg = ((ground_rgba[1] * 256.0) as i32 as u32) & 0xFF;
    let gb = ((ground_rgba[2] * 256.0) as i32 as u32) & 0xFF;
    let ga = ((ground_rgba[3] * 256.0) as i32 as u32) & 0xFF;
    let dw_col = (((lamp_col & 0xFF) + gb) >> 1)
        | (((((lamp_col >> 8) & 0xFF) + gg) >> 1) << 8)
        | (((((lamp_col >> 16) & 0xFF) + gr) >> 1) << 16)
        | (((((lamp_col >> 24) & 0xFF) + ga) >> 1) << 24);
    Some((dw_col, shade_col))
}

/// Computes bounds-safe `0..128` `m_pVAttrData` coordinates `([x0, x1], [y0, y1])` for `TMLeaf` footprints.
#[inline]
#[must_use]
pub fn compute_leaf_vattr_coords(pos_x: f32, pos_y: f32) -> ([u8; 2], [u8; 2]) {
    let wrap = |v: f32| (v as i32).rem_euclid(128) as u8;
    ([wrap(pos_x), wrap(pos_x + 1.0)], [wrap(pos_y), wrap(pos_y + 1.0)])
}
