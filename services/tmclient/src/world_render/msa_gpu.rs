//! GPU pipeline (`static_msa.wgsl`), `Legend`/`Sanc` multi-texture Stage-1 combiners,
//! uniform UV scroll calculator, and `MsaMeshCache` (`Mesh/MeshList.txt` + `object.bin` + `.msa`).

use crate::gpu::{
    DEPTH_FORMAT, GpuContext, GpuTextureCache, TextureHandle, argb_to_rgba_f32, create_2d_target, write_texture_mip,
};
use crate::vfs::AssetVfs;
use bytemuck::{Pod, Zeroable};
use std::{collections::BTreeMap, io};
use tmclient_assets::{
    error::AssetError,
    legend_stage::{LegendStageDecision, evaluate_legend_multitex_stage as eval_legend},
    msa_parser::{MeshBounds3, MsaAttributeRange, ParsedMsaMesh, parse_common_mesh_list, parse_msa},
    object_mask::{GLOBAL_OBJECT_MASK_COUNT, LEGACY_OBJECT_MASK_COUNT, MASK_BYTES, ObjectMaskBank},
    tex_list_soa::DEFAULT_ALPHA_TAG,
    tex_policy::TextureCategory,
};

/// Embedded WGSL source for the unified `FVF 530` & `FVF 322` `.msa` 3D pipeline.
pub const STATIC_MSA_WGSL: &str = include_str!("static_msa.wgsl");
/// Flag bit enabling directional + ambient vertex lighting in `static_msa.wgsl`.
pub const MSA_FLAG_LIGHTING: u32 = 1 << 0;
/// Flag bit enabling `D3DFOG_LINEAR` distance fog in `static_msa.wgsl`.
pub const MSA_FLAG_FOG: u32 = 1 << 1;

/// Direct3D9 Stage-1 multi-texture combiner selector consumed by `static_msa.wgsl`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[rustfmt::skip]
pub enum MsaCombinerMode {
    #[default] SingleTex = 0, Modulate = 1, Modulate2x = 2, Modulate4x = 3,
    Add = 4, AddSmooth = 5, ModulateAlphaAddColor = 6, Lerp = 7,
}

impl MsaCombinerMode {
    /// Maps a raw Direct3D9 `D3DTEXTUREOP` enum value to its [`MsaCombinerMode`] equivalent.
    #[rustfmt::skip]
    pub const fn from_d3d_color_op(op: u32) -> Self {
        match op {
            4 => Self::Modulate, 5 => Self::Modulate2x, 6 => Self::Modulate4x, 7 => Self::Add,
            11 => Self::AddSmooth, 18 => Self::ModulateAlphaAddColor, 8 | 24 | 26 => Self::Lerp,
            _ => Self::SingleTex,
        }
    }

    /// Translates a [`LegendStageDecision`] into `(combiner_mode, stage0_scale)`.
    #[rustfmt::skip]
    pub const fn from_legend_decision(d: &LegendStageDecision) -> (Self, f32) {
        if !d.enabled || d.stage1_color_op <= 1 { return (Self::SingleTex, 1.0); }
        let s0 = match d.stage0_color_op { 5 => 2.0, 6 => 4.0, _ => 1.0 };
        let m = if d.stage0_color_op == 24 || d.stage1_color_op == 8 { Self::Lerp } else { Self::from_d3d_color_op(d.stage1_color_op) };
        (m, s0)
    }

    /// Pure-Rust reference implementation mirroring `evaluate_stage1_combiner` in `static_msa.wgsl`.
    #[rustfmt::skip]
    pub fn eval_cpu(self, c0: [f32; 3], a0: f32, c1: [f32; 3], a1: f32) -> [f32; 3] {
        let (t, p) = (a1.clamp(0.0, 1.0), [0, 1, 2].map(|k| (c0[k], c1[k])));
        match self {
            Self::SingleTex => c0, Self::Lerp => p.map(|(a, b)| a + (b - a) * t),
            Self::Modulate => p.map(|(a, b)| (a * b).clamp(0.0, 1.0)),
            Self::Modulate2x => p.map(|(a, b)| (a * b * 2.0).clamp(0.0, 1.0)),
            Self::Modulate4x => p.map(|(a, b)| (a * b * 4.0).clamp(0.0, 1.0)),
            Self::Add => p.map(|(a, b)| (a + b).clamp(0.0, 1.0)),
            Self::AddSmooth => p.map(|(a, b)| (a + b * (1.0 - a)).clamp(0.0, 1.0)),
            Self::ModulateAlphaAddColor => p.map(|(a, b)| (a + b * a0).clamp(0.0, 1.0)),
        }
    }
}

/// Computes `(uv_scroll_xy, uv_scroll_target)` (`0 = uv2`, `1 = uv1`) matching `step_msa_uv_scroll`.
#[rustfmt::skip]
pub fn compute_msa_uv_scroll_uniform(c_multi: u8, dst_fvf: u32, server_time_ms: u32) -> ([f32; 2], u32) {
    if c_multi == 0 || dst_fvf != 530 { return ([0.0, 0.0], 0); }
    let period = if c_multi == 100 { 8000 } else { 4000 };
    let p = ((server_time_ms % period) as f32) / (period as f32);
    let dirs = [[p, p], [p, 0.0], [0.0, p], [-p, 0.0], [0.0, -p]];
    match c_multi {
        1..=5 => (dirs[(c_multi - 1) as usize], 0),
        6 => ([0.0, -p], 1), 101 => ([p, -p], 1),
        7 => ([-(f64::from(p) * 3.0) as f32, 0.0], 1), 100 => ([-(f64::from(p) * 2.0) as f32, 0.0], 1),
        _ => ([0.0, 0.0], 0),
    }
}

/// Packs `lighting`, `fog`, and `uv_scroll_target` (`0..=2`) into [`MsaDrawUniforms::flags`].
pub const fn pack_msa_draw_flags(lit: bool, fog: bool, uv_target: u32) -> u32 {
    (if lit { MSA_FLAG_LIGHTING } else { 0 }) | (if fog { MSA_FLAG_FOG } else { 0 }) | ((uv_target & 3) << 2)
}

/// 3D blend/depth pipeline variant for static and effect `.msa` draws.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[rustfmt::skip]
pub enum MsaBlendVariant { #[default] OpaqueAlphaTest = 0, AlphaBlend = 1, AdditiveBright = 2 }

/// Unified 56-byte POD 3D `.msa` vertex (`FVF 530` & `FVF 322`) consumed by `static_msa.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
#[rustfmt::skip]
pub struct MsaVertexGpu {
    pub pos: [f32; 3], pub normal: [f32; 3], pub uv1: [f32; 2], pub uv2: [f32; 2], pub color_rgba: [f32; 4],
}

impl MsaVertexGpu {
    const ATTRIBS: [wgpu::VertexAttribute; 5] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x2, 4 => Float32x4];

    /// `wgpu` vertex buffer layout descriptor (`stride = 56` bytes).
    #[rustfmt::skip]
    pub const fn buffer_layout() -> wgpu::VertexBufferLayout<'static> {
        let array_stride = core::mem::size_of::<Self>() as wgpu::BufferAddress;
        wgpu::VertexBufferLayout { array_stride, step_mode: wgpu::VertexStepMode::Vertex, attributes: &Self::ATTRIBS }
    }
}

/// Converts a decoded [`ParsedMsaMesh`] (`FVF 530`, `FVF 274`, or `FVF 322`) into [`MsaVertexGpu`]s.
#[rustfmt::skip]
pub fn convert_parsed_msa_vertices(mesh: &ParsedMsaMesh) -> Vec<MsaVertexGpu> {
    let fpv = (mesh.dst_vertex_size as usize) / 4;
    if fpv < 6 || mesh.vertex_count == 0 { return Vec::new(); }
    mesh.vertices_f32.chunks_exact(fpv).take(mesh.vertex_count as usize).map(|c| {
        let (normal, uv1, uv2, color_rgba) = if mesh.dst_fvf == 322 {
            ([0.0, 1.0, 0.0], [c[4], c[5]], [c[4], c[5]], argb_to_rgba_f32(c[3].to_bits()))
        } else {
            let u1 = if fpv >= 8 { [c[6], c[7]] } else { [0.0; 2] };
            ([c[3], c[4], c[5]], u1, if fpv >= 10 { [c[8], c[9]] } else { u1 }, [1.0; 4])
        };
        MsaVertexGpu { pos: [c[0], c[1], c[2]], normal, uv1, uv2, color_rgba }
    }).collect()
}

/// 240-byte 16-byte-aligned uniform block bound at `@group(0) @binding(0)` of `static_msa.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
#[rustfmt::skip]
pub struct MsaDrawUniforms {
    pub model: [[f32; 4]; 4], pub view_proj: [[f32; 4]; 4], pub tint_rgba: [f32; 4],
    pub light_dir_scale0: [f32; 4], pub light_rgb_floor: [f32; 4], pub ambient_rgb_alpha_ref: [f32; 4],
    pub camera_pos_fog_start: [f32; 4], pub fog_rgb_fog_end: [f32; 4],
    pub uv_scroll: [f32; 2], pub combiner_mode: u32, pub flags: u32,
}

#[rustfmt::skip]
impl Default for MsaDrawUniforms {
    fn default() -> Self {
        let mut u = Self::zeroed();
        for (i, (m, vp)) in u.model.iter_mut().zip(&mut u.view_proj).enumerate() { (m[i], vp[i]) = (1.0, 1.0); }
        (u.tint_rgba, u.light_dir_scale0, u.light_rgb_floor) = ([1.0; 4], [-0.577, 0.577, 0.577, 1.0], [0.7, 0.7, 0.7, 0.15]);
        (u.ambient_rgb_alpha_ref, u.camera_pos_fog_start[3], u.fog_rgb_fog_end, u.flags) = ([0.35, 0.35, 0.35, 0.0], 20.0, [0.1, 0.4, 0.7, 45.0], MSA_FLAG_LIGHTING);
        u
    }
}

/// Builds a column-major `4x4` model matrix replicating `TMMesh::Render` (`Rot(yaw, pitch - 90°, roll) * Scale(sh, sv, sh) * Pos`).
#[rustfmt::skip]
pub fn build_msa_model_matrix(pos: [f32; 3], ypr: [f32; 3], [sh, sv]: [f32; 2]) -> [[f32; 4]; 4] {
    let ((sy, cy), (sp, cp), (sr, cr)) = (ypr[0].sin_cos(), (ypr[1] - core::f32::consts::FRAC_PI_2).sin_cos(), ypr[2].sin_cos());
    [
        [(cy * cr + sy * sp * sr) * sh, (cp * sr) * sv, (-sy * cr + cy * sp * sr) * sh, 0.0],
        [(-cy * sr + sy * sp * cr) * sh, (cp * cr) * sv, (sy * sr + cy * sp * cr) * sh, 0.0],
        [(sy * cp) * sh, (-sp) * sv, (cy * cp) * sh, 0.0], [pos[0], pos[1], pos[2], 1.0],
    ]
}

/// Compiled `static_msa.wgsl` pipelines (`OpaqueAlphaTest`, `AlphaBlend`, `AdditiveBright`) with `Depth24Plus`.
#[rustfmt::skip]
pub struct StaticMsaPipeline {
    pipelines: [wgpu::RenderPipeline; 3], u_bgl: wgpu::BindGroupLayout, texture_bgl: wgpu::BindGroupLayout,
    uniform_buf: wgpu::Buffer, uniform_bg: wgpu::BindGroup, repeat_sampler: wgpu::Sampler,
    clamp_sampler: wgpu::Sampler, white_view: wgpu::TextureView, white_bg: wgpu::BindGroup,
}

impl StaticMsaPipeline {
    /// Compiles `static_msa.wgsl` against `ctx`'s color format and `Depth24Plus` depth buffer.
    pub fn for_context(ctx: &GpuContext) -> Self {
        Self::new(ctx.device(), ctx.queue(), ctx.color_format(), DEPTH_FORMAT)
    }

    /// Compiles all 3 blend/depth pipeline variants for `c_fmt` and `d_fmt`.
    #[rustfmt::skip]
    pub fn new(dev: &wgpu::Device, q: &wgpu::Queue, c_fmt: wgpu::TextureFormat, d_fmt: wgpu::TextureFormat) -> Self {
        let shader = dev.create_shader_module(wgpu::include_wgsl!("static_msa.wgsl"));
        let (u_bgl, texture_bgl, layout) = create_msa_layouts(dev);
        let mk_b = |dst_factor| Some(wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor, operation: wgpu::BlendOperation::Add },
        });
        let ctx = PipeCtx(dev, &layout, &shader, c_fmt, d_fmt);
        let pipelines = [build_msa_pipe(&ctx, None, true), build_msa_pipe(&ctx, mk_b(wgpu::BlendFactor::OneMinusSrcAlpha), false), build_msa_pipe(&ctx, mk_b(wgpu::BlendFactor::One), false)];
        let u0 = MsaDrawUniforms::default();
        let uniform_buf = create_gpu_buf(dev, q, wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(&u0));
        let u_e = [wgpu::BindGroupEntry { binding: 0, resource: uniform_buf.as_entire_binding() }];
        let uniform_bg = dev.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &u_bgl, entries: &u_e });
        let (rep, lin) = (wgpu::AddressMode::Repeat, wgpu::FilterMode::Linear);
        let mut sd = wgpu::SamplerDescriptor::default();
        (sd.address_mode_u, sd.address_mode_v, sd.address_mode_w) = (rep, rep, rep);
        (sd.mag_filter, sd.min_filter, sd.mipmap_filter) = (lin, lin, wgpu::MipmapFilterMode::Linear);
        let repeat_sampler = dev.create_sampler(&sd);
        let clp = wgpu::AddressMode::ClampToEdge;
        (sd.address_mode_u, sd.address_mode_v, sd.address_mode_w) = (clp, clp, clp);
        let clamp_sampler = dev.create_sampler(&sd);
        let (w_tex, white_view) = create_2d_target(dev, "msa_w", 1, 1, wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST);
        write_texture_mip(q, &w_tex, 0, (1, 1), (4, 1), &[255, 255, 255, 255]);
        let white_bg = make_tex_bg(dev, &texture_bgl, &repeat_sampler, &white_view, &white_view);
        Self { pipelines, u_bgl, texture_bgl, uniform_buf, uniform_bg, repeat_sampler, clamp_sampler, white_view, white_bg }
    }

    /// Selects the [`wgpu::RenderPipeline`] matching `variant`.
    #[rustfmt::skip]
    pub fn pipeline_for(&self, variant: MsaBlendVariant) -> &wgpu::RenderPipeline { &self.pipelines[variant as usize] }
    /// Writes `uniforms` into `@group(0)` uniform buffer.
    #[rustfmt::skip]
    pub fn update_uniforms(&self, queue: &wgpu::Queue, u: &MsaDrawUniforms) { queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(u)); }
    /// Returns `@group(0)` draw uniform bind group.
    #[rustfmt::skip]
    pub fn uniform_bind_group(&self) -> &wgpu::BindGroup { &self.uniform_bg }
    /// Returns fallback `1x1` white `@group(1)` bind group.
    #[rustfmt::skip]
    pub fn white_bind_group(&self) -> &wgpu::BindGroup { &self.white_bg }
    /// Creates a `@group(1)` dual-stage texture bind group with wrap/repeat sampling.
    #[rustfmt::skip]
    pub fn create_texture_bind_group(&self, dev: &wgpu::Device, s0: &wgpu::TextureView, s1: Option<&wgpu::TextureView>) -> wgpu::BindGroup {
        make_tex_bg(dev, &self.texture_bgl, &self.repeat_sampler, s0, s1.unwrap_or(&self.white_view))
    }
    /// Creates a `@group(1)` dual-stage texture bind group with `ClampToEdge` sampling (for `TMShade` quads).
    #[rustfmt::skip]
    pub fn create_clamped_texture_bind_group(&self, dev: &wgpu::Device, s0: &wgpu::TextureView, s1: Option<&wgpu::TextureView>) -> wgpu::BindGroup {
        make_tex_bg(dev, &self.texture_bgl, &self.clamp_sampler, s0, s1.unwrap_or(&self.white_view))
    }
    /// Allocates an independent `@group(0)` uniform buffer and bind group for multi-draw passes.
    #[rustfmt::skip]
    pub fn create_draw_binding(&self, dev: &wgpu::Device, q: &wgpu::Queue, u: &MsaDrawUniforms) -> (wgpu::Buffer, wgpu::BindGroup) {
        let b = create_gpu_buf(dev, q, wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(u));
        (b.clone(), dev.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.u_bgl, entries: &[wgpu::BindGroupEntry { binding: 0, resource: b.as_entire_binding() }] }))
    }
}

#[rustfmt::skip]
struct PipeCtx<'a>(&'a wgpu::Device, &'a wgpu::PipelineLayout, &'a wgpu::ShaderModule, wgpu::TextureFormat, wgpu::TextureFormat);

#[rustfmt::skip]
fn create_msa_layouts(dev: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::BindGroupLayout, wgpu::PipelineLayout) {
    let min_binding_size = core::num::NonZeroU64::new(core::mem::size_of::<MsaDrawUniforms>() as u64);
    let u_ty = wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size };
    let bge = |binding, visibility, ty| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None };
    let u_bgl = dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[bge(0, wgpu::ShaderStages::VERTEX_FRAGMENT, u_ty)] });
    let t_ty = wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false };
    let (s_ty, fs) = (wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), wgpu::ShaderStages::FRAGMENT);
    let t_bgl = dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[bge(0, fs, t_ty), bge(1, fs, s_ty), bge(2, fs, t_ty), bge(3, fs, s_ty)] });
    let layout = dev.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&u_bgl), Some(&t_bgl)], immediate_size: 0 });
    (u_bgl, t_bgl, layout)
}

#[rustfmt::skip]
fn build_msa_pipe(ctx: &PipeCtx<'_>, blend: Option<wgpu::BlendState>, depth_write: bool) -> wgpu::RenderPipeline {
    let (comp, v_bufs) = (wgpu::PipelineCompilationOptions::default(), [Some(MsaVertexGpu::buffer_layout())]);
    let write_mask = if depth_write { wgpu::ColorWrites::COLOR } else { wgpu::ColorWrites::ALL };
    let targets = [Some(wgpu::ColorTargetState { format: ctx.3, blend, write_mask })];
    let ds = wgpu::DepthStencilState { format: ctx.4, depth_write_enabled: Some(depth_write), depth_compare: Some(wgpu::CompareFunction::LessEqual), stencil: Default::default(), bias: Default::default() };
    ctx.0.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None, layout: Some(ctx.1), primitive: Default::default(), depth_stencil: Some(ds), multisample: Default::default(), multiview_mask: None, cache: None,
        vertex: wgpu::VertexState { module: ctx.2, entry_point: Some("vs_main"), compilation_options: comp.clone(), buffers: &v_bufs },
        fragment: Some(wgpu::FragmentState { module: ctx.2, entry_point: Some("fs_main"), compilation_options: comp, targets: &targets }),
    })
}

#[rustfmt::skip]
fn make_tex_bg(dev: &wgpu::Device, layout: &wgpu::BindGroupLayout, samp: &wgpu::Sampler, s0: &wgpu::TextureView, s1: &wgpu::TextureView) -> wgpu::BindGroup {
    use wgpu::BindingResource as R;
    let e = |binding, resource| wgpu::BindGroupEntry { binding, resource };
    let entries = [e(0, R::TextureView(s0)), e(1, R::Sampler(samp)), e(2, R::TextureView(s1)), e(3, R::Sampler(samp))];
    dev.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout, entries: &entries })
}

#[rustfmt::skip]
fn create_gpu_buf(dev: &wgpu::Device, q: &wgpu::Queue, usage: wgpu::BufferUsages, data: &[u8]) -> wgpu::Buffer {
    super::alloc_vbuf(dev, q, usage, data)
}

/// Decoded `.msa` mesh entry resident in [`MsaMeshCache`].
#[rustfmt::skip]
pub struct CachedMsaMesh {
    pub dst_fvf: u32, pub is_effect_namespace: bool, pub bounds: MeshBounds3,
    pub attributes: Vec<MsaAttributeRange>, pub texture_indices: Vec<Option<usize>>,
    pub vertices: Vec<MsaVertexGpu>, pub indices_u16: Vec<u16>, pub gpu_buffers: Option<(wgpu::Buffer, wgpu::Buffer)>,
}

/// Errors raised while loading `Mesh/MeshList.txt`, `object.bin`, or `.msa` files.
#[derive(Debug, thiserror::Error)]
#[rustfmt::skip]
pub enum MsaCacheError {
    #[error("MSA VFS error: {0}")] Io(#[from] io::Error),
    #[error("MSA asset error: {0}")] Asset(#[from] AssetError),
    #[error("mesh ID {0} is unassigned in MeshList.txt")] UnassignedMeshId(u32),
}

/// Cache managing `Mesh/MeshList.txt` paths, decrypted `object.bin` masks, and `.msa` meshes.
#[derive(Default)]
#[rustfmt::skip]
pub struct MsaMeshCache { mesh_paths: Vec<Option<String>>, object_masks: Option<ObjectMaskBank>, meshes: BTreeMap<u32, CachedMsaMesh> }

impl MsaMeshCache {
    /// Loads `Mesh/MeshList.txt` (if present) and decrypts/verifies `object.bin` (if present) via `vfs`.
    #[rustfmt::skip]
    pub fn from_vfs(vfs: &AssetVfs) -> Result<Self, MsaCacheError> {
        let mut cache = Self::default();
        if let Ok(raw) = vfs.read("Mesh/MeshList.txt").or_else(|_| vfs.read("MeshList.txt")) {
            cache.mesh_paths = parse_common_mesh_list(&String::from_utf8_lossy(&raw));
        }
        if let Ok(raw) = vfs.read("object.bin").or_else(|_| vfs.read("Mesh/object.bin")) {
            let max_leg = LEGACY_OBJECT_MASK_COUNT.min(raw.len().saturating_sub(4) / MASK_BYTES);
            let n = if raw.len() >= GLOBAL_OBJECT_MASK_COUNT * MASK_BYTES + 4 { GLOBAL_OBJECT_MASK_COUNT } else { max_leg };
            cache.object_masks = Some(ObjectMaskBank::from_encrypted_bytes(&raw, n)?);
        }
        Ok(cache)
    }

    /// Decrypted `object.bin` `16x16` footprint collision mask bank, when loaded.
    #[rustfmt::skip]
    pub fn object_masks(&self) -> Option<&ObjectMaskBank> { self.object_masks.as_ref() }
    /// Relative `.msa` path registered for `mesh_id` in `MeshList.txt`.
    #[rustfmt::skip]
    pub fn mesh_path(&self, mesh_id: u32) -> Option<&str> { self.mesh_paths.get(mesh_id as usize)?.as_deref() }
    /// Returns a resident [`CachedMsaMesh`] by `mesh_id`.
    #[rustfmt::skip]
    pub fn get(&self, mesh_id: u32) -> Option<&CachedMsaMesh> { self.meshes.get(&mesh_id) }

    /// Lazily loads, parses, and caches `mesh_id` from `vfs`, optionally uploading GPU VBs/IBs.
    #[rustfmt::skip]
    pub fn ensure_loaded(&mut self, id: u32, vfs: &AssetVfs, tex: &GpuTextureCache, gpu: Option<(&wgpu::Device, &wgpu::Queue)>) -> Result<&CachedMsaMesh, MsaCacheError> {
        if !self.meshes.contains_key(&id) {
            let rel = self.mesh_path(id).ok_or(MsaCacheError::UnassignedMeshId(id))?.to_owned();
            let (p, lu) = (parse_msa(&rel, &vfs.read(&rel)?)?, |ef, s: &str| {
                let (cat, dir) = if ef { (TextureCategory::Effect, "Effect") } else { (TextureCategory::Model, "mesh") };
                tex.find_index_by_stem(cat, &format!("{dir}\\{s}.wyt")).or_else(|| tex.find_index_by_stem(cat, s))
            });
            let texture_indices = p.texture_stems.iter().map(|s| lu(p.is_effect_namespace, s).or_else(|| lu(p.is_effect_namespace, &p.file_stem))).collect();
            let vertices = convert_parsed_msa_vertices(&p);
            let gpu_buffers = gpu.map(|(d, q)| (create_gpu_buf(d, q, wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&vertices)), create_gpu_buf(d, q, wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&p.indices_u16))));
            self.meshes.insert(id, CachedMsaMesh { dst_fvf: p.dst_fvf, is_effect_namespace: p.is_effect_namespace, bounds: p.bounds, attributes: p.attributes, texture_indices, vertices, indices_u16: p.indices_u16, gpu_buffers });
        }
        Ok(self.meshes.get(&id).expect("just inserted"))
    }

    /// Resolves `Legend`/`Sanc` Stage-1 sheen effect texture handle, combiner mode, and Stage-0 scale.
    #[rustfmt::skip]
    pub fn resolve_sheen(&self, tex: &GpuTextureCache, id: u32, multi: i16, legend: i16, mount: bool, hs: bool) -> (LegendStageDecision, MsaCombinerMode, f32, TextureHandle) {
        let tag = self.get(id).and_then(|m| m.texture_indices.first().copied().flatten()).and_then(|i| tex.table(TextureCategory::Model).alpha_at(i)).unwrap_or(DEFAULT_ALPHA_TAG);
        let dec = eval_legend(multi, legend, tag, mount, hs, false);
        let (mode, s0) = MsaCombinerMode::from_legend_decision(&dec);
        let h = if dec.enabled && dec.effect_texture_index >= 0 { TextureHandle::from_category(TextureCategory::Effect, dec.effect_texture_index as u32) } else { TextureHandle::NONE };
        (dec, mode, s0, h)
    }
}
