//! Binary `.trn` terrain chunk parser and `cdata.bin` checksum verifier.

use std::fmt;

use crate::tables::{attach_enable_flags, default_checksum_matrix, dungeon_zone_for_pos};

/// Number of `2x2` terrain tiles along one axis of a chunk (`64`).
pub const CHUNK_TILES_DIM: usize = 64;
/// Total number of terrain tiles per chunk (`64 * 64 = 4096`).
pub const CHUNK_TILE_COUNT: usize = CHUNK_TILES_DIM * CHUNK_TILES_DIM;
/// Serialized byte size of a single [`FileTileInfo`] entry (`12` bytes).
pub const FILE_TILE_BYTES: usize = 12;
/// Total serialized byte size of the 4096-tile payload (`49,152` bytes).
pub const TILE_PAYLOAD_BYTES: usize = CHUNK_TILE_COUNT * FILE_TILE_BYTES;

/// Decoded 12-byte WYD Global `.trn` tile entry.
///
/// # Examples
/// ```
/// use tmclient_world::FileTileInfo;
///
/// let tile = FileTileInfo {
///     c_height: -12,
///     by_tile_coord: 3,
///     by_back_tile_coord: 14,
///     c_reserved: 0,
///     s_tile_index: 42,
///     s_back_tile_index: 7,
///     dw_color: 0xFF80_90A0,
/// };
/// assert_eq!(FileTileInfo::from_le_bytes(tile.to_le_bytes()), tile);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileTileInfo {
    /// Signed terrain elevation (`0.1` world units per step).
    pub c_height: i8,
    /// Primary UV coordinate index into [`crate::TILE_COORD_LIST`].
    pub by_tile_coord: u8,
    /// Blend UV coordinate index into [`crate::BACK_TILE_COORD_LIST`].
    pub by_back_tile_coord: u8,
    /// Padding/reserved byte in the WYD Global `.trn` record.
    pub c_reserved: i8,
    /// Primary texture index offset from [`crate::TILE_TEXTURE_BASE`].
    pub s_tile_index: i16,
    /// Background texture index offset from [`crate::BACK_TILE_TEXTURE_BASE`].
    pub s_back_tile_index: i16,
    /// Packed `0xAARRGGBB` vertex diffuse color.
    pub dw_color: u32,
}

impl FileTileInfo {
    /// Decodes a 12-byte little-endian `.trn` tile record.
    #[must_use]
    pub const fn from_le_bytes(b: [u8; 12]) -> Self {
        Self {
            c_height: b[0] as i8,
            by_tile_coord: b[1],
            by_back_tile_coord: b[2],
            c_reserved: b[3] as i8,
            s_tile_index: i16::from_le_bytes([b[4], b[5]]),
            s_back_tile_index: i16::from_le_bytes([b[6], b[7]]),
            dw_color: u32::from_le_bytes([b[8], b[9], b[10], b[11]]),
        }
    }

    /// Encodes this tile record back into 12 little-endian bytes.
    #[must_use]
    pub const fn to_le_bytes(self) -> [u8; 12] {
        let t = self.s_tile_index.to_le_bytes();
        let bt = self.s_back_tile_index.to_le_bytes();
        let c = self.dw_color.to_le_bytes();
        [
            self.c_height as u8,
            self.by_tile_coord,
            self.by_back_tile_coord,
            self.c_reserved as u8,
            t[0],
            t[1],
            bt[0],
            bt[1],
            c[0],
            c[1],
            c[2],
            c[3],
        ]
    }
}

/// Errors produced when parsing `cdata.bin` or `.trn` terrain files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrnError {
    /// `cdata.bin` did not contain the required `64 * 32 * 4 = 8,192` bytes.
    InvalidCdataLength(usize),
    /// `.trn` byte slice ended before reading header or 49,152-byte tile payload.
    TruncatedTrn {
        /// Actual slice length.
        actual: usize,
        /// Minimum required length.
        expected: usize,
    },
    /// Chunk coordinates `(pos_x, pos_y)` exceeded the `32 x 64` checksum table bounds.
    ChunkCoordsOutOfBounds {
        /// Chunk X coordinate (`>= 32` is invalid).
        pos_x: u8,
        /// Chunk Y coordinate (`>= 64` is invalid).
        pos_y: u8,
    },
    /// Signed byte sum of the tile payload failed `cdata.bin` integrity verification.
    ChecksumMismatch {
        /// Chunk X coordinate.
        pos_x: u8,
        /// Chunk Y coordinate.
        pos_y: u8,
        /// Expected checksum in `cdata.bin`.
        expected: i32,
        /// Computed `sum(i8) + pos_x * pos_y`.
        computed: i32,
    },
}

impl fmt::Display for TrnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCdataLength(n) => write!(f, "invalid cdata.bin length: {n} (expected 8192)"),
            Self::TruncatedTrn { actual, expected } => {
                write!(f, "truncated .trn buffer: {actual} bytes (need >= {expected})")
            }
            Self::ChunkCoordsOutOfBounds { pos_x, pos_y } => {
                write!(f, "chunk coords ({pos_x}, {pos_y}) exceed 32x64 checksum matrix")
            }
            Self::ChecksumMismatch {
                pos_x,
                pos_y,
                expected,
                computed,
            } => write!(
                f,
                "checksum mismatch at ({pos_x}, {pos_y}): expected {expected}, got {computed}"
            ),
        }
    }
}

impl std::error::Error for TrnError {}

/// Bounds-checked `64 x 32` terrain checksum matrix (`cdata.bin`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChecksumMatrix {
    /// Checksum entries indexed as `[pos_y][pos_x]`.
    pub entries: [[i32; 32]; 64],
}

impl Default for ChecksumMatrix {
    fn default() -> Self {
        Self {
            entries: default_checksum_matrix(),
        }
    }
}

impl ChecksumMatrix {
    /// Decodes `cdata.bin` (`8,192` little-endian bytes = `64 x 32` `i32` entries).
    pub fn from_cdata_bytes(bytes: &[u8]) -> Result<Self, TrnError> {
        if bytes.len() < 64 * 32 * 4 {
            return Err(TrnError::InvalidCdataLength(bytes.len()));
        }
        let mut entries = [[0i32; 32]; 64];
        for (y, row) in entries.iter_mut().enumerate() {
            for (x, slot) in row.iter_mut().enumerate() {
                let off = (y * 32 + x) * 4;
                *slot = i32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]);
            }
        }
        Ok(Self { entries })
    }

    /// Computes the legacy signed-byte `.trn` checksum for `raw_tiles` at `(pos_x, pos_y)`.
    #[must_use]
    pub fn compute_tile_checksum(pos_x: u8, pos_y: u8, raw_tiles: &[u8]) -> i32 {
        let sum = raw_tiles
            .iter()
            .fold(0i32, |acc, &b| acc.wrapping_add(i32::from(b as i8)));
        sum.wrapping_add(i32::from(pos_x) * i32::from(pos_y))
    }

    /// Verifies `(pos_x, pos_y)` and `raw_tiles` against the `64 x 32` matrix without OOB indexing.
    pub fn verify(&self, pos_x: u8, pos_y: u8, raw_tiles: &[u8]) -> Result<(), TrnError> {
        let x = pos_x as usize;
        let y = pos_y as usize;
        if x >= 32 || y >= 64 {
            return Err(TrnError::ChunkCoordsOutOfBounds { pos_x, pos_y });
        }
        let expected = self.entries[y][x];
        let computed = Self::compute_tile_checksum(pos_x, pos_y, raw_tiles);
        if expected != computed {
            return Err(TrnError::ChecksumMismatch {
                pos_x,
                pos_y,
                expected,
                computed,
            });
        }
        Ok(())
    }
}

/// Decoded `.trn` chunk header and raw un-clamped 4096-tile array.
#[derive(Clone, Debug)]
pub struct ParsedTrnChunk {
    /// NUL-terminated map name safely clamped to `127` content bytes (`128` total).
    pub map_name: [u8; 128],
    /// Number of valid map name bytes before the NUL terminator (`<= 127`).
    pub map_name_len: usize,
    /// Chunk grid X coordinate (`bPosX`).
    pub pos_x: u8,
    /// Chunk grid Y coordinate (`bPosY`).
    pub pos_y: u8,
    /// Dungeon zone ID (`0..=5`).
    pub dungeon_zone: i32,
    /// Optional `[left, right, up, down]` seam flags if `(pos_x, pos_y)` has an entry.
    pub attach_flags: Option<[i8; 4]>,
    /// Un-clamped 4096 tile records as stored on disk (ready for normal computation).
    pub tiles: Box<[FileTileInfo; CHUNK_TILE_COUNT]>,
}

impl ParsedTrnChunk {
    /// Returns the map name up to the first NUL byte.
    #[must_use]
    pub fn map_name_bytes(&self) -> &[u8] {
        let nul = self.map_name[..self.map_name_len]
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.map_name_len);
        &self.map_name[..nul]
    }
}

/// Parses a binary `.trn` terrain buffer, enforcing map-name and checksum bounds safety.
pub fn parse_trn_bytes(
    bytes: &[u8],
    checksums: Option<&ChecksumMatrix>,
    legacy_compat: bool,
) -> Result<ParsedTrnChunk, TrnError> {
    if bytes.is_empty() {
        return Err(TrnError::TruncatedTrn {
            actual: 0,
            expected: 3 + TILE_PAYLOAD_BYTES,
        });
    }
    let raw_name_len = bytes[0] as usize;
    let stream_name_len = if legacy_compat {
        raw_name_len.min(128)
    } else {
        raw_name_len
    };
    let header_end = 1 + stream_name_len + 2;
    let total_needed = header_end + TILE_PAYLOAD_BYTES;
    if bytes.len() < total_needed {
        return Err(TrnError::TruncatedTrn {
            actual: bytes.len(),
            expected: total_needed,
        });
    }

    let mut map_name = [0u8; 128];
    let copy_len = stream_name_len.min(127);
    map_name[..copy_len].copy_from_slice(&bytes[1..1 + copy_len]);

    let pos_x = bytes[1 + stream_name_len];
    let pos_y = bytes[1 + stream_name_len + 1];
    let raw_tiles = &bytes[header_end..total_needed];

    if let Some(matrix) = checksums {
        matrix.verify(pos_x, pos_y, raw_tiles)?;
    }

    let mut tiles = Box::new([FileTileInfo::default(); CHUNK_TILE_COUNT]);
    for (i, slot) in tiles.iter_mut().enumerate() {
        let off = i * FILE_TILE_BYTES;
        let mut rec = [0u8; 12];
        rec.copy_from_slice(&raw_tiles[off..off + 12]);
        *slot = FileTileInfo::from_le_bytes(rec);
    }

    let dungeon_zone = dungeon_zone_for_pos(i32::from(pos_x), i32::from(pos_y), legacy_compat);
    let attach_flags = attach_enable_flags(i32::from(pos_x), i32::from(pos_y));

    Ok(ParsedTrnChunk {
        map_name,
        map_name_len: copy_len,
        pos_x,
        pos_y,
        dungeon_zone,
        attach_flags,
        tiles,
    })
}
