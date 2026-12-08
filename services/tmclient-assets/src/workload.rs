//!Deterministic 100-seed visual asset workload corpus, FNV-1a/SplitMix64 primitives,
//! and pre-allocated `AssetWorkspaceArena`.

use std::fs;
use std::path::Path;

use crate::error::AssetError;
use crate::msa_parser::ParsedMsaMesh;
use crate::msh_parser::ParsedSkinMsh;
use crate::object_mask::{GLOBAL_OBJECT_MASK_COUNT, MASK_BYTES};
use crate::rc_bin_parser::RcControlRecord;
use crate::tex_list_soa::TextureTableSoA;
use crate::tex_set_atlas::UiTextureAtlas;
use crate::workload_audio::{AudioWorkloadArena, run_workload_7_audio};
use crate::workload_fixture::build_synthetic_fixture_corpus;
use crate::workload_kernels::run_workloads_1_to_3;
use crate::workload_mesh_ui::run_workloads_4_to_6;

/// Deterministic 64-bit FNV-1a hash accumulator matching the C++17 Stage 0 golden baseline.
#[derive(Debug, Clone, Copy)]
pub struct Fnv1a64 {
    /// Current 64-bit FNV-1a digest state.
    pub h: u64,
}

impl Default for Fnv1a64 {
    fn default() -> Self {
        Self::new()
    }
}

impl Fnv1a64 {
    /// Initializes FNV-1a with the standard offset basis `14695981039346656037`.
    #[inline]
    pub const fn new() -> Self {
        Self {
            h: 14695981039346656037_u64,
        }
    }

    /// Feeds a single byte.
    #[inline]
    pub fn u8(&mut self, v: u8) {
        self.h ^= u64::from(v);
        self.h = self.h.wrapping_mul(1099511628211_u64);
    }

    /// Feeds a 32-bit unsigned integer in little-endian byte order.
    #[inline]
    pub fn u32(&mut self, v: u32) {
        for b in v.to_le_bytes() {
            self.u8(b);
        }
    }

    /// Feeds a 32-bit signed integer in two's-complement little-endian byte order.
    #[inline]
    pub fn i32(&mut self, v: i32) {
        self.u32(v as u32);
    }

    /// Feeds an arbitrary byte slice.
    #[inline]
    pub fn bytes(&mut self, slice: &[u8]) {
        for &b in slice {
            self.u8(b);
        }
    }

    /// Feeds a quantized IEEE-754 float (`llround(v * 10_000.0)` as `i32`).
    #[inline]
    pub fn f32_q(&mut self, v: f32) {
        let q_away = (f64::from(v) * 10_000.0).round() as i64;
        self.i32(q_away as i32);
    }
}

/// Deterministic `SplitMix64` PRNG identical bit-for-bit to the C++17 Stage 0 harness.
#[derive(Debug, Clone, Copy)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    /// Seeds a new `SplitMix64` stream.
    #[inline]
    pub const fn new(seed: u64) -> Self {
        Self {
            state: seed.wrapping_add(0x9E37_79B9_7F4A_7C15),
        }
    }

    /// Advances state and returns the next 64-bit pseudorandom word.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Low 32 bits of [`Self::next_u64`].
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        self.next_u64() as u32
    }

    /// Uniform modulo sample in `0..hi` (`0` if `hi == 0`).
    #[inline]
    pub fn range(&mut self, hi: u32) -> u32 {
        if hi == 0 { 0 } else { self.next_u32() % hi }
    }
}

/// Pre-loaded raw bytes of the WYD Global visual asset corpus.
#[derive(Debug, Clone)]
pub struct RawAssetCorpus {
    /// `UI\UITextureListN.bin`
    pub ui_tex_list: Vec<u8>,
    /// `Effect\EffectTextureList.bin`
    pub eff_tex_list: Vec<u8>,
    /// `mesh\MeshTextureList.bin`
    pub mesh_tex_list: Vec<u8>,
    /// `Env\EnvTextureList3.bin`
    pub env_tex_list: Vec<u8>,
    /// `UI\UITextureSetList.txt`
    pub ui_tex_set_txt: String,
    /// `object.bin` (`1,048,580` bytes)
    pub object_bin: Vec<u8>,
    /// `mesh\BoneAni4.txt`
    pub bone_ani_txt: String,
    /// `mesh\ValidIndex.bin`
    pub valid_index_bin: Vec<u8>,
    /// `UI\FieldScene2.bin`
    pub field_scene_bin: Vec<u8>,
    /// `UI\SelCharScene2.bin`
    pub selchar_scene_bin: Vec<u8>,
    /// `UI\SelServerScene2.bin`
    pub selserver_scene_bin: Vec<u8>,
    /// `UI\chardesc*.txt`
    pub chardesc_txts: Vec<Vec<u8>>,
    /// Real `.wyt` files
    pub wyts: Vec<(String, Vec<u8>)>,
    /// Real `.wys` files
    pub wyss: Vec<(String, Vec<u8>)>,
    /// Real `.msa` files
    pub msas: Vec<(String, Vec<u8>)>,
    /// Real `.msh` files
    pub mshs: Vec<(String, Vec<u8>)>,
    /// Real `.bon` files
    pub bons: Vec<(String, Vec<u8>)>,
    /// Real `.ani` files
    pub anis: Vec<(String, Vec<u8>)>,
}

fn read_req(root: &Path, rel: &str) -> Result<Vec<u8>, AssetError> {
    fs::read(root.join(rel)).map_err(|_| AssetError::InvalidHeader {
        reason: "missing required visual asset file",
    })
}

impl RawAssetCorpus {
    /// Loads the real WYD Global visual asset corpus from `root` (e.g. `build/derust-cliente/Derust`).
    pub fn load_from_dir(root: &Path) -> Result<Self, AssetError> {
        let ui_set_bytes = read_req(root, "UI/UITextureSetList.txt")?;
        let bone_bytes = read_req(root, "mesh/BoneAni4.txt")?;

        let mut chardesc_txts = Vec::with_capacity(4);
        for d in [
            "UI/chardescbeast.txt",
            "UI/chardescfoema.txt",
            "UI/chardeschunter.txt",
            "UI/chardesctrans.txt",
        ] {
            chardesc_txts.push(read_req(root, d)?);
        }

        let load_list = |paths: &[&str]| -> Result<Vec<(String, Vec<u8>)>, AssetError> {
            let mut v = Vec::with_capacity(paths.len());
            for &p in paths {
                v.push((p.to_owned(), read_req(root, p)?));
            }
            Ok(v)
        };

        Ok(Self {
            ui_tex_list: read_req(root, "UI/UITextureListN.bin")?,
            eff_tex_list: read_req(root, "Effect/EffectTextureList.bin")?,
            mesh_tex_list: read_req(root, "mesh/MeshTextureList.bin")?,
            env_tex_list: read_req(root, "Env/EnvTextureList3.bin")?,
            ui_tex_set_txt: String::from_utf8_lossy(&ui_set_bytes).into_owned(),
            object_bin: read_req(root, "object.bin")?,
            bone_ani_txt: String::from_utf8_lossy(&bone_bytes).into_owned(),
            valid_index_bin: read_req(root, "mesh/ValidIndex.bin")?,
            field_scene_bin: read_req(root, "UI/FieldScene2.bin")?,
            selchar_scene_bin: read_req(root, "UI/SelCharScene2.bin")?,
            selserver_scene_bin: read_req(root, "UI/SelServerScene2.bin")?,
            chardesc_txts,
            wyts: load_list(&[
                "UI/AutoTrade.wyt",
                "UI/Combine102.wyt",
                "UI/Combine103.wyt",
                "UI/Combine104.wyt",
                "UI/Combine92.wyt",
                "UI/CombineEvent.wyt",
                "UI/GameGrade.wyt",
                "UI/Hellgate_icon.wyt",
            ])?,
            wyss: load_list(&[
                "mesh/BL010101.wys",
                "mesh/Bownew1.wys",
                "mesh/CharmPowder.wys",
                "mesh/CharmStone.wys",
                "mesh/GreenPolice.wys",
                "mesh/HgateP.wys",
                "mesh/HgateS.wys",
                "mesh/KK010103.wys",
            ])?,
            msas: load_list(&[
                "mesh/Bownew1.msa",
                "mesh/CharmPowder.msa",
                "mesh/CharmStone.msa",
                "mesh/HgateP.msa",
                "mesh/HgateS.msa",
                "mesh/Lunch1.msa",
                "mesh/Rechan.msa",
                "mesh/Spearnew1.msa",
            ])?,
            mshs: load_list(&[
                "mesh/BL010101.msh",
                "mesh/BL010201.msh",
                "mesh/BL010301.msh",
                "mesh/BL010401.msh",
                "mesh/CP010101.msh",
                "mesh/CP010102.msh",
                "mesh/CP010106.msh",
                "mesh/CP010107.msh",
            ])?,
            bons: load_list(&[
                "mesh/BL01.bon",
                "mesh/CP01.bon",
                "mesh/DD01.bon",
                "mesh/KK01.bon",
                "mesh/LB01.bon",
                "mesh/LK01.bon",
            ])?,
            anis: load_list(&[
                "mesh/BL010101.ani",
                "mesh/BL010102.ani",
                "mesh/BL010103.ani",
                "mesh/BL010104.ani",
                "mesh/BL010105.ani",
                "mesh/BL010106.ani",
            ])?,
        })
    }

    /// Synthesizes a deterministic in-memory visual asset corpus for clean CI runners.
    #[inline]
    pub fn build_synthetic_fixture() -> Self {
        build_synthetic_fixture_corpus()
    }
}

/// Pre-indexed SoA tables and reusable scratch buffers for zero-allocation Stage 3 (`soa_simd`)
/// and Stage 4 (`pgo_lto`) execution.
#[derive(Debug, Clone)]
pub struct AssetWorkspaceArena {
    /// SoA UI texture table (`512` slots).
    pub ui_soa: TextureTableSoA,
    /// SoA Effect texture table (`600` slots).
    pub eff_soa: TextureTableSoA,
    /// SoA Model texture table (`1024` benchmark slots).
    pub mesh_soa: TextureTableSoA,
    /// SoA Environment texture table (`512` slots).
    pub env_soa: TextureTableSoA,
    /// Flat UI sub-rectangle atlas (`600` sets).
    pub atlas: UiTextureAtlas,
    /// Precomputed 512x512 base source pixels for dynamic blitter workload.
    pub base_src32: Vec<u32>,
    /// Reusable 256x256 destination surface scratch buffer.
    pub dst32_scratch: Vec<u32>,
    /// Reusable `.wyt` -> TGA transcode buffer.
    pub tga_scratch: Vec<u8>,
    /// Reusable `.wys` -> DDS transcode buffer.
    pub dds_scratch: Vec<u8>,
    /// Reusable decrypted `object.bin` collision mask buffer.
    pub mask_scratch: Vec<u8>,
    /// Reusable `.msa` static mesh scratch arena.
    pub msa_scratch: ParsedMsaMesh,
    /// Reusable `.msh` skeletal mesh scratch arena.
    pub msh_scratch: ParsedSkinMsh,
    /// Reusable `.ani` quaternion batch buffer.
    pub quat_scratch: Vec<[f32; 4]>,
    /// Reusable `ReadRCBin` UI control vector.
    pub rc_scratch: Vec<RcControlRecord>,
    /// Reusable Wave 14 WAV/BGM `.bon` audio arena.
    pub audio_arena: AudioWorkloadArena,
}

impl AssetWorkspaceArena {
    /// Pre-indexes SoA texture tables, UI atlas, and reusable buffers from `corpus`.
    pub fn from_corpus(corpus: &RawAssetCorpus) -> Self {
        let mut base_src32 = Vec::with_capacity(512 * 512);
        for i in 0..(512 * 512_u32) {
            base_src32.push(i.wrapping_mul(2_654_435_761));
        }
        Self {
            ui_soa: TextureTableSoA::from_global_bytes(&corpus.ui_tex_list, 512),
            eff_soa: TextureTableSoA::from_global_bytes(&corpus.eff_tex_list, 600),
            mesh_soa: TextureTableSoA::from_global_bytes(&corpus.mesh_tex_list, 1024),
            env_soa: TextureTableSoA::from_global_bytes(&corpus.env_tex_list, 512),
            atlas: UiTextureAtlas::parse_text(&corpus.ui_tex_set_txt),
            base_src32,
            dst32_scratch: vec![0_u32; 256 * 256],
            tga_scratch: Vec::with_capacity(300_000),
            dds_scratch: Vec::with_capacity(200_000),
            mask_scratch: vec![0_u8; GLOBAL_OBJECT_MASK_COUNT * MASK_BYTES],
            msa_scratch: ParsedMsaMesh::default(),
            msh_scratch: ParsedSkinMsh::default(),
            quat_scratch: Vec::with_capacity(2500),
            rc_scratch: Vec::with_capacity(1400),
            audio_arena: AudioWorkloadArena::default(),
        }
    }
}

/// Executes all 7 visual & audio asset workloads for deterministic `seed`, returning `(fnv_digest, fsum)`.
pub fn run_seed(seed: u32, corpus: &RawAssetCorpus, arena: &mut AssetWorkspaceArena, scalar_mode: bool) -> (u64, f64) {
    let mut rng = SplitMix64::new(u64::from(seed));
    let mut fnv = Fnv1a64::new();
    let mut fsum = 0.0_f64;

    run_workloads_1_to_3(seed, corpus, arena, scalar_mode, &mut rng, &mut fnv);
    run_workloads_4_to_6(seed, corpus, arena, scalar_mode, &mut rng, &mut fnv, &mut fsum);
    run_workload_7_audio(seed, &mut arena.audio_arena, scalar_mode, &mut rng, &mut fnv, &mut fsum);

    (fnv.h, fsum)
}
