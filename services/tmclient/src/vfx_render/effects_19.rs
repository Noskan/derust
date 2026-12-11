//! Unified SoA-backed runtime (`EffectsArena19`) driving all **19 `TMEffect*` families**,
//! `48`-frame Catmull-Rom / quaternion-Slerp sword-swing ribbon trails, and `TMArrow`
//! ballistic projectiles into coalesced [`VfxVertexGpu`] + [`VfxDrawBatch`] streams.

#![forbid(unsafe_code)]

use super::{VfxBlendMode, VfxDrawBatch, VfxVertexGpu};
use crate::camera::Camera3D;
use core::f32::consts::TAU;
#[rustfmt::skip]
use tmclient_entities::projectile_soa::{ArrowStepInput, arrow_type151_effect_color, compute_arrow_lifetime_ms, step_arrow};
#[rustfmt::skip]
use tmclient_vfx::{
    billboard_ext_soa::{Billboard2StepInput, Billboard3StepInput, Billboard4StepInput, step_billboard2, step_billboard3, step_billboard4},
    billboard_soa::{BillboardBatchSoA, BillboardStepInput, step_billboard_single},
    billboard_trajectory::{eval_billboard_fade_diffuse, pack_argb_f32}, d3d_math::{Fvf322Vertex, mat4_identity as d3d_identity},
    effect_charge_start::{ChargeStepInput, step_effect_charge, step_effect_start},
    effect_mesh_soa::{EffectMeshBatchSoA, MeshRotateStepInput, eval_effect_frustum_visible, eval_effect_mesh_render, is_lifetime_expired, resolve_levelup_config, step_effect_mesh, step_mesh_rotate},
    effect_skin_soa::{SkinMeshStepInput, resolve_skin_poison_color, step_effect_skin_mesh},
    particle_emitters_soa::{ParticleEmitterBatchSoA, clamp_spark_count, eval_particle_cone_dir, init_fire_effect, resolve_particle_palette, safe_spark_lifetime, step_dust_stones, step_fire_effect, step_firework_particle, step_gold_arc, step_spark_chain, step_spark2_bone_chain},
    skills_melee_magic::QUAD_PILLAR_XZ, sw_swing_trail::SwSwingTrailSoA,
    sw_swing_soa::{SW_SWING_HISTORY_LEN, SW_SWING_VERTEX_COUNT, SwSwingStepInput, compute_sforce_fade_term, resolve_sw_mix_color, step_sw_swing_ribbon},
};

/// Enumeration of all **19** legacy `TMEffect*` visual kernel families.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[rustfmt::skip]
pub enum EffectFamily19 {
    EffectBase = 0, BillBoard = 1, BillBoard2 = 2, BillBoard3 = 3, BillBoard4 = 4,
    EffectMesh = 5, EffectMeshRotate = 6, EffectSkinMesh = 7, EffectCharge = 8, EffectStart = 9,
    EffectLevelUp = 10, EffectSpark = 11, EffectSpark2 = 12, EffectParticle = 13, EffectDust = 14,
    EffectFire = 15, EffectFireWork = 16, EffectGold = 17, EffectSwSwing = 18,
}

impl EffectFamily19 {
    /// Canonical table containing all 19 `TMEffect*` families for exhaustive parity verification.
    #[rustfmt::skip]
    pub const ALL: [Self; 19] = [
        Self::EffectBase, Self::BillBoard, Self::BillBoard2, Self::BillBoard3, Self::BillBoard4,
        Self::EffectMesh, Self::EffectMeshRotate, Self::EffectSkinMesh, Self::EffectCharge, Self::EffectStart,
        Self::EffectLevelUp, Self::EffectSpark, Self::EffectSpark2, Self::EffectParticle, Self::EffectDust,
        Self::EffectFire, Self::EffectFireWork, Self::EffectGold, Self::EffectSwSwing,
    ];
}

/// Spawn descriptor for any of the 19 `TMEffect*` families inside [`EffectsArena19`].
#[derive(Debug, Clone, Copy, PartialEq)]
#[rustfmt::skip]
pub struct EffectSpawnSpec {
    pub family: EffectFamily19, pub start_pos: [f32; 3], pub end_pos: [f32; 3], pub scale: [f32; 3],
    pub scale_vel: f32, pub color_argb: u32, pub sub_type: i32, pub effect_tex_idx: Option<usize>,
    pub blend: VfxBlendMode, pub create_ms: u32, pub life_ms: u32, pub cycle_ms: u32,
    pub fade_mode: i32, pub particle_type: i32, pub owner_id: Option<u16>, pub bone_matrix: [f32; 16],
}

#[rustfmt::skip]
impl Default for EffectSpawnSpec {
    fn default() -> Self {
        Self { family: EffectFamily19::BillBoard, start_pos: [0.0; 3], end_pos: [0.0, 2.0, 0.0], scale: [1.0; 3], scale_vel: 0.0, color_argb: 0xFFFF_FFFF, sub_type: 0, effect_tex_idx: Some(2), blend: VfxBlendMode::AdditiveBright, create_ms: 0, life_ms: 1000, cycle_ms: 200, fade_mode: 1, particle_type: 0, owner_id: None, bone_matrix: d3d_identity() }
    }
}

impl EffectSpawnSpec {
    /// Creates an [`EffectSpawnSpec`] for `family` at `start_pos` with `color_argb` and `[create_ms, life_ms]`.
    #[rustfmt::skip]    pub fn new(family: EffectFamily19, start_pos: [f32; 3], color_argb: u32, [create_ms, life_ms]: [u32; 2]) -> Self { Self { family, start_pos, color_argb, create_ms, life_ms, ..Self::default() } }
    /// Sets `end_pos` (beam endpoint, target anchor, or initial velocity/direction).
    #[rustfmt::skip]    pub const fn with_end(mut self, end_pos: [f32; 3]) -> Self { self.end_pos = end_pos; self }
    /// Sets 3D uniform or anisotropic `scale`.
    #[rustfmt::skip]    pub const fn with_scale(mut self, scale: [f32; 3]) -> Self { self.scale = scale; self }
    /// Sets family-specific `sub_type` (`nType` / spark segment count / level-up tier).
    #[rustfmt::skip]    pub const fn with_sub_type(mut self, sub_type: i32) -> Self { self.sub_type = sub_type; self }
    /// Sets `EffectTextureList.bin` texture slot.
    #[rustfmt::skip]    pub const fn with_tex(mut self, tex: Option<usize>) -> Self { self.effect_tex_idx = tex; self }
    /// Sets `VfxBlendMode` (`AlphaDefault` vs `AdditiveBright`).
    #[rustfmt::skip]    pub const fn with_blend(mut self, blend: VfxBlendMode) -> Self { self.blend = blend; self }
    /// Sets `particle_type` trajectory selector (`0..=17`).
    #[rustfmt::skip]    pub const fn with_particle_type(mut self, pt: i32) -> Self { self.particle_type = pt; self }
    /// Attaches an owner actor ID for homing/orbiting tracking.
    #[rustfmt::skip]    pub const fn with_owner(mut self, owner_id: Option<u16>) -> Self { self.owner_id = owner_id; self }
}

/// Spawn parameters for a `48`-frame Catmull-Rom / quaternion-Slerp weapon swing trail (`TMEffectSWSwing`).
#[derive(Debug, Clone, Copy, PartialEq)]
#[rustfmt::skip]
pub struct SwSwingSpawnSpec { pub owner_id: Option<u16>, pub weapon_type: i32, pub effect_length: f32, pub mix_effect: u8, pub sforce: i8, pub rgb_override: Option<[u8; 3]>, pub start_ms: u32, pub effect_tex_idx: Option<usize> }
#[rustfmt::skip]
impl Default for SwSwingSpawnSpec { fn default() -> Self { Self { owner_id: None, weapon_type: 1, effect_length: 1.4, mix_effect: 0, sforce: 0, rgb_override: None, start_ms: 0, effect_tex_idx: Some(3) } } }

/// Spawn parameters for a ballistic / parabolic / triple-spiral `TMArrow` projectile.
#[derive(Debug, Clone, Copy, PartialEq)]
#[rustfmt::skip]
pub struct ArrowSpawnSpec { pub start_pos: [f32; 3], pub target_pos: [f32; 3], pub arc_height: f32, pub proj_type: i32, pub level: i32, pub start_ms: u32 }

#[derive(Debug, Clone)]
#[rustfmt::skip]
struct ActiveNode { spec: EffectSpawnSpec, cur_pos: [f32; 3], aux_pos: [f32; 3], cur_scale: [f32; 3], angle: f32, diffuse: u32, uv_delta: [f32; 2], dropped: [u8; 4], fire_entity: i32, alive: bool }
#[derive(Debug, Clone)]
#[rustfmt::skip]
struct ActiveSwSwing { spec: SwSwingSpawnSpec, trail_soa: SwSwingTrailSoA, rot_history: Box<[[f32; 16]; SW_SWING_HISTORY_LEN]>, slerp_strip: [Fvf322Vertex; SW_SWING_VERTEX_COUNT], use_slerp: bool, rgb_tint: [u8; 3], alive: bool }
#[derive(Debug, Clone, Copy)]
#[rustfmt::skip]
struct ActiveArrow { inp: ArrowStepInput, cur_pos: [f32; 3], tail_pos: [f32; 3], beam_active: bool, tex_idx: usize, color_argb: u32, alive: bool }
#[derive(Debug, Clone, Copy)]
#[rustfmt::skip]
enum PrimGeom { CamQuad([f32; 3], f32, f32, u32), GroundQuad([f32; 3], f32, f32, f32, u32), CrossBeam([f32; 3], [f32; 3], f32, u32), Prism3D([f32; 3], f32, f32, f32, u32, [f32; 2]) }
type BatchKey = (VfxBlendMode, Option<usize>);
type TaggedTri = (BatchKey, [VfxVertexGpu; 3]);

/// Unified SoA + specialized kernel arena stepping and batching all 19 `TMEffect*` families & `TMArrow`.
#[derive(Debug, Clone, Default)]
#[rustfmt::skip]
pub struct EffectsArena19 {
    pub billboard_soa: BillboardBatchSoA, bb_meta: Vec<(Option<usize>, f32, VfxBlendMode)>,
    pub particle_soa: ParticleEmitterBatchSoA, part_meta: Vec<(Option<usize>, VfxBlendMode)>,
    pub mesh_soa: EffectMeshBatchSoA, mesh_meta: Vec<([f32; 3], Option<usize>, VfxBlendMode)>,
    nodes: Vec<ActiveNode>, swings: Vec<ActiveSwSwing>, arrows: Vec<ActiveArrow>,
    pub screen_quads_2d: Vec<([f32; 4], u32, Option<usize>)>,
}

impl EffectsArena19 {
    /// Pre-allocates all underlying SoA batches for `cap` concurrent effects.
    #[rustfmt::skip]    pub fn with_capacity(cap: usize) -> Self { Self { billboard_soa: BillboardBatchSoA::with_capacity(cap), bb_meta: Vec::with_capacity(cap), particle_soa: ParticleEmitterBatchSoA::with_capacity(cap * 2), part_meta: Vec::with_capacity(cap * 2), mesh_soa: EffectMeshBatchSoA::with_capacity(cap), mesh_meta: Vec::with_capacity(cap), ..Self::default() } }
    /// Total number of alive SoA billboards, particles, meshes, nodes, sword trails, and arrows.
    #[rustfmt::skip]    pub fn active_count(&self) -> usize {
        let soa = self.billboard_soa.alive_out.iter().chain(&self.particle_soa.out_alive).chain(&self.mesh_soa.out_alive).filter(|&&a| a != 0).count();
        soa + self.nodes.iter().filter(|x| x.alive).count() + self.swings.iter().filter(|s| s.alive).count() + self.arrows.iter().filter(|a| a.alive).count()
    }
    /// Appends a fast-path camera billboard particle directly into [`BillboardBatchSoA`].
    #[allow(clippy::too_many_arguments)]
    #[rustfmt::skip]    pub fn push_soa_billboard(&mut self, pos: [f32; 3], vel: [f32; 3], grav: f32, [cr, lf]: [u32; 2], col: u32, sz: f32, tex: Option<usize>, blend: VfxBlendMode) {
        self.billboard_soa.push(pos, vel, grav, cr, lf, 1, 0.7, col);
        self.bb_meta.push((tex, sz.max(0.05), blend));
    }
    /// Spawns a radial/cone burst of pastel or tinted particles into [`ParticleEmitterBatchSoA`].
    #[rustfmt::skip]    pub fn spawn_particle_burst(&mut self, pos: [f32; 3], count: usize, speed: f32, [cr, lf]: [u32; 2], tex: Option<usize>, col_override: Option<u32>) {
        let total = count.clamp(1, 64);
        for (idx, _) in [0_u8; 64].iter().enumerate().take(total) {
            let u = idx as u32;
            let dir = eval_particle_cone_dir([0.0, 1.0, 0.0], (u as f32 / total as f32) * TAU, 0.35 + ((u % 5) as f32) * 0.12);
            self.particle_soa.push(pos, dir.map(|d| d * speed), -4.9, cr, lf, 1, col_override.unwrap_or_else(|| resolve_particle_palette(u)), 0.25, 0.0004);
            self.part_meta.push((tex, VfxBlendMode::AdditiveBright));
        }
    }
    /// Spawns an instance of any of the **19 `TMEffect*` families**, returning a slot handle.
    #[rustfmt::skip]    pub fn spawn_effect(&mut self, mut spec: EffectSpawnSpec) -> usize {
        if spec.family == EffectFamily19::EffectSwSwing { return self.spawn_sw_swing(SwSwingSpawnSpec { start_ms: spec.create_ms, effect_tex_idx: spec.effect_tex_idx, ..Default::default() }); }
        if spec.family == EffectFamily19::EffectParticle {
            self.spawn_particle_burst(spec.start_pos, spec.sub_type.clamp(4, 24) as usize, 2.6, [spec.create_ms, spec.life_ms.max(400)], spec.effect_tex_idx, (spec.color_argb != 0xFFFF_FFFF).then_some(spec.color_argb));
            return self.particle_soa.pos_x.len().saturating_sub(1);
        }
        if spec.family == EffectFamily19::EffectLevelUp {
            let cfg = resolve_levelup_config(spec.sub_type);
            for &[ox, oz] in &QUAD_PILLAR_XZ { self.mesh_soa.push(spec.create_ms, 800, spec.life_ms.max(1200), 1, 0.6, 2.2, 0.0, cfg.primary_color); self.mesh_meta.push(([spec.start_pos[0] + ox, spec.start_pos[1], spec.start_pos[2] + oz], Some(cfg.pillar_tex as usize), VfxBlendMode::AdditiveBright)); }
            if cfg.spawn_burst != 0 { self.spawn_particle_burst(spec.start_pos, 8, 3.0, [spec.create_ms, 900], Some(cfg.ring_tex as usize), Some(cfg.burst_color)); }
            (spec.effect_tex_idx, spec.color_argb) = (Some(cfg.ring_tex as usize), cfg.primary_color);
        }
        if spec.family == EffectFamily19::EffectSpark { spec.life_ms = safe_spark_lifetime(spec.life_ms.max(250)); }
        if spec.family == EffectFamily19::EffectFire { let fc = init_fire_effect(spec.start_pos, spec.end_pos); (spec.end_pos, spec.life_ms) = (fc.dir, fc.life_time); }
        let id = self.nodes.len();
        self.nodes.push(ActiveNode { spec, cur_pos: spec.start_pos, aux_pos: spec.end_pos, cur_scale: spec.scale, angle: 0.0, diffuse: spec.color_argb, uv_delta: [0.0; 2], dropped: [0; 4], fire_entity: 0, alive: true });
        id
    }
    /// Spawns a `48`-frame weapon swing ribbon (`TMEffectSWSwing`) tinted by `resolve_sw_mix_color`.
    #[rustfmt::skip]    pub fn spawn_sw_swing(&mut self, spec: SwSwingSpawnSpec) -> usize {
        let rgb_tint = spec.rgb_override.unwrap_or_else(|| resolve_sw_mix_color(spec.mix_effect).map_or([255; 3], |c| [((c >> 16) & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, (c & 0xFF) as u8]));
        let id = self.swings.len();
        self.swings.push(ActiveSwSwing { spec, trail_soa: SwSwingTrailSoA::new(), rot_history: Box::new([d3d_identity(); SW_SWING_HISTORY_LEN]), slerp_strip: [Fvf322Vertex::default(); SW_SWING_VERTEX_COUNT], use_slerp: false, rgb_tint, alive: true });
        id
    }
    /// Appends a `(base_xyz, tip_xyz)` bone sample to a Catmull-Rom weapon swing trail.
    #[rustfmt::skip]    pub fn push_swing_sample(&mut self, swing_id: usize, base: [f32; 3], tip: [f32; 3]) {
        if let Some(sw) = self.swings.get_mut(swing_id) { sw.use_slerp = false; sw.trail_soa.push_sample(base, tip); }
    }
    /// Steps a quaternion-Slerp `step_sw_swing_ribbon` frame on `swing_id`.
    #[rustfmt::skip]    pub fn step_swing_slerp_frame(&mut self, swing_id: usize, now_ms: u32, slot: usize, mat_rot: [f32; 16], mat_effect: [f32; 16]) {
        let Some(sw) = self.swings.get_mut(swing_id) else { return };
        sw.rot_history[slot % SW_SWING_HISTORY_LEN] = mat_rot;
        let [tr, tg, tb] = sw.rgb_tint.map(u32::from);
        let inp = SwSwingStepInput { server_time: now_ms, start_time: sw.spec.start_ms, parent_fps: 30, num_ticks: 28, weapon_type: sw.spec.weapon_type, effect_length: sw.spec.effect_length, tint_r: tr, tint_g: tg, tint_b: tb, mat_effect, mat_effect_mat: d3d_identity(), mat_effect_combine: d3d_identity() };
        let out = step_sw_swing_ribbon(&inp, &sw.rot_history, &mut sw.slerp_strip);
        (sw.use_slerp, sw.alive) = (out.vertices_updated != 0, out.expired == 0);
    }
    /// Spawns a `TMArrow` projectile (`compute_arrow_lifetime_ms` + `arrow_type151_effect_color`).
    #[rustfmt::skip]    pub fn spawn_arrow(&mut self, spec: ArrowSpawnSpec) -> usize {
        let [dx, dy, dz] = [0, 1, 2].map(|k| spec.target_pos[k] - spec.start_pos[k]);
        let lifetime_ms = compute_arrow_lifetime_ms(dx, dy, dz, spec.proj_type, spec.level);
        let col = if spec.proj_type == 151 { arrow_type151_effect_color(spec.level).map_or(0xFFFF_DDAA, |c| 0xFF00_0000 | c) } else { 0xFFAA_DDFF };
        let inp = ArrowStepInput { start_pos: spec.start_pos, target_pos: spec.target_pos, arc_height: spec.arc_height, start_time_ms: spec.start_ms, server_time_ms: spec.start_ms, lifetime_ms, proj_type: spec.proj_type, level: spec.level };
        let id = self.arrows.len();
        self.arrows.push(ActiveArrow { inp, cur_pos: spec.start_pos, tail_pos: spec.start_pos, beam_active: false, tex_idx: 11, color_argb: col, alive: true });
        id
    }
    /// Steps all 19 `TMEffect*` families, sword-swing fade timers, and `TMArrow` flights at `now_ms`.
    #[rustfmt::skip]    pub fn step_all(&mut self, now_ms: u32, dt_sec: f32, owner_fn: impl Fn(u16) -> Option<([f32; 3], f32, bool)>) {
        self.billboard_soa.step_batch(now_ms, dt_sec);
        self.particle_soa.step_batch(now_ms, dt_sec);
        self.mesh_soa.step_batch(now_ms);
        self.screen_quads_2d.clear();
        let mut spawns: Vec<([f32; 3], f32, usize, u32)> = Vec::new();
        for n in self.nodes.iter_mut().filter(|n| n.alive) { step_active_node(n, now_ms, &owner_fn, &mut self.screen_quads_2d, &mut spawns); }
        for (p, sz, ti, col) in spawns { self.push_soa_billboard(p, [0.0, 0.8, 0.0], 0.0, [now_ms, 550], col, sz, Some(ti), VfxBlendMode::AdditiveBright); }
        for sw in self.swings.iter_mut().filter(|s| s.alive) { sw.alive = compute_sforce_fade_term(sw.spec.sforce, now_ms, sw.spec.start_ms) > 0.0; }
        let mut puffs: Vec<([f32; 3], u32)> = Vec::new();
        let mut impacts: Vec<([f32; 3], u32)> = Vec::new();
        for ar in self.arrows.iter_mut().filter(|a| a.alive) {
            ar.inp.server_time_ms = now_ms;
            let o = step_arrow(&ar.inp);
            (ar.cur_pos, ar.tail_pos, ar.beam_active, ar.tex_idx, ar.alive) = (o.current_pos, o.beam_tail_pos, o.beam_active != 0, o.effect_tex_index as usize, o.arrived == 0);
            if ar.alive && ar.inp.proj_type != 10000 {
                puffs.push((ar.cur_pos, o.trail_color_argb));
            } else if !ar.alive {
                // `D7-09`: spawn impact spark burst when a `TMArrow` reaches its target.
                impacts.push((ar.inp.target_pos, ar.color_argb));
            }
        }
        for (p, col) in puffs { self.push_soa_billboard([p[0], p[1] - 0.3, p[2]], [0.0, 0.2, 0.0], 0.0, [now_ms, 350], col, 0.35, Some(2), VfxBlendMode::AdditiveBright); }
        for (p, col) in impacts { self.spawn_particle_burst(p, 6, 2.2, [now_ms, 450], Some(56), Some(col)); }
    }
    /// Emits all active 3D VFX geometry: `AlphaDefault` back-to-front depth-sorted (`D7-17`) followed by `AdditiveBright`.
    #[rustfmt::skip]    pub fn build_batches(&self, cam: &Camera3D) -> (Vec<VfxVertexGpu>, Vec<VfxDrawBatch>) {
        let vm = cam.view_matrix();
        let eye = cam.eye_pos();
        let (right, up, jit) = ([vm[0][0], vm[1][0], vm[2][0]], [vm[0][1], vm[1][1], vm[2][1]], [[1, 7, 3], [6, 2, 8], [3, 8, 1], [7, 1, 6], [2, 6, 4]]);
        let mut tagged: Vec<TaggedTri> = Vec::new();
        for ((((&px, &py), &pz), (&col, &al)), &(tex, sz, bl)) in self.billboard_soa.pos_x.iter().zip(&self.billboard_soa.pos_y).zip(&self.billboard_soa.pos_z).zip(self.billboard_soa.diffuse_out.iter().zip(&self.billboard_soa.alive_out)).zip(&self.bb_meta) {
            if al != 0 { emit_prim(&mut tagged, (bl, tex), PrimGeom::CamQuad([px, py, pz], sz, sz, col), right, up); }
        }
        for ((((&px, &py), &pz), ((&sz, &col), &al)), &(tex, bl)) in self.particle_soa.pos_x.iter().zip(&self.particle_soa.pos_y).zip(&self.particle_soa.pos_z).zip(self.particle_soa.out_scale.iter().zip(&self.particle_soa.out_diffuse).zip(&self.particle_soa.out_alive)).zip(&self.part_meta) {
            if al != 0 { emit_prim(&mut tagged, (bl, tex), PrimGeom::CamQuad([px, py, pz], sz.max(0.08), sz.max(0.08), col), right, up); }
        }
        for ((((&sh, &sv), &ang), (&col, &al)), &(pos, tex, bl)) in self.mesh_soa.out_scale_h.iter().zip(&self.mesh_soa.out_scale_v).zip(&self.mesh_soa.out_angle).zip(self.mesh_soa.out_diffuse.iter().zip(&self.mesh_soa.out_alive)).zip(&self.mesh_meta) {
            if al != 0 { emit_prim(&mut tagged, (bl, tex), PrimGeom::Prism3D(pos, sh, sv, ang, col, [0.0; 2]), right, up); }
        }
        for n in self.nodes.iter().filter(|n| n.alive && n.spec.family != EffectFamily19::BillBoard4) {
            let (key, s0, s1) = ((n.spec.blend, n.spec.effect_tex_idx), n.cur_scale[0].max(0.2), n.cur_scale[1].max(0.2));
            match n.spec.family {
                EffectFamily19::BillBoard2 | EffectFamily19::EffectLevelUp => {
                    emit_prim(&mut tagged, key, PrimGeom::GroundQuad(n.cur_pos, n.cur_scale[0], n.cur_scale[2], n.angle, n.diffuse), right, up);
                    if n.spec.family == EffectFamily19::EffectLevelUp {
                        emit_prim(&mut tagged, key, PrimGeom::Prism3D(n.cur_pos, s0 * 0.9, s1 * 2.2, n.angle, n.diffuse, n.uv_delta), right, up);
                    }
                }
                EffectFamily19::BillBoard3 => emit_prim(&mut tagged, key, PrimGeom::CrossBeam(n.cur_pos, n.aux_pos, s0, n.diffuse), right, up),
                EffectFamily19::EffectSpark | EffectFamily19::EffectSpark2 => {
                    let ch = if n.spec.family == EffectFamily19::EffectSpark2 { step_spark2_bone_chain(n.spec.start_pos, n.spec.end_pos, &n.spec.bone_matrix, 0.5, &jit) } else { step_spark_chain(n.spec.start_pos, n.spec.end_pos, clamp_spark_count(n.spec.sub_type.max(3)), 0.5, &jit) };
                    for (&s, &e) in ch.seg_start.iter().zip(&ch.seg_end).take(ch.count as usize) { emit_prim(&mut tagged, key, PrimGeom::CrossBeam(s, e, 0.18, n.diffuse), right, up); }
                }
                EffectFamily19::EffectMesh | EffectFamily19::EffectMeshRotate | EffectFamily19::EffectSkinMesh | EffectFamily19::EffectCharge | EffectFamily19::EffectStart => {
                    emit_prim(&mut tagged, key, PrimGeom::Prism3D(n.cur_pos, s0, s1, n.angle, n.diffuse, n.uv_delta), right, up);
                    emit_prim(&mut tagged, key, PrimGeom::GroundQuad(n.cur_pos, s0 * 1.15, s0 * 1.15, -n.angle, n.diffuse), right, up);
                    if matches!(n.spec.family, EffectFamily19::EffectCharge | EffectFamily19::EffectStart) {
                        emit_prim(&mut tagged, key, PrimGeom::Prism3D(n.cur_pos, s0 * 0.75, s1 * 1.25, -n.angle, n.diffuse, n.uv_delta), right, up);
                    }
                }
                _ => emit_prim(&mut tagged, key, PrimGeom::CamQuad(n.cur_pos, s0, s1, n.diffuse), right, up),
            }
        }
        for sw in self.swings.iter().filter(|s| s.alive) {
            let mut strip = sw.slerp_strip;
            if sw.use_slerp || sw.trail_soa.build_catmull_rom_strip(sw.rgb_tint, &mut strip) {
                for win in strip.windows(3) { tagged.push(((VfxBlendMode::AdditiveBright, sw.spec.effect_tex_idx), [VfxVertexGpu::from_fvf322(win[0], true), VfxVertexGpu::from_fvf322(win[1], true), VfxVertexGpu::from_fvf322(win[2], true)])); }
            }
        }
        for ar in self.arrows.iter().filter(|a| a.alive) {
            let key = (VfxBlendMode::AdditiveBright, Some(ar.tex_idx));
            // `D7-09`: render 3D crossed-fin arrow shaft along flight vector + glowing tip billboard.
            let tail = if ar.beam_active {
                ar.tail_pos
            } else {
                let d = [ar.inp.target_pos[0] - ar.inp.start_pos[0], ar.inp.target_pos[1] - ar.inp.start_pos[1], ar.inp.target_pos[2] - ar.inp.start_pos[2]];
                let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-4);
                [ar.cur_pos[0] - d[0] / len * 0.9, ar.cur_pos[1] - d[1] / len * 0.9, ar.cur_pos[2] - d[2] / len * 0.9]
            };
            emit_prim(&mut tagged, key, PrimGeom::CrossBeam(tail, ar.cur_pos, 0.16, ar.color_argb), right, up);
            emit_prim(&mut tagged, key, PrimGeom::CamQuad(ar.cur_pos, 0.42, 0.42, ar.color_argb), right, up);
        }
        // `D7-17`: draw `AlphaDefault` triangles back-to-front by distance from `eye`, then batch `AdditiveBright` by texture.
        let tri_dist_sq = |tri: &[VfxVertexGpu; 3]| {
            let cx = (tri[0].pos[0] + tri[1].pos[0] + tri[2].pos[0]) / 3.0 - eye[0];
            let cy = (tri[0].pos[1] + tri[1].pos[1] + tri[2].pos[1]) / 3.0 - eye[1];
            let cz = (tri[0].pos[2] + tri[1].pos[2] + tri[2].pos[2]) / 3.0 - eye[2];
            cx * cx + cy * cy + cz * cz
        };
        tagged.sort_by(|a, b| match (a.0.0, b.0.0) {
            (VfxBlendMode::AlphaDefault, VfxBlendMode::AlphaDefault) => tri_dist_sq(&b.1).total_cmp(&tri_dist_sq(&a.1)),
            (VfxBlendMode::AlphaDefault, VfxBlendMode::AdditiveBright) => core::cmp::Ordering::Less,
            (VfxBlendMode::AdditiveBright, VfxBlendMode::AlphaDefault) => core::cmp::Ordering::Greater,
            (VfxBlendMode::AdditiveBright, VfxBlendMode::AdditiveBright) => a.0.1.cmp(&b.0.1),
        });
        coalesce_triangles(&tagged)
    }
}

#[rustfmt::skip]
fn step_active_node(n: &mut ActiveNode, now_ms: u32, owner_fn: &impl Fn(u16) -> Option<([f32; 3], f32, bool)>, quads_2d: &mut Vec<([f32; 4], u32, Option<usize>)>, spawns: &mut Vec<([f32; 3], f32, usize, u32)>) {
    let (sp, rgba) = (n.spec, [(n.spec.color_argb >> 24) & 0xFF, (n.spec.color_argb >> 16) & 0xFF, (n.spec.color_argb >> 8) & 0xFF, n.spec.color_argb & 0xFF]);
    let (ho, op, oa, om) = sp.owner_id.and_then(owner_fn).map_or((0, sp.start_pos, 0.0, 0), |(p, a, m)| (1, p, a, i32::from(m)));
    match sp.family {
        EffectFamily19::EffectBase => { let (vis, p) = (eval_effect_frustum_visible(1, 1, 1, [n.cur_pos[0], n.cur_pos[2]], [n.cur_pos[0], n.cur_pos[2]], [-9999.0, 9999.0, -9999.0, 9999.0]), ((now_ms.wrapping_sub(sp.create_ms) as f32) / (sp.life_ms.max(1) as f32)).clamp(0.0, 1.0)); (n.diffuse, n.alive) = (eval_billboard_fade_diffuse(sp.fade_mode, p, 0.7, now_ms, 0, rgba, sp.color_argb), vis != 0 && is_lifetime_expired(now_ms, sp.create_ms, sp.life_ms) == 0); }
        EffectFamily19::BillBoard => { let o = step_billboard_single(&BillboardStepInput { server_time: now_ms, create_time: sp.create_ms, life_time: sp.life_ms, base_alpha: 0.7, fade_mode: sp.fade_mode, particle_type: sp.particle_type, look_cam: 1, has_owner: ho, rgba, current_diffuse: n.diffuse, pos: n.cur_pos, start_pos: sp.start_pos, dir: sp.end_pos, owner_target_pos: op, scale: sp.scale, scale_vel: [sp.scale_vel; 3], particle_h: 0.6, particle_v: 1.5, circle_speed: 2.0, rot_axis_angle: n.angle, ..Default::default() }); (n.cur_pos, n.cur_pos[1], n.cur_scale, n.diffuse, n.angle, n.alive) = (o.pos, o.translated_y, o.effective_scale, o.diffuse, o.rot_axis_angle, o.expired == 0); }
        EffectFamily19::BillBoard2 | EffectFamily19::EffectLevelUp => { let o = step_billboard2(&Billboard2StepInput { server_time: now_ms, create_time: sp.create_ms, life_time: sp.life_ms, rot_vel: 2000, fade_mode: sp.fade_mode.max(1), is_bright: 1, has_owner: ho, scale_vel: sp.scale_vel, cur_diffuse: n.diffuse, cur_pos: n.cur_pos, owner_xhy: op, base_scale: sp.scale, rgba, ..Default::default() }); (n.cur_pos, n.cur_scale, n.angle, n.diffuse, n.alive) = (o.pos, o.effective_scale, o.axis_angle, o.diffuse, o.expired == 0); }
        EffectFamily19::BillBoard3 => { let o = step_billboard3(&Billboard3StepInput { server_time: now_ms, create_time: sp.create_ms, life_time: sp.life_ms, short_time: 0, fade_mode: 1, scale_v: 0.0, cur_diffuse: n.diffuse, v0_pos: sp.start_pos, v1_pos: sp.end_pos, rgba }); n.diffuse = if o.update_diffuse != 0 { o.diffuse } else { n.diffuse }; (n.cur_pos, n.aux_pos, n.alive) = if o.update_positions != 0 { (o.new_start, o.new_end, o.expired == 0) } else { (n.cur_pos, n.aux_pos, o.expired == 0) }; }
        EffectFamily19::BillBoard4 => { let o = step_billboard4(&Billboard4StepInput { server_time: now_ms, create_time: sp.create_ms, life_time: sp.life_ms, fade_mode: 1, pos_xy: [sp.start_pos[0] as i32, sp.start_pos[1] as i32], scale_xy: [sp.scale[0] * 32.0, sp.scale[1] * 32.0], scale_vel_xy: [1.0, 1.0], cur_diffuse: n.diffuse, rgba, ..Default::default() }); n.alive = o.expired == 0; if n.alive { quads_2d.push((o.quad_lr_tb, o.diffuse, sp.effect_tex_idx)); } }
        EffectFamily19::EffectMesh => { let (prog, exp) = step_effect_mesh(now_ms, sp.create_ms, sp.cycle_ms.max(200), sp.life_ms); let rp = eval_effect_mesh_render(sp.sub_type, 1, 1, prog, now_ms, sp.scale[0], sp.scale[1], n.angle, rgba, sp.color_argb); (n.diffuse, n.uv_delta, n.cur_scale, n.angle, n.alive) = (rp.diffuse, [rp.delta_tu, rp.delta_tv], [rp.mesh_scale_h, rp.mesh_scale_v, rp.mesh_scale_h], rp.render_angle, exp == 0); }
        EffectFamily19::EffectMeshRotate => { let o = step_mesh_rotate(&MeshRotateStepInput { server_time: now_ms, start_time: sp.create_ms, rotate_time: sp.cycle_ms.max(600), life_time: sp.life_ms, n_type: sp.sub_type.max(2), pulse_scale: 1, has_owner: ho, cur_scale: sp.scale[0], start_pos: sp.start_pos, owner_xhy_ang: [op[0], op[1], op[2], oa], rgba, ..Default::default() }); (n.cur_pos, n.aux_pos, n.angle, n.cur_scale, n.diffuse, n.alive) = (o.pos, o.billboard_pos, o.angle, [o.scale; 3], o.bright_diffuse, o.expired == 0); }
        EffectFamily19::EffectSkinMesh => { let o = step_effect_skin_mesh(&SkinMeshStepInput { server_time: now_ms, start_time: sp.create_ms, life_time: sp.life_ms, motion_type: sp.sub_type.max(2), fade_mode: 1, level: sp.particle_type, has_owner: ho, cur_pos_2d: [n.cur_pos[0], n.cur_pos[2]], cur_height: n.cur_pos[1], start_pos: sp.start_pos, target_pos: sp.end_pos, start_rgb: [1.0; 3], cur_rgb: [1.0; 3], cur_skin_scale: sp.scale[0], owner_xy: [op[0], op[2]], owner_height: op[1], owner_angle: oa, owner_scale: 1.0, ..Default::default() }); (n.cur_pos, n.angle, n.alive, n.diffuse) = ([o.pos_2d[0], o.height, o.pos_2d[1]], o.angle, o.expired == 0, if o.spawn_poison != 0 { resolve_skin_poison_color(sp.particle_type) } else { pack_argb_f32(255.0, o.color_rgb[0] * 255.0, o.color_rgb[1] * 255.0, o.color_rgb[2] * 255.0) }); }
        EffectFamily19::EffectCharge => { let o = step_effect_charge(&ChargeStepInput { server_time: now_ms, start_time: sp.create_ms, life_time: sp.life_ms, rand_seed: 7, n_type: sp.sub_type, has_owner: ho, owner_is_human: 1, owner_mounted: om, cur_pos: n.cur_pos, owner_pos: op, rgba }); (n.spec.create_ms, n.cur_pos, n.angle, n.cur_scale, n.diffuse, n.alive, n.spec.effect_tex_idx) = (o.start_time, o.pos, o.angle, [o.scale_h, sp.scale[1], o.scale_h], o.diffuse, o.expired == 0, Some(o.tex_index as usize)); }
        EffectFamily19::EffectStart => { let o = step_effect_start(now_ms, sp.create_ms, sp.life_ms, sp.sub_type, ho, om, n.cur_pos, op); (n.cur_pos, n.angle, n.cur_scale, n.diffuse, n.alive, n.spec.effect_tex_idx) = (o.pos, o.angle, [o.scale_h, o.scale_v, o.scale_h], 0xFF00_0000 | (o.diffuse & 0x00FF_FFFF), o.expired == 0, Some(o.tex_index as usize)); }
        EffectFamily19::EffectSpark | EffectFamily19::EffectSpark2 => n.alive = is_lifetime_expired(now_ms, sp.create_ms, sp.life_ms) == 0,
        EffectFamily19::EffectDust => { let o = step_dust_stones(now_ms, sp.create_ms, sp.life_ms, sp.start_pos[1], n.dropped); (n.dropped, n.cur_pos[1], n.alive) = (o.dropped_out, o.stone_y[0], o.expired == 0); if o.just_impacted.iter().any(|&b| b != 0) { spawns.push((sp.start_pos, 0.9, sp.effect_tex_idx.unwrap_or(59), 0xCCAA_9988)); } }
        EffectFamily19::EffectFire => { let o = step_fire_effect(now_ms, sp.create_ms, sp.life_ms, n.fire_entity); (n.fire_entity, n.alive) = (o.next_entity, o.expired == 0); if o.spawn_billboard != 0 { spawns.push(([0, 1, 2].map(|k| sp.start_pos[k] + sp.end_pos[k] * (o.next_entity as f32 * 0.35)), 0.5 + o.scale_vel * 200.0, 33 + o.tex_offset as usize, sp.color_argb)); } }
        EffectFamily19::EffectFireWork => { let (p, mat, al) = step_firework_particle(sp.start_pos, sp.end_pos, now_ms.wrapping_sub(sp.create_ms) as f32 * 0.001, sp.life_ms.max(1) as f32 * 0.001); (n.cur_pos, n.diffuse, n.alive) = (p, pack_argb_f32((1.0 - mat) * 255.0, 255.0, 200.0, 90.0), al != 0); }
        EffectFamily19::EffectGold => { let (p, al) = step_gold_arc(sp.start_pos, sp.end_pos, 2.2, (now_ms.wrapping_sub(sp.create_ms) as f32) / (sp.life_ms.max(1) as f32)); (n.cur_pos, n.alive) = (p, al != 0); }
        EffectFamily19::EffectParticle | EffectFamily19::EffectSwSwing => {}
    }
}

#[rustfmt::skip]
fn emit_prim(out: &mut Vec<TaggedTri>, key: BatchKey, g: PrimGeom, r: [f32; 3], u: [f32; 3]) {
    let norm3 = |v: [f32; 3], fb: [f32; 3]| { let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt(); if l > 1e-5 { [v[0] / l, v[1] / l, v[2] / l] } else { fb } };
    let push_q = |dst: &mut Vec<_>, p: [[f32; 3]; 4], col: u32, uvd: [f32; 2]| {
        let mk = |pos, uv| VfxVertexGpu { pos, color_argb: col, uv, uv_delta: uvd };
        let (v0, v1, v2, v3) = (mk(p[0], [0.0, 1.0]), mk(p[1], [1.0, 1.0]), mk(p[2], [1.0, 0.0]), mk(p[3], [0.0, 0.0]));
        dst.extend_from_slice(&[(key, [v0, v1, v2]), (key, [v0, v2, v3])]);
    };
    match g {
        PrimGeom::CamQuad(c, sx, sy, col) => push_q(out, [[-sx * 0.5, -sy * 0.5], [sx * 0.5, -sy * 0.5], [sx * 0.5, sy * 0.5], [-sx * 0.5, sy * 0.5]].map(|[ox, oy]| [0, 1, 2].map(|k| c[k] + r[k] * ox + u[k] * oy)), col, [0.0; 2]),
        PrimGeom::GroundQuad(c, sx, sz, ang, col) => { let ((s, cs), hx, hz) = (ang.sin_cos(), sx * 0.5, sz * 0.5); push_q(out, [[-hx, -hz], [hx, -hz], [hx, hz], [-hx, hz]].map(|[x, z]| [c[0] + x * cs - z * s, c[1] + 0.05, c[2] + x * s + z * cs]), col, [0.0; 2]); }
        PrimGeom::CrossBeam(a, b, w, col) => {
            let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let n1 = norm3([d[1], -d[0] + 0.001, d[2] * 0.2], [0.0, 1.0, 0.0]);
            for axis in [n1, norm3([d[1] * n1[2] - d[2] * n1[1], d[2] * n1[0] - d[0] * n1[2], d[0] * n1[1] - d[1] * n1[0]], [1.0, 0.0, 0.0])] {
                let hw = axis.map(|v| v * (w * 0.5));
                push_q(out, [[a[0] - hw[0], a[1] - hw[1], a[2] - hw[2]], [b[0] - hw[0], b[1] - hw[1], b[2] - hw[2]], [b[0] + hw[0], b[1] + hw[1], b[2] + hw[2]], [a[0] + hw[0], a[1] + hw[1], a[2] + hw[2]]], col, [0.0; 2]);
            }
        }
        PrimGeom::Prism3D(c, sh, sv, ang, col, uvd) => {
            // `D7-09`: 3-plane 60-degree star prism for volumetric `EffectMesh`/`Charge`/`Start`/`LevelUp` visuals.
            let hr = sh * 0.5;
            for step in 0..3 {
                let a = ang + (step as f32) * (core::f32::consts::FRAC_PI_3);
                let (s, cs) = a.sin_cos();
                let (p0, p1) = ([c[0] - hr * cs, c[2] - hr * s], [c[0] + hr * cs, c[2] + hr * s]);
                push_q(out, [[p0[0], c[1], p0[1]], [p1[0], c[1], p1[1]], [p1[0], c[1] + sv, p1[1]], [p0[0], c[1] + sv, p0[1]]], col, uvd);
            }
        }
    }
}

#[rustfmt::skip]
fn coalesce_triangles(tagged: &[TaggedTri]) -> (Vec<VfxVertexGpu>, Vec<VfxDrawBatch>) {
    let (mut verts, mut batches) = (Vec::with_capacity(tagged.len() * 3), Vec::<VfxDrawBatch>::new());
    for &((blend, effect_tex_idx), tri) in tagged {
        let (start, end) = (verts.len() as u32, verts.len() as u32 + 3);
        verts.extend_from_slice(&tri);
        if let Some(last) = batches.last_mut().filter(|b| b.blend == blend && b.effect_tex_idx == effect_tex_idx) { last.vertex_range.end = end; }
        else { batches.push(VfxDrawBatch { effect_tex_idx, blend, vertex_range: start..end }); }
    }
    (verts, batches)
}
