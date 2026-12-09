//! `.msa` world structure, ground drop, weapon, `TMShade` terrain shadow, and `SkyAndWeather3D`
//! GPU batch builders and render-pass recorders for [`super::field_3d_gpu::WorldRenderer3D`].

#![forbid(unsafe_code)]

use tmclient_assets::tex_policy::TextureCategory;

use super::field_3d::FieldScene3D;
use crate::{
    camera::mat4_identity,
    gpu::{GpuContext, GpuTextureCache, Pipeline2D, argb_to_rgba_f32},
    skin_render::{AssembledActorParts, AssembledWeaponMsa, EvaluatedSkeletonPose, mat16_to_4x4},
    vfs::AssetVfs,
    world_render::{
        MsaBlendVariant, MsaCombinerMode, MsaDrawUniforms, MsaMeshCache, MsaVertexGpu, RAIN_EFFECT_TEXTURE_INDEX,
        SNOW_EFFECT_TEXTURE_INDEX, StaticMsaPipeline, alloc_vbuf, build_msa_model_matrix,
        compute_msa_uv_scroll_uniform, ensure_tex, pack_msa_draw_flags,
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
}

pub(crate) fn prep_world_and_drop_msas(
    field: &mut FieldScene3D,
    msa_pipe: &StaticMsaPipeline,
    (ctx, p2d, tc, vfs, now_ms): UploadEnv<'_>,
    base_u: &MsaDrawUniforms,
    out: &mut Vec<PreparedMsaDraw>,
) {
    let (dev, q) = (ctx.device(), ctx.queue());
    for inst in &field.last_world_step.draws {
        let Ok(m) = field.msa_cache.ensure_loaded(inst.mesh_id, vfs, tc, Some((dev, q))) else {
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
        u.flags = pack_msa_draw_flags(m.dst_fvf != 322, true, uv_t);
        let (_, draw_bg) = msa_pipe.create_draw_binding(dev, q, &u);
        let cat = if m.is_effect_namespace {
            TextureCategory::Effect
        } else {
            TextureCategory::Model
        };
        for (ai, attr) in m.attributes.iter().enumerate() {
            let ti = m
                .texture_indices
                .get(ai)
                .copied()
                .flatten()
                .map(|i| (i as i32 + inst.texture_offset).max(0) as usize);
            let h = ensure_tex((ctx, p2d, tc, vfs, now_ms), cat, ti);
            let tex_bg = h
                .and_then(|th| tc.get(th)?.view())
                .map(|v| msa_pipe.create_texture_bind_group(dev, v, None));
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
            });
        }
    }
    for d in &field.env_entities.ground_drops {
        let (_, mode, s0_sc, sh_h) = field.msa_cache.resolve_sheen(
            tc,
            d.obj_type,
            d.classify.multi_texture,
            d.classify.legend_type,
            false,
            false,
        );
        let Ok(m) = field.msa_cache.ensure_loaded(d.obj_type, vfs, tc, Some((dev, q))) else {
            continue;
        };
        let Some((vb, ib)) = m.gpu_buffers.clone() else {
            continue;
        };
        let (is_eff, attrs, tex_idxs, idx_len) = (
            m.is_effect_namespace,
            m.attributes.clone(),
            m.texture_indices.clone(),
            m.indices_u16.len() as u32,
        );
        let cat = if is_eff {
            TextureCategory::Effect
        } else {
            TextureCategory::Model
        };
        let mut u = *base_u;
        u.model = build_msa_model_matrix(d.world_pos, [d.spin_yaw_rad, d.render.axis_angle_rad, 0.0], [1.0; 2]);
        (u.light_dir_scale0[3], u.combiner_mode, u.ambient_rgb_alpha_ref[3]) = (s0_sc, mode as u32, 0.2);
        let (_, draw_bg) = msa_pipe.create_draw_binding(dev, q, &u);
        if let Some((c, i)) = sh_h.category_and_index() {
            let _ = ensure_tex((ctx, p2d, tc, vfs, now_ms), c, Some(i));
        }
        let ranges: Vec<(u32, u32, Option<usize>)> = if attrs.is_empty() {
            vec![(0, idx_len, tex_idxs.first().copied().flatten())]
        } else {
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
        };
        for (start, count, ti) in ranges {
            let h0 = ensure_tex((ctx, p2d, tc, vfs, now_ms), cat, ti);
            let s1 = (!sh_h.is_none()).then(|| tc.get(sh_h)?.view()).flatten();
            let tex_bg = h0
                .and_then(|th| tc.get(th)?.view())
                .map(|p| msa_pipe.create_texture_bind_group(dev, p, s1));
            out.push(PreparedMsaDraw {
                variant: MsaBlendVariant::OpaqueAlphaTest,
                draw_bg: draw_bg.clone(),
                tex_bg,
                vb: vb.clone(),
                ib: Some((ib.clone(), start, count)),
                vtx_count: 0,
            });
        }
    }
}

pub(crate) fn prep_weapons(
    msa_cache: &mut MsaMeshCache,
    msa_pipe: &StaticMsaPipeline,
    (ctx, p2d, tc, vfs, now_ms): UploadEnv<'_>,
    parts: &AssembledActorParts,
    pose: &EvaluatedSkeletonPose,
    base_u: &mut MsaDrawUniforms,
    out: &mut Vec<PreparedMsaDraw>,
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
        let (is_eff, attrs, tex_idxs, idx_len) = (
            m.is_effect_namespace,
            m.attributes.clone(),
            m.texture_indices.clone(),
            m.indices_u16.len() as u32,
        );
        let cat = if is_eff {
            TextureCategory::Effect
        } else {
            TextureCategory::Model
        };
        let (mode, s0) = MsaCombinerMode::from_legend_decision(&wpn.sheen);
        let mut u = *base_u;
        (u.model, u.light_dir_scale0[3], u.combiner_mode) = (mat16_to_4x4(h_mat), s0, mode as u32);
        let (_, draw_bg) = msa_pipe.create_draw_binding(dev, q, &u);
        let s1_i = (wpn.sheen.enabled && wpn.sheen.effect_texture_index >= 0)
            .then_some(wpn.sheen.effect_texture_index as usize);
        let h1 = ensure_tex((ctx, p2d, tc, vfs, now_ms), TextureCategory::Effect, s1_i);
        let ranges: Vec<(u32, u32, Option<usize>)> = if attrs.is_empty() {
            vec![(0, idx_len, tex_idxs.first().copied().flatten())]
        } else {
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
        };
        for (start, count, ti) in ranges {
            let h0 = ensure_tex((ctx, p2d, tc, vfs, now_ms), cat, ti);
            let v1 = h1.and_then(|th| tc.get(th)?.view());
            let tex_bg = h0
                .and_then(|th| tc.get(th)?.view())
                .map(|p| msa_pipe.create_texture_bind_group(dev, p, v1));
            out.push(PreparedMsaDraw {
                variant: MsaBlendVariant::OpaqueAlphaTest,
                draw_bg: draw_bg.clone(),
                tex_bg,
                vb: vb.clone(),
                ib: Some((ib.clone(), start, count)),
                vtx_count: 0,
            });
        }
    }
}

pub(crate) fn prep_shadows_and_weather(
    field: &FieldScene3D,
    msa_pipe: &StaticMsaPipeline,
    (ctx, p2d, tc, vfs, now_ms): UploadEnv<'_>,
    base_u: &MsaDrawUniforms,
    out: &mut Vec<PreparedMsaDraw>,
) -> (usize, usize) {
    let (dev, q) = (ctx.device(), ctx.queue());
    let mut u = *base_u;
    (u.model, u.ambient_rgb_alpha_ref[3], u.flags) = (mat4_identity(), 0.0, pack_msa_draw_flags(false, true, 0));
    let (_, fx_bg) = msa_pipe.create_draw_binding(dev, q, &u);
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
        let vb = alloc_vbuf(dev, q, wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&sh_v));
        let ib = alloc_vbuf(
            dev,
            q,
            wgpu::BufferUsages::INDEX,
            bytemuck::cast_slice(&field.env_entities.shade_indices),
        );
        for quad in &field.env_entities.shadow_quads {
            let h = ensure_tex(
                (ctx, p2d, tc, vfs, now_ms),
                TextureCategory::Effect,
                (quad.texture_index >= 0).then_some(quad.texture_index as usize),
            );
            let tex_bg = h
                .and_then(|th| tc.get(th)?.view())
                .map(|v| msa_pipe.create_texture_bind_group(dev, v, None));
            let variant = if quad.additive_bright {
                MsaBlendVariant::AdditiveBright
            } else {
                MsaBlendVariant::AlphaBlend
            };
            let ib_r = Some((ib.clone(), quad.first_index as u32, quad.index_count as u32));
            out.push(PreparedMsaDraw {
                variant,
                draw_bg: fx_bg.clone(),
                tex_bg,
                vb: vb.clone(),
                ib: ib_r,
                vtx_count: 0,
            });
            sh_draws += 1;
        }
    }
    let mut w_verts = 0_usize;
    if let Some(wb) = &field.last_weather {
        let (r_i, s_i) = (
            Some(RAIN_EFFECT_TEXTURE_INDEX as usize),
            Some(SNOW_EFFECT_TEXTURE_INDEX as usize),
        );
        for (verts, eff_idx, variant) in [
            (&wb.sea_vertices, None, MsaBlendVariant::AlphaBlend),
            (&wb.star_vertices, None, MsaBlendVariant::AdditiveBright),
            (&wb.rain_vertices, r_i, MsaBlendVariant::AlphaBlend),
            (&wb.snow_vertices, s_i, MsaBlendVariant::AlphaBlend),
        ] {
            if verts.is_empty() {
                continue;
            }
            w_verts += verts.len();
            let mv: Vec<MsaVertexGpu> = verts.iter().copied().map(|v| v.to_msa_vertex_gpu()).collect();
            let vb = alloc_vbuf(dev, q, wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&mv));
            let h = ensure_tex((ctx, p2d, tc, vfs, now_ms), TextureCategory::Effect, eff_idx);
            let tex_bg = h
                .and_then(|th| tc.get(th)?.view())
                .map(|v| msa_pipe.create_texture_bind_group(dev, v, None));
            out.push(PreparedMsaDraw {
                variant,
                draw_bg: fx_bg.clone(),
                tex_bg,
                vb,
                ib: None,
                vtx_count: mv.len() as u32,
            });
        }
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
