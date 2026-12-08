//! Scalar Safe Rust terrain chunk (`GroundChunkScalar`) for Stage 2 baseline and 3D ray picking.

use crate::geometry_mask::{
    SeaRect, build_mask_data, build_tile_normals, clamp_edge_heights, get_water_height, intersect_tri_3d, is_in_water,
};
use crate::tables::{attach_enable_flags, classify_tile_type, dungeon_zone_for_pos};
use crate::trn_codec::{CHUNK_TILE_COUNT, ChecksumMatrix, FileTileInfo, TrnError, parse_trn_bytes};

/// Floating-point RGBA terrain vertex color (`D3DCOLORVALUE` equivalent).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GroundColorRgba {
    /// Red channel (`0.0..1.0`).
    pub r: f32,
    /// Green channel (`0.0..1.0`).
    pub g: f32,
    /// Blue channel (`0.0..1.0`).
    pub b: f32,
    /// Alpha channel (`1.0`).
    pub a: f32,
}

/// Direction of an adjacent terrain chunk attached via [`GroundChunkScalar::attach_neighbor`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachSide {
    /// Neighbor is at `offset_index.x + 1`.
    Right,
    /// Neighbor is at `offset_index.x - 1`.
    Left,
    /// Neighbor is at `offset_index.y + 1`.
    Down,
    /// Neighbor is at `offset_index.y - 1`.
    Up,
}

/// Direct AoS Safe Rust port of `TMGround` used for Stage 2 (`safe_rust`) benchmarking.
#[derive(Clone, Debug)]
pub struct GroundChunkScalar {
    /// NUL-terminated map name (`<= 127` chars).
    pub map_name: [u8; 128],
    /// Length of `map_name` up to NUL.
    pub map_name_len: usize,
    /// Chunk grid index `(nX, nY)`.
    pub offset_index: [i32; 2],
    /// World-space chunk origin `(nX * 128.0, nY * 128.0)`.
    pub offset: [f32; 2],
    /// Dungeon lighting zone (`0..=5`).
    pub dungeon: i32,
    /// Minimap quadrant position (`0..=2`).
    pub minimap_pos: i32,
    /// Seam attachment flags `[left, right, up, down]`.
    pub attach_enable: [i8; 4],
    /// AoS array of 4096 terrain tiles.
    pub tiles: Box<[FileTileInfo; CHUNK_TILE_COUNT]>,
    /// Computed vertex normals (`4096 x [x, y, z]`).
    pub normals: Box<[[f32; 3]; CHUNK_TILE_COUNT]>,
    /// Sub-tile collision/elevation mask (`128 x 128`).
    pub mask_data: Box<[[i8; 128]; 128]>,
    /// Dynamic attribute overlay (`128 x 128`).
    pub vattr_data: Box<[[i8; 128]; 128]>,
    /// Attached water rectangles (up to 10 `TMSea` volumes).
    pub seas: [Option<SeaRect>; 10],
}

impl Default for GroundChunkScalar {
    fn default() -> Self {
        let mut s = Self {
            map_name: [0; 128],
            map_name_len: 0,
            offset_index: [0, 0],
            offset: [0.0, 0.0],
            dungeon: 0,
            minimap_pos: 0,
            attach_enable: [0; 4],
            tiles: Box::new([FileTileInfo::default(); CHUNK_TILE_COUNT]),
            normals: Box::new([[0.0; 3]; CHUNK_TILE_COUNT]),
            mask_data: Box::new([[0; 128]; 128]),
            vattr_data: Box::new([[0; 128]; 128]),
            seas: [None; 10],
        };
        s.set_pos(0, 0, false);
        s
    }
}

impl GroundChunkScalar {
    /// Updates `offset_index`, world `offset`, and `dungeon` zone (`TMGround::SetPos`).
    pub fn set_pos(&mut self, nx: i32, ny: i32, legacy_compat: bool) {
        self.offset_index = [nx, ny];
        self.offset = [(nx as f32 * 2.0) * 64.0, (ny as f32 * 2.0) * 64.0];
        self.dungeon = dungeon_zone_for_pos(nx, ny, legacy_compat);
    }

    /// Updates `attach_enable` if `(nx, ny)` has an entry in `TMGround::SetAttatchEnable`.
    pub fn set_attach_enable(&mut self, nx: i32, ny: i32) {
        if let Some(flags) = attach_enable_flags(nx, ny) {
            self.attach_enable = flags;
        }
    }

    /// Loads a `.trn` buffer into this chunk, computing normals, clamping edges, and building masks.
    pub fn load_trn_bytes(
        &mut self,
        bytes: &[u8],
        checksums: Option<&ChecksumMatrix>,
        legacy_compat: bool,
    ) -> Result<(), TrnError> {
        let mut parsed = parse_trn_bytes(bytes, checksums, legacy_compat)?;
        self.map_name = parsed.map_name;
        self.map_name_len = parsed.map_name_len;
        self.set_pos(i32::from(parsed.pos_x), i32::from(parsed.pos_y), legacy_compat);
        if let Some(flags) = parsed.attach_flags {
            self.attach_enable = flags;
        }
        self.normals = build_tile_normals(&parsed.tiles);
        clamp_edge_heights(&mut parsed.tiles);
        self.mask_data = build_mask_data(&parsed.tiles, self.attach_enable);
        self.tiles = parsed.tiles;
        Ok(())
    }

    /// Stitches boundary heights, colors, and normals between `self` and an adjacent `other` chunk.
    pub fn attach_neighbor(&mut self, other: &mut Self) -> Option<AttachSide> {
        if other.offset_index[0] == self.offset_index[0] + 1 {
            for i in 0..64usize {
                other.tiles[64 * i].c_height = self.tiles[64 * i + 63].c_height;
                other.tiles[64 * i].dw_color = self.tiles[64 * i + 63].dw_color;
                other.normals[64 * i] = self.normals[64 * i + 63];
            }
            self.minimap_pos = 0;
            other.minimap_pos = 1;
            Some(AttachSide::Right)
        } else if other.offset_index[0] == self.offset_index[0] - 1 {
            for i in 0..64usize {
                self.tiles[64 * i].c_height = other.tiles[64 * i + 63].c_height;
                self.tiles[64 * i].dw_color = other.tiles[64 * i + 63].dw_color;
                self.normals[64 * i] = other.normals[64 * i + 63];
            }
            self.minimap_pos = 1;
            other.minimap_pos = 0;
            Some(AttachSide::Left)
        } else if other.offset_index[1] == self.offset_index[1] + 1 {
            for i in 0..64usize {
                other.tiles[i].c_height = self.tiles[i + 4032].c_height;
                other.tiles[i].dw_color = self.tiles[i + 4032].dw_color;
                other.normals[i] = self.normals[i + 4032];
            }
            self.minimap_pos = 0;
            other.minimap_pos = 2;
            Some(AttachSide::Down)
        } else if other.offset_index[1] == self.offset_index[1] - 1 {
            for i in 0..64usize {
                self.tiles[i].c_height = other.tiles[i + 4032].c_height;
                self.tiles[i].dw_color = other.tiles[i + 4032].dw_color;
                self.normals[i] = other.normals[i + 4032];
            }
            self.minimap_pos = 2;
            other.minimap_pos = 0;
            Some(AttachSide::Up)
        } else {
            None
        }
    }

    /// Queries terrain height at `pos` via 3D Möller–Trumbore ray-triangle intersection.
    #[must_use]
    pub fn get_height(&self, pos: [f32; 2]) -> f32 {
        let nx = ((pos[0] - self.offset[0]) / 2.0) as i32;
        let ny = ((pos[1] - self.offset[1]) / 2.0) as i32;
        if nx < 0 || ny < 0 || nx > 64 || ny > 64 {
            return -10000.0;
        }
        let mut v0 = [0.0f32; 3];
        let mut v2 = [0.0f32; 3];
        let mut v6 = [0.0f32; 3];
        let mut v8 = [0.0f32; 3];
        let ux = nx as usize;
        let uy = ny as usize;
        if ux < 63 && uy < 63 {
            v0 = [
                (nx as f32) * 2.0 + self.offset[0],
                f32::from(self.tiles[ux + (uy << 6)].c_height) * 0.1,
                (ny as f32) * 2.0 + self.offset[1],
            ];
            v2 = [
                ((nx + 1) as f32) * 2.0 + self.offset[0],
                f32::from(self.tiles[ux + (uy << 6) + 1].c_height) * 0.1,
                (ny as f32) * 2.0 + self.offset[1],
            ];
            v6 = [
                (nx as f32) * 2.0 + self.offset[0],
                f32::from(self.tiles[ux + ((uy + 1) << 6)].c_height) * 0.1,
                ((ny + 1) as f32) * 2.0 + self.offset[1],
            ];
            v8 = [
                ((nx + 1) as f32) * 2.0 + self.offset[0],
                f32::from(self.tiles[ux + ((uy + 1) << 6) + 1].c_height) * 0.1,
                ((ny + 1) as f32) * 2.0 + self.offset[1],
            ];
        } else if ux == 63 && uy <= 63 {
            let uy1 = (uy + 1).min(63);
            let h_top = f32::from(self.tiles[(uy << 6) + 63].c_height) * 0.1;
            let h_bot = f32::from(self.tiles[(uy1 << 6) + 63].c_height) * 0.1;
            v0 = [126.0 + self.offset[0], h_top, (ny as f32) * 2.0 + self.offset[1]];
            v2 = [128.0 + self.offset[0], h_top, (ny as f32) * 2.0 + self.offset[1]];
            v6 = [126.0 + self.offset[0], h_bot, ((ny + 1) as f32) * 2.0 + self.offset[1]];
            v8 = [128.0 + self.offset[0], h_bot, ((ny + 1) as f32) * 2.0 + self.offset[1]];
        } else if uy == 63 && ux < 63 {
            let h_l = f32::from(self.tiles[ux + 4032].c_height) * 0.1;
            let h_r = f32::from(self.tiles[ux + 4033].c_height) * 0.1;
            v0 = [(nx as f32) * 2.0 + self.offset[0], h_l, 126.0 + self.offset[1]];
            v2 = [((nx + 1) as f32) * 2.0 + self.offset[0], h_r, 126.0 + self.offset[1]];
            v6 = [(nx as f32) * 2.0 + self.offset[0], h_l, 128.0 + self.offset[1]];
            v8 = [((nx + 1) as f32) * 2.0 + self.offset[0], h_r, 128.0 + self.offset[1]];
        }
        let orig = [pos[0], 100.0, pos[1]];
        let dir = [0.0, -1.0, 0.0];
        if let Some(d) = intersect_tri_3d(v0, v2, v6, orig, dir) {
            return 100.0 - d;
        }
        if let Some(d) = intersect_tri_3d(v8, v6, v2, orig, dir) {
            return 100.0 - d;
        }
        if ux > 63 || uy > 63 {
            return -10000.0;
        }
        let ux1 = (ux + 1).min(63);
        let uy1 = (uy + 1).min(63);
        let sum = 1.0
            + f32::from(self.tiles[ux + (uy << 6)].c_height)
            + f32::from(self.tiles[ux1 + (uy << 6)].c_height)
            + f32::from(self.tiles[ux + (uy1 << 6)].c_height)
            + f32::from(self.tiles[ux1 + (uy1 << 6)].c_height);
        (sum * 0.1) / 4.0
    }

    /// Queries the `128 x 128` mask cell at `pos`, returning `-10000` outside `[0, 128)`.
    #[must_use]
    pub fn get_mask(&self, pos: [f32; 2]) -> i32 {
        let mx = (pos[0] - self.offset[0]) as i32;
        let my = (pos[1] - self.offset[1]) as i32;
        if (0..128).contains(&mx) && (0..128).contains(&my) {
            i32::from(self.mask_data[my as usize][mx as usize])
        } else {
            -10000
        }
    }

    /// Interpolates the 4-corner terrain diffuse color at `pos` (`TMGround::GetColor`).
    #[must_use]
    pub fn get_color(&self, pos: [f32; 2]) -> GroundColorRgba {
        let nx = ((pos[0] - self.offset[0]) / 2.0) as i32;
        let ny = ((pos[1] - self.offset[1]) / 2.0) as i32;
        let mut dw = [0u32; 4];
        if (0..=63).contains(&nx) && (0..=63).contains(&ny) {
            let ux = nx as usize;
            let uy = ny as usize;
            let ux1 = (ux + 1).min(63);
            let uy1 = (uy + 1).min(63);
            dw[0] = self.tiles[ux + (uy << 6)].dw_color;
            dw[1] = self.tiles[ux1 + (uy << 6)].dw_color;
            dw[2] = self.tiles[ux + (uy1 << 6)].dw_color;
            dw[3] = self.tiles[ux1 + (uy1 << 6)].dw_color;
        }
        let mut c = [[0.0f32; 3]; 4];
        for i in 0..4 {
            c[i][0] = ((dw[i] >> 16) & 0xFF) as f32 / 256.0;
            c[i][1] = ((dw[i] >> 8) & 0xFF) as f32 / 256.0;
            c[i][2] = (dw[i] & 0xFF) as f32 / 256.0;
        }
        let fdx = (nx as f32 * 2.0) - (pos[0] - self.offset[0]);
        let fdy = (ny as f32 * 2.0) - (pos[1] - self.offset[1]);
        let w3 = fdx + fdy;
        let w0 = (4.0 - fdx) - fdy;
        let w1 = (fdx + 2.0) - fdy;
        let w2 = (2.0 - fdx) + fdy;
        GroundColorRgba {
            r: (((w3 * c[3][0]) + (w0 * c[0][0])) + (w1 * c[1][0]) + (w2 * c[2][0])) / 12.0,
            g: (((w3 * c[3][1]) + (w0 * c[0][1])) + (w1 * c[1][1]) + (w2 * c[2][1])) / 12.0,
            b: (((w3 * c[3][2]) + (w0 * c[0][2])) + (w1 * c[1][2]) + (w2 * c[2][2])) / 12.0,
            a: 1.0,
        }
    }

    /// Updates the packed `0xAARRGGBB` color at tile `(pos - offset) / 2` (`TMGround::SetColor`).
    pub fn set_color(&mut self, pos: [f32; 2], dw_color: u32) {
        let nx = (pos[0] - self.offset[0]) as i32 / 2;
        let ny = (pos[1] - self.offset[1]) as i32 / 2;
        if (0..=63).contains(&nx) && (0..=63).contains(&ny) {
            self.tiles[(nx as usize) + ((ny as usize) << 6)].dw_color = dw_color;
        }
    }

    /// Bounds-checked tile surface sound classifier (`TMGround::GetTileType`).
    #[must_use]
    pub fn get_tile_type(&self, pos: [f32; 2], legacy_compat: bool) -> i32 {
        let nx = (pos[0] - self.offset[0]) as i32;
        let ny = (pos[1] - self.offset[1]) as i32;
        if !(0..128).contains(&nx) || !(0..128).contains(&ny) {
            return 3;
        }
        let ux = nx as usize;
        let uy = ny as usize;
        let vattr = self.vattr_data[uy][ux];
        let tile_idx = self.tiles[(ux / 2) + ((uy / 2) << 6)].s_tile_index;
        classify_tile_type(tile_idx, vattr, legacy_compat)
    }

    /// Checks water submersion against attached `seas` (`TMGround::IsInWater`).
    #[must_use]
    pub fn is_in_water(&self, pos: [f32; 2], terrain_height: f32) -> Option<f32> {
        is_in_water(pos, terrain_height, &self.seas)
    }

    /// Queries wave water height at `pos`, returning `-100.0` if outside all `seas`.
    #[must_use]
    pub fn get_water_height(&self, pos: [f32; 2]) -> (f32, Option<f32>) {
        match get_water_height(pos, &self.seas) {
            Some(wh) => (wh, Some(wh)),
            None => (-100.0, None),
        }
    }
}
