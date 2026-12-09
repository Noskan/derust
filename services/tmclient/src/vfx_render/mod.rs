//! Unified `wgpu 30` 3D VFX billboard, Catmull-Rom sword-ribbon, `TMArrow`, 19-family
//! `TMEffect*`, 24-family visual skill, and floating `TMFont3` combat damage subsystem
//! (**Phase 3 — Wave 19 Part D**).

#![forbid(unsafe_code)]

pub mod damage_numbers;
pub mod effects_19;
pub mod skills_24;

use bytemuck::{Pod, Zeroable};
use core::ops::Range;
use tmclient_assets::tex_policy::TextureCategory;
use tmclient_vfx::d3d_math::Fvf322Vertex;

use crate::{
    camera::{Camera3D, mat4_identity},
    gpu::{
        DEPTH_FORMAT, GpuContext, GpuTextureCache, TextureHandle, argb_to_rgba_f32, create_2d_target,
        textures::GpuUploadCtx, write_texture_mip,
    },
    vfs::AssetVfs,
};

pub use damage_numbers::{
    DecodedMobKillPacket, DecodedReqSummonPacket, FloatingDamageArena, FloatingDamageEntry, FloatingDamageKind,
    OPCODE_ATTACK_MULTI, OPCODE_ATTACK_ONE, OPCODE_ATTACK_TWO, OPCODE_CNF_MOB_KILL, OPCODE_REQ_SUMMON, VfxFrameOutput,
    VfxPacketOutcome, VfxSceneManager, decode_cnf_mob_kill_wire, decode_req_summon_wire,
};
pub use effects_19::{ArrowSpawnSpec, EffectFamily19, EffectSpawnSpec, EffectsArena19, SwSwingSpawnSpec};
pub use skills_24::{SkillCastReport, SkillCastRequest, SkillsVfxDirector24, VisualSkill24};

/// Embedded WGSL shader source for [`VfxBillboardPipeline`].
pub const VFX_BILLBOARD_WGSL: &str = include_str!("vfx_billboard.wgsl");
/// Uniform flag bit enabling `D3DFOG_LINEAR` distance fog (`fog_rgb` in alpha, `0.0` in additive).
pub const VFX_FLAG_FOG: u32 = 1 << 0;
/// Uniform flag bit enabling fragment discard when `alpha <= alpha_threshold`.
pub const VFX_FLAG_ALPHA_DISCARD: u32 = 1 << 1;
/// Uniform flag bit treating pure-black texels (`<= black_key_threshold`) as transparent.
pub const VFX_FLAG_BLACK_COLOR_KEY: u32 = 1 << 2;
/// Uniform flag bit emulating `D3DTSS_ALPHAOP = D3DTOP_SELECTARG1` (texture alpha only).
pub const VFX_FLAG_SELECT_TEX_ALPHA: u32 = 1 << 3;

/// 3D VFX blend mode (`Depth24Plus`, `CompareFunction::LessEqual`, `depth_write_enabled: false`).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum VfxBlendMode {
    /// Standard translucent alpha blending (`EF_DEFAULT`: `SrcAlpha`, `OneMinusSrcAlpha`).
    #[default]
    AlphaDefault = 0,
    /// Additive bright spell/ribbon blending (`EF_BRIGHT`: `SrcAlpha`, `One`, fog -> `vec3(0.0)`).
    AdditiveBright = 1,
}

/// 32-byte (16B/32B-aligned) POD 3D VFX vertex (`FVF 322` / `RDLVERTEX`) consumed by `vfx_billboard.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
pub struct VfxVertexGpu {
    /// World-space (or model-local) 3D position `[x, y, z]`.
    pub pos: [f32; 3],
    /// Packed saturating `0xAARRGGBB` (`dwA | dwR | dwG | dwB`) vertex color.
    pub color_argb: u32,
    /// Base texture coordinates `[u, v]`.
    pub uv: [f32; 2],
    /// Per-vertex UV scroll / atlas offset `[du, dv]`.
    pub uv_delta: [f32; 2],
}

const _: () = assert!(core::mem::size_of::<VfxVertexGpu>() == 32);

impl VfxVertexGpu {
    const ATTRIBS: [wgpu::VertexAttribute; 4] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Uint32, 2 => Float32x2, 3 => Float32x2];

    /// Constructs a [`VfxVertexGpu`] with zero `uv_delta`.
    #[inline]
    #[must_use]
    #[rustfmt::skip]
    pub const fn new(pos: [f32; 3], color_argb: u32, uv: [f32; 2]) -> Self { Self { pos, color_argb, uv, uv_delta: [0.0, 0.0] } }

    /// Converts a `24 B` [`Fvf322Vertex`] (`RDLVERTEX`) into a `32 B` [`VfxVertexGpu`].
    #[inline]
    #[must_use]
    #[rustfmt::skip]
    pub const fn from_fvf322(v: Fvf322Vertex, lift_zero_alpha: bool) -> Self {
        let c = if lift_zero_alpha && (v.diffuse >> 24) == 0 { 0xFF00_0000 | v.diffuse } else { v.diffuse };
        Self::new([v.x, v.y, v.z], c, [v.tu, v.tv])
    }

    /// Unpacks `self.color_argb` (`dwA | dwR | dwG | dwB`) into normalized `[r, g, b, a]`.
    #[inline]
    #[must_use]
    pub fn unpacked_rgba(self) -> [f32; 4] {
        argb_to_rgba_f32(self.color_argb)
    }

    /// `wgpu` vertex buffer layout descriptor (`stride = 32` bytes).
    #[must_use]
    #[rustfmt::skip]
    pub const fn buffer_layout() -> wgpu::VertexBufferLayout<'static> {
        let array_stride = core::mem::size_of::<Self>() as wgpu::BufferAddress;
        wgpu::VertexBufferLayout { array_stride, step_mode: wgpu::VertexStepMode::Vertex, attributes: &Self::ATTRIBS }
    }
}

/// 208-byte (16B-aligned) POD uniform block bound at `@group(0) @binding(0)` of `vfx_billboard.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
#[rustfmt::skip]
pub struct VfxUniforms {
    /// Combined left-handed `[0, 1]` `proj * view` matrix in WGSL column-major layout.
    pub view_proj: [[f32; 4]; 4],
    /// Per-draw world matrix in WGSL column-major layout (identity for world-batched vertices).
    pub model: [[f32; 4]; 4],
    /// Global `[r, g, b, a]` tint multiplier.
    pub tint_rgba: [f32; 4],
    /// `[cam_x, cam_y, cam_z, fog_start]`.
    pub camera_pos_fog_start: [f32; 4],
    /// `[fog_r, fog_g, fog_b, fog_end]`.
    pub fog_rgb_fog_end: [f32; 4],
    /// `[uv_scroll_u, uv_scroll_v, alpha_cutoff, black_key_eps]`.
    pub uv_scroll_alpha_key: [f32; 4],
    /// `[flags, blend_mode, 0, 0]`.
    pub flags_vec: [u32; 4],
}

const _: () = assert!(core::mem::size_of::<VfxUniforms>() == 208);

#[rustfmt::skip]
impl Default for VfxUniforms {
    fn default() -> Self {
        Self {
            view_proj: mat4_identity(), model: mat4_identity(), tint_rgba: [1.0; 4],
            camera_pos_fog_start: [0.0, 0.0, 0.0, 25.0], fog_rgb_fog_end: [0.1, 0.4, 0.7, 90.0],
            uv_scroll_alpha_key: [0.0, 0.0, 1.0 / 255.0, 1.0 / 255.0],
            flags_vec: [VFX_FLAG_FOG | VFX_FLAG_ALPHA_DISCARD, 0, 0, 0],
        }
    }
}

impl VfxUniforms {
    /// Builds scene uniforms from `camera`, linear fog parameters, and `blend` mode.
    #[must_use]
    #[rustfmt::skip]
    pub fn from_camera(camera: &Camera3D, fog_rgb: [f32; 3], [fs, fe]: [f32; 2], blend: VfxBlendMode) -> Self {
        let e = camera.eye_pos();
        Self {
            view_proj: camera.view_proj_matrix(), camera_pos_fog_start: [e[0], e[1], e[2], fs],
            fog_rgb_fog_end: [fog_rgb[0], fog_rgb[1], fog_rgb[2], fe],
            flags_vec: [VFX_FLAG_FOG | VFX_FLAG_ALPHA_DISCARD, blend as u32, 0, 0], ..Self::default()
        }
    }

    /// Returns a copy configured for `blend` (`0` = fog toward `fog_rgb`, `1` = fog toward black).
    #[inline]
    #[must_use]
    pub const fn with_blend(mut self, blend: VfxBlendMode) -> Self {
        self.flags_vec[1] = blend as u32;
        self
    }
}

/// CPU reference evaluator mirroring `vfx_billboard.wgsl` linear fog (`EF_BRIGHT` -> black, `EF_DEFAULT` -> `fog_rgb`).
#[inline]
#[must_use]
#[rustfmt::skip]
pub fn eval_vfx_fog_cpu(rgb: [f32; 3], dist: f32, [fog_start, fog_end]: [f32; 2], fog_rgb: [f32; 3], blend: VfxBlendMode) -> [f32; 3] {
    let f = ((fog_end - dist) / (fog_end - fog_start).max(0.001)).clamp(0.0, 1.0);
    let tgt = if blend == VfxBlendMode::AdditiveBright { [0.0; 3] } else { fog_rgb };
    [0, 1, 2].map(|c| tgt[c] + (rgb[c] - tgt[c]) * f)
}

/// Coalesced draw batch emitted by [`EffectsArena19`] sorted by `(blend, effect_tex_idx)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VfxDrawBatch {
    /// Resolved `EffectTextureList.bin` index (`None` binds the `1x1` white fallback texture).
    pub effect_tex_idx: Option<usize>,
    /// Active Direct3D9 blend state (`AlphaDefault` vs `AdditiveBright`).
    pub blend: VfxBlendMode,
    /// Contiguous triangle-list vertex range inside the frame's [`VfxVertexGpu`] buffer.
    pub vertex_range: Range<u32>,
}

/// Compiled `vfx_billboard.wgsl` render pipelines (`AlphaDefault` + `AdditiveBright`, `depth_write_enabled: false`).
#[rustfmt::skip]
pub struct VfxBillboardPipeline {
    pipelines: [wgpu::RenderPipeline; 2], u_bgl: wgpu::BindGroupLayout, tex_bgl: wgpu::BindGroupLayout,
    uniform_buf: wgpu::Buffer, uniform_bg: wgpu::BindGroup, linear_sampler: wgpu::Sampler, white_bg: wgpu::BindGroup,
}

impl VfxBillboardPipeline {
    /// Compiles `vfx_billboard.wgsl` against `ctx`'s color format and `Depth24Plus` depth attachment.
    #[must_use]
    pub fn for_context(ctx: &GpuContext) -> Self {
        Self::new(ctx.device(), ctx.queue(), ctx.color_format(), DEPTH_FORMAT)
    }

    /// Compiles both `AlphaDefault` and `AdditiveBright` pipelines with `Depth24Plus` `LessEqual` & `depth_write: false`.
    #[must_use]
    #[rustfmt::skip]
    pub fn new(dev: &wgpu::Device, q: &wgpu::Queue, c_fmt: wgpu::TextureFormat, d_fmt: wgpu::TextureFormat) -> Self {
        let shader = dev.create_shader_module(wgpu::include_wgsl!("vfx_billboard.wgsl"));
        let (u_bgl, tex_bgl, layout) = create_vfx_layouts(dev);
        let mk_b = |dst_factor| wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor, operation: wgpu::BlendOperation::Add },
        };
        let pipelines = [
            build_vfx_pipe(dev, &layout, &shader, (c_fmt, d_fmt), mk_b(wgpu::BlendFactor::OneMinusSrcAlpha)),
            build_vfx_pipe(dev, &layout, &shader, (c_fmt, d_fmt), mk_b(wgpu::BlendFactor::One)),
        ];
        let (uniform_buf, uniform_bg) = alloc_uniform_binding(dev, q, &u_bgl, &VfxUniforms::default());
        let (mut sd, rep, lin) = (wgpu::SamplerDescriptor::default(), wgpu::AddressMode::Repeat, wgpu::FilterMode::Linear);
        (sd.address_mode_u, sd.address_mode_v, sd.address_mode_w) = (rep, rep, rep);
        (sd.mag_filter, sd.min_filter, sd.mipmap_filter) = (lin, lin, wgpu::MipmapFilterMode::Linear);
        let linear_sampler = dev.create_sampler(&sd);
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        let (w_tex, w_view) = create_2d_target(dev, "vfx_w1", 1, 1, wgpu::TextureFormat::Rgba8Unorm, usage);
        write_texture_mip(q, &w_tex, 0, (1, 1), (4, 1), &[255, 255, 255, 255]);
        let white_bg = make_single_tex_bg(dev, &tex_bgl, &linear_sampler, &w_view);
        Self { pipelines, u_bgl, tex_bgl, uniform_buf, uniform_bg, linear_sampler, white_bg }
    }

    /// Returns the compiled [`wgpu::RenderPipeline`] for `blend`.
    #[rustfmt::skip]
    pub fn pipeline_for(&self, blend: VfxBlendMode) -> &wgpu::RenderPipeline { &self.pipelines[blend as usize] }
    /// Updates the shared `@group(0)` uniform buffer in-place.
    #[rustfmt::skip]
    pub fn update_uniforms(&self, queue: &wgpu::Queue, u: &VfxUniforms) { queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(u)); }
    /// Shared `@group(0)` uniform bind group.
    #[rustfmt::skip]
    pub fn uniform_bind_group(&self) -> &wgpu::BindGroup { &self.uniform_bg }
    /// Fallback `1x1` opaque white `@group(1)` texture bind group.
    #[rustfmt::skip]
    pub fn white_bind_group(&self) -> &wgpu::BindGroup { &self.white_bg }
    /// Allocates a standalone `(Buffer, BindGroup)` pair for `@group(0)` multi-pass draws.
    #[rustfmt::skip]
    pub fn create_draw_binding(&self, dev: &wgpu::Device, q: &wgpu::Queue, u: &VfxUniforms) -> (wgpu::Buffer, wgpu::BindGroup) {
        alloc_uniform_binding(dev, q, &self.u_bgl, u)
    }
    /// Creates a `@group(1)` bind group wrapping an uploaded `EffectTextureList` [`wgpu::TextureView`].
    #[rustfmt::skip]
    pub fn create_tex_bind_group(&self, dev: &wgpu::Device, view: &wgpu::TextureView) -> wgpu::BindGroup {
        make_single_tex_bg(dev, &self.tex_bgl, &self.linear_sampler, view)
    }
    /// Uploads a slice of [`VfxVertexGpu`] vertices into a `VERTEX | COPY_DST` GPU buffer.
    #[rustfmt::skip]
    pub fn create_vertex_buffer(&self, dev: &wgpu::Device, q: &wgpu::Queue, verts: &[VfxVertexGpu]) -> wgpu::Buffer {
        create_vfx_buf(dev, q, wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(verts))
    }
}

/// Resolves an `EffectTextureList.bin` slot index from either a numeric index string (`"0".."599"`),
/// a prefixed path (`"Effect\\Swing.wyt"`, `"Effect/smog.wys"`), or a bare stem (`"Swing"`, `"levelup.wyt"`).
#[must_use]
pub fn resolve_effect_tex_index(tex_cache: &GpuTextureCache, stem_or_idx: &str) -> Option<usize> {
    let q = stem_or_idx.trim();
    if q.is_empty() {
        return None;
    }
    let table = tex_cache.table(TextureCategory::Effect);
    if let Ok(idx) = q.parse::<usize>() {
        return (idx < table.len() && !table.name_bytes(idx).is_empty()).then_some(idx);
    }
    if let Some(idx) = tex_cache.find_index_by_stem(TextureCategory::Effect, q) {
        return Some(idx);
    }
    let tail = ["Effect\\", "Effect/", "effect\\", "effect/"]
        .into_iter()
        .find_map(|pfx| q.strip_prefix(pfx))
        .unwrap_or(q);
    let bare = tail.rsplit_once('.').map_or(tail, |(s, _)| s);
    (!bare.is_empty()).then_some(())?;
    tex_cache
        .find_index_by_stem(TextureCategory::Effect, &format!("Effect\\{bare}.wyt"))
        .or_else(|| tex_cache.find_index_by_stem(TextureCategory::Effect, &format!("{bare}.wyt")))
}

/// Lazily decodes and uploads `EffectTextureList.bin[effect_idx]` (`.wys` or `.wyt`) from `vfs` into `cache`.
pub fn ensure_effect_tex_resident(
    cache: &mut GpuTextureCache,
    vfs: Option<&AssetVfs>,
    gpu: GpuUploadCtx<'_>,
    effect_idx: usize,
    now_ms: u32,
) -> Option<TextureHandle> {
    crate::try_upload_vfs_categorized_tex(cache, vfs, gpu, TextureCategory::Effect, effect_idx, now_ms)
}

#[rustfmt::skip]
fn create_vfx_layouts(dev: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::BindGroupLayout, wgpu::PipelineLayout) {
    let min_binding_size = core::num::NonZeroU64::new(core::mem::size_of::<VfxUniforms>() as u64);
    let u_ty = wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size };
    let bge = |binding, visibility, ty| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None };
    let u_bgl = dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("vfx_u_bgl"), entries: &[bge(0, wgpu::ShaderStages::VERTEX_FRAGMENT, u_ty)] });
    let t_ty = wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false };
    let s_ty = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
    let tex_bgl = dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("vfx_tex_bgl"), entries: &[bge(0, wgpu::ShaderStages::FRAGMENT, t_ty), bge(1, wgpu::ShaderStages::FRAGMENT, s_ty)] });
    let layout = dev.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("vfx_pipe_layout"), bind_group_layouts: &[Some(&u_bgl), Some(&tex_bgl)], immediate_size: 0 });
    (u_bgl, tex_bgl, layout)
}

#[rustfmt::skip]
fn build_vfx_pipe(dev: &wgpu::Device, layout: &wgpu::PipelineLayout, shader: &wgpu::ShaderModule, (c_fmt, d_fmt): (wgpu::TextureFormat, wgpu::TextureFormat), blend: wgpu::BlendState) -> wgpu::RenderPipeline {
    let (comp, v_bufs) = (wgpu::PipelineCompilationOptions::default(), [Some(VfxVertexGpu::buffer_layout())]);
    let targets = [Some(wgpu::ColorTargetState { format: c_fmt, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })];
    let ds = wgpu::DepthStencilState { format: d_fmt, depth_write_enabled: Some(false), depth_compare: Some(wgpu::CompareFunction::LessEqual), stencil: Default::default(), bias: Default::default() };
    let prim = wgpu::PrimitiveState { cull_mode: None, ..Default::default() };
    dev.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("vfx_billboard_pipe"), layout: Some(layout), primitive: prim, depth_stencil: Some(ds), multisample: Default::default(), multiview_mask: None, cache: None,
        vertex: wgpu::VertexState { module: shader, entry_point: Some("vs_main"), compilation_options: comp.clone(), buffers: &v_bufs },
        fragment: Some(wgpu::FragmentState { module: shader, entry_point: Some("fs_main"), compilation_options: comp, targets: &targets }),
    })
}

#[rustfmt::skip]
fn alloc_uniform_binding(dev: &wgpu::Device, q: &wgpu::Queue, layout: &wgpu::BindGroupLayout, u: &VfxUniforms) -> (wgpu::Buffer, wgpu::BindGroup) {
    let buf = create_vfx_buf(dev, q, wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(u));
    let bg = dev.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("vfx_u_bg"), layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() }] });
    (buf, bg)
}

#[rustfmt::skip]
fn make_single_tex_bg(dev: &wgpu::Device, layout: &wgpu::BindGroupLayout, samp: &wgpu::Sampler, view: &wgpu::TextureView) -> wgpu::BindGroup {
    let entries = [wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(samp) }];
    dev.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("vfx_tex_bg"), layout, entries: &entries })
}

#[rustfmt::skip]
fn create_vfx_buf(dev: &wgpu::Device, q: &wgpu::Queue, usage: wgpu::BufferUsages, data: &[u8]) -> wgpu::Buffer {
    let size = ((data.len().max(32) + 15) & !15) as u64;
    let buf = dev.create_buffer(&wgpu::BufferDescriptor { label: Some("vfx_buf"), size, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    crate::world_render::write_buf_aligned(q, &buf, data);
    buf
}
