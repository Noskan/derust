//! Skeletal `.msh` pose evaluation and `SkinnedMshPipeline` main/highlight draw builders
//! for [`super::field_3d_gpu::WorldRenderer3D`].

#![forbid(unsafe_code)]

use tmclient_assets::{legend_stage::evaluate_legend_multitex_stage, tex_policy::TextureCategory};
use tmclient_entities::anisound_table::AniSoundTable;

use super::field_3d_gpu::FrameRenderStats3D;
use super::field_3d_gpu_pool::WorldGpuFramePool;
use super::field_3d_prep::{PreparedMsaDraw, UploadEnv, prep_weapons};
use crate::{
    camera::Camera3D,
    entities_render::{FieldActor, SlotPreview3DDescriptor},
    gpu::{TextureHandle, argb_to_rgba_f32},
    skin_render::{
        ActorVisualRequest, AnimEvalRequest, AssembledActorParts, AssembledSkinPart, EvaluatedSkeletonPose,
        HumanPartSlot, HumanVisualAssembler, IDENTITY_MAT4_4X4, SkeletonAnimCache, SkinDrawUniform, SkinMeshGpuCache,
        SkinSceneUniform, SkinnedMshPipeline,
    },
    try_upload_vfs_categorized_tex,
    world_render::{
        MsaDrawUniforms, MsaMeshCache, StaticMsaPipeline, build_skin_root_matrix, ensure_skeleton_slot,
        pack_msa_draw_flags, resolve_clip_index, resolve_weapon_anim_index,
    },
};

pub(crate) struct PreparedSkinDraw {
    pub stem: String,
    pub draw_bg: wgpu::BindGroup,
    pub tex_bg: Option<wgpu::BindGroup>,
    pub highlight_bg: Option<wgpu::BindGroup>,
}

pub(crate) type PreviewSlotBatch = ([f32; 4], wgpu::BindGroup, Vec<PreparedSkinDraw>, Vec<PreparedMsaDraw>);

#[allow(clippy::too_many_arguments)]
pub(crate) fn prep_preview_slot(
    (skin_meshes, skin_pipe, skels): (&mut SkinMeshGpuCache, &SkinnedMshPipeline, &mut SkeletonAnimCache),
    (msa_cache, msa_pipe, asm): (&mut MsaMeshCache, &StaticMsaPipeline, &HumanVisualAssembler),
    (ctx, p2d, tc, vfs, now_ms): UploadEnv<'_>,
    ani: &AniSoundTable,
    slot: &SlotPreview3DDescriptor,
    stage_cam: Option<(&Camera3D, &MsaDrawUniforms, &SkinSceneUniform)>,
    (pool, stats): (&mut WorldGpuFramePool, &mut FrameRenderStats3D),
) -> Option<PreviewSlotBatch> {
    let ((w, h), b_idx) = (ctx.dimensions(), slot.bone_ani_index.max(0) as usize);
    ensure_skeleton_slot(skels, vfs, b_idx);
    if slot.resolved_equip.mantua > 0 {
        ensure_skeleton_slot(skels, vfs, 85);
    }
    let parts = asm.assemble(&ActorVisualRequest {
        bone_ani_index: b_idx,
        class_id: 1 << slot.class_index,
        actor_scale: slot.char_scale,
        equip: slot.resolved_equip,
        ..Default::default()
    });
    let eq = &slot.resolved_equip;
    let mounted = eq.mount.mounted > 0;
    let has_sh = slot.weapon_types[0] == 0 && eq.look.right_mesh > 0;
    let w_idx = resolve_weapon_anim_index(
        b_idx,
        1 << slot.class_index,
        mounted,
        slot.weapon_types,
        (has_sh, eq.look.face_mesh),
    );
    let use_stage = slot.use_world_stage && stage_cam.is_some();
    let (pos, yaw) = if use_stage {
        (slot.world_pos, slot.world_yaw_rad)
    } else {
        ([0.0; 3], slot.turntable_yaw_rad)
    };
    let root = build_skin_root_matrix(pos, yaw, [slot.char_scale; 3], b_idx, slot.skin_ani_slot);
    let pose = skels.evaluate_pose(&AnimEvalRequest {
        bone_ani_index: b_idx,
        clip_index: resolve_clip_index(skels, ani, b_idx, slot.skin_ani_slot, w_idx, (eq.head_index, mounted)),
        server_time_ms: now_ms,
        start_offset_ms: slot.motion_start_ms,
        fps: slot.skin_fps.max(1),
        root_transform: root,
        left_weapon_mesh: eq.look.left_mesh,
        ..Default::default()
    })?;
    #[rustfmt::skip]
    let (scene_u, mut w_u, rect) = if let Some((_, base_msa, base_skin)) = stage_cam.filter(|_| slot.use_world_stage) {
        (*base_skin, *base_msa, [0.0, 0.0, w as f32, h as f32])
    } else {
        let su = SkinSceneUniform { view: IDENTITY_MAT4_4X4, proj: slot.view_proj, light_dir: [-0.4, 0.6, -0.7, ((now_ms % 4000) as f32) / 4000.0], fog_params: [100.0, 300.0, 0.0, 0.5], ..Default::default() };
        let mu = MsaDrawUniforms { view_proj: slot.view_proj, flags: pack_msa_draw_flags(true, false, 0), ..Default::default() };
        let vp = slot.viewport;
        (su, mu, [vp.x.clamp(0.0, (w - 1) as f32), vp.y.clamp(0.0, (h - 1) as f32), vp.width.max(1.0).min(w as f32), vp.height.max(1.0).min(h as f32)])
    };
    let s_bg = pool.write_skin_scene_uniform(ctx.device(), ctx.queue(), skin_pipe, &scene_u, stats);
    let (mut p_skins, mut p_msas) = (Vec::new(), Vec::new());
    prep_pose_parts(
        (skin_meshes, skin_pipe, skels),
        (ctx, p2d, tc, vfs, now_ms),
        &parts,
        &pose,
        slot.hovered.then_some(0x8899_DDFF),
        &mut p_skins,
        (pool, stats),
    );
    prep_weapons(
        msa_cache,
        msa_pipe,
        (ctx, p2d, tc, vfs, now_ms),
        &parts,
        &pose,
        &mut w_u,
        &mut p_msas,
        (pool, stats),
    );
    Some((rect, s_bg, p_skins, p_msas))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prep_field_actor(
    (skin_meshes, skin_pipe, msa_pipe): (&mut SkinMeshGpuCache, &SkinnedMshPipeline, &StaticMsaPipeline),
    (assembler, skel_cache, ani_sound, msa_cache): (
        &HumanVisualAssembler,
        &SkeletonAnimCache,
        &AniSoundTable,
        &mut MsaMeshCache,
    ),
    (ctx, p2d, tc, vfs, now_ms): UploadEnv<'_>,
    actor: &FieldActor,
    hover_argb: Option<u32>,
    w_u: &mut MsaDrawUniforms,
    (skin_out, wpn_out): (&mut Vec<PreparedSkinDraw>, &mut Vec<PreparedMsaDraw>),
    (pool, stats): (&mut WorldGpuFramePool, &mut FrameRenderStats3D),
) {
    let b_idx = actor.skin_mesh_type.max(0) as usize;
    let parts = assembler.assemble(&ActorVisualRequest {
        bone_ani_index: b_idx,
        class_id: actor.class_id,
        actor_scale: actor.scale,
        equip: actor.resolved_equip,
        ..Default::default()
    });
    let mut actor_root = build_skin_root_matrix(
        actor.world_pos,
        actor.yaw_rad,
        parts.actor_scale,
        b_idx,
        actor.anim_timing.0[0],
    );
    if let Some(mnt) = &parts.mount {
        let m_root = build_skin_root_matrix(
            actor.world_pos,
            actor.yaw_rad,
            [mnt.scale; 3],
            mnt.skin_mesh_type,
            actor.anim_timing.0[1],
        );
        let m_clip = resolve_clip_index(
            skel_cache,
            ani_sound,
            mnt.skin_mesh_type,
            actor.anim_timing.0[1],
            0,
            (0, false),
        );
        let m_req = AnimEvalRequest {
            bone_ani_index: mnt.skin_mesh_type,
            clip_index: m_clip,
            server_time_ms: now_ms,
            start_offset_ms: actor.timers_ms[3],
            fps: actor.anim_timing.1[1].max(20),
            root_transform: m_root,
            look_mesh0: actor.resolved_equip.mount.look.mesh0,
            ..Default::default()
        };
        if let Some(m_pose) = skel_cache.evaluate_pose(&m_req) {
            for mp in &mnt.parts {
                push_one_skin_part(
                    skin_meshes,
                    skin_pipe,
                    (ctx, p2d, tc, vfs, now_ms),
                    mp,
                    &m_pose,
                    hover_argb,
                    skin_out,
                    (pool, stats),
                );
            }
            actor_root = mnt.compose_rider_root_matrix(&m_pose.out_matrix);
        }
    }
    let eq = &actor.resolved_equip;
    let mounted = eq.mount.mounted > 0;
    let has_sh = actor.weapon_types[0] == 0 && eq.look.right_mesh > 0;
    let w_idx = resolve_weapon_anim_index(
        b_idx,
        actor.class_id,
        mounted,
        actor.weapon_types,
        (has_sh, eq.look.face_mesh),
    );
    let clip = resolve_clip_index(
        skel_cache,
        ani_sound,
        b_idx,
        actor.anim_timing.0[0],
        w_idx,
        (eq.head_index, mounted),
    );
    let req = AnimEvalRequest {
        bone_ani_index: b_idx,
        clip_index: clip,
        server_time_ms: now_ms,
        start_offset_ms: actor.timers_ms[3],
        fps: actor.anim_timing.1[0].max(1),
        root_transform: actor_root,
        left_weapon_mesh: actor.resolved_equip.look.left_mesh,
        ..Default::default()
    };
    if let Some(pose) = skel_cache.evaluate_pose(&req) {
        prep_pose_parts(
            (skin_meshes, skin_pipe, skel_cache),
            (ctx, p2d, tc, vfs, now_ms),
            &parts,
            &pose,
            hover_argb,
            skin_out,
            (pool, stats),
        );
        prep_weapons(
            msa_cache,
            msa_pipe,
            (ctx, p2d, tc, vfs, now_ms),
            &parts,
            &pose,
            w_u,
            wpn_out,
            (pool, stats),
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prep_pose_parts(
    (skin_meshes, skin_pipe, skels): (&mut SkinMeshGpuCache, &SkinnedMshPipeline, &SkeletonAnimCache),
    (ctx, p2d, tc, vfs, now_ms): UploadEnv<'_>,
    parts: &AssembledActorParts,
    pose: &EvaluatedSkeletonPose,
    hover_argb: Option<u32>,
    out: &mut Vec<PreparedSkinDraw>,
    (pool, stats): (&mut WorldGpuFramePool, &mut FrameRenderStats3D),
) {
    let cape_pose = parts.compose_mantua_root_matrix(&pose.out_matrix).and_then(|c_root| {
        skels.evaluate_pose(&AnimEvalRequest {
            bone_ani_index: 85,
            server_time_ms: now_ms,
            fps: 20,
            root_transform: c_root,
            ..Default::default()
        })
    });
    for part in &parts.body_parts {
        let use_pose = if part.slot == HumanPartSlot::Mantle {
            cape_pose.as_ref().unwrap_or(pose)
        } else {
            pose
        };
        push_one_skin_part(
            skin_meshes,
            skin_pipe,
            (ctx, p2d, tc, vfs, now_ms),
            part,
            use_pose,
            hover_argb,
            out,
            (pool, stats),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn push_one_skin_part(
    skin_meshes: &mut SkinMeshGpuCache,
    skin_pipe: &SkinnedMshPipeline,
    (ctx, p2d, tc, vfs, now_ms): UploadEnv<'_>,
    part: &AssembledSkinPart,
    pose: &EvaluatedSkeletonPose,
    hover_argb: Option<u32>,
    out: &mut Vec<PreparedSkinDraw>,
    (pool, stats): (&mut WorldGpuFramePool, &mut FrameRenderStats3D),
) {
    let (dev, q, gpu2) = (ctx.device(), ctx.queue(), Some((ctx.device(), ctx.queue(), p2d)));
    let Ok(entry) = skin_meshes.get_or_load_from_vfs(vfs, Some((dev, q)), &part.msh_path) else {
        return;
    };
    let stem = entry.stem.clone();
    let p_idx = tc.find_index_by_stem(TextureCategory::Model, &part.tex_path);
    let p_handle = if let Some(i) = p_idx {
        try_upload_vfs_categorized_tex(tc, Some(vfs), gpu2, TextureCategory::Model, i, now_ms)
    } else {
        tc.get_or_upload_skin_vfs(gpu2, vfs, &part.tex_path)
    };
    let a_tag = p_idx
        .and_then(|i| tc.table(TextureCategory::Model).alpha_at(i))
        .unwrap_or(b'A');
    let is_mnt = part.bone_ani_index >= 20 && part.bone_ani_index != 85;
    let mut sheen = if part.is_dye {
        part.sheen
    } else {
        evaluate_legend_multitex_stage(i16::from(part.sanc), part.legend, a_tag, is_mnt, false, false)
    };
    sheen.disable_alpha_test |= matches!(a_tag, b'C' | b'N');
    let pal = pose.build_gpu_palette(&entry.palette_bone_names, &entry.inv_bind_matrices);
    let draw_u = SkinDrawUniform::from_palette_and_sheen(pal, part.bone_ani_index as u32, sheen, part.is_dye);
    let draw_bg = pool.write_skin_uniform(dev, q, skin_pipe, &draw_u, stats);
    let highlight_bg = hover_argb.map(|c| {
        let hl_u = draw_u.as_highlight_pass(argb_to_rgba_f32(c), 0.025, [0.0; 3]);
        pool.write_skin_uniform(dev, q, skin_pipe, &hl_u, stats)
    });
    let s_idx = (sheen.enabled && sheen.effect_texture_index >= 0).then_some(sheen.effect_texture_index as usize);
    if let Some(si) = s_idx {
        let _ = try_upload_vfs_categorized_tex(tc, Some(vfs), gpu2, TextureCategory::Effect, si, now_ms);
    }
    let s_handle = s_idx.map(|si| TextureHandle::from_category(TextureCategory::Effect, si as u32));
    let tex_bg = pool.skin_tex_bg(dev, skin_pipe, tc, p_handle, s_handle, stats);
    out.push(PreparedSkinDraw {
        stem,
        draw_bg,
        tex_bg,
        highlight_bg,
    });
}

pub(crate) fn record_skin_draws<'a>(
    pipe: &'a SkinnedMshPipeline,
    cache: &'a SkinMeshGpuCache,
    scene_bg: &'a wgpu::BindGroup,
    draws: &'a [PreparedSkinDraw],
    rp: &mut wgpu::RenderPass<'a>,
) {
    for d in draws {
        let Some(entry) = cache.get(&d.stem) else { continue };
        let Some((vb, ib)) = entry.gpu_buffers() else { continue };
        if entry.index_count == 0 {
            continue;
        }
        rp.set_pipeline(pipe.main_pipeline());
        rp.set_bind_group(0, scene_bg, &[]);
        rp.set_bind_group(1, &d.draw_bg, &[]);
        rp.set_bind_group(2, d.tex_bg.as_ref().unwrap_or_else(|| pipe.white_bind_group()), &[]);
        rp.set_vertex_buffer(0, vb.slice(..));
        rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint16);
        rp.draw_indexed(0..entry.index_count, 0, 0..1);
        if let Some(hl_bg) = &d.highlight_bg {
            rp.set_pipeline(pipe.highlight_pipeline());
            rp.set_bind_group(1, hl_bg, &[]);
            rp.draw_indexed(0..entry.index_count, 0, 0..1);
        }
    }
}
