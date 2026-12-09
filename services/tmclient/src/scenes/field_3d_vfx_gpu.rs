//! `VfxBillboardPipeline` (`AlphaDefault` + `AdditiveBright` 19 `TMEffect*` families, Catmull-Rom
//! sword ribbons, `TMArrow`, and 24 visual skills) and `EguiWgpuPass` (`[F5]` `QolEguiHub`) GPU
//! batch preparation and render-pass recording helpers for [`super::field_3d_gpu::WorldRenderer3D`].

#![forbid(unsafe_code)]

use core::ops::Range;

use super::field_3d::FieldScene3D;
use super::field_3d_gpu::FrameRenderStats3D;
use crate::{
    gpu::{GpuContext, GpuTextureCache, Pipeline2D},
    hud::EguiWgpuPass,
    vfs::AssetVfs,
    vfx_render::{
        VFX_FLAG_ALPHA_DISCARD, VFX_FLAG_FOG, VfxBillboardPipeline, VfxBlendMode, VfxUniforms,
        ensure_effect_tex_resident,
    },
};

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
    let vb = vfx_pipe.create_vertex_buffer(dev, q, &frame.vertices);
    let mut u_alpha = VfxUniforms::from_camera(&field.camera, fog_rgb, [fog_s, fog_e], VfxBlendMode::AlphaDefault);
    u_alpha.flags_vec[0] = if fog_on != 0 {
        VFX_FLAG_FOG | VFX_FLAG_ALPHA_DISCARD
    } else {
        VFX_FLAG_ALPHA_DISCARD
    };
    let u_add = u_alpha.with_blend(VfxBlendMode::AdditiveBright);
    let (_, alpha_u_bg) = vfx_pipe.create_draw_binding(dev, q, &u_alpha);
    let (_, add_u_bg) = vfx_pipe.create_draw_binding(dev, q, &u_add);

    let mut draws = Vec::with_capacity(frame.batches.len());
    for batch in &frame.batches {
        if batch.vertex_range.is_empty() {
            continue;
        }
        let tex_bg = batch
            .effect_tex_idx
            .and_then(|idx| ensure_effect_tex_resident(tc, Some(vfs), Some((dev, q, pipe_2d)), idx, now_ms))
            .and_then(|h| tc.get(h)?.view())
            .map(|view| vfx_pipe.create_tex_bind_group(dev, view));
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
