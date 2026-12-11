//! Reusable GPU vertex/index growing buffers, uniform slot pools, and generation-guarded
//! texture bind-group caches eliminating per-frame `create_buffer` / `create_bind_group` churn
//! across Terrain, `.msa`, Skinned `.msh`, Shadows/Weather, and VFX passes (**Slice 4**).

#![forbid(unsafe_code)]

use std::collections::HashMap;

use super::field_3d_gpu::FrameRenderStats3D;
use crate::{
    gpu::{GpuTextureCache, TextureHandle},
    skin_render::{SkinDrawUniform, SkinSceneUniform, SkinnedMshPipeline},
    vfx_render::{VfxBillboardPipeline, VfxUniforms},
    world_render::{MsaDrawUniforms, StaticMsaPipeline, TerrainPipeline, TerrainUniforms},
};

/// Growing, reusable `wgpu::Buffer` that only allocates on initial creation or capacity growth.
pub(crate) struct GrowingGpuBuffer {
    buf: Option<wgpu::Buffer>,
    capacity: u64,
    usage: wgpu::BufferUsages,
    label: &'static str,
}

impl GrowingGpuBuffer {
    #[must_use]
    pub const fn new(usage: wgpu::BufferUsages, label: &'static str) -> Self {
        Self {
            buf: None,
            capacity: 0,
            usage: usage.union(wgpu::BufferUsages::COPY_DST),
            label,
        }
    }

    /// Uploads `bytes` into the resident buffer (growing to next power-of-two only when needed),
    /// returning a lightweight handle clone for render-pass binding.
    pub fn write_bytes(
        &mut self,
        dev: &wgpu::Device,
        q: &wgpu::Queue,
        bytes: &[u8],
        stats: &mut FrameRenderStats3D,
    ) -> wgpu::Buffer {
        let aligned = ((bytes.len().max(4) + 3) & !3) as u64;
        if self.buf.is_none() || aligned > self.capacity {
            let cap = aligned.next_power_of_two().max(256);
            self.buf = Some(dev.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: cap,
                usage: self.usage,
                mapped_at_creation: false,
            }));
            self.capacity = cap;
            stats.gpu_buffers_created += 1;
        }
        let buf = self.buf.as_ref().expect("buffer allocated above");
        if !bytes.is_empty() {
            let full = bytes.len() & !3;
            if full > 0 {
                q.write_buffer(buf, 0, &bytes[..full]);
            }
            if full < bytes.len() {
                let mut tail = [0_u8; 4];
                tail[..bytes.len() - full].copy_from_slice(&bytes[full..]);
                q.write_buffer(buf, full as u64, &tail);
            }
        }
        buf.clone()
    }
}

/// Per-frame cursor-resetting pool of `(wgpu::Buffer, wgpu::BindGroup)` uniform bindings.
#[derive(Default)]
pub(crate) struct UniformSlotPool {
    slots: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
    cursor: usize,
}

impl UniformSlotPool {
    #[inline]
    pub fn begin_frame(&mut self) {
        self.cursor = 0;
    }

    /// Writes `bytes` into the next pooled uniform slot (zero GPU allocations once warmed).
    pub fn write_slot(
        &mut self,
        q: &wgpu::Queue,
        bytes: &[u8],
        stats: &mut FrameRenderStats3D,
        create: impl FnOnce() -> (wgpu::Buffer, wgpu::BindGroup),
    ) -> wgpu::BindGroup {
        let idx = self.cursor;
        self.cursor += 1;
        if let Some((buf, bg)) = self.slots.get(idx) {
            q.write_buffer(buf, 0, bytes);
            bg.clone()
        } else {
            let (buf, bg) = create();
            stats.gpu_buffers_created += 1;
            stats.gpu_bind_groups_created += 1;
            self.slots.push((buf, bg.clone()));
            bg
        }
    }
}

/// Frame-persistent GPU buffer pools and generation-guarded texture bind-group caches
/// owned by [`super::field_3d_gpu::WorldRenderer3D`].
pub(crate) struct WorldGpuFramePool {
    pub terrain_vb: GrowingGpuBuffer,
    pub terrain_ib: GrowingGpuBuffer,
    pub shadow_vb: GrowingGpuBuffer,
    pub shadow_ib: GrowingGpuBuffer,
    pub weather_vbs: [GrowingGpuBuffer; 6],
    pub vfx_vb: GrowingGpuBuffer,
    pub sky_vb: GrowingGpuBuffer,
    terrain_u: UniformSlotPool,
    msa_u: UniformSlotPool,
    skin_u: UniformSlotPool,
    skin_scene_u: UniformSlotPool,
    vfx_u: UniformSlotPool,
    cached_tex_gen: u64,
    terrain_tex_bgs: HashMap<(TextureHandle, TextureHandle), wgpu::BindGroup>,
    msa_tex_bgs: HashMap<(TextureHandle, Option<TextureHandle>, bool), wgpu::BindGroup>,
    skin_tex_bgs: HashMap<(Option<TextureHandle>, Option<TextureHandle>), wgpu::BindGroup>,
    vfx_tex_bgs: HashMap<TextureHandle, wgpu::BindGroup>,
}

impl Default for WorldGpuFramePool {
    fn default() -> Self {
        Self::new()
    }
}

impl WorldGpuFramePool {
    #[must_use]
    pub fn new() -> Self {
        Self {
            terrain_vb: GrowingGpuBuffer::new(wgpu::BufferUsages::VERTEX, "pool_terrain_vb"),
            terrain_ib: GrowingGpuBuffer::new(wgpu::BufferUsages::INDEX, "pool_terrain_ib"),
            shadow_vb: GrowingGpuBuffer::new(wgpu::BufferUsages::VERTEX, "pool_shadow_vb"),
            shadow_ib: GrowingGpuBuffer::new(wgpu::BufferUsages::INDEX, "pool_shadow_ib"),
            weather_vbs: [
                GrowingGpuBuffer::new(wgpu::BufferUsages::VERTEX, "pool_weather_sea_vb"),
                GrowingGpuBuffer::new(wgpu::BufferUsages::VERTEX, "pool_weather_star_vb"),
                GrowingGpuBuffer::new(wgpu::BufferUsages::VERTEX, "pool_weather_rain_vb"),
                GrowingGpuBuffer::new(wgpu::BufferUsages::VERTEX, "pool_weather_snow_vb"),
                GrowingGpuBuffer::new(wgpu::BufferUsages::VERTEX, "pool_weather_moon_vb"),
                GrowingGpuBuffer::new(wgpu::BufferUsages::VERTEX, "pool_bone_auras_vb"),
            ],
            vfx_vb: GrowingGpuBuffer::new(wgpu::BufferUsages::VERTEX, "pool_vfx_vb"),
            sky_vb: GrowingGpuBuffer::new(wgpu::BufferUsages::VERTEX, "pool_sky_vb"),
            terrain_u: UniformSlotPool::default(),
            msa_u: UniformSlotPool::default(),
            skin_u: UniformSlotPool::default(),
            skin_scene_u: UniformSlotPool::default(),
            vfx_u: UniformSlotPool::default(),
            cached_tex_gen: u64::MAX,
            terrain_tex_bgs: HashMap::new(),
            msa_tex_bgs: HashMap::new(),
            skin_tex_bgs: HashMap::new(),
            vfx_tex_bgs: HashMap::new(),
        }
    }

    /// Resets uniform pool cursors for the new frame and invalidates cached texture bind groups
    /// only when [`GpuTextureCache::view_generation`] changed (LRU eviction / table reload).
    pub fn begin_frame(&mut self, tex_gen: u64) {
        self.terrain_u.begin_frame();
        self.msa_u.begin_frame();
        self.skin_u.begin_frame();
        self.skin_scene_u.begin_frame();
        self.vfx_u.begin_frame();
        if self.cached_tex_gen != tex_gen {
            self.cached_tex_gen = tex_gen;
            self.terrain_tex_bgs.clear();
            self.msa_tex_bgs.clear();
            self.skin_tex_bgs.clear();
            self.vfx_tex_bgs.clear();
        }
    }

    pub fn write_terrain_uniform(
        &mut self,
        dev: &wgpu::Device,
        q: &wgpu::Queue,
        pipe: &TerrainPipeline,
        u: &TerrainUniforms,
        stats: &mut FrameRenderStats3D,
    ) -> wgpu::BindGroup {
        self.terrain_u
            .write_slot(q, bytemuck::bytes_of(u), stats, || pipe.create_draw_binding(dev, q, u))
    }

    pub fn write_msa_uniform(
        &mut self,
        dev: &wgpu::Device,
        q: &wgpu::Queue,
        pipe: &StaticMsaPipeline,
        u: &MsaDrawUniforms,
        stats: &mut FrameRenderStats3D,
    ) -> wgpu::BindGroup {
        self.msa_u
            .write_slot(q, bytemuck::bytes_of(u), stats, || pipe.create_draw_binding(dev, q, u))
    }

    pub fn write_skin_uniform(
        &mut self,
        dev: &wgpu::Device,
        q: &wgpu::Queue,
        pipe: &SkinnedMshPipeline,
        u: &SkinDrawUniform,
        stats: &mut FrameRenderStats3D,
    ) -> wgpu::BindGroup {
        self.skin_u
            .write_slot(q, bytemuck::bytes_of(u), stats, || pipe.create_draw_binding(dev, u))
    }

    pub fn write_skin_scene_uniform(
        &mut self,
        dev: &wgpu::Device,
        q: &wgpu::Queue,
        pipe: &SkinnedMshPipeline,
        u: &SkinSceneUniform,
        stats: &mut FrameRenderStats3D,
    ) -> wgpu::BindGroup {
        self.skin_scene_u
            .write_slot(q, bytemuck::bytes_of(u), stats, || pipe.create_scene_binding(dev, u))
    }

    pub fn write_vfx_uniform(
        &mut self,
        dev: &wgpu::Device,
        q: &wgpu::Queue,
        pipe: &VfxBillboardPipeline,
        u: &VfxUniforms,
        stats: &mut FrameRenderStats3D,
    ) -> wgpu::BindGroup {
        self.vfx_u
            .write_slot(q, bytemuck::bytes_of(u), stats, || pipe.create_draw_binding(dev, q, u))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn terrain_tex_bg(
        &mut self,
        dev: &wgpu::Device,
        pipe: &TerrainPipeline,
        tc: &GpuTextureCache,
        h0: TextureHandle,
        h1: TextureHandle,
        stats: &mut FrameRenderStats3D,
    ) -> Option<wgpu::BindGroup> {
        let h1_eff = if tc.get(h1).and_then(|e| e.view()).is_some() {
            h1
        } else {
            h0
        };
        let key = (h0, h1_eff);
        if let Some(bg) = self.terrain_tex_bgs.get(&key) {
            return Some(bg.clone());
        }
        let v0 = tc.get(h0)?.view()?;
        let v1 = tc.get(h1_eff).and_then(|e| e.view()).unwrap_or(v0);
        let bg = pipe.create_stage_bind_group(dev, v0, v1);
        stats.gpu_bind_groups_created += 1;
        self.terrain_tex_bgs.insert(key, bg.clone());
        Some(bg)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn msa_tex_bg(
        &mut self,
        dev: &wgpu::Device,
        pipe: &StaticMsaPipeline,
        tc: &GpuTextureCache,
        h0: TextureHandle,
        h1: Option<TextureHandle>,
        clamped: bool,
        stats: &mut FrameRenderStats3D,
    ) -> Option<wgpu::BindGroup> {
        let h1_clean = h1.filter(|h| !h.is_none() && tc.get(*h).and_then(|e| e.view()).is_some());
        let key = (h0, h1_clean, clamped);
        if let Some(bg) = self.msa_tex_bgs.get(&key) {
            return Some(bg.clone());
        }
        let v0 = tc.get(h0)?.view()?;
        let v1 = h1_clean.and_then(|h| tc.get(h)?.view());
        let bg = if clamped {
            pipe.create_clamped_texture_bind_group(dev, v0, v1)
        } else {
            pipe.create_texture_bind_group(dev, v0, v1)
        };
        stats.gpu_bind_groups_created += 1;
        self.msa_tex_bgs.insert(key, bg.clone());
        Some(bg)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn skin_tex_bg(
        &mut self,
        dev: &wgpu::Device,
        pipe: &SkinnedMshPipeline,
        tc: &GpuTextureCache,
        h0: Option<TextureHandle>,
        h1: Option<TextureHandle>,
        stats: &mut FrameRenderStats3D,
    ) -> Option<wgpu::BindGroup> {
        let k0 = h0.filter(|h| !h.is_none() && tc.get(*h).and_then(|e| e.view()).is_some());
        let k1 = h1.filter(|h| !h.is_none() && tc.get(*h).and_then(|e| e.view()).is_some());
        if k0.is_none() && k1.is_none() {
            return None;
        }
        let key = (k0, k1);
        if let Some(bg) = self.skin_tex_bgs.get(&key) {
            return Some(bg.clone());
        }
        let v0 = k0.and_then(|h| tc.get(h)?.view());
        let v1 = k1.and_then(|h| tc.get(h)?.view());
        let bg = pipe.create_texture_bind_group(dev, v0, v1);
        stats.gpu_bind_groups_created += 1;
        self.skin_tex_bgs.insert(key, bg.clone());
        Some(bg)
    }

    pub fn vfx_tex_bg(
        &mut self,
        dev: &wgpu::Device,
        pipe: &VfxBillboardPipeline,
        tc: &GpuTextureCache,
        h: TextureHandle,
        stats: &mut FrameRenderStats3D,
    ) -> Option<wgpu::BindGroup> {
        if let Some(bg) = self.vfx_tex_bgs.get(&h) {
            return Some(bg.clone());
        }
        let view = tc.get(h)?.view()?;
        let bg = pipe.create_tex_bind_group(dev, view);
        stats.gpu_bind_groups_created += 1;
        self.vfx_tex_bgs.insert(h, bg.clone());
        Some(bg)
    }
}
