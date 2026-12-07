//! Static UV texture coordinate tables, dungeon zone rules, chunk seam flags, and tile classifiers.

/// First primary tile texture index in `EnvTextureList3.bin`.
pub const TILE_TEXTURE_BASE: i32 = 10;

/// First background blend texture index in `EnvTextureList3.bin` (WYD Global 2048-entry table).
pub const BACK_TILE_TEXTURE_BASE: i32 = 1024;

/// Primary 4-vertex UV rotation/flip coordinate sets (`8 x 4 x 2`).
pub static TILE_COORD_LIST: [[[f32; 2]; 4]; 8] = [
    [[0.0, 0.0], [0.0, 1.0], [1.0, 0.0], [1.0, 1.0]],
    [[1.0, 0.0], [0.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
    [[1.0, 1.0], [1.0, 0.0], [0.0, 1.0], [0.0, 0.0]],
    [[0.0, 1.0], [1.0, 1.0], [0.0, 0.0], [1.0, 0.0]],
    [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]],
    [[0.0, 1.0], [0.0, 0.0], [1.0, 1.0], [1.0, 0.0]],
    [[1.0, 1.0], [0.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
    [[1.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 1.0]],
];

/// Sub-quadrant background 4-vertex UV coordinate sets (`32 x 4 x 2`).
pub static BACK_TILE_COORD_LIST: [[[f32; 2]; 4]; 32] = [
    [[0.0, 0.0], [0.0, 0.5], [0.5, 0.0], [0.5, 0.5]],
    [[1.0, 0.0], [0.5, 0.0], [1.0, 0.5], [0.5, 0.5]],
    [[1.0, 1.0], [1.0, 0.5], [0.5, 1.0], [0.5, 0.5]],
    [[0.0, 1.0], [0.5, 1.0], [0.0, 0.5], [0.5, 0.5]],
    [[0.0, 0.0], [0.5, 0.0], [0.0, 0.5], [0.5, 0.5]],
    [[0.0, 1.0], [0.0, 0.5], [0.5, 1.0], [0.5, 0.5]],
    [[1.0, 1.0], [0.5, 1.0], [1.0, 0.5], [0.5, 0.5]],
    [[1.0, 0.0], [1.0, 0.5], [0.5, 0.0], [0.5, 0.5]],
    [[0.0, 0.5], [0.0, 1.0], [0.5, 0.5], [0.5, 1.0]],
    [[0.5, 0.0], [0.0, 0.0], [0.5, 0.5], [0.0, 0.5]],
    [[1.0, 0.5], [1.0, 0.0], [0.5, 0.5], [0.5, 0.0]],
    [[0.5, 1.0], [1.0, 1.0], [0.5, 0.5], [1.0, 0.5]],
    [[0.5, 0.0], [1.0, 0.0], [0.5, 0.5], [1.0, 0.5]],
    [[0.0, 0.5], [0.0, 0.0], [0.5, 0.5], [0.5, 0.0]],
    [[0.5, 1.0], [0.0, 1.0], [0.5, 0.5], [0.0, 0.5]],
    [[1.0, 0.5], [1.0, 1.0], [0.5, 0.5], [0.5, 1.0]],
    [[0.5, 0.0], [0.5, 0.5], [1.0, 0.0], [1.0, 0.5]],
    [[1.0, 0.5], [0.5, 0.5], [1.0, 1.0], [0.5, 1.0]],
    [[0.5, 1.0], [0.5, 0.5], [0.0, 1.0], [0.0, 0.5]],
    [[0.0, 0.5], [0.5, 0.5], [0.0, 0.0], [0.5, 0.0]],
    [[0.0, 0.5], [0.5, 0.5], [0.0, 1.0], [0.5, 1.0]],
    [[0.5, 1.0], [0.5, 0.5], [1.0, 1.0], [1.0, 0.5]],
    [[1.0, 0.5], [0.5, 0.5], [1.0, 0.0], [0.5, 0.0]],
    [[0.5, 0.0], [0.5, 0.5], [0.0, 0.0], [0.0, 0.5]],
    [[0.5, 0.5], [0.5, 1.0], [1.0, 0.5], [1.0, 1.0]],
    [[0.5, 0.5], [0.0, 0.5], [0.5, 1.0], [0.0, 1.0]],
    [[0.5, 0.5], [0.5, 0.0], [0.0, 0.5], [0.0, 0.0]],
    [[0.5, 0.5], [1.0, 0.5], [0.5, 0.0], [1.0, 0.0]],
    [[0.5, 0.5], [1.0, 0.5], [0.5, 1.0], [1.0, 1.0]],
    [[0.5, 0.5], [0.5, 0.0], [1.0, 0.5], [1.0, 0.0]],
    [[0.5, 0.5], [0.0, 0.5], [0.5, 0.0], [0.0, 0.0]],
    [[0.5, 0.5], [0.5, 1.0], [0.0, 0.5], [0.0, 1.0]],
];

/// Resolves the 4-vertex UV coordinate quad for a `.trn` `byTileCoord` byte.
///
/// Indices `0..8` map to [`TILE_COORD_LIST`], `8..40` map to [`BACK_TILE_COORD_LIST`]
/// (matching the contiguous memory layout relied upon by legacy maps such as `Field0102.trn`),
/// and out-of-range indices (`>= 40`) safely fall back to `&TILE_COORD_LIST[0]`.
///
/// # Examples
/// ```
/// use tmclient_world::get_tile_coord;
///
/// assert_eq!(get_tile_coord(0)[3], [1.0, 1.0]);
/// assert_eq!(get_tile_coord(8)[3], [0.5, 0.5]);
/// assert_eq!(get_tile_coord(101), get_tile_coord(0));
/// ```
#[must_use]
pub fn get_tile_coord(by_coord: u8) -> &'static [[f32; 2]; 4] {
    let idx = by_coord as usize;
    if idx < 8 {
        &TILE_COORD_LIST[idx]
    } else if idx < 40 {
        &BACK_TILE_COORD_LIST[idx - 8]
    } else {
        &TILE_COORD_LIST[0]
    }
}

/// Classifies the dungeon lighting/environment zone ID (`0..=5`) for chunk `(nx, ny)`.
///
/// In production (`legacy_compat == false`), fixes the legacy C++ typo `nY <= 12 && nY >= 11 && nY <= 14`
/// (`TMGround.cpp:113`) to the intended `nx >= 8 && nx <= 12 && ny >= 11 && ny <= 14`.
///
/// # Examples
/// ```
/// use tmclient_world::dungeon_zone_for_pos;
///
/// assert_eq!(dungeon_zone_for_pos(10, 13, false), 3);
/// assert_eq!(dungeon_zone_for_pos(10, 13, true), 0);
/// assert_eq!(dungeon_zone_for_pos(5, 2, false), 4);
/// assert_eq!(dungeon_zone_for_pos(28, 10, false), 5);
/// assert_eq!(dungeon_zone_for_pos(12, 30, false), 2);
/// assert_eq!(dungeon_zone_for_pos(20, 30, false), 1);
/// ```
#[must_use]
pub const fn dungeon_zone_for_pos(nx: i32, ny: i32, legacy_compat: bool) -> i32 {
    if ny <= 25 {
        let in_dungeon3 = if legacy_compat {
            nx >= 8 && ny <= 12 && ny >= 11 && ny <= 14
        } else {
            nx >= 8 && nx <= 12 && ny >= 11 && ny <= 14
        };
        if in_dungeon3 {
            3
        } else if nx > 1 && nx < 11 && ny < 5 {
            4
        } else if nx >= 26 && nx <= 30 && ny >= 8 && ny <= 12 {
            5
        } else {
            0
        }
    } else if nx > 8 && nx < 16 {
        2
    } else {
        1
    }
}

/// Returns the default compile-time `64 x 32` checksum matrix before `cdata.bin` is loaded.
#[must_use]
pub const fn default_checksum_matrix() -> [[i32; 32]; 64] {
    let mut m = [[0i32; 32]; 64];
    m[0][0] = -1;
    m
}

/// Classifies the footstep/surface sound tile type at a cell given its `sTileIndex` and `vattr` flag.
///
/// In production (`legacy_compat == false`), fixes the impossible conjunction across disjoint texture
/// ranges (`TMGround.cpp:637`) to a logical disjunction (`||`) returning `0` (dirt/grass).
///
/// # Examples
/// ```
/// use tmclient_world::classify_tile_type;
///
/// assert_eq!(classify_tile_type(5, 1, false), 1);
/// assert_eq!(classify_tile_type(5, 0, false), 0); // 5 + 10 = 15 in 14..=17
/// assert_eq!(classify_tile_type(5, 0, true), 3);  // legacy dead && branch
/// assert_eq!(classify_tile_type(180, 0, false), 11);
/// ```
#[must_use]
pub const fn classify_tile_type(tile_index: i16, vattr_val: i8, legacy_compat: bool) -> i32 {
    if vattr_val == 1 {
        return 1;
    }
    let idx = (tile_index as i32) + TILE_TEXTURE_BASE;
    if !legacy_compat
        && ((idx >= 14 && idx <= 17)
            || (idx >= 38 && idx <= 77)
            || (idx >= 86 && idx <= 101)
            || (idx >= 130 && idx <= 149))
    {
        return 0;
    }
    if idx >= 186 && idx <= 193 {
        return 11;
    }
    if idx >= 202 && idx <= 205 {
        return 8;
    }
    if idx < 230 || idx > 231 {
        return 3;
    }
    9
}

/// Resolves `[left, right, up, down]` chunk seam attachment enable flags for chunk `(nx, ny)`.
///
/// Returns `None` when `TMGround::SetAttatchEnable` leaves existing attachment flags unchanged.
///
/// # Examples
/// ```
/// use tmclient_world::attach_enable_flags;
///
/// assert_eq!(attach_enable_flags(1, 1), Some([2, 2, 2, 2]));
/// assert_eq!(attach_enable_flags(16, 16), Some([0, 1, 1, 0]));
/// assert_eq!(attach_enable_flags(2, 2), None);
/// ```
#[must_use]
pub const fn attach_enable_flags(nx: i32, ny: i32) -> Option<[i8; 4]> {
    match (nx, ny) {
        (1, 1) | (9, 1) | (8, 2) | (10, 2) | (26, 8) => Some([2, 2, 2, 2]),
        (26, 9) | (26, 10) | (10, 11) | (26, 11) | (27, 11) => Some([2, 2, 2, 2]),
        (26, 12) | (25, 13) | (8, 27) | (10, 27) | (6, 28) => Some([2, 2, 2, 2]),
        (9, 28) | (17, 28) | (14, 30) | (1, 31) | (13, 31) => Some([2, 2, 2, 2]),
        (15, 31) | (31, 31) => Some([2, 2, 2, 2]),
        (17, 9) => Some([2, 2, 0, 1]),
        (17, 10) | (17, 11) | (19, 14) | (3, 30) => Some([0, 0, 1, 1]),
        (13, 12) | (19, 12) | (16, 15) | (28, 21) | (6, 30) => Some([0, 0, 0, 1]),
        (15, 12) | (8, 15) | (27, 22) | (17, 30) => Some([0, 1, 0, 1]),
        (16, 12) | (9, 13) | (11, 13) | (12, 13) | (14, 13) => Some([1, 1, 0, 0]),
        (17, 16) | (2, 29) | (4, 29) | (18, 30) | (10, 31) => Some([1, 1, 0, 0]),
        (18, 31) => Some([1, 1, 0, 0]),
        (17, 12) | (13, 13) | (19, 13) | (28, 22) | (28, 23) => Some([1, 1, 1, 1]),
        (18, 12) | (9, 15) | (20, 15) | (19, 30) => Some([1, 0, 0, 1]),
        (8, 13) | (13, 28) | (1, 29) | (7, 29) | (10, 29) => Some([0, 1, 0, 0]),
        (5, 31) | (9, 31) => Some([0, 1, 0, 0]),
        (10, 13) | (18, 16) | (29, 22) | (3, 29) => Some([1, 1, 0, 1]),
        (15, 13) | (9, 16) | (20, 16) | (19, 31) => Some([1, 0, 1, 0]),
        (17, 13) | (8, 16) | (16, 16) | (27, 23) | (17, 31) => Some([0, 1, 1, 0]),
        (18, 13) | (19, 16) | (6, 31) => Some([1, 1, 1, 0]),
        (20, 13) | (30, 22) | (14, 28) | (5, 29) | (8, 29) => Some([1, 0, 0, 0]),
        (11, 29) | (7, 31) | (11, 31) => Some([1, 0, 0, 0]),
        (10, 14) | (13, 14) | (18, 17) | (28, 24) | (3, 31) => Some([0, 0, 1, 0]),
        (19, 15) => Some([0, 1, 1, 1]),
        (29, 23) => Some([1, 2, 1, 2]),
        (29, 27) | (28, 28) | (30, 28) => Some([0, 0, 0, 0]),
        _ => None,
    }
}
