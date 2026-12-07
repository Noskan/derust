//! Cache-aligned Struct-of-Arrays terrain chunk (`GroundChunkSoA`) with 2D barycentric height queries.

use crate::geometry_mask::{
    SeaRect, build_mask_data, build_tile_normals, clamp_edge_heights, get_water_height, is_in_water,
};
use crate::ground_scalar::{AttachSide, GroundColorRgba};
use crate::tables::{attach_enable_flags, classify_tile_type, dungeon_zone_for_pos};
use crate::trn_codec::{CHUNK_TILE_COUNT, ChecksumMatrix, TrnError, parse_trn_bytes};

/// 64-byte cache-line-aligned `4096`-element `f32` plane (`16 KiB`, fits cleanly in L1D cache).
#[repr(C, align(64))]
#[derive(Clone, Debug)]
pub struct AlignedF32Plane(pub [f32; CHUNK_TILE_COUNT]);

impl Default for AlignedF32Plane {
    fn default() -> Self {
        Self([0.0; CHUNK_TILE_COUNT])
    }
}

/// Data-oriented Struct-of-Arrays terrain chunk optimized for L1 cache locality and auto-vectorization.
///
/// Unlike [`crate::GroundChunkScalar`] (which mirrors `TMGround`'s 12-byte AoS `FileTileInfo` stride
/// and runs two 3D Möller–Trumbore ray-triangle intersections on every `GetHeight` query),
/// `GroundChunkSoA` separates hot spatial planes (`heights`, `color_r/g/b`, `normal_x/y/z`,
/// `tile_indices`) into dense 64-byte-aligned arrays and evaluates vertical height via branch-minimal
/// 2D half-cell barycentric plane interpolation (`4` FMAs, `0` divisions).
#[derive(Clone, Debug)]
pub struct GroundChunkSoA {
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
    /// Pre-scaled elevation plane (`c_height as f32 * 0.1`, `16 KiB` aligned).
    pub heights: Box<AlignedF32Plane>,
    /// Raw signed byte heights retained for lossless FFI/minimaps.
    pub raw_heights: Box<[i8; CHUNK_TILE_COUNT]>,
    /// Pre-unpacked red diffuse plane (`((dw >> 16) & 0xFF) / 256.0`).
    pub color_r: Box<AlignedF32Plane>,
    /// Pre-unpacked green diffuse plane (`((dw >> 8) & 0xFF) / 256.0`).
    pub color_g: Box<AlignedF32Plane>,
    /// Pre-unpacked blue diffuse plane (`(dw & 0xFF) / 256.0`).
    pub color_b: Box<AlignedF32Plane>,
    /// Packed `0xAARRGGBB` color plane for FFI sync.
    pub raw_colors: Box<[u32; CHUNK_TILE_COUNT]>,
    /// Vertex normal X plane.
    pub normal_x: Box<AlignedF32Plane>,
    /// Vertex normal Y plane.
    pub normal_y: Box<AlignedF32Plane>,
    /// Vertex normal Z plane.
    pub normal_z: Box<AlignedF32Plane>,
    /// Primary texture indices (`sTileIndex`).
    pub tile_indices: Box<[i16; CHUNK_TILE_COUNT]>,
    /// Background texture indices (`sBackTileIndex`).
    pub back_tile_indices: Box<[i16; CHUNK_TILE_COUNT]>,
    /// Packed `[byTileCoord, byBackTileCoord]` UV indices.
    pub tile_uv_coords: Box<[[u8; 2]; CHUNK_TILE_COUNT]>,
    /// Sub-tile collision/elevation mask (`128 x 128`).
    pub mask_data: Box<[[i8; 128]; 128]>,
    /// Dynamic attribute overlay (`128 x 128`).
    pub vattr_data: Box<[[i8; 128]; 128]>,
    /// Attached water rectangles (up to 10 `TMSea` volumes).
    pub seas: [Option<SeaRect>; 10],
}

impl Default for GroundChunkSoA {
    fn default() -> Self {
        let mut s = Self {
            map_name: [0; 128],
            map_name_len: 0,
            offset_index: [0, 0],
            offset: [0.0, 0.0],
            dungeon: 0,
            minimap_pos: 0,
            attach_enable: [0; 4],
            heights: Box::default(),
            raw_heights: Box::new([0; CHUNK_TILE_COUNT]),
            color_r: Box::default(),
            color_g: Box::default(),
            color_b: Box::default(),
            raw_colors: Box::new([0; CHUNK_TILE_COUNT]),
            normal_x: Box::default(),
            normal_y: Box::default(),
            normal_z: Box::default(),
            tile_indices: Box::new([0; CHUNK_TILE_COUNT]),
            back_tile_indices: Box::new([0; CHUNK_TILE_COUNT]),
            tile_uv_coords: Box::new([[0; 2]; CHUNK_TILE_COUNT]),
            mask_data: Box::new([[0; 128]; 128]),
            vattr_data: Box::new([[0; 128]; 128]),
            seas: [None; 10],
        };
        s.set_pos(0, 0, false);
        s
    }
}

impl GroundChunkSoA {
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

    /// Loads a `.trn` buffer directly into cache-aligned SoA planes.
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

        let normals = build_tile_normals(&parsed.tiles);
        for (i, nv) in normals.iter().enumerate() {
            self.normal_x.0[i] = nv[0];
            self.normal_y.0[i] = nv[1];
            self.normal_z.0[i] = nv[2];
        }

        clamp_edge_heights(&mut parsed.tiles);
        self.mask_data = build_mask_data(&parsed.tiles, self.attach_enable);

        const INV_256: f32 = 1.0 / 256.0;
        for (i, t) in parsed.tiles.iter().enumerate() {
            self.raw_heights[i] = t.c_height;
            self.heights.0[i] = f32::from(t.c_height) * 0.1;
            self.raw_colors[i] = t.dw_color;
            self.color_r.0[i] = ((t.dw_color >> 16) & 0xFF) as f32 * INV_256;
            self.color_g.0[i] = ((t.dw_color >> 8) & 0xFF) as f32 * INV_256;
            self.color_b.0[i] = (t.dw_color & 0xFF) as f32 * INV_256;
            self.tile_indices[i] = t.s_tile_index;
            self.back_tile_indices[i] = t.s_back_tile_index;
            self.tile_uv_coords[i] = [t.by_tile_coord, t.by_back_tile_coord];
        }
        Ok(())
    }

    #[inline]
    fn copy_seam_tile(dst: &mut Self, dst_idx: usize, src: &Self, src_idx: usize) {
        dst.raw_heights[dst_idx] = src.raw_heights[src_idx];
        dst.heights.0[dst_idx] = src.heights.0[src_idx];
        dst.raw_colors[dst_idx] = src.raw_colors[src_idx];
        dst.color_r.0[dst_idx] = src.color_r.0[src_idx];
        dst.color_g.0[dst_idx] = src.color_g.0[src_idx];
        dst.color_b.0[dst_idx] = src.color_b.0[src_idx];
        dst.normal_x.0[dst_idx] = src.normal_x.0[src_idx];
        dst.normal_y.0[dst_idx] = src.normal_y.0[src_idx];
        dst.normal_z.0[dst_idx] = src.normal_z.0[src_idx];
    }

    /// Stitches boundary SoA planes between `self` and an adjacent `other` chunk (`TMGround::Attach`).
    pub fn attach_neighbor(&mut self, other: &mut Self) -> Option<AttachSide> {
        if other.offset_index[0] == self.offset_index[0] + 1 {
            for i in 0..64usize {
                Self::copy_seam_tile(other, 64 * i, self, 64 * i + 63);
            }
            self.minimap_pos = 0;
            other.minimap_pos = 1;
            Some(AttachSide::Right)
        } else if other.offset_index[0] == self.offset_index[0] - 1 {
            for i in 0..64usize {
                Self::copy_seam_tile(self, 64 * i, other, 64 * i + 63);
            }
            self.minimap_pos = 1;
            other.minimap_pos = 0;
            Some(AttachSide::Left)
        } else if other.offset_index[1] == self.offset_index[1] + 1 {
            for i in 0..64usize {
                Self::copy_seam_tile(other, i, self, i + 4032);
            }
            self.minimap_pos = 0;
            other.minimap_pos = 2;
            Some(AttachSide::Down)
        } else if other.offset_index[1] == self.offset_index[1] - 1 {
            for i in 0..64usize {
                Self::copy_seam_tile(self, i, other, i + 4032);
            }
            self.minimap_pos = 2;
            other.minimap_pos = 0;
            Some(AttachSide::Up)
        } else {
            None
        }
    }

    /// Fast 2D half-cell barycentric terrain height query (`0` divisions, `0` 3D cross products).
    #[inline]
    #[must_use]
    pub fn get_height(&self, pos: [f32; 2]) -> f32 {
        let lx = pos[0] - self.offset[0];
        let ly = pos[1] - self.offset[1];
        let nx = (lx * 0.5) as i32;
        let ny = (ly * 0.5) as i32;
        if nx < 0 || ny < 0 || nx > 64 || ny > 64 {
            return -10000.0;
        }
        if nx < 64 && ny < 64 && lx >= 0.0 && ly >= 0.0 {
            let ux = nx as usize;
            let uy = ny as usize;
            let ux1 = (ux + 1).min(63);
            let uy1 = (uy + 1).min(63);
            let row0 = uy << 6;
            let row1 = uy1 << 6;
            let h0 = self.heights.0[ux + row0];
            let h2 = self.heights.0[ux1 + row0];
            let h6 = self.heights.0[ux + row1];
            let h8 = self.heights.0[ux1 + row1];

            let u = (lx - (nx as f32) * 2.0) * 0.5;
            let v = (ly - (ny as f32) * 2.0) * 0.5;
            if u + v <= 1.0 {
                return h0 + u * (h2 - h0) + v * (h6 - h0);
            }
            let u2 = 1.0 - u;
            let v2 = 1.0 - v;
            return h8 + u2 * (h6 - h8) + v2 * (h2 - h8);
        }
        if nx > 63 || ny > 63 {
            return -10000.0;
        }
        let ux = nx as usize;
        let uy = ny as usize;
        let ux1 = (ux + 1).min(63);
        let uy1 = (uy + 1).min(63);
        (0.1 + self.heights.0[ux + (uy << 6)]
            + self.heights.0[ux1 + (uy << 6)]
            + self.heights.0[ux + (uy1 << 6)]
            + self.heights.0[ux1 + (uy1 << 6)])
            * 0.25
    }

    /// Queries the `128 x 128` mask cell at `pos`, returning `-10000` outside `[0, 128)`.
    #[inline]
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

    /// Interpolates the 4-corner terrain diffuse color directly from pre-unpacked RGB SoA planes.
    #[inline]
    #[must_use]
    pub fn get_color(&self, pos: [f32; 2]) -> GroundColorRgba {
        let lx = pos[0] - self.offset[0];
        let ly = pos[1] - self.offset[1];
        let nx = (lx * 0.5) as i32;
        let ny = (ly * 0.5) as i32;
        if !(0..=63).contains(&nx) || !(0..=63).contains(&ny) {
            return GroundColorRgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            };
        }
        let ux = nx as usize;
        let uy = ny as usize;
        let ux1 = (ux + 1).min(63);
        let uy1 = (uy + 1).min(63);
        let i0 = ux + (uy << 6);
        let i1 = ux1 + (uy << 6);
        let i2 = ux + (uy1 << 6);
        let i3 = ux1 + (uy1 << 6);

        let fdx = (nx as f32 * 2.0) - lx;
        let fdy = (ny as f32 * 2.0) - ly;
        let w3 = fdx + fdy;
        let w0 = (4.0 - fdx) - fdy;
        let w1 = (fdx + 2.0) - fdy;
        let w2 = (2.0 - fdx) + fdy;
        const INV_12: f32 = 1.0 / 12.0;

        GroundColorRgba {
            r: (((w3 * self.color_r.0[i3]) + (w0 * self.color_r.0[i0]))
                + (w1 * self.color_r.0[i1])
                + (w2 * self.color_r.0[i2]))
                * INV_12,
            g: (((w3 * self.color_g.0[i3]) + (w0 * self.color_g.0[i0]))
                + (w1 * self.color_g.0[i1])
                + (w2 * self.color_g.0[i2]))
                * INV_12,
            b: (((w3 * self.color_b.0[i3]) + (w0 * self.color_b.0[i0]))
                + (w1 * self.color_b.0[i1])
                + (w2 * self.color_b.0[i2]))
                * INV_12,
            a: 1.0,
        }
    }

    /// Updates both `raw_colors` and pre-unpacked `color_r/g/b` at tile `(pos - offset) / 2`.
    #[inline]
    pub fn set_color(&mut self, pos: [f32; 2], dw_color: u32) {
        let nx = (pos[0] - self.offset[0]) as i32 / 2;
        let ny = (pos[1] - self.offset[1]) as i32 / 2;
        if (0..=63).contains(&nx) && (0..=63).contains(&ny) {
            let idx = (nx as usize) + ((ny as usize) << 6);
            const INV_256: f32 = 1.0 / 256.0;
            self.raw_colors[idx] = dw_color;
            self.color_r.0[idx] = ((dw_color >> 16) & 0xFF) as f32 * INV_256;
            self.color_g.0[idx] = ((dw_color >> 8) & 0xFF) as f32 * INV_256;
            self.color_b.0[idx] = (dw_color & 0xFF) as f32 * INV_256;
        }
    }

    /// Bounds-checked tile surface sound classifier (`TMGround::GetTileType`).
    #[inline]
    #[must_use]
    pub fn get_tile_type(&self, pos: [f32; 2], legacy_compat: bool) -> i32 {
        let nx = (pos[0] - self.offset[0]) as i32;
        let ny = (pos[1] - self.offset[1]) as i32;
        if !(0..128).contains(&nx) || !(0..128).contains(&ny) {
            return 3;
        }
        let ux = nx as usize;
        let uy = ny as usize;
        classify_tile_type(
            self.tile_indices[(ux >> 1) + ((uy >> 1) << 6)],
            self.vattr_data[uy][ux],
            legacy_compat,
        )
    }

    /// Checks water submersion against attached `seas` (`TMGround::IsInWater`).
    #[inline]
    #[must_use]
    pub fn is_in_water(&self, pos: [f32; 2], terrain_height: f32) -> Option<f32> {
        is_in_water(pos, terrain_height, &self.seas)
    }

    /// Queries wave water height at `pos`, returning `-100.0` if outside all `seas`.
    #[inline]
    #[must_use]
    pub fn get_water_height(&self, pos: [f32; 2]) -> (f32, Option<f32>) {
        match get_water_height(pos, &self.seas) {
            Some(wh) => (wh, Some(wh)),
            None => (-100.0, None),
        }
    }
}
