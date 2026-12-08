//! Real `data/global` and hermetic synthetic corpus loader plus reusable SoA workspace arena for
//! `tmclient-world` 100-seed parity and 4-stage PGO benchmarking.

use std::fs;
use std::path::Path;

use crate::field_objects::FieldObjectSoA;
use crate::ground_scalar::GroundChunkScalar;
use crate::ground_soa::GroundChunkSoA;
use crate::structures_soa::StructureBatchSoA;
use crate::trn_codec::{ChecksumMatrix, FileTileInfo};
use crate::weather_soa::{ATTR_MAP_BYTES, RainSoA, SeaVertexAoS, SnowSoA, init_sea_grid_vertices};

/// Corpus of real or synthetic `Field*.trn`, `Field*.dat`, `cdata.bin`, and `AttributeMap.dat` buffers.
pub struct WorldWorkloadCorpus {
    pub cdata: ChecksumMatrix,
    pub trn_chunks: Vec<Vec<u8>>,
    pub dat_blobs: Vec<([i32; 2], Vec<u8>)>,
    pub attr_map: Vec<u8>,
    pub ground_soa: Vec<GroundChunkSoA>,
    pub ground_scalar: Vec<GroundChunkScalar>,
}

impl WorldWorkloadCorpus {
    /// Loads real WYD Global `data/global` files when available, falling back to a deterministic fixture.
    #[must_use]
    pub fn load_or_synthetic(data_dir: Option<&Path>) -> Self {
        if let Some(dir) = data_dir
            && let Some(loaded) = Self::try_load_real(dir)
        {
            return loaded;
        }
        Self::build_synthetic()
    }

    fn try_load_real(dir: &Path) -> Option<Self> {
        let env = dir.join("Env");
        let cdata_raw = fs::read(dir.join("cdata.bin")).ok()?;
        let cdata = ChecksumMatrix::from_cdata_bytes(&cdata_raw).ok()?;
        let attr_map = fs::read(env.join("AttributeMap.dat"))
            .ok()
            .filter(|v| v.len() >= ATTR_MAP_BYTES)?;

        let mut trn_chunks = Vec::new();
        let mut dat_blobs = Vec::new();
        for name in ["Field0101", "Field0329", "Field0630", "Field2121"] {
            if let Ok(tb) = fs::read(env.join(format!("{name}.trn"))) {
                trn_chunks.push(tb);
            }
            if let Ok(db) = fs::read(env.join(format!("{name}.dat"))) {
                let x = name[5..7].parse::<i32>().unwrap_or(1);
                let y = name[7..9].parse::<i32>().unwrap_or(1);
                dat_blobs.push(([x, y], db));
            }
        }
        if trn_chunks.is_empty() || dat_blobs.is_empty() {
            return None;
        }
        Some(Self::finalize(cdata, trn_chunks, dat_blobs, attr_map))
    }

    /// Builds a hermetic synthetic corpus covering 28-byte and 36-byte object records, terrain, and roofs.
    #[must_use]
    pub fn build_synthetic() -> Self {
        let mut trn = Vec::with_capacity(16 + 49_152);
        trn.push(5);
        trn.extend_from_slice(b"Armia");
        trn.extend_from_slice(&[16, 16]);
        let mut raw_tiles = vec![0u8; 49_152];
        for (idx, chunk) in raw_tiles.as_chunks_mut::<12>().0.iter_mut().enumerate() {
            let (x, y) = (idx & 63, idx >> 6);
            let tile = FileTileInfo {
                c_height: (((x * 5 + y * 7) % 45) as i8) - 12,
                by_tile_coord: (idx % 40) as u8,
                by_back_tile_coord: ((idx + 5) % 40) as u8,
                c_reserved: 0,
                s_tile_index: ((x + y) % 30) as i16,
                s_back_tile_index: 3,
                dw_color: 0xFF55_88CC,
            };
            *chunk = tile.to_le_bytes();
        }
        trn.extend_from_slice(&raw_tiles);

        let mut dat = Vec::with_capacity(512 * 32);
        for k in 0..256_u32 {
            let typ: u32 = match k % 6 {
                0 => 335,
                1 => 501,
                2 => 273,
                3 => 525,
                4 => 0x750,
                _ => 1528,
            };
            dat.extend_from_slice(&typ.to_le_bytes());
            for f in [(k % 120) as f32 + 0.5, ((k * 3) % 120) as f32 + 0.25, 4.5_f32, 1.2_f32] {
                dat.extend_from_slice(&f.to_le_bytes());
            }
            dat.extend_from_slice(&12_i32.to_le_bytes());
            dat.extend_from_slice(&((k % 9) as i32).to_le_bytes());
            if matches!(typ, 501..=506 | 511..=518 | 520..=599) {
                dat.extend_from_slice(&1.5_f32.to_le_bytes());
                dat.extend_from_slice(&2.25_f32.to_le_bytes());
            }
        }
        let mut attr = vec![0u8; ATTR_MAP_BYTES];
        for (i, slot) in attr.iter_mut().enumerate() {
            if i % 11 == 0 {
                *slot = 8;
            }
        }
        Self::finalize(ChecksumMatrix::default(), vec![trn], vec![([16, 16], dat)], attr)
    }

    fn finalize(
        cdata: ChecksumMatrix,
        trn_chunks: Vec<Vec<u8>>,
        dat_blobs: Vec<([i32; 2], Vec<u8>)>,
        attr_map: Vec<u8>,
    ) -> Self {
        let mut ground_soa = Vec::with_capacity(trn_chunks.len());
        let mut ground_scalar = Vec::with_capacity(trn_chunks.len());
        for tb in &trn_chunks {
            let (mut soa, mut scl) = (GroundChunkSoA::default(), GroundChunkScalar::default());
            let _ = soa.load_trn_bytes(tb, None, false);
            let _ = scl.load_trn_bytes(tb, None, false);
            ground_soa.push(soa);
            ground_scalar.push(scl);
        }
        Self {
            cdata,
            trn_chunks,
            dat_blobs,
            attr_map,
            ground_soa,
            ground_scalar,
        }
    }
}

/// Reusable SoA scratch buffers avoiding hot-loop heap allocations during `--mode soa` benchmarks.
pub struct WorldWorkspaceArena {
    pub obj_soa: FieldObjectSoA,
    pub sea_verts: Vec<SeaVertexAoS>,
    pub rain_soa: RainSoA,
    pub snow_soa: SnowSoA,
    pub struct_soa: StructureBatchSoA,
    pub rand_buf: Vec<u32>,
}

impl Default for WorldWorkspaceArena {
    fn default() -> Self {
        let mut sea_verts = vec![SeaVertexAoS::default(); 65 * 57];
        init_sea_grid_vertices(64, 56, &mut sea_verts);
        Self {
            obj_soa: FieldObjectSoA::default(),
            sea_verts,
            rain_soa: RainSoA::default(),
            snow_soa: SnowSoA::new(),
            struct_soa: StructureBatchSoA::default(),
            rand_buf: vec![0u32; 1024],
        }
    }
}
