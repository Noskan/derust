//! Multi-texture `.trn` terrain GPU pipeline (`terrain.wgsl`), `48 B` [`TerrainVertex`],
//! [`TerrainChunkManager`] (`Env/FieldXXYY.trn` + `cdata.bin` + visible LOD/quake VB/IB builder),
//! and `3x3` (`128x128` -> `512x512`) dynamic minimap compositor (`UI/m%02d%02d.wyt`).

use std::{collections::BTreeMap, io};

use bytemuck::{Pod, Zeroable};
use tmclient_world::{ground_pick_batch::*, *};

use crate::{camera::Camera3D, gpu::textures::GpuUploadCtx, gpu::*, vfs::AssetVfs};

/// Embedded WGSL source for the multi-texture `.trn` terrain shader (`FVF 594` equivalent).
pub const TERRAIN_WGSL: &str = include_str!("terrain.wgsl");
/// Stage-1 combiner `0`: single-texture Stage 0 only (`D3DTSS_COLOROP[1] = D3DTOP_DISABLE`).
pub const TERRAIN_STAGE1_DISABLED: u32 = 0;
/// Stage-1 combiner `1`: multiplicative modulate (`D3DTOP_MODULATE`, `g_pGround->m_bBackTile == 1`).
pub const TERRAIN_STAGE1_MODULATE: u32 = 1;
/// Stage-1 combiner `2`: `BackTile` alpha-blend (`D3DTOP_BLENDTEXTUREALPHA`, `m_bBackTile == 2`).
pub const TERRAIN_STAGE1_ALPHA_BLEND: u32 = 2;
/// Stage-1 combiner `3`: dungeon lava/shore additive (`D3DTOP_ADD`).
pub const TERRAIN_STAGE1_ADD: u32 = 3;
/// Stage-1 combiner `4`: dungeon water `MODULATE2X` (`D3DTOP_MODULATE2X`, `TMGround_Render.cpp:272`, `D7-12`).
pub const TERRAIN_STAGE1_MODULATE2X: u32 = 4;
/// Edge dimension in pixels (`128x128`) of each `UI/mXXYY.wyt` minimap tile.
pub const MINIMAP_TILE_DIM: usize = 128;

/// Face culling variants supported by [`TerrainPipeline`] (`FrontFace::Cw` left-handed D3D9 convention).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TerrainCullMode {
    #[default]
    Back = 0,
    None = 1,
}

/// 48-byte POD terrain vertex (`FVF 594` equivalent) consumed by `terrain.wgsl`.
#[rustfmt::skip]
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct TerrainVertex {
    pub pos: [f32; 3], pub normal: [f32; 3], pub uv1: [f32; 2], pub uv2: [f32; 2],
    pub color_rgba: [u8; 4], pub _pad: u32,
}

impl TerrainVertex {
    const ATTRIBS: [wgpu::VertexAttribute; 5] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x2, 4 => Unorm8x4];

    /// `wgpu` vertex buffer layout descriptor (`stride = 48` bytes).
    #[rustfmt::skip]
    pub const fn buffer_layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout { array_stride: 48, step_mode: wgpu::VertexStepMode::Vertex, attributes: &Self::ATTRIBS }
    }

    /// Unpacks a `.trn` `0xAARRGGBB` (`0x00RRGGBB` when alpha is omitted) color into `[r, g, b, a]`.
    pub const fn pack_trn_color(c: u32) -> [u8; 4] {
        let [b, g, r, a] = c.to_le_bytes();
        [r, g, b, if a == 0 { 255 } else { a }]
    }
}

/// 160-byte 16-byte-aligned uniform block bound at `@group(0) @binding(0)` in `terrain.wgsl`.
#[rustfmt::skip]
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct TerrainUniforms {
    pub view_proj: [[f32; 4]; 4], pub light_dir_weight: [f32; 4], pub light_color_ambient: [f32; 4],
    pub fill_light_dir_intensity: [f32; 4], pub fog_color_start: [f32; 4], pub scroll_uv01: [f32; 4],
    pub fog_end: f32, pub fog_enabled: u32, pub stage1_mode: u32, pub _pad: u32,
}

impl TerrainUniforms {
    /// Builds default D3D9-matching terrain uniforms (`SetRenderStateBlock(1)`) for `cam`.
    #[rustfmt::skip]
    pub fn from_camera(cam: &Camera3D) -> Self {
        Self {
            view_proj: cam.view_proj_matrix(),
            light_dir_weight: [-0.577_350_26, 0.577_350_26, 0.577_350_26, 0.0],
            light_color_ambient: [1.0, 1.0, 1.0, 0.2], fill_light_dir_intensity: [0.0, 0.0, -1.0, 0.69],
            fog_color_start: [0.0, 0.0, 0.0, 52.0 + cam.sight_length], fog_end: 141.0 + cam.sight_length,
            fog_enabled: 1, stage1_mode: TERRAIN_STAGE1_ALPHA_BLEND, ..Self::zeroed()
        }
    }

    /// Computes the `[0.0, 1.0)` 10-second dungeon lava/water UV scroll phase (`TMGround_Render.cpp:179,275`).
    pub fn dungeon_uv_scroll_phase(server_time_ms: u32) -> f32 {
        ((server_time_ms % 10_000) as f32) / 10_000.0
    }
}

/// Compiled `terrain.wgsl` `wgpu` pipelines (`Depth24Plus` write + `LessEqual` + cull modes).
#[rustfmt::skip]
pub struct TerrainPipeline {
    pipelines: [wgpu::RenderPipeline; 2], u_bgl: wgpu::BindGroupLayout, texture_bgl: wgpu::BindGroupLayout,
    repeat_sampler: wgpu::Sampler, uniform_buf: wgpu::Buffer, uniform_bg: wgpu::BindGroup,
}

impl TerrainPipeline {
    /// Compiles `terrain.wgsl` against `ctx`'s active color and `Depth24Plus` formats.
    pub fn for_context(ctx: &GpuContext) -> Self {
        Self::new(ctx.device(), ctx.queue(), ctx.color_format(), ctx.depth_format())
    }

    /// Compiles `terrain.wgsl` for `c_fmt` and `d_fmt` (`Depth24Plus` write + `LessEqual`).
    #[rustfmt::skip]
    pub fn new(dev: &wgpu::Device, queue: &wgpu::Queue, c_fmt: wgpu::TextureFormat, d_fmt: wgpu::TextureFormat) -> Self {
        use wgpu::*;
        let sh = dev.create_shader_module(ShaderModuleDescriptor { label: None, source: ShaderSource::Wgsl(TERRAIN_WGSL.into()) });
        let u_sz = core::mem::size_of::<TerrainUniforms>() as u64;
        let u_ty = BindingType::Buffer { ty: BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: core::num::NonZeroU64::new(u_sz) };
        let u_bgl = dev.create_bind_group_layout(&BindGroupLayoutDescriptor { label: None, entries: &[BindGroupLayoutEntry { binding: 0, visibility: ShaderStages::VERTEX_FRAGMENT, ty: u_ty, count: None }] });
        let t_ty = BindingType::Texture { sample_type: TextureSampleType::Float { filterable: true }, view_dimension: TextureViewDimension::D2, multisampled: false };
        let s_ty = BindingType::Sampler(SamplerBindingType::Filtering);
        let t_es = [(0, t_ty), (1, s_ty), (2, t_ty), (3, s_ty)].map(|(binding, ty)| BindGroupLayoutEntry { binding, visibility: ShaderStages::FRAGMENT, ty, count: None });
        let texture_bgl = dev.create_bind_group_layout(&BindGroupLayoutDescriptor { label: None, entries: &t_es });
        let layout = dev.create_pipeline_layout(&PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&u_bgl), Some(&texture_bgl)], immediate_size: 0 });
        let tgt = [Some(ColorTargetState { format: c_fmt, blend: None, write_mask: ColorWrites::ALL })];
        let pipelines = [Some(Face::Back), None].map(|cull_mode| dev.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("trn_pipe"), layout: Some(&layout),
            vertex: VertexState { module: &sh, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[Some(TerrainVertex::buffer_layout())] },
            fragment: Some(FragmentState { module: &sh, entry_point: Some("fs_main"), compilation_options: Default::default(), targets: &tgt }),
            primitive: PrimitiveState { topology: PrimitiveTopology::TriangleList, front_face: FrontFace::Cw, cull_mode, ..Default::default() },
            depth_stencil: Some(DepthStencilState { format: d_fmt, depth_write_enabled: Some(true), depth_compare: Some(CompareFunction::LessEqual), stencil: Default::default(), bias: Default::default() }),
            multisample: Default::default(), multiview_mask: None, cache: None,
        }));
        let uniform_buf = upload_buf(dev, queue, BufferUsages::UNIFORM, bytemuck::bytes_of(&TerrainUniforms::zeroed()));
        let uniform_bg = dev.create_bind_group(&BindGroupDescriptor { label: None, layout: &u_bgl, entries: &[BindGroupEntry { binding: 0, resource: uniform_buf.as_entire_binding() }] });
        let (rep, lin) = (AddressMode::Repeat, FilterMode::Linear);
        let repeat_sampler = dev.create_sampler(&SamplerDescriptor { address_mode_u: rep, address_mode_v: rep, mag_filter: lin, min_filter: lin, ..Default::default() });
        Self { pipelines, u_bgl, texture_bgl, repeat_sampler, uniform_buf, uniform_bg }
    }

    /// Returns the compiled [`wgpu::RenderPipeline`] for `cull_mode` (`Depth24Plus` `LessEqual` + write).
    pub fn pipeline_for(&self, cull_mode: TerrainCullMode) -> &wgpu::RenderPipeline {
        &self.pipelines[cull_mode as usize]
    }
    /// `@group(0)` uniform bind group.
    pub fn uniform_bind_group(&self) -> &wgpu::BindGroup {
        &self.uniform_bg
    }
    /// Writes `uniforms` into `@group(0)` on `queue`.
    pub fn update_uniforms(&self, queue: &wgpu::Queue, u: &TerrainUniforms) {
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(u));
    }
    /// Allocates an independent `@group(0)` uniform buffer and bind group for per-batch `stage1_mode` / UV scroll.
    #[rustfmt::skip]
    pub fn create_draw_binding(&self, dev: &wgpu::Device, q: &wgpu::Queue, u: &TerrainUniforms) -> (wgpu::Buffer, wgpu::BindGroup) {
        let b = upload_buf(dev, q, wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(u));
        (b.clone(), dev.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.u_bgl, entries: &[wgpu::BindGroupEntry { binding: 0, resource: b.as_entire_binding() }] }))
    }

    /// Allocates and uploads `(vertex_buffer, index_buffer)` for `mesh`.
    #[rustfmt::skip]
    pub fn create_mesh_buffers(&self, dev: &wgpu::Device, q: &wgpu::Queue, mesh: &TerrainFrameMesh) -> (wgpu::Buffer, wgpu::Buffer) {
        (upload_buf(dev, q, wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&mesh.vertices)), upload_buf(dev, q, wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&mesh.indices)))
    }

    /// Builds a `@group(1)` bind group for Stage-0 `Env` and Stage-1 `BackTile` / caustic views.
    #[rustfmt::skip]
    pub fn create_stage_bind_group(&self, dev: &wgpu::Device, s0: &wgpu::TextureView, s1: &wgpu::TextureView) -> wgpu::BindGroup {
        use wgpu::BindingResource as R;
        let b = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let entries = [b(0, R::TextureView(s0)), b(1, R::Sampler(&self.repeat_sampler)), b(2, R::TextureView(s1)), b(3, R::Sampler(&self.repeat_sampler))];
        dev.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.texture_bgl, entries: &entries })
    }
}

#[rustfmt::skip]
fn upload_buf(dev: &wgpu::Device, q: &wgpu::Queue, usage: wgpu::BufferUsages, data: &[u8]) -> wgpu::Buffer {
    super::alloc_vbuf(dev, q, usage, data)
}

/// Errors raised while loading `cdata.bin` or `Env/FieldXXYY.trn` via [`AssetVfs`].
#[derive(Debug, thiserror::Error)]
pub enum TerrainLoadError {
    #[error("terrain VFS I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("terrain codec/checksum error: {0}")]
    Trn(#[from] TrnError),
}

/// Contiguous indexed draw range sharing `(stage1_mode, tex0_env_idx, tex1_env_idx)` and UV scroll.
#[rustfmt::skip]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerrainDrawBatch {
    pub index_start: u32, pub index_count: u32, pub tex0_env_idx: u32,
    pub tex1_env_idx: u32, pub stage1_mode: u32, pub scroll_uv01: [f32; 4],
}

/// Generated visible terrain vertex/index buffers and sorted multi-texture draw batches.
#[rustfmt::skip]
#[derive(Debug, Clone, Default)]
pub struct TerrainFrameMesh {
    pub vertices: Vec<TerrainVertex>, pub indices: Vec<u32>, pub batches: Vec<TerrainDrawBatch>,
}

/// Manages `cdata.bin`, center + 4-neighbor `GroundChunkSoA` chunks, visible `TerrainVertex` mesh
/// generation (`scale (2.0, 0.1, 2.0)` + quake Y offset), and `3x3` `512x512` minimap composition.
#[rustfmt::skip]
#[derive(Default)]
pub struct TerrainChunkManager {
    cdata: ChecksumMatrix, has_cdata: bool, quake: ([f32; 2], f32, u32), pub back_tile_mode: u32,
    pub center: Option<GroundChunkSoA>, pub neighbors: [Option<GroundChunkSoA>; 4],
}

type ChunkRes<'a> = Result<&'a GroundChunkSoA, TerrainLoadError>;
type AttachRes = Result<Option<AttachSide>, TerrainLoadError>;
type StageKey = (u32, u32, u32, u8);
type QuadUv = [[f32; 2]; 4];

impl TerrainChunkManager {
    /// Creates an empty [`TerrainChunkManager`] defaulting `back_tile_mode` to [`TERRAIN_STAGE1_MODULATE`] (`TMGround_Render.cpp:76`).
    #[rustfmt::skip]
    pub fn new() -> Self { Self { back_tile_mode: TERRAIN_STAGE1_MODULATE, ..Default::default() } }
    /// Converts world-space `(world_x, world_z)` meters (`128m` per chunk) into `[chunk_x, chunk_y]`.
    pub fn chunk_coords_for_world_pos(world_x: f32, world_z: f32) -> [i32; 2] {
        [(world_x.floor() as i32) >> 7, (world_z.floor() as i32) >> 7]
    }

    /// Loads and parses `cdata.bin` (`8,192` bytes = `64x32` chunk checksum matrix) from `vfs`.
    pub fn load_cdata(&mut self, vfs: &AssetVfs) -> Result<(), TerrainLoadError> {
        self.cdata = ChecksumMatrix::from_cdata_bytes(&vfs.read("cdata.bin")?)?;
        self.has_cdata = true;
        Ok(())
    }

    #[rustfmt::skip]
    fn read_trn(&self, vfs: &AssetVfs, cx: i32, cy: i32, verify: bool) -> Result<GroundChunkSoA, TerrainLoadError> {
        let mut ch = GroundChunkSoA::default();
        ch.load_trn_bytes(&vfs.read(&format!("Env/Field{cx:02}{cy:02}.trn"))?, (verify && self.has_cdata).then_some(&self.cdata), false)?;
        Ok(ch)
    }

    /// Loads `Env/Field{cx:02}{cy:02}.trn` as the active center chunk, clearing stale neighbors.
    pub fn load_center_chunk(&mut self, vfs: &AssetVfs, cx: i32, cy: i32, verify: bool) -> ChunkRes<'_> {
        let chunk = self.read_trn(vfs, cx, cy, verify)?;
        self.neighbors = [None, None, None, None];
        Ok(self.center.insert(chunk))
    }

    /// Resolves `(wx, wz)` to `[chunk_x, chunk_y]` and loads its `.trn` as the center chunk.
    pub fn load_chunk_for_world_pos(&mut self, vfs: &AssetVfs, wx: f32, wz: f32, verify: bool) -> ChunkRes<'_> {
        let [cx, cy] = Self::chunk_coords_for_world_pos(wx, wz);
        self.load_center_chunk(vfs, cx, cy, verify)
    }

    /// Returns `true` when the loaded center chunk permits attaching the neighbor at offset `(dx, dy)`
    /// (`TMScene_Ground.cpp:40-71`: `attach_enable` `[left, right, up, down]` must equal `1`).
    #[must_use]
    pub fn is_neighbor_attach_enabled(&self, dx: i32, dy: i32) -> bool {
        let Some(c) = &self.center else {
            return false;
        };
        let slot = match (dx, dy) {
            (-1, 0) => 0,
            (1, 0) => 1,
            (0, -1) => 2,
            (0, 1) => 3,
            _ => return false,
        };
        c.attach_enable[slot] == 1
    }

    /// Loads an adjacent `Env/FieldXXYY.trn` chunk and stitches its seam against the center chunk.
    pub fn attach_neighbor_chunk(&mut self, vfs: &AssetVfs, cx: i32, cy: i32, verify: bool) -> AttachRes {
        let mut nb = self.read_trn(vfs, cx, cy, verify)?;
        let side = self.center.as_mut().and_then(|c| c.attach_neighbor(&mut nb));
        if let Some(s) = side {
            self.neighbors[s as usize] = Some(nb);
        }
        Ok(side)
    }

    /// Queries interpolated world height (`m`) across the center and attached neighbor chunks.
    #[rustfmt::skip]
    pub fn sample_height(&self, wx: f32, wz: f32) -> f32 {
        core::iter::once(&self.center).chain(&self.neighbors).flatten().map(|c| c.get_height([wx, wz])).find(|&h| h > -9999.0).unwrap_or(-10000.0)
    }

    /// Queries walkable surface height (`m`) combining `.trn` height and `ObjectMaskBank`-stamped
    /// bridge/stair `mask_data` elevations (`TMHuman_FrameMove.cpp:481-489`, `D3-02`).
    #[must_use]
    pub fn sample_surface_height(&self, wx: f32, wz: f32) -> f32 {
        let trn_h = self.sample_height(wx, wz);
        for ch in core::iter::once(&self.center).chain(&self.neighbors).flatten() {
            let lx = wx as i32 - ch.offset[0] as i32;
            let ly = wz as i32 - ch.offset[1] as i32;
            if (0..128).contains(&lx) && (0..128).contains(&ly) {
                let raw = ch.mask_data[ly as usize][lx as usize];
                if raw != 127 {
                    let mh = f32::from(raw) * 0.1;
                    if mh > trn_h + 0.05 {
                        return mh;
                    }
                }
                break;
            }
        }
        trn_h
    }

    /// Triggers a 2000ms ground earthquake wave (`compute_ground_quake_offset_y`).
    pub fn trigger_earthquake(&mut self, eff_set: [f32; 2], eff_height: f32, start_ms: u32) {
        self.quake = (eff_set, eff_height, start_ms);
    }

    /// Generates `TerrainVertex` (`scale (2.0, 0.1, 2.0)` + quake Y) and grouped index buffers.
    #[rustfmt::skip]
    pub fn build_visible_mesh(&self, cam: &Camera3D, scene_type: i32, now_ms: u32) -> TerrainFrameMesh {
        let mut grouped: BTreeMap<StageKey, Vec<[TerrainVertex; 4]>> = BTreeMap::new();
        if cam.vertical_angle <= 0.65 {
            for ch in core::iter::once(&self.center).chain(&self.neighbors).flatten() {
                self.collect_quads(ch, cam, scene_type, now_ms, &mut grouped);
            }
        }
        let (sc, mut out) = (TerrainUniforms::dungeon_uv_scroll_phase(now_ms), TerrainFrameMesh::default());
        for (&(stage1_mode, tex0_env_idx, tex1_env_idx, sk), quads) in &grouped {
            let index_start = out.indices.len() as u32;
            for q in quads {
                let b = out.vertices.len() as u32;
                out.vertices.extend_from_slice(q);
                out.indices.extend_from_slice(&[b, b + 1, b + 2, b + 2, b + 1, b + 3]);
            }
            let scroll_uv01 = [[0.0; 4], [sc, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, sc]][usize::from(sk.min(2))];
            let index_count = (out.indices.len() as u32) - index_start;
            out.batches.push(TerrainDrawBatch { index_start, index_count, tex0_env_idx, tex1_env_idx, stage1_mode, scroll_uv01 });
        }
        out
    }

    /// Composes the `3x3` (`128x128` -> `512x512`) dynamic minimap RGBA buffer (`UI/m%02d%02d.wyt`) into `cache`.
    #[rustfmt::skip]
    pub fn compose_minimap_3x3(&self, vfs: &AssetVfs, cache: &mut GpuTextureCache, gpu: GpuUploadCtx<'_>) -> usize {
        let Some(center) = &self.center else { return 0 };
        let (idx, td, tdi) = (center.offset_index, MINIMAP_TILE_DIM, MINIMAP_TILE_DIM as i32);
        let fb = decode_minimap_tile(vfs, "UI/m0000.wyt").unwrap_or_else(|| vec![0xFF00_0000_u32; td * td]);
        (0..9_usize).map(|slot| {
            let ([mx, my], [dx, dy]) = compute_minimap_atlas_slot(idx, slot % 3, slot / 3);
            let t = (mx >= 0 && my >= 0).then(|| decode_minimap_tile(vfs, &format!("UI/m{mx:02}{my:02}.wyt"))).flatten();
            cache.blit_minimap_subrect(t.as_deref().unwrap_or(&fb), (td, td), (dx, dy), (0, 0), (tdi, tdi), gpu)
        }).sum()
    }

    /// Computes the UI minimap sub-rectangle for `focus_xz` (`TMGround::FrameMove`).
    pub fn minimap_uv_rect(&self, focus_xz: [f32; 2], scale: f32) -> Option<MinimapUvRect> {
        let off = self.center.as_ref()?.offset;
        Some(compute_minimap_uv_window(focus_xz, off, [MINIMAP_DIM as i32; 2], scale))
    }

    #[rustfmt::skip]
    fn collect_quads(&self, ch: &GroundChunkSoA, cam: &Camera3D, scene_type: i32, now_ms: u32, grouped: &mut BTreeMap<StageKey, Vec<[TerrainVertex; 4]>>) {
        // `D7-02`: pass `ch.dungeon` unmodified (`0` = open field!) so directional yaw culling activates
        // in Armia/Azran/Erion/Noatun instead of clipping the ground under/in front of the player!
        let (eye, (q_set, q_h, q_start), dungeon) = (cam.eye_pos(), self.quake, ch.dungeon);
        let vis = compute_tile_vis_window(&TileVisWindowInput { cam_pos_xz: [eye[0], eye[2]], offset_xy: ch.offset, vertical_angle: cam.vertical_angle, horizon_angle: cam.horizon_angle, sight_length: cam.sight_length, dungeon, scene_type });
        let (kefra, open) = ((26..=30).contains(&ch.offset_index[0]) && (8..=12).contains(&ch.offset_index[1]), matches!(ch.dungeon, 0 | 3 | 4));
        // `D7-01`: iterate through `vis.max_x`/`vis.max_y` (up to `64`, covering tile `63` -> `126..128m`)
        // so adjacent 128m chunks meet seamlessly with zero 2m seam gap!
        for ny in vis.min_y..vis.max_y {
            for nx in vis.min_x..vis.max_x {
                let Some(([tx, ty], cs)) = compute_tile_lod_ticks(nx, ny, vis.cam_tile_x, vis.cam_tile_y) else { continue };
                let (nx1, ny1) = ((nx + tx).min(64), (ny + ty).min(64));
                let ((key, uv1_q, uv2_q), pts) = (classify_tile_stage(ch, cs[0], open, kefra, self.back_tile_mode), [[nx, ny], [nx, ny1], [nx1, ny], [nx1, ny1]]);
                let quad = [0_usize, 1, 2, 3].map(|k| {
                    let (ci, lx, lz) = (cs[k], pts[k][0] as f32, pts[k][1] as f32);
                    let wy = ch.heights.0[ci] + compute_ground_quake_offset_y(lx, lz, q_set, q_h, q_start, now_ms) * 0.1;
                    TerrainVertex { pos: [lx * 2.0 + ch.offset[0], wy, lz * 2.0 + ch.offset[1]], normal: [ch.normal_x.0[ci], ch.normal_y.0[ci], ch.normal_z.0[ci]], uv1: uv1_q[k], uv2: uv2_q[k], color_rgba: TerrainVertex::pack_trn_color(ch.raw_colors[ci]), _pad: 0 }
                });
                grouped.entry(key).or_default().push(quad);
            }
        }
    }
}

#[rustfmt::skip]
fn classify_tile_stage(ch: &GroundChunkSoA, c: usize, open: bool, kf: bool, bm: u32) -> (StageKey, QuadUv, QuadUv) {
    const WATER_UV: QuadUv = [[0.0, 0.0], [0.0, 1.0], [1.0, 0.0], [1.0, 1.0]];
    let [by_tile, by_back] = ch.tile_uv_coords[c];
    let (uv1_q, buv) = (*get_tile_coord(by_tile), if by_back < 32 { usize::from(by_back) } else { 0 });
    let (base, back) = (i32::from(ch.tile_indices[c]) + TILE_TEXTURE_BASE, (i32::from(ch.back_tile_indices[c]) + BACK_TILE_TEXTURE_BASE).max(0) as u32);
    let (t_dis, t_add, t_m2x) = (TERRAIN_STAGE1_DISABLED, TERRAIN_STAGE1_ADD, TERRAIN_STAGE1_MODULATE2X);
    let (m, t0, t1, sk, uv2_q) = if open { (bm, base.max(0) as u32, back, 0_u8, BACK_TILE_COORD_LIST[buv]) }
        else if !kf && matches!(base, 170 | 171) { (t_dis, base as u32, 0, 1, [[0.0; 2]; 4]) }
        else if !kf && matches!(base, 38 | 39) { (t_m2x, (base + 92) as u32, 344, 2, WATER_UV) }
        else if !kf && (62..=65).contains(&base) { (t_add, (base % 2 + 130) as u32, (base + 286) as u32, 0, uv1_q) }
        else { (t_dis, base.max(0) as u32, 0, 0, [[0.0; 2]; 4]) };
    ((m, t0, t1, sk), uv1_q, uv2_q)
}

fn decode_minimap_tile(vfs: &AssetVfs, rel_path: &str) -> Option<Vec<u32>> {
    let img = decode_wyt_to_rgba8(&vfs.read(rel_path).ok()?, 0).ok()?;
    let to_u32 = |b: &[u8]| b.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
    (img.width >= MINIMAP_TILE_DIM as u32 && img.height >= MINIMAP_TILE_DIM as u32).then(|| to_u32(&img.rgba8))
}
