//! Deterministic 100-seed `SplitMix64` + `FNV-1a` workload runner exercising Wave 10
//! (sword-swing ribbon trails, saturating billboards, magic-arrow/meteor trajectories) and
//! Wave 13 (effect meshes, charge/start/rotate, ballistic/spark/dust emitters, and 22 remaining
//! visual skills) in both AoS (`scalar`) and pre-allocated Struct-of-Arrays (`soa`) modes.

use core::f32::consts::PI;

use crate::billboard_soa::BillboardBatchSoA;
use crate::d3d_math::{Fvf322Vertex, SlerpArc, mat4_from_quat, mat4_identity, quat_from_mat4};
use crate::effect_mesh_soa::EffectMeshBatchSoA;
use crate::particle_emitters_soa::ParticleEmitterBatchSoA;
use crate::skill_kinematics::SkillProjectileBatchSoA;
use crate::skills_aoe_buffs::Wave13SkillBatchSoA;
use crate::sw_swing_soa::{
    SW_SWING_HISTORY_LEN, SW_SWING_VERTEX_COUNT, SwSwingStepInput, SwSwingTrailSoA, resolve_sw_mix_color,
    step_sw_swing_ribbon, step_sw_swing_with_window_arcs,
};
use crate::workload_kernels::{step_billboards_workload, step_skills_workload};
use crate::workload_wave13_kernels::{step_wave13_emitters_workload, step_wave13_meshes_workload};
use crate::workload_wave13_skills::step_wave13_skills_workload;

/// Deterministic 64-bit FNV-1a digest accumulator.
#[derive(Clone, Copy, Debug)]
pub struct Fnv1a64 {
    /// Current 64-bit FNV-1a hash state.
    pub h: u64,
}

impl Default for Fnv1a64 {
    fn default() -> Self {
        Self::new()
    }
}

impl Fnv1a64 {
    /// Initializes FNV-1a with standard offset basis `14695981039346656037`.
    #[inline]
    pub const fn new() -> Self {
        Self {
            h: 14_695_981_039_346_656_037,
        }
    }

    /// Feeds one byte.
    #[inline]
    pub fn u8(&mut self, v: u8) {
        self.h ^= u64::from(v);
        self.h = self.h.wrapping_mul(1_099_511_628_211);
    }

    /// Feeds a 32-bit unsigned integer in little-endian byte order.
    #[inline]
    pub fn u32(&mut self, v: u32) {
        for b in v.to_le_bytes() {
            self.u8(b);
        }
    }

    /// Feeds a quantized `f32` (`round(v * 10_000.0)` as `i32`).
    #[inline]
    pub fn f32_q(&mut self, v: f32) {
        let q = (f64::from(v) * 10_000.0).round() as i64;
        self.u32((q as i32) as u32);
    }
}

/// Deterministic `SplitMix64` PRNG stream identical to the C++17 Stage 0 baseline harness.
#[derive(Clone, Copy, Debug)]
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

    /// Advances state and returns the next 64-bit word.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Returns a uniform float in `[0.0, 1.0)`.
    #[inline]
    pub fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) * (1.0 / ((1_u32 << 24) as f32))
    }
}

/// Reusable Struct-of-Arrays scratch arena eliminating per-tick allocations in `soa` mode.
#[derive(Clone, Debug)]
pub struct VfxWorkspaceArena {
    /// Reusable SoA billboard batch (`512` particles per seed, Wave 10).
    pub billboards: BillboardBatchSoA,
    /// Reusable SoA skill projectile batch (`256` projectiles per seed, Wave 10).
    pub skills: SkillProjectileBatchSoA,
    /// Reusable SoA sword-swing bone trail history ring (Wave 10).
    pub trail: SwSwingTrailSoA,
    /// Reusable 48-slot rotation matrix history buffer (Wave 10).
    pub rot_history: Box<[[f32; 16]; SW_SWING_HISTORY_LEN]>,
    /// Reusable 32-vertex `FVF-322` triangle-strip scratch buffer (Wave 10).
    pub strip_buf: [Fvf322Vertex; SW_SWING_VERTEX_COUNT],
    /// Reusable SoA Wave 13 mesh/charge/rotate/start batch (`384` instances per seed).
    pub meshes13: EffectMeshBatchSoA,
    /// Reusable SoA Wave 13 particle/firework/dust/billboard2..4 batch (`512` instances per seed).
    pub emitters13: ParticleEmitterBatchSoA,
    /// Reusable SoA Wave 13 melee/shield/portal/AoE skill batch (`256` instances per seed).
    pub skills13: Wave13SkillBatchSoA,
}

impl Default for VfxWorkspaceArena {
    fn default() -> Self {
        Self::new()
    }
}

impl VfxWorkspaceArena {
    /// Pre-allocates all Wave 10 and Wave 13 VFX SoA workspace buffers.
    pub fn new() -> Self {
        Self {
            billboards: BillboardBatchSoA::with_capacity(512),
            skills: SkillProjectileBatchSoA::with_capacity(256),
            trail: SwSwingTrailSoA::new(),
            rot_history: Box::new([mat4_identity(); SW_SWING_HISTORY_LEN]),
            strip_buf: [Fvf322Vertex::default(); SW_SWING_VERTEX_COUNT],
            meshes13: EffectMeshBatchSoA::with_capacity(384),
            emitters13: ParticleEmitterBatchSoA::with_capacity(512),
            skills13: Wave13SkillBatchSoA::with_capacity(256),
        }
    }
}

/// Runs one deterministic Wave 13-only seed (`384` meshes + `512` emitters + `256` skills x `8`
/// ticks = `1,152` entities), matching the C++17 Stage 0 golden baseline bit-for-bit.
///
/// # Examples
///
/// ```
/// use tmclient_vfx::workload::{VfxWorkspaceArena, run_wave13_seed};
///
/// let mut arena = VfxWorkspaceArena::new();
/// let (d_scalar, f_scalar) = run_wave13_seed(42, &mut arena, true);
/// let (d_soa, f_soa) = run_wave13_seed(42, &mut arena, false);
/// assert_eq!(d_scalar, d_soa);
/// assert!((f_scalar - f_soa).abs() < 1e-9);
/// ```
pub fn run_wave13_seed(seed: u32, arena: &mut VfxWorkspaceArena, scalar_mode: bool) -> (u64, f64) {
    let mut rng = SplitMix64::new(u64::from(seed) ^ 0x5741_5645_3133);
    let mut fnv = Fnv1a64::new();
    let mut fsum = 0.0_f64;
    step_wave13_meshes_workload(&mut rng, &mut fnv, &mut fsum, arena, scalar_mode);
    step_wave13_emitters_workload(&mut rng, &mut fnv, &mut fsum, arena, scalar_mode);
    step_wave13_skills_workload(&mut rng, &mut fnv, &mut fsum, arena, scalar_mode);
    (fnv.h, fsum)
}

/// Runs one combined Wave 10 + Wave 13 deterministic seed, returning `(fnv_digest, fsum)`.
///
/// # Examples
///
/// ```
/// use tmclient_vfx::workload::{VfxWorkspaceArena, run_seed};
///
/// let mut arena = VfxWorkspaceArena::new();
/// let (d_scalar, f_scalar) = run_seed(7, &mut arena, true);
/// let (d_soa, f_soa) = run_seed(7, &mut arena, false);
/// assert_eq!(d_scalar, d_soa);
/// assert!((f_scalar - f_soa).abs() < 1e-9);
/// ```
pub fn run_seed(seed: u32, arena: &mut VfxWorkspaceArena, scalar_mode: bool) -> (u64, f64) {
    let mut rng = SplitMix64::new(u64::from(seed));
    let mut fnv = Fnv1a64::new();
    let mut fsum = 0.0_f64;

    arena.trail.clear();
    for (idx, mat_slot) in arena.rot_history.iter_mut().enumerate() {
        let ang = rng.next_f32() * PI;
        let half = 0.5 * ang;
        *mat_slot = mat4_from_quat([0.0, half.sin(), 0.0, half.cos()]);
        let bx = (idx as f32) * 0.15;
        let by = (ang * 0.5).sin();
        arena.trail.push_sample([bx, by, 0.0], [bx, by + 1.8, 0.4]);
    }
    let mix_code = 80 + ((rng.next_u64() % 65) as u8);
    fnv.u32(resolve_sw_mix_color(mix_code).unwrap_or(0));

    let pre_arcs: Option<[SlerpArc; SW_SWING_HISTORY_LEN - 1]> = if scalar_mode {
        None
    } else {
        let quats: [[f32; 4]; SW_SWING_HISTORY_LEN] = core::array::from_fn(|i| quat_from_mat4(&arena.rot_history[i]));
        Some(core::array::from_fn(|i| SlerpArc::new(quats[i], quats[i + 1])))
    };

    let id = mat4_identity();
    for step_idx in 4..20_u32 {
        let inp = SwSwingStepInput {
            server_time: 1000 + step_idx * 100 + 40,
            start_time: 1000,
            parent_fps: 30,
            num_ticks: 28,
            weapon_type: if (step_idx & 3) == 0 { 33 } else { 1 },
            effect_length: 2.2,
            tint_r: 255,
            tint_g: 220,
            tint_b: 180,
            mat_effect: id,
            mat_effect_mat: id,
            mat_effect_combine: id,
        };
        let out = if let Some(ref all_arcs) = pre_arcs {
            let base = (step_idx as usize) - 3;
            let win = [
                all_arcs[base],
                all_arcs[base + 1],
                all_arcs[base + 2],
                all_arcs[base + 3],
            ];
            step_sw_swing_with_window_arcs(&inp, &win, &mut arena.strip_buf)
        } else {
            step_sw_swing_ribbon(&inp, &arena.rot_history, &mut arena.strip_buf)
        };
        fnv.u8(out.draw);
        for v in &arena.strip_buf {
            fnv.f32_q(v.x);
            fnv.u32(v.diffuse);
            fsum += f64::from(v.x + v.y + v.z + v.tu);
        }
    }
    if arena
        .trail
        .build_catmull_rom_strip([240, 200, 255], &mut arena.strip_buf)
    {
        for v in &arena.strip_buf {
            fnv.f32_q(v.y);
            fnv.u32(v.diffuse);
        }
    }

    step_billboards_workload(&mut rng, &mut fnv, &mut fsum, arena, scalar_mode);
    step_skills_workload(&mut rng, &mut fnv, &mut fsum, arena, scalar_mode);
    let (w13_d, w13_f) = run_wave13_seed(seed, arena, scalar_mode);
    fnv.u32(w13_d as u32);
    fnv.u32((w13_d >> 32) as u32);
    fsum += w13_f;
    (fnv.h, fsum)
}
