//! `.msa` world structure, ground drop, weapon, `TMShade` terrain shadow, and `SkyAndWeather3D`
//! GPU batch builders and render-pass recorders for [`super::field_3d_gpu::WorldRenderer3D`].

#![forbid(unsafe_code)]

use tmclient_assets::{msa_parser::MsaAttributeRange, tex_policy::TextureCategory};

use super::field_3d::FieldScene3D;
use super::field_3d_gpu::FrameRenderStats3D;
use super::field_3d_gpu_pool::WorldGpuFramePool;
use super::field_3d_vfx_gpu::prep_weather_draws;
use crate::{
    camera::mat4_identity,
    gpu::{GpuContext, GpuTextureCache, Pipeline2D, argb_to_rgba_f32},
    skin_render::{
        AssembledActorParts, AssembledWeaponMsa, EvaluatedSkeletonPose, evaluate_weapon_sheen, mat16_to_4x4,
    },
    vfs::AssetVfs,
    world_render::{
        MSA_FLAG_FOG, MsaBlendVariant, MsaCombinerMode, MsaDrawUniforms, MsaInstanceDraw, MsaMeshCache, MsaVertexGpu,
        StaticMsaPipeline, build_msa_model_matrix, compute_msa_uv_scroll_uniform, ensure_tex, pack_msa_draw_flags,
    },
};

pub(crate) type UploadEnv<'a> = (
    &'a GpuContext,
    &'a Pipeline2D,
    &'a mut GpuTextureCache,
    &'a AssetVfs,
    u32,
);

pub(crate) struct PreparedMsaDraw {
    pub variant: MsaBlendVariant,
    pub draw_bg: wgpu::BindGroup,
    pub tex_bg: Option<wgpu::BindGroup>,
    pub vb: wgpu::Buffer,
    pub ib: Option<(wgpu::Buffer, u32, u32)>,
    pub vtx_count: u32,
    /// Squared distance from camera eye for back-to-front transparent `.msa` sorting (`D7-04`).
    pub dist_sq: f32,
}

#[inline]
fn dist_sq_to_eye(eye: [f32; 3], pos: [f32; 3]) -> f32 {
    let (dx, dy, dz) = (pos[0] - eye[0], pos[1] - eye[1], pos[2] - eye[2]);
    dx * dx + dy * dy + dz * dz
}

/// Splits `draws` into `(opaque_draws, back_to_front_transparent_draws)` (`D7-04`).
pub(crate) fn partition_and_sort_msa_draws(
    draws: Vec<PreparedMsaDraw>,
) -> (Vec<PreparedMsaDraw>, Vec<PreparedMsaDraw>) {
    let mut opaque = Vec::with_capacity(draws.len());
    let mut transparent = Vec::new();
    for d in draws {
        if d.variant == MsaBlendVariant::OpaqueAlphaTest {
            opaque.push(d);
        } else {
            transparent.push(d);
        }
    }
    transparent.sort_by(|a, b| b.dist_sq.total_cmp(&a.dist_sq));
    (opaque, transparent)
}

fn attr_ranges(
    attrs: &[MsaAttributeRange],
    tex_idxs: &[Option<usize>],
    idx_len: u32,
) -> Vec<(u32, u32, Option<usize>)> {
    if attrs.is_empty() {
        return vec![(0, idx_len, tex_idxs.first().copied().flatten())];
    }
    attrs
        .iter()
        .enumerate()
        .map(|(ai, a)| {
            (
                a.face_start.saturating_mul(3),
                a.face_count.saturating_mul(3),
                tex_idxs.get(ai).copied().flatten(),
            )
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prep_msa_instance_draws(
    msa_cache: &mut MsaMeshCache,
    instances: &[MsaInstanceDraw],
    msa_pipe: &StaticMsaPipeline,
    (ctx, p2d, tc, vfs, now_ms): UploadEnv<'_>,
    base_u: &MsaDrawUniforms,
    out: &mut Vec<PreparedMsaDraw>,
    (pool, stats): (&mut WorldGpuFramePool, &mut FrameRenderStats3D),
) {
    let (dev, q) = (ctx.device(), ctx.queue());
    let fog_on = (base_u.flags & MSA_FLAG_FOG) != 0;
    let eye = [
        base_u.camera_pos_fog_start[0],
        base_u.camera_pos_fog_start[1],
        base_u.camera_pos_fog_start[2],
    ];
    for inst in instances {
        let Ok(m) = msa_cache.ensure_loaded(inst.mesh_id, vfs, tc, Some((dev, q))) else {
            continue;
        };
        let Some((vb, ib)) = m.gpu_buffers.clone() else {
            continue;
        };
        let (uv_sc, uv_t) = compute_msa_uv_scroll_uniform(inst.c_multi, m.dst_fvf, now_ms);
        let mut u = *base_u;
        u.model = build_msa_model_matrix(inst.world_pos, inst.yaw_pitch_roll, inst.scale_hv);
        (u.tint_rgba, u.ambient_rgb_alpha_ref[3]) = (inst.tint_rgba, inst.alpha_ref);
        (u.uv_scroll, u.combiner_mode) = (uv_sc, inst.combiner_mode as u32);
        // `D7-13`: honor `base_u.flags` fog bit instead of forcing fog on in dungeons!
        u.flags = pack_msa_draw_flags(m.dst_fvf != 322, fog_on, uv_t);
        let draw_bg = pool.write_msa_uniform(dev, q, msa_pipe, &u, stats);
        let cat = if m.is_effect_namespace {
            TextureCategory::Effect
        } else {
            TextureCategory::Model
        };
        // `D7-13`: bind optional Stage-1 texture for multi-textured world `.msa` meshes (`c_multi > 0`).
        let s1_h = if inst.c_multi > 0 && inst.combiner_mode != MsaCombinerMode::SingleTex {
            let ti1 = m.texture_indices.get(1).copied().flatten();
            ensure_tex((ctx, p2d, tc, vfs, now_ms), cat, ti1)
        } else {
            None
        };
        let dist_sq = dist_sq_to_eye(eye, inst.world_pos);
        for (ai, attr) in m.attributes.iter().enumerate() {
            let ti = m
                .texture_indices
                .get(ai)
                .copied()
                .flatten()
                .map(|i| (i as i32 + inst.texture_offset).max(0) as usize);
            let h = ensure_tex((ctx, p2d, tc, vfs, now_ms), cat, ti);
            let tex_bg = h.and_then(|th| pool.msa_tex_bg(dev, msa_pipe, tc, th, s1_h, false, stats));
            let ib_r = Some((
                ib.clone(),
                attr.face_start.saturating_mul(3),
                attr.face_count.saturating_mul(3),
            ));
            out.push(PreparedMsaDraw {
                variant: inst.blend_variant,
                draw_bg: draw_bg.clone(),
                tex_bg,
                vb: vb.clone(),
                ib: ib_r,
                vtx_count: 0,
                dist_sq,
            });
        }
    }
}

pub(crate) fn prep_world_and_drop_msas(
    field: &mut FieldScene3D,
    msa_pipe: &StaticMsaPipeline,
    (ctx, p2d, tc, vfs, now_ms): UploadEnv<'_>,
    base_u: &MsaDrawUniforms,
    out: &mut Vec<PreparedMsaDraw>,
    (pool, stats): (&mut WorldGpuFramePool, &mut FrameRenderStats3D),
) {
    prep_msa_instance_draws(
        &mut field.msa_cache,
        &field.last_world_step.draws,
        msa_pipe,
        (ctx, p2d, tc, vfs, now_ms),
        base_u,
        out,
        (pool, stats),
    );
    let (dev, q) = (ctx.device(), ctx.queue());
    let eye = [
        base_u.camera_pos_fog_start[0],
        base_u.camera_pos_fog_start[1],
        base_u.camera_pos_fog_start[2],
    ];
    for d in &field.env_entities.ground_drops {
        let Ok(m) = field.msa_cache.ensure_loaded(d.obj_type, vfs, tc, Some((dev, q))) else {
            continue;
        };
        let Some((vb, ib)) = m.gpu_buffers.clone() else {
            continue;
        };
        let cat = if m.is_effect_namespace {
            TextureCategory::Effect
        } else {
            TextureCategory::Model
        };
        let ranges = attr_ranges(&m.attributes, &m.texture_indices, m.indices_u16.len() as u32);
        // `D3-15`: resolve sheen AFTER `ensure_loaded` so 1st-frame drop sheen has its model texture alpha tag!
        let (_, mode, s0_sc, sh_h) = field.msa_cache.resolve_sheen(
            tc,
            d.obj_type,
            d.classify.multi_texture,
            d.classify.legend_type,
            false,
            false,
        );
        let mut u = *base_u;
        u.model = build_msa_model_matrix(d.world_pos, [d.spin_yaw_rad, d.render.axis_angle_rad, 0.0], [1.0; 2]);
        (u.light_dir_scale0[3], u.combiner_mode, u.ambient_rgb_alpha_ref[3]) = (s0_sc, mode as u32, 0.2);
        // `D3-11`: emissive highlight glow when cursor hovers this ground drop!
        if field.hovered_drop_id == Some(d.item_id) {
            u.tint_rgba = [1.45, 1.45, 1.25, 1.0];
            u.ambient_rgb_alpha_ref[0] = (u.ambient_rgb_alpha_ref[0] + 0.35).min(1.0);
            u.ambient_rgb_alpha_ref[1] = (u.ambient_rgb_alpha_ref[1] + 0.35).min(1.0);
            u.ambient_rgb_alpha_ref[2] = (u.ambient_rgb_alpha_ref[2] + 0.25).min(1.0);
        }
        let draw_bg = pool.write_msa_uniform(dev, q, msa_pipe, &u, stats);
        if let Some((c, i)) = sh_h.category_and_index() {
            let _ = ensure_tex((ctx, p2d, tc, vfs, now_ms), c, Some(i));
        }
        let dist_sq = dist_sq_to_eye(eye, d.world_pos);
        for (start, count, ti) in ranges {
            let h0 = ensure_tex((ctx, p2d, tc, vfs, now_ms), cat, ti);
            let tex_bg = h0.and_then(|th| pool.msa_tex_bg(dev, msa_pipe, tc, th, Some(sh_h), false, stats));
            out.push(PreparedMsaDraw {
                variant: MsaBlendVariant::OpaqueAlphaTest,
                draw_bg: draw_bg.clone(),
                tex_bg,
                vb: vb.clone(),
                ib: Some((ib.clone(), start, count)),
                vtx_count: 0,
                dist_sq,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prep_weapons(
    msa_cache: &mut MsaMeshCache,
    msa_pipe: &StaticMsaPipeline,
    (ctx, p2d, tc, vfs, now_ms): UploadEnv<'_>,
    parts: &AssembledActorParts,
    pose: &EvaluatedSkeletonPose,
    base_u: &mut MsaDrawUniforms,
    out: &mut Vec<PreparedMsaDraw>,
    (pool, stats): (&mut WorldGpuFramePool, &mut FrameRenderStats3D),
) {
    let (dev, q) = (ctx.device(), ctx.queue());
    let items: [(Option<&AssembledWeaponMsa>, &[f32; 16]); 2] = [
        (parts.right_weapon.as_ref(), &pose.right_hand_matrix),
        (parts.left_weapon.as_ref(), &pose.left_hand_matrix),
    ];
    for (wpn_opt, h_mat) in items {
        let Some(wpn) = wpn_opt else { continue };
        let Ok(m) = msa_cache.ensure_loaded(wpn.mesh_index.max(0) as u32, vfs, tc, Some((dev, q))) else {
            continue;
        };
        let Some((vb, ib)) = m.gpu_buffers.clone() else {
            continue;
        };
        let (is_eff, dst_fvf) = (m.is_effect_namespace, m.dst_fvf);
        let cat = if is_eff {
            TextureCategory::Effect
        } else {
            TextureCategory::Model
        };
        let t0_tag = m
            .texture_indices
            .first()
            .copied()
            .flatten()
            .and_then(|i| tc.table(cat).alpha_at(i))
            .unwrap_or(b'A');
        let ranges = attr_ranges(&m.attributes, &m.texture_indices, m.indices_u16.len() as u32);
        // `D7-15` (`CMesh.cpp:97-264`): Arch/Celestial weapons (`2889..=2923`) get `260`/`440` + `MODULATE4X` + `10s` UV scroll.
        let w_sh = evaluate_weapon_sheen(wpn.mesh_index, wpn.sanc, wpn.legend, t0_tag, wpn.is_shield, false);
        let (mode, s0) = MsaCombinerMode::from_legend_decision(&w_sh);
        let is_arch_wpn = (2889..=2901).contains(&wpn.mesh_index)
            || (2906..=2909).contains(&wpn.mesh_index)
            || (2912..=2923).contains(&wpn.mesh_index);
        let (uv_sc, uv_t) = if is_arch_wpn {
            let p = ((now_ms % 10_000) as f32) / 10_000.0;
            ([p, p], 0)
        } else {
            compute_msa_uv_scroll_uniform(u8::from(w_sh.enabled), dst_fvf, now_ms)
        };
        let fog_on = (base_u.flags & MSA_FLAG_FOG) != 0;
        let eye = [
            base_u.camera_pos_fog_start[0],
            base_u.camera_pos_fog_start[1],
            base_u.camera_pos_fog_start[2],
        ];
        let mut u = *base_u;
        (u.model, u.light_dir_scale0[3], u.combiner_mode) = (mat16_to_4x4(h_mat), s0, mode as u32);
        (u.uv_scroll, u.flags) = (uv_sc, pack_msa_draw_flags(dst_fvf != 322, fog_on, uv_t));
        u.ambient_rgb_alpha_ref[3] = if is_eff || w_sh.disable_alpha_test || matches!(t0_tag, b'C' | b'N') {
            0.0
        } else {
            0.5
        };
        let draw_bg = pool.write_msa_uniform(dev, q, msa_pipe, &u, stats);
        let s1_i = (w_sh.enabled && w_sh.effect_texture_index >= 0).then_some(w_sh.effect_texture_index as usize);
        let h1 = ensure_tex((ctx, p2d, tc, vfs, now_ms), TextureCategory::Effect, s1_i);
        let variant = if is_eff {
            MsaBlendVariant::AdditiveBright
        } else {
            MsaBlendVariant::OpaqueAlphaTest
        };
        let dist_sq = dist_sq_to_eye(eye, [h_mat[12], h_mat[13], h_mat[14]]);
        for (start, count, ti) in ranges {
            let h0 = ensure_tex((ctx, p2d, tc, vfs, now_ms), cat, ti);
            let tex_bg = h0.and_then(|th| pool.msa_tex_bg(dev, msa_pipe, tc, th, h1, false, stats));
            out.push(PreparedMsaDraw {
                variant,
                draw_bg: draw_bg.clone(),
                tex_bg,
                vb: vb.clone(),
                ib: Some((ib.clone(), start, count)),
                vtx_count: 0,
                dist_sq,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prep_shadows_and_weather(
    field: &FieldScene3D,
    msa_pipe: &StaticMsaPipeline,
    (ctx, p2d, tc, vfs, now_ms): UploadEnv<'_>,
    base_u: &MsaDrawUniforms,
    shadow_out: &mut Vec<PreparedMsaDraw>,
    weather_out: &mut Vec<PreparedMsaDraw>,
    (pool, stats): (&mut WorldGpuFramePool, &mut FrameRenderStats3D),
) -> (usize, usize) {
    let (dev, q) = (ctx.device(), ctx.queue());
    let fog_on = (base_u.flags & MSA_FLAG_FOG) != 0;
    let mut u = *base_u;
    (u.model, u.ambient_rgb_alpha_ref[3], u.flags) = (mat4_identity(), 0.0, pack_msa_draw_flags(false, fog_on, 0));
    let fx_bg = pool.write_msa_uniform(dev, q, msa_pipe, &u, stats);
    let mut sh_draws = 0_usize;
    if !field.env_entities.shade_vertices.is_empty() && !field.env_entities.shade_indices.is_empty() {
        let sh_v: Vec<MsaVertexGpu> = field
            .env_entities
            .shade_vertices
            .iter()
            .map(|s| MsaVertexGpu {
                pos: s.pos,
                normal: [0.0, 1.0, 0.0],
                uv1: s.uv,
                uv2: s.uv,
                color_rgba: argb_to_rgba_f32(s.color_argb),
            })
            .collect();
        let vb = pool.shadow_vb.write_bytes(dev, q, bytemuck::cast_slice(&sh_v), stats);
        let ib = pool
            .shadow_ib
            .write_bytes(dev, q, bytemuck::cast_slice(&field.env_entities.shade_indices), stats);
        for quad in &field.env_entities.shadow_quads {
            let ti = (quad.texture_index >= 0).then_some(quad.texture_index as usize);
            let h = ensure_tex((ctx, p2d, tc, vfs, now_ms), TextureCategory::Effect, ti);
            let tex_bg = h.and_then(|th| pool.msa_tex_bg(dev, msa_pipe, tc, th, None, true, stats));
            if ti.is_some() && tex_bg.is_none() {
                continue;
            }
            let variant = if quad.additive_bright {
                MsaBlendVariant::AdditiveBright
            } else {
                MsaBlendVariant::AlphaBlend
            };
            let ib_r = Some((ib.clone(), quad.first_index as u32, quad.index_count as u32));
            shadow_out.push(PreparedMsaDraw {
                variant,
                draw_bg: fx_bg.clone(),
                tex_bg,
                vb: vb.clone(),
                ib: ib_r,
                vtx_count: 0,
                dist_sq: 0.0,
            });
            sh_draws += 1;
        }
    }
    let vm = field.camera.view_matrix();
    let cam_axes = ([vm[0][0], vm[1][0], vm[2][0]], [vm[0][1], vm[1][1], vm[2][1]]);
    let mut w_verts = field.last_weather.as_ref().map_or(0, |wb| {
        prep_weather_draws(
            wb,
            cam_axes,
            msa_pipe,
            (ctx, p2d, tc, vfs, now_ms),
            &fx_bg,
            weather_out,
            (pool, stats),
        )
    });
    // `D3-10` / `D3-13`: emit ambient butterflies, falling leaves, and torch/lamp glow billboards!
    let mut amb_verts: Vec<MsaVertexGpu> = Vec::new();
    let (cr, cu) = cam_axes;
    let mut push_bb = |pos: [f32; 3], half: f32, col: [f32; 4]| {
        let c0 = [
            pos[0] - cr[0] * half - cu[0] * half,
            pos[1] - cr[1] * half - cu[1] * half,
            pos[2] - cr[2] * half - cu[2] * half,
        ];
        let c1 = [
            pos[0] + cr[0] * half - cu[0] * half,
            pos[1] + cr[1] * half - cu[1] * half,
            pos[2] + cr[2] * half - cu[2] * half,
        ];
        let c2 = [
            pos[0] + cr[0] * half + cu[0] * half,
            pos[1] + cr[1] * half + cu[1] * half,
            pos[2] + cr[2] * half + cu[2] * half,
        ];
        let c3 = [
            pos[0] - cr[0] * half + cu[0] * half,
            pos[1] - cr[1] * half + cu[1] * half,
            pos[2] - cr[2] * half + cu[2] * half,
        ];
        let mk = |p: [f32; 3], uv: [f32; 2]| MsaVertexGpu {
            pos: p,
            normal: [0.0, 1.0, 0.0],
            uv1: uv,
            uv2: uv,
            color_rgba: col,
        };
        amb_verts.extend_from_slice(&[
            mk(c0, [0.0, 1.0]),
            mk(c1, [1.0, 1.0]),
            mk(c2, [1.0, 0.0]),
            mk(c0, [0.0, 1.0]),
            mk(c2, [1.0, 0.0]),
            mk(c3, [0.0, 0.0]),
        ]);
    };
    let flicker = 0.85 + 0.15 * ((now_ms as f32) * 0.012).sin();
    for &tpos in &field.env_entities.torch_glows {
        push_bb(tpos, 0.55 * flicker, [1.0, 0.72, 0.30, 0.55 * flicker]);
    }
    for bf in &field.env_entities.fauna_soa.fly_outputs {
        push_bb([bf.pos_x, bf.height, bf.pos_y], 0.18, [0.98, 0.94, 0.55, 0.85]);
    }
    for lf in &field.env_entities.leaves {
        if lf.alpha > 0.05 {
            push_bb(lf.pos_xyz, 0.16, [0.78, 0.52, 0.24, lf.alpha * 0.8]);
        }
    }
    if !amb_verts.is_empty() {
        let vb = pool.vfx_vb.write_bytes(dev, q, bytemuck::cast_slice(&amb_verts), stats);
        let h_glow = ensure_tex((ctx, p2d, tc, vfs, now_ms), TextureCategory::Effect, Some(56));
        let tex_bg = h_glow.and_then(|th| pool.msa_tex_bg(dev, msa_pipe, tc, th, None, false, stats));
        let v_cnt = amb_verts.len() as u32;
        weather_out.push(PreparedMsaDraw {
            variant: MsaBlendVariant::AdditiveBright,
            draw_bg: fx_bg,
            tex_bg,
            vb,
            ib: None,
            vtx_count: v_cnt,
            dist_sq: 0.0,
        });
        w_verts += amb_verts.len();
    }
    (sh_draws, w_verts)
}

pub(crate) fn record_msa_draws<'a>(
    pipe: &'a StaticMsaPipeline,
    draws: &'a [PreparedMsaDraw],
    rp: &mut wgpu::RenderPass<'a>,
) {
    for d in draws {
        rp.set_pipeline(pipe.pipeline_for(d.variant));
        rp.set_bind_group(0, &d.draw_bg, &[]);
        rp.set_bind_group(1, d.tex_bg.as_ref().unwrap_or_else(|| pipe.white_bind_group()), &[]);
        rp.set_vertex_buffer(0, d.vb.slice(..));
        if let Some((ib, start, count)) = &d.ib {
            if *count > 0 {
                rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint16);
                rp.draw_indexed(*start..*start + *count, 0, 0..1);
            }
        } else if d.vtx_count > 0 {
            rp.draw(0..d.vtx_count, 0..1);
        }
    }
}
