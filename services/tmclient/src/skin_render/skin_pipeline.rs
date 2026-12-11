//! `wgpu 30` skeletal mesh render pipeline (`skinned_msh.wgsl`) supporting main lit/sheen
//! and mouse-over highlight passes with `Depth24Plus`, plus stem-keyed [`SkinMeshGpuCache`].

#![forbid(unsafe_code)]

use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};
use tmclient_assets::{
    error::AssetError,
    msa_parser::MeshBounds3,
    msh_parser::{MshHeader, ParsedSkinMsh, parse_msh},
};

use crate::{
    gpu::{DEPTH_FORMAT, GpuContext, create_2d_target, write_texture_mip},
    skin_render::{SkinnedVertexGpu, normalize_msh_to_gpu_vertices},
    vfs::AssetVfs,
};

pub use crate::skin_render::{
    SKIN_FLAG_DISABLE_ALPHA_TEST, SKIN_FLAG_EDGE_PASS, SKIN_FLAG_STAGE1_UV0, SKIN_FLAG_TRANSLUCENT, SkinDrawUniform,
    SkinSceneUniform, normalize_msh_stem,
};

/// Embedded WGSL source for [`SkinnedMshPipeline`].
pub const SKINNED_MSH_WGSL: &str = include_str!("skinned_msh.wgsl");

/// Errors raised while loading and caching a `.msh` asset through [`SkinMeshGpuCache`].
#[derive(Debug, thiserror::Error)]
pub enum SkinMeshLoadError {
    #[error("failed to read .msh from AssetVfs: {0}")]
    Io(#[from] io::Error),
    #[error("invalid .msh binary stream: {0}")]
    Parse(#[from] AssetError),
}

/// Resident `.msh` geometry entry with normalized `48 B` CPU vertices and optional GPU VB/IB.
pub struct CachedSkinMeshGpu {
    pub stem: String,
    pub header: MshHeader,
    pub bounds: MeshBounds3,
    pub palette_bone_names: Vec<u32>,
    pub inv_bind_matrices: Vec<[f32; 16]>,
    pub vertices: Vec<SkinnedVertexGpu>,
    pub index_count: u32,
    gpu_buffers: Option<(wgpu::Buffer, wgpu::Buffer)>,
}

impl CachedSkinMeshGpu {
    /// Uploaded `(vertex_buffer, u16_index_buffer)` pair when backed by a live `wgpu::Device`.
    pub fn gpu_buffers(&self) -> Option<(&wgpu::Buffer, &wgpu::Buffer)> {
        self.gpu_buffers.as_ref().map(|(vb, ib)| (vb, ib))
    }
}

/// Stem-indexed cache of normalized `.msh` skeletal meshes and their `wgpu` vertex/index buffers.
#[derive(Default)]
pub struct SkinMeshGpuCache {
    entries: BTreeMap<String, CachedSkinMeshGpu>,
    failed_stems: BTreeSet<String>,
}

impl SkinMeshGpuCache {
    /// Creates an empty `.msh` GPU mesh cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of cached `.msh` stems.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when no `.msh` entries are cached.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Clears all cached `.msh` CPU and GPU buffers.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.failed_stems.clear();
    }

    /// Looks up a cached `.msh` entry by relative path or stem (case-insensitive).
    pub fn get(&self, path_or_stem: &str) -> Option<&CachedSkinMeshGpu> {
        self.entries.get(&normalize_msh_stem(path_or_stem))
    }

    /// Normalizes and caches a pre-parsed [`ParsedSkinMsh`], uploading VB/IB when `(device, queue)` is `Some`.
    pub fn upload_parsed(
        &mut self,
        gpu: Option<(&wgpu::Device, &wgpu::Queue)>,
        path_or_stem: &str,
        msh: &ParsedSkinMsh,
    ) -> &CachedSkinMeshGpu {
        let (stem, vertices) = (normalize_msh_stem(path_or_stem), normalize_msh_to_gpu_vertices(msh));
        let gpu_buffers = gpu.map(|(dev, _)| {
            let vb = create_init_buf(
                dev,
                bytemuck::cast_slice(&vertices),
                wgpu::BufferUsages::VERTEX,
                "skin_vb",
            );
            let ib = create_init_buf(dev, &msh.index_bytes, wgpu::BufferUsages::INDEX, "skin_ib");
            (vb, ib)
        });
        let inv_bind_matrices = msh.bone_matrices_f32.as_chunks::<16>().0.to_vec();
        #[rustfmt::skip]
        let entry = CachedSkinMeshGpu {
            stem: stem.clone(), header: msh.header, bounds: msh.bounds, palette_bone_names: msh.bone_names.clone(),
            inv_bind_matrices, vertices, index_count: msh.header.index_count, gpu_buffers,
        };
        self.entries.insert(stem.clone(), entry);
        self.entries.get(&stem).expect("entry inserted above")
    }

    /// Resolves `rel_path` from `vfs` on cache miss, parses `.msh`, and uploads to GPU if present.
    pub fn get_or_load_from_vfs(
        &mut self,
        vfs: &AssetVfs,
        gpu: Option<(&wgpu::Device, &wgpu::Queue)>,
        rel_path: &str,
    ) -> Result<&CachedSkinMeshGpu, SkinMeshLoadError> {
        let stem = normalize_msh_stem(rel_path);
        if self.failed_stems.contains(&stem) {
            return Err(SkinMeshLoadError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                "negative-cached missing .msh",
            )));
        }
        if !self.entries.contains_key(&stem) {
            let has_ext = rel_path.to_ascii_lowercase().ends_with(".msh");
            let cand = if has_ext {
                rel_path.to_owned()
            } else {
                format!("{rel_path}.msh")
            };
            let raw = match vfs.read(&cand) {
                Ok(b) => b,
                Err(e) => {
                    self.failed_stems.insert(stem);
                    return Err(SkinMeshLoadError::Io(e));
                }
            };
            let parsed = match parse_msh(&raw) {
                Ok(p) => p,
                Err(e) => {
                    self.failed_stems.insert(stem);
                    return Err(SkinMeshLoadError::Parse(e));
                }
            };
            let _ = self.upload_parsed(gpu, &stem, &parsed);
        }
        Ok(self.entries.get(&stem).expect("entry inserted above"))
    }
}

/// Compiled `skinned_msh.wgsl` pipelines (main opaque pass, stealth/ghost translucent pass, and highlight pass).
pub struct SkinnedMshPipeline {
    main_pipeline: wgpu::RenderPipeline,
    translucent_pipeline: wgpu::RenderPipeline,
    highlight_pipeline: wgpu::RenderPipeline,
    scene_bgl: wgpu::BindGroupLayout,
    draw_bgl: wgpu::BindGroupLayout,
    texture_bgl: wgpu::BindGroupLayout,
    scene_uniform_buf: wgpu::Buffer,
    scene_bind_group: wgpu::BindGroup,
    clamp_sampler: wgpu::Sampler,
    repeat_sampler: wgpu::Sampler,
    white_tex_view: wgpu::TextureView,
    white_bind_group: wgpu::BindGroup,
}

impl SkinnedMshPipeline {
    /// Compiles `skinned_msh.wgsl` against `ctx`'s color attachment and `Depth24Plus` depth buffer.
    pub fn for_context(ctx: &GpuContext) -> Self {
        Self::new(ctx.device(), ctx.queue(), ctx.color_format(), DEPTH_FORMAT)
    }

    /// Compiles main and mouse-over highlight `wgpu::RenderPipeline`s with `depth_format`.
    pub fn new(dev: &wgpu::Device, q: &wgpu::Queue, c_fmt: wgpu::TextureFormat, d_fmt: wgpu::TextureFormat) -> Self {
        #[rustfmt::skip]
        let shader = dev.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(SKINNED_MSH_WGSL.into()) });
        let scene_bgl = create_uniform_bgl(dev, core::mem::size_of::<SkinSceneUniform>());
        let draw_bgl = create_uniform_bgl(dev, core::mem::size_of::<SkinDrawUniform>());
        let texture_bgl = create_tex_bgl(dev);
        let bgls = [Some(&scene_bgl), Some(&draw_bgl), Some(&texture_bgl)];
        #[rustfmt::skip]
        let layout = dev.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &bgls, immediate_size: 0 });
        let main_pipeline = build_skin_pipeline(dev, &layout, &shader, (c_fmt, d_fmt), true);
        let translucent_pipeline = build_skin_pipeline(dev, &layout, &shader, (c_fmt, d_fmt), false);
        let highlight_pipeline = build_skin_pipeline(dev, &layout, &shader, (c_fmt, d_fmt), false);
        let (scene_uniform_buf, scene_bind_group) =
            create_uniform_pair(dev, &scene_bgl, bytemuck::bytes_of(&SkinSceneUniform::default()));
        let clamp_sampler = create_lin_sampler(dev, wgpu::AddressMode::ClampToEdge);
        let repeat_sampler = create_lin_sampler(dev, wgpu::AddressMode::Repeat);
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        let (w_tex, white_tex_view) = create_2d_target(dev, "skin_w1", 1, 1, wgpu::TextureFormat::Rgba8Unorm, usage);
        write_texture_mip(q, &w_tex, 0, (1, 1), (4, 1), &[255, 255, 255, 255]);
        let white_bind_group = make_skin_tex_bg(
            dev,
            &texture_bgl,
            (&white_tex_view, &clamp_sampler),
            (&white_tex_view, &repeat_sampler),
        );
        #[rustfmt::skip]
        let out = Self {
            main_pipeline, translucent_pipeline, highlight_pipeline, scene_bgl, draw_bgl, texture_bgl, scene_uniform_buf, scene_bind_group,
            clamp_sampler, repeat_sampler, white_tex_view, white_bind_group,
        };
        out
    }

    /// Uploads per-frame camera/light/fog uniform values.
    pub fn update_scene(&self, queue: &wgpu::Queue, scene: &SkinSceneUniform) {
        queue.write_buffer(&self.scene_uniform_buf, 0, bytemuck::bytes_of(scene));
    }

    /// Allocates an independent `@group(0)` scene uniform buffer and bind group (e.g. per UI 3D preview viewport).
    pub fn create_scene_binding(&self, dev: &wgpu::Device, s: &SkinSceneUniform) -> (wgpu::Buffer, wgpu::BindGroup) {
        create_uniform_pair(dev, &self.scene_bgl, bytemuck::bytes_of(s))
    }

    /// Allocates a `@group(1)` per-part draw uniform buffer and bind group initialized with `draw`.
    pub fn create_draw_binding(&self, dev: &wgpu::Device, draw: &SkinDrawUniform) -> (wgpu::Buffer, wgpu::BindGroup) {
        create_uniform_pair(dev, &self.draw_bgl, bytemuck::bytes_of(draw))
    }

    /// Updates an existing `@group(1)` draw uniform buffer.
    pub fn update_draw_buffer(&self, queue: &wgpu::Queue, buffer: &wgpu::Buffer, draw: &SkinDrawUniform) {
        queue.write_buffer(buffer, 0, bytemuck::bytes_of(draw));
    }

    /// Builds a `@group(2)` bind group pairing primary model texture and optional Stage-1 sheen texture.
    pub fn create_texture_bind_group(
        &self,
        dev: &wgpu::Device,
        primary: Option<&wgpu::TextureView>,
        sheen: Option<&wgpu::TextureView>,
    ) -> wgpu::BindGroup {
        let p = (primary.unwrap_or(&self.white_tex_view), &self.clamp_sampler);
        let s = (sheen.unwrap_or(&self.white_tex_view), &self.repeat_sampler);
        make_skin_tex_bg(dev, &self.texture_bgl, p, s)
    }

    /// Main lit + multi-texture sheen pass (`Depth24Plus` write enabled).
    pub fn main_pipeline(&self) -> &wgpu::RenderPipeline {
        &self.main_pipeline
    }

    /// Alpha-blended stealth/ghost skin pass (`Depth24Plus` read-only `LessEqual`, `D7-16`).
    pub fn translucent_pipeline(&self) -> &wgpu::RenderPipeline {
        &self.translucent_pipeline
    }

    /// Mouse-over silhouette/highlight pass (`Depth24Plus` read-only `LessEqual`).
    pub fn highlight_pipeline(&self) -> &wgpu::RenderPipeline {
        &self.highlight_pipeline
    }

    /// `@group(0)` scene uniform bind group.
    pub fn scene_bind_group(&self) -> &wgpu::BindGroup {
        &self.scene_bind_group
    }

    /// Fallback `1x1` white `@group(2)` texture bind group.
    pub fn white_bind_group(&self) -> &wgpu::BindGroup {
        &self.white_bind_group
    }
}

fn create_uniform_bgl(dev: &wgpu::Device, sz: usize) -> wgpu::BindGroupLayout {
    #[rustfmt::skip]
    let ty = wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: core::num::NonZeroU64::new(sz as u64),
    };
    #[rustfmt::skip]
    let e = [wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty, count: None }];
    #[rustfmt::skip]
    return dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &e });
}

fn create_tex_bgl(dev: &wgpu::Device) -> wgpu::BindGroupLayout {
    let sample_type = wgpu::TextureSampleType::Float { filterable: true };
    #[rustfmt::skip]
    let tex = wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false };
    let smp = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
    #[rustfmt::skip]
    let e = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
    let entries = [e(0, tex), e(1, smp), e(2, tex), e(3, smp)];
    #[rustfmt::skip]
    return dev.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &entries });
}

fn create_lin_sampler(dev: &wgpu::Device, mode: wgpu::AddressMode) -> wgpu::Sampler {
    let lin = wgpu::FilterMode::Linear;
    #[rustfmt::skip]
    let desc = wgpu::SamplerDescriptor {
        address_mode_u: mode, address_mode_v: mode, address_mode_w: mode,
        mag_filter: lin, min_filter: lin, mipmap_filter: wgpu::MipmapFilterMode::Linear, ..Default::default()
    };
    dev.create_sampler(&desc)
}

fn create_init_buf(dev: &wgpu::Device, raw: &[u8], usage: wgpu::BufferUsages, lbl: &str) -> wgpu::Buffer {
    let size = ((raw.len().max(4) + 3) & !3) as u64;
    #[rustfmt::skip]
    let desc = wgpu::BufferDescriptor { label: Some(lbl), size, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: true };
    let buf = dev.create_buffer(&desc);
    if !raw.is_empty()
        && let Ok(mut view) = buf.slice(..).get_mapped_range_mut()
    {
        view.slice(..raw.len()).copy_from_slice(raw);
    }
    buf.unmap();
    buf
}

fn create_uniform_pair(
    dev: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    init: &[u8],
) -> (wgpu::Buffer, wgpu::BindGroup) {
    let buf = create_init_buf(dev, init, wgpu::BufferUsages::UNIFORM, "skin_ubuf");
    #[rustfmt::skip]
    let bg = dev.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() }] });
    (buf, bg)
}

fn build_skin_pipeline(
    dev: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    (c_fmt, d_fmt): (wgpu::TextureFormat, wgpu::TextureFormat),
    depth_write: bool,
) -> wgpu::RenderPipeline {
    let comp = wgpu::PipelineCompilationOptions::default();
    #[rustfmt::skip]
    let mk_b = |src_factor| wgpu::BlendComponent { src_factor, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
    let blend = (!depth_write).then(|| wgpu::BlendState {
        color: mk_b(wgpu::BlendFactor::SrcAlpha),
        alpha: mk_b(wgpu::BlendFactor::One),
    });
    let write_mask = if depth_write {
        wgpu::ColorWrites::COLOR
    } else {
        wgpu::ColorWrites::ALL
    };
    #[rustfmt::skip]
    let targets = [Some(wgpu::ColorTargetState { format: c_fmt, blend, write_mask })];
    let vbufs = [Some(SkinnedVertexGpu::buffer_layout())];
    #[rustfmt::skip]
    let depth_stencil = Some(wgpu::DepthStencilState {
        format: d_fmt, depth_write_enabled: Some(depth_write), depth_compare: Some(wgpu::CompareFunction::LessEqual),
        stencil: wgpu::StencilState::default(), bias: wgpu::DepthBiasState::default(),
    });
    #[rustfmt::skip]
    let desc = wgpu::RenderPipelineDescriptor {
        label: None, layout: Some(layout),
        vertex: wgpu::VertexState { module, entry_point: Some("vs_main"), compilation_options: comp.clone(), buffers: &vbufs },
        fragment: Some(wgpu::FragmentState { module, entry_point: Some("fs_main"), compilation_options: comp, targets: &targets }),
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        depth_stencil, multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
    };
    dev.create_render_pipeline(&desc)
}

fn make_skin_tex_bg(
    dev: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    (pv, ps): (&wgpu::TextureView, &wgpu::Sampler),
    (sv, ss): (&wgpu::TextureView, &wgpu::Sampler),
) -> wgpu::BindGroup {
    use wgpu::BindingResource as R;
    let bge = |binding, resource| wgpu::BindGroupEntry { binding, resource };
    #[rustfmt::skip]
    let e = [bge(0, R::TextureView(pv)), bge(1, R::Sampler(ps)), bge(2, R::TextureView(sv)), bge(3, R::Sampler(ss))];
    #[rustfmt::skip]
    return dev.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout, entries: &e });
}
