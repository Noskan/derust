//! `VfxBillboardPipeline` (`AlphaDefault` + `AdditiveBright` 19 `TMEffect*` families, Catmull-Rom
//! sword ribbons, `TMArrow`, and 24 visual skills) and `EguiWgpuPass` (`[F5]` `QolEguiHub`) GPU
//! batch preparation and render-pass recording helpers for [`super::field_3d_gpu::WorldRenderer3D`].

#![forbid(unsafe_code)]

use core::ops::Range;
use tmclient_assets::tex_policy::TextureCategory;

use super::field_3d::FieldScene3D;
use super::field_3d_gpu::FrameRenderStats3D;
use super::field_3d_gpu_pool::WorldGpuFramePool;
use super::field_3d_prep::{PreparedMsaDraw, UploadEnv};
use crate::{
    gpu::{GpuContext, GpuTextureCache, Pipeline2D},
    hud::EguiWgpuPass,
    vfs::AssetVfs,
    vfx_render::{
        VFX_FLAG_ALPHA_DISCARD, VFX_FLAG_FOG, VfxBillboardPipeline, VfxBlendMode, VfxUniforms,
        ensure_effect_tex_resident,
    },
    world_render::{
        MsaBlendVariant, MsaVertexGpu, RAIN_EFFECT_TEXTURE_INDEX, SNOW_EFFECT_TEXTURE_INDEX, StaticMsaPipeline,
        WeatherBatches3D, ensure_tex,
    },
};

pub(crate) fn prep_weather_draws(
    wb: &WeatherBatches3D,
    msa_pipe: &StaticMsaPipeline,
    (ctx, p2d, tc, vfs, now_ms): UploadEnv<'_>,
    fx_bg: &wgpu::BindGroup,
    out: &mut Vec<PreparedMsaDraw>,
    (pool, stats): (&mut WorldGpuFramePool, &mut FrameRenderStats3D),
) -> usize {
    let (dev, q) = (ctx.device(), ctx.queue());
    let (r_i, s_i) = (
        Some(RAIN_EFFECT_TEXTURE_INDEX as usize),
        Some(SNOW_EFFECT_TEXTURE_INDEX as usize),
    );
    let mut w_verts = 0_usize;
    for (layer_idx, (verts, eff_idx, variant)) in [
        (&wb.sea_vertices, None, MsaBlendVariant::AlphaBlend),
        (&wb.star_vertices, Some(56), MsaBlendVariant::AdditiveBright),
        (&wb.rain_vertices, r_i, MsaBlendVariant::AlphaBlend),
        (&wb.snow_vertices, s_i, MsaBlendVariant::AlphaBlend),
    ]
    .into_iter()
    .enumerate()
    {
        if verts.is_empty() {
            continue;
        }
        w_verts += verts.len();
        let mv: Vec<MsaVertexGpu> = verts.iter().copied().map(|v| v.to_msa_vertex_gpu()).collect();
        let vb = pool.weather_vbs[layer_idx].write_bytes(dev, q, bytemuck::cast_slice(&mv), stats);
        let h = ensure_tex((ctx, p2d, tc, vfs, now_ms), TextureCategory::Effect, eff_idx);
        let tex_bg = h.and_then(|th| pool.msa_tex_bg(dev, msa_pipe, tc, th, None, false, stats));
        out.push(PreparedMsaDraw {
            variant,
            draw_bg: fx_bg.clone(),
            tex_bg,
            vb,
            ib: None,
            vtx_count: mv.len() as u32,
        });
    }
    w_verts
}

pub(crate) struct PreparedVfxPass {
    pub vb: wgpu::Buffer,
    pub alpha_u_bg: wgpu::BindGroup,
    pub add_u_bg: wgpu::BindGroup,
    pub draws: Vec<(VfxBlendMode, Option<wgpu::BindGroup>, Range<u32>)>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_vfx_pass(
    vfx_pipe: &VfxBillboardPipeline,
    (ctx, pipe_2d, tc, vfs, now_ms): (&GpuContext, &Pipeline2D, &mut GpuTextureCache, &AssetVfs, u32),
    field: &FieldScene3D,
    (fog_rgb, fog_s, fog_e, fog_on): ([f32; 3], f32, f32, u32),
    pool: &mut WorldGpuFramePool,
    stats: &mut FrameRenderStats3D,
) -> Option<PreparedVfxPass> {
    let vis = &field.ui.visual_audio.visual;
    if !vis.show_effects || vis.hide_effect {
        return None;
    }
    let frame = &field.last_vfx_frame;
    if frame.vertices.is_empty() || frame.batches.is_empty() {
        return None;
    }
    let (dev, q) = (ctx.device(), ctx.queue());
    let vb = pool
        .vfx_vb
        .write_bytes(dev, q, bytemuck::cast_slice(&frame.vertices), stats);
    let mut u_alpha = VfxUniforms::from_camera(&field.camera, fog_rgb, [fog_s, fog_e], VfxBlendMode::AlphaDefault);
    u_alpha.flags_vec[0] = if fog_on != 0 {
        VFX_FLAG_FOG | VFX_FLAG_ALPHA_DISCARD
    } else {
        VFX_FLAG_ALPHA_DISCARD
    };
    let u_add = u_alpha.with_blend(VfxBlendMode::AdditiveBright);
    let alpha_u_bg = pool.write_vfx_uniform(dev, q, vfx_pipe, &u_alpha, stats);
    let add_u_bg = pool.write_vfx_uniform(dev, q, vfx_pipe, &u_add, stats);

    let mut draws = Vec::with_capacity(frame.batches.len());
    for batch in &frame.batches {
        if batch.vertex_range.is_empty() {
            continue;
        }
        let tex_bg = batch
            .effect_tex_idx
            .and_then(|idx| ensure_effect_tex_resident(tc, Some(vfs), Some((dev, q, pipe_2d)), idx, now_ms))
            .and_then(|h| pool.vfx_tex_bg(dev, vfx_pipe, tc, h, stats));
        stats.vfx_batches += 1;
        stats.vfx_vertices += batch.vertex_range.len();
        draws.push((batch.blend, tex_bg, batch.vertex_range.clone()));
    }
    (!draws.is_empty()).then_some(PreparedVfxPass {
        vb,
        alpha_u_bg,
        add_u_bg,
        draws,
    })
}

pub(crate) fn record_vfx_draws<'a>(
    vfx_pipe: &'a VfxBillboardPipeline,
    prepared: &'a PreparedVfxPass,
    rp: &mut wgpu::RenderPass<'a>,
) {
    rp.set_vertex_buffer(0, prepared.vb.slice(..));
    for (blend, tex_bg, range) in &prepared.draws {
        rp.set_pipeline(vfx_pipe.pipeline_for(*blend));
        let u_bg = if *blend == VfxBlendMode::AdditiveBright {
            &prepared.add_u_bg
        } else {
            &prepared.alpha_u_bg
        };
        rp.set_bind_group(0, u_bg, &[]);
        rp.set_bind_group(1, tex_bg.as_ref().unwrap_or_else(|| vfx_pipe.white_bind_group()), &[]);
        rp.draw(range.clone(), 0..1);
    }
}

pub(crate) fn encode_qol_egui_overlay(
    egui_pass: &mut EguiWgpuPass,
    ctx: &GpuContext,
    enc: &mut wgpu::CommandEncoder,
    color_view: &wgpu::TextureView,
    field: &mut FieldScene3D,
    stats: &mut FrameRenderStats3D,
) -> Vec<wgpu::CommandBuffer> {
    let (w, h) = ctx.dimensions();
    let mut tex_delta = core::mem::take(&mut field.ui.pending_egui_textures);
    if field.ui.last_egui_primitives.is_empty() && tex_delta.set.is_empty() && tex_delta.free.is_empty() {
        return Vec::new();
    }
    let screen = EguiWgpuPass::screen_descriptor(w, h, field.ui.last_egui_ppp);
    stats.egui_primitives = field.ui.last_egui_primitives.len();
    let cmds = egui_pass.encode_overlay_pass(
        ctx.device(),
        ctx.queue(),
        enc,
        color_view,
        None,
        &field.ui.last_egui_primitives,
        &tex_delta,
        &screen,
    );
    tex_delta.clear();
    cmds
}
