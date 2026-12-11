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
use super::field_3d_skin_prep::BoneAuraQuad;
use crate::{
    gpu::{BlendMode2D, GpuContext, GpuTextureCache, Pipeline2D, argb_to_rgba_f32},
    hud::EguiWgpuPass,
    ui_render::{DrawBatcher2D, TexturedQuad2D},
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

fn push_cam_facing_msa_quad(
    out: &mut Vec<MsaVertexGpu>,
    center: [f32; 3],
    (right, up): ([f32; 3], [f32; 3]),
    size_xy: [f32; 2],
    color_argb: u32,
) {
    let col = argb_to_rgba_f32(color_argb);
    let (hx, hy) = (size_xy[0] * 0.5, size_xy[1] * 0.5);
    let p = |sx: f32, sy: f32| {
        [
            center[0] + right[0] * sx + up[0] * sy,
            center[1] + right[1] * sx + up[1] * sy,
            center[2] + right[2] * sx + up[2] * sy,
        ]
    };
    let mk = |pos, uv| MsaVertexGpu {
        pos,
        normal: [0.0, 1.0, 0.0],
        uv1: uv,
        uv2: uv,
        color_rgba: col,
    };
    let (v0, v1, v2, v3) = (
        mk(p(-hx, -hy), [0.0, 1.0]),
        mk(p(hx, -hy), [1.0, 1.0]),
        mk(p(hx, hy), [1.0, 0.0]),
        mk(p(-hx, hy), [0.0, 0.0]),
    );
    out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prep_weather_draws(
    wb: &WeatherBatches3D,
    cam_axes: ([f32; 3], [f32; 3]),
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
            dist_sq: 0.0,
        });
    }
    // `D7-03`: Night Moon celestial billboard (`wb.moon_billboard`).
    if let Some((moon_pos, moon_col)) = wb.moon_billboard {
        let mut mv = Vec::with_capacity(6);
        push_cam_facing_msa_quad(&mut mv, moon_pos, cam_axes, [6.5, 6.5], moon_col);
        w_verts += mv.len();
        let vb = pool.weather_vbs[4].write_bytes(dev, q, bytemuck::cast_slice(&mv), stats);
        let h = ensure_tex((ctx, p2d, tc, vfs, now_ms), TextureCategory::Effect, Some(56));
        let tex_bg = h.and_then(|th| pool.msa_tex_bg(dev, msa_pipe, tc, th, None, false, stats));
        out.push(PreparedMsaDraw {
            variant: MsaBlendVariant::AdditiveBright,
            draw_bg: fx_bg.clone(),
            tex_bg,
            vb,
            ib: None,
            vtx_count: mv.len() as u32,
            dist_sq: f32::MAX,
        });
    }
    w_verts
}

/// Builds camera-facing 3D billboard draws for all evaluated [`BoneAuraQuad`]s (`D7-07`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn prep_bone_aura_draws(
    auras: &[BoneAuraQuad],
    cam_axes: ([f32; 3], [f32; 3]),
    msa_pipe: &StaticMsaPipeline,
    (ctx, p2d, tc, vfs, now_ms): UploadEnv<'_>,
    fx_bg: &wgpu::BindGroup,
    out: &mut Vec<PreparedMsaDraw>,
    (pool, stats): (&mut WorldGpuFramePool, &mut FrameRenderStats3D),
) {
    if auras.is_empty() {
        return;
    }
    let (dev, q) = (ctx.device(), ctx.queue());
    let mut sorted: Vec<BoneAuraQuad> = auras.to_vec();
    sorted.sort_by_key(|a| (a.additive_bright, a.effect_tex_idx));
    let mut all_verts: Vec<MsaVertexGpu> = Vec::with_capacity(sorted.len() * 6);
    let mut spans: Vec<(bool, Option<usize>, u32, u32)> = Vec::new();
    for a in &sorted {
        let v_start = all_verts.len() as u32;
        push_cam_facing_msa_quad(&mut all_verts, a.world_pos, cam_axes, a.size_xy, a.color_argb);
        let v_count = all_verts.len() as u32 - v_start;
        if let Some(last) = spans
            .last_mut()
            .filter(|s| s.0 == a.additive_bright && s.1 == a.effect_tex_idx)
        {
            last.3 += v_count;
        } else {
            spans.push((a.additive_bright, a.effect_tex_idx, v_start, v_count));
        }
    }
    let vb = pool.weather_vbs[5].write_bytes(dev, q, bytemuck::cast_slice(&all_verts), stats);
    for (add, tex_i, start, count) in spans {
        let h = ensure_tex((ctx, p2d, tc, vfs, now_ms), TextureCategory::Effect, tex_i);
        let tex_bg = h.and_then(|th| pool.msa_tex_bg(dev, msa_pipe, tc, th, None, false, stats));
        let variant = if add {
            MsaBlendVariant::AdditiveBright
        } else {
            MsaBlendVariant::AlphaBlend
        };
        if start == 0 {
            out.push(PreparedMsaDraw {
                variant,
                draw_bg: fx_bg.clone(),
                tex_bg,
                vb: vb.clone(),
                ib: None,
                vtx_count: count,
                dist_sq: 0.0,
            });
        } else {
            // Multiple aura texture batches share `all_verts`; draw via a dedicated sub-slice VB or single call.
            let slice_v = &all_verts[start as usize..(start + count) as usize];
            let sub_vb =
                crate::world_render::alloc_vbuf(dev, q, wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(slice_v));
            out.push(PreparedMsaDraw {
                variant,
                draw_bg: fx_bg.clone(),
                tex_bg,
                vb: sub_vb,
                ib: None,
                vtx_count: count,
                dist_sq: 0.0,
            });
        }
    }
}

/// Emits 2D additive `TMSun` lens-flare sprites (`D7-03`) and textured `EffectBillBoard4` 2D screen quads (`D7-09`).
pub(crate) fn push_sun_flare_quads(
    wb: Option<&WeatherBatches3D>,
    dungeon_zone: i32,
    screen_quads_2d: &[([f32; 4], u32, Option<usize>)],
    (ctx, p2d, tc, vfs, now_ms): UploadEnv<'_>,
    batcher: &mut DrawBatcher2D,
) {
    batcher.set_layer(0);
    if let Some(wb) = wb
        && dungeon_zone == 0
    {
        for flare in &wb.sun_flares {
            let eff_idx = Some(flare.spec.tex_index.max(0) as usize);
            let Some(tex) = ensure_tex((ctx, p2d, tc, vfs, now_ms), TextureCategory::Effect, eff_idx) else {
                continue;
            };
            let he = flare.half_extent.max(1.0);
            batcher.push_textured_quad(&TexturedQuad2D {
                texture: tex,
                dst_rect: [flare.center[0] - he, flare.center[1] - he, he * 2.0, he * 2.0],
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                argb_color: (flare.spec.diffuse & 0x00FF_FFFF) | 0x8800_0000,
                rotation_rad: 0.0,
                blend_mode: BlendMode2D::Additive,
            });
        }
    }
    for &([l, r, t, b], col, eff_tex) in screen_quads_2d {
        let (w, h) = ((r - l).max(1.0), (b - t).max(1.0));
        if let Some(tex) =
            eff_tex.and_then(|i| ensure_tex((ctx, p2d, tc, vfs, now_ms), TextureCategory::Effect, Some(i)))
        {
            batcher.push_textured_quad(&TexturedQuad2D {
                texture: tex,
                dst_rect: [l, t, w, h],
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                argb_color: col,
                rotation_rad: 0.0,
                blend_mode: BlendMode2D::Additive,
            });
        } else {
            batcher.push_solid_rect(l, t, w, h, col, BlendMode2D::Additive);
        }
    }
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
