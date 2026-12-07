//! 3D ray-triangle intersection, terrain normal generation, `128x128` sub-tile mask builder, and `SeaRect` water volumes.

use crate::trn_codec::{CHUNK_TILE_COUNT, CHUNK_TILES_DIM, FileTileInfo};

/// Two-sided Möller–Trumbore 3D ray-triangle intersection (`D3DXIntersectTri` equivalent).
///
/// Returns `Some(distance)` along `ray_dir` when the ray hits triangle `(p0, p1, p2)`.
///
/// # Examples
/// ```
/// use tmclient_world::intersect_tri_3d;
///
/// let hit = intersect_tri_3d(
///     [0.0, 2.0, 0.0],
///     [2.0, 2.0, 0.0],
///     [0.0, 2.0, 2.0],
///     [0.5, 100.0, 0.5],
///     [0.0, -1.0, 0.0],
/// );
/// assert!((hit.unwrap() - 98.0).abs() < 1e-5);
/// ```
#[must_use]
pub fn intersect_tri_3d(p0: [f32; 3], p1: [f32; 3], p2: [f32; 3], ray_pos: [f32; 3], ray_dir: [f32; 3]) -> Option<f32> {
    let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
    let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
    let pvec = [
        ray_dir[1] * e2[2] - ray_dir[2] * e2[1],
        ray_dir[2] * e2[0] - ray_dir[0] * e2[2],
        ray_dir[0] * e2[1] - ray_dir[1] * e2[0],
    ];
    let mut det = e1[0] * pvec[0] + e1[1] * pvec[1] + e1[2] * pvec[2];
    let tvec = if det > 0.0 {
        [ray_pos[0] - p0[0], ray_pos[1] - p0[1], ray_pos[2] - p0[2]]
    } else {
        det = -det;
        [p0[0] - ray_pos[0], p0[1] - ray_pos[1], p0[2] - ray_pos[2]]
    };
    if det < 0.0001 {
        return None;
    }
    let u = tvec[0] * pvec[0] + tvec[1] * pvec[1] + tvec[2] * pvec[2];
    if u < 0.0 || u > det {
        return None;
    }
    let qvec = [
        tvec[1] * e1[2] - tvec[2] * e1[1],
        tvec[2] * e1[0] - tvec[0] * e1[2],
        tvec[0] * e1[1] - tvec[1] * e1[0],
    ];
    let v = ray_dir[0] * qvec[0] + ray_dir[1] * qvec[1] + ray_dir[2] * qvec[2];
    if v < 0.0 || u + v > det {
        return None;
    }
    let dist = (e2[0] * qvec[0] + e2[1] * qvec[1] + e2[2] * qvec[2]) / det;
    if dist < 0.0 {
        return None;
    }
    Some(dist)
}

#[inline]
fn compute_face_normal(v1: [f32; 3], v2: [f32; 3], v3: [f32; 3]) -> [f32; 3] {
    let a = [v2[0] - v1[0], v2[1] - v1[1], v2[2] - v1[2]];
    let b = [v3[0] - v1[0], v3[1] - v1[1], v3[2] - v1[2]];
    let cx = a[1] * b[2] - a[2] * b[1];
    let cy = a[2] * b[0] - a[0] * b[2];
    let cz = a[0] * b[1] - a[1] * b[0];
    let len = (cx * cx + cy * cy + cz * cz).sqrt();
    if len > 0.0 {
        [cx / len, cy / len, cz / len]
    } else {
        [cx, cy, cz]
    }
}

/// Computes the 4-quadrant averaged vertex normal at `(nx, ny)` (`TMGround::GetNormalInGround`).
#[must_use]
pub fn compute_normal_in_ground(tiles: &[FileTileInfo; CHUNK_TILE_COUNT], nx: usize, ny: usize) -> [f32; 3] {
    if nx == 0 || nx >= 63 || ny == 0 || ny >= 63 {
        return [0.0, 1.0, 0.0];
    }
    let center = [0.0, f32::from(tiles[nx + (ny << 6)].c_height), 0.0];
    let around = [
        [-1.0, f32::from(tiles[nx + (ny << 6) - 1].c_height), 0.0],
        [0.0, f32::from(tiles[nx + ((ny + 1) << 6)].c_height), 1.0],
        [1.0, f32::from(tiles[nx + (ny << 6) + 1].c_height), 0.0],
        [0.0, f32::from(tiles[nx + ((ny - 1) << 6)].c_height), -1.0],
    ];
    let n0 = compute_face_normal(center, around[0], around[1]);
    let n1 = compute_face_normal(center, around[1], around[2]);
    let n2 = compute_face_normal(center, around[2], around[3]);
    let n3 = compute_face_normal(center, around[3], around[0]);
    [
        (n0[0] + n1[0] + n2[0] + n3[0]) / 4.0,
        (n0[1] + n1[1] + n2[1] + n3[1]) / 4.0,
        (n0[2] + n1[2] + n2[2] + n3[2]) / 4.0,
    ]
}

/// Computes all 4096 vertex normals with border replication (`TMGround.cpp:282-300`).
#[must_use]
pub fn build_tile_normals(tiles: &[FileTileInfo; CHUNK_TILE_COUNT]) -> Box<[[f32; 3]; CHUNK_TILE_COUNT]> {
    let mut normals = Box::new([[0.0f32; 3]; CHUNK_TILE_COUNT]);
    for ny in 1..63usize {
        for nx in 1..63usize {
            normals[nx + (ny << 6)] = compute_normal_in_ground(tiles, nx, ny);
        }
    }
    for i in 0..CHUNK_TILES_DIM {
        normals[64 * i] = normals[64 * i + 1];
        normals[64 * i + 63] = normals[64 * i + 62];
    }
    for i in 0..CHUNK_TILES_DIM {
        normals[i] = normals[i + 64];
        normals[i + 4032] = normals[i + 3968];
    }
    normals
}

/// Clamps column 0 and row 0 tile heights in place (`TMGround.cpp:321-326`), called *after* normals.
pub fn clamp_edge_heights(tiles: &mut [FileTileInfo; CHUNK_TILE_COUNT]) {
    for ny in 0..CHUNK_TILES_DIM {
        tiles[64 * ny].c_height = tiles[64 * ny + 1].c_height;
    }
    for j in 0..CHUNK_TILES_DIM {
        tiles[j].c_height = tiles[j + 64].c_height;
    }
}

/// Builds the `128 x 128` sub-tile collision/elevation mask array (`TMGround.cpp:327-440`).
#[must_use]
pub fn build_mask_data(tiles: &[FileTileInfo; CHUNK_TILE_COUNT], attach: [i8; 4]) -> Box<[[i8; 128]; 128]> {
    let mut mask = Box::new([[0i8; 128]; 128]);
    for ny in 0..64usize {
        for j in 0..64usize {
            let f1 = f32::from(tiles[j + (ny << 6)].c_height);
            let f3 = if ny < 62 {
                f32::from(tiles[j + ((ny + 1) << 6)].c_height)
            } else {
                f1
            };
            let (f2, f4) = if j < 62 {
                let right = f32::from(tiles[j + (ny << 6) + 1].c_height);
                let diag = if ny >= 62 {
                    right
                } else {
                    f32::from(tiles[j + ((ny + 1) << 6) + 1].c_height)
                };
                (right, diag)
            } else {
                let diag = if ny >= 62 { f1 } else { f3 };
                (f1, diag)
            };
            let f_center = (((f1 + f2) + f3) + f4) / 4.0;
            mask[2 * ny][2 * j] = ((f1 + f_center) / 2.0) as i32 as i8;
            mask[2 * ny][2 * j + 1] = ((f2 + f_center) / 2.0) as i32 as i8;
            mask[2 * ny + 1][2 * j] = ((f3 + f_center) / 2.0) as i32 as i8;
            mask[2 * ny + 1][2 * j + 1] = ((f4 + f_center) / 2.0) as i32 as i8;
        }
    }

    let [left, right, up, down] = attach;
    if up == 0 {
        for row in mask.iter_mut().take(15) {
            row.fill(127);
        }
    }
    if down == 0 {
        for row in mask.iter_mut().skip(114) {
            row.fill(127);
        }
    }
    if left == 0 {
        for row in mask.iter_mut() {
            row[..15].fill(127);
        }
    }
    if right == 0 {
        for row in mask.iter_mut() {
            row[114..128].fill(127);
        }
    }
    if left == 1 && down == 1 {
        for row in mask.iter_mut().skip(113) {
            row[..16].fill(127);
        }
    }
    if left == 1 && up == 1 {
        for row in mask.iter_mut().take(16) {
            row[..16].fill(127);
        }
    }
    if right == 1 && down == 1 {
        for row in mask.iter_mut().skip(113) {
            row[113..128].fill(127);
        }
    }
    if right == 1 && up == 1 {
        for row in mask.iter_mut().take(16) {
            row[113..128].fill(127);
        }
    }
    mask
}

/// Axis-aligned water volume (`TMSea` equivalent) attached to a terrain chunk.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SeaRect {
    /// Inclusive left X bound (`RECT::left`).
    pub left: i32,
    /// Inclusive top Y bound (`RECT::top`).
    pub top: i32,
    /// Exclusive right X bound (`RECT::right`).
    pub right: i32,
    /// Exclusive bottom Y bound (`RECT::bottom`).
    pub bottom: i32,
    /// Base water surface elevation (`TMSea::m_fHeight`).
    pub height: f32,
    /// Wave height delta (`TMSea::GetHeight` return when inside rect).
    pub wave_delta: f32,
}

impl SeaRect {
    /// Win32 `PtInRect` check using truncated integer coordinates `(pos[0] as i32, pos[1] as i32)`.
    #[must_use]
    pub fn contains_point(self, pos: [f32; 2]) -> bool {
        let px = pos[0] as i32;
        let py = pos[1] as i32;
        px >= self.left && px < self.right && py >= self.top && py < self.bottom
    }
}

/// Checks whether `(pos, terrain_height)` is submerged (`TMGround::IsInWater`), returning `Some(sea_height)`.
#[must_use]
pub fn is_in_water(pos: [f32; 2], terrain_height: f32, seas: &[Option<SeaRect>]) -> Option<f32> {
    for sea in seas.iter().take(10).flatten() {
        if sea.contains_point(pos) {
            return if sea.height <= terrain_height {
                None
            } else {
                Some(sea.height)
            };
        }
    }
    None
}

/// Queries the wave-adjusted water surface elevation at `pos` (`TMGround::GetWaterHeight`).
#[must_use]
pub fn get_water_height(pos: [f32; 2], seas: &[Option<SeaRect>]) -> Option<f32> {
    for sea in seas.iter().take(10).flatten() {
        let h = if sea.contains_point(pos) {
            sea.wave_delta
        } else {
            -1000.0
        };
        if h > -100.0 {
            return Some(h + sea.height);
        }
    }
    None
}
