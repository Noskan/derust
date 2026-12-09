//! Unified `wgpu 30` 3D + VFX + 2D + `egui` world and character-preview renderer (`WorldRenderer3D`)
//! uniting `TerrainPipeline`, `StaticMsaPipeline`, `SkinnedMshPipeline`, `VfxBillboardPipeline`,
//! `DrawBatcher2D`, and `EguiWgpuPass` (`[F5]` `QolEguiHub`).

#![forbid(unsafe_code)]

use tmclient_assets::tex_policy::TextureCategory;
use tmclient_entities::anisound_table::AniSoundTable;

use super::field_3d::FieldScene3D;
use super::field_3d_prep::{prep_shadows_and_weather, prep_world_and_drop_msas, record_msa_draws};
use super::field_3d_skin_prep::{PreviewSlotBatch, prep_field_actor, prep_preview_slot, record_skin_draws};
use super::field_3d_step::push_minimap_hud_quad;
use super::field_3d_vfx_gpu::{encode_qol_egui_overlay, prepare_vfx_pass, record_vfx_draws};
use crate::world_render::{begin_main_pass, ensure_tex};
pub use crate::world_render::{
    build_skin_root_matrix, ensure_skeleton_slot, resolve_clip_index, resolve_weapon_anim_index,
};
use crate::{
    bridge_2d::BatchRenderCtx,
    camera::mat4_identity,
    entities_render::{FieldActor, SlotPreview3DDescriptor},
    gpu::{GpuContext, GpuTextureCache, Pipeline2D, TextureHandle},
    hud::EguiWgpuPass,
    skin_render::{HumanVisualAssembler, SkeletonAnimCache, SkinMeshGpuCache, SkinSceneUniform, SkinnedMshPipeline},
    ui_render::{Cp1252FontAtlas, DrawBatcher2D},
    vfs::AssetVfs,
    vfx_render::VfxBillboardPipeline,
    world_render::{
        MsaDrawUniforms, MsaMeshCache, StaticMsaPipeline, TerrainCullMode, TerrainPipeline, TerrainUniforms,
        pack_msa_draw_flags,
    },
};

type PreparedTerrainBatch = (core::ops::Range<u32>, wgpu::BindGroup, wgpu::BindGroup);

/// Per-frame GPU draw-call telemetry recorded by [`WorldRenderer3D`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FrameRenderStats3D {
    pub terrain_batches: usize,
    pub terrain_indices: u32,
    pub msa_draws: usize,
    pub skin_part_draws: usize,
    pub skin_highlight_draws: usize,
    pub shadow_draws: usize,
    pub weather_vertices: usize,
    pub vfx_batches: usize,
    pub vfx_vertices: usize,
    pub preview_3d_draws: usize,
    pub ui_2d_commands: usize,
    pub egui_primitives: usize,
}

/// Compiled 3D + VFX + 2D + `egui` `wgpu` renderer owning all 5 WGSL pipelines and `EguiWgpuPass`.
pub struct WorldRenderer3D {
    pub terrain_pipe: TerrainPipeline,
    pub msa_pipe: StaticMsaPipeline,
    pub skin_pipe: SkinnedMshPipeline,
    pub vfx_pipe: VfxBillboardPipeline,
    pub egui_pass: EguiWgpuPass,
    pub skin_meshes: SkinMeshGpuCache,
    pub msa_preview_cache: MsaMeshCache,
    pub preview_skels: SkeletonAnimCache,
    pub preview_assembler: HumanVisualAssembler,
    fallback_font: Cp1252FontAtlas,
    preview_ready: bool,
    pub last_stats: FrameRenderStats3D,
}

impl WorldRenderer3D {
    /// Compiles all 3D/VFX WGSL pipelines (`terrain`, `static_msa`, `skinned_msh`, `vfx_billboard`) and `EguiWgpuPass`.
    pub fn for_context(ctx: &GpuContext) -> Self {
        Self {
            terrain_pipe: TerrainPipeline::for_context(ctx),
            msa_pipe: StaticMsaPipeline::for_context(ctx),
            skin_pipe: SkinnedMshPipeline::for_context(ctx),
            vfx_pipe: VfxBillboardPipeline::for_context(ctx),
            egui_pass: EguiWgpuPass::for_context(ctx),
            skin_meshes: SkinMeshGpuCache::new(),
            msa_preview_cache: MsaMeshCache::default(),
            preview_skels: SkeletonAnimCache::default(),
            preview_assembler: HumanVisualAssembler::new(),
            fallback_font: Cp1252FontAtlas::new_bitmap_fallback(),
            preview_ready: false,
            last_stats: FrameRenderStats3D::default(),
        }
    }

    fn ensure_preview_assets(&mut self, vfs: &AssetVfs) {
        if !self.preview_ready {
            self.preview_ready = true;
            self.preview_assembler = HumanVisualAssembler::from_vfs(vfs);
            self.msa_preview_cache = MsaMeshCache::from_vfs(vfs).unwrap_or_default();
            if let Ok(sk) = SkeletonAnimCache::from_vfs_slots(vfs, &[0, 1, 85]) {
                self.preview_skels = sk;
            }
        }
    }

    /// Renders 2D UI batches plus any occupied `SelectCharScene` 3D character turntables (`Preview3D`).
    #[allow(clippy::too_many_arguments)]
    pub fn render_2d_and_previews(
        &mut self,
        ctx: &GpuContext,
        pipe_2d: &mut Pipeline2D,
        tc: &mut GpuTextureCache,
        batcher: &mut DrawBatcher2D,
        vfs: &AssetVfs,
        ani: &AniSoundTable,
        previews: Option<&[SlotPreview3DDescriptor; 4]>,
        now_ms: u32,
        color_view: &wgpu::TextureView,
    ) -> FrameRenderStats3D {
        let ((w, h), dev, q) = (ctx.dimensions(), ctx.device(), ctx.queue());
        let mut stats = FrameRenderStats3D {
            ui_2d_commands: batcher.finalize_batches().1.len(),
            ..Default::default()
        };
        let mut slot_draws: Vec<PreviewSlotBatch> = Vec::new();
        if let Some(slots) = previews {
            self.ensure_preview_assets(vfs);
            for slot in slots.iter().filter(|s| s.occupied) {
                let sk = (&mut self.skin_meshes, &self.skin_pipe, &mut self.preview_skels);
                let ms = (&mut self.msa_preview_cache, &self.msa_pipe, &self.preview_assembler);
                if let Some(b) = prep_preview_slot(sk, ms, (ctx, pipe_2d, tc, vfs, now_ms), ani, slot) {
                    stats.preview_3d_draws += b.2.len() + b.3.len();
                    slot_draws.push(b);
                }
            }
        }
        let mut enc = dev.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut rp = begin_main_pass(&mut enc, color_view, ctx.depth_view(), [0.0, 0.0, 0.0, 1.0]);
            batcher.render_in_pass(dev, q, pipe_2d, tc, [w as f32, h as f32], &mut rp);
            for (rect, s_bg, skins, msas) in &slot_draws {
                if rect[0] + rect[2] <= w as f32 && rect[1] + rect[3] <= h as f32 {
                    rp.set_viewport(rect[0], rect[1], rect[2], rect[3], 0.0, 1.0);
                }
                record_skin_draws(&self.skin_pipe, &self.skin_meshes, s_bg, skins, &mut rp);
                record_msa_draws(&self.msa_pipe, msas, &mut rp);
            }
            rp.set_viewport(0.0, 0.0, w as f32, h as f32, 0.0, 1.0);
        }
        q.submit(core::iter::once(enc.finish()));
        self.last_stats = stats;
        stats
    }

    /// Executes the full `EnterField` 3D (`Depth24Plus` -> Terrain -> `.msa` -> `.msh` -> Shadows/Weather) + 2D HUD pass.
    #[allow(clippy::too_many_arguments)]
    pub fn render_field_frame(
        &mut self,
        ctx: &GpuContext,
        pipe_2d: &mut Pipeline2D,
        tc: &mut GpuTextureCache,
        batcher: &mut DrawBatcher2D,
        field: &mut FieldScene3D,
        vfs: &AssetVfs,
        now_ms: u32,
        color_view: &wgpu::TextureView,
    ) -> FrameRenderStats3D {
        let ((w, h), dev, q) = (ctx.dimensions(), ctx.device(), ctx.queue());
        if batcher.finalize_batches().1.is_empty() {
            let mut scratch = Vec::new();
            let mut rc = BatchRenderCtx {
                font: &self.fallback_font,
                cache: tc,
                vfs: Some(vfs),
                gpu: Some((dev, q, pipe_2d)),
                now_ms,
            };
            field.emit_and_batch_field_2d([w, h], &mut scratch, batcher, &mut rc);
        }
        push_minimap_hud_quad(w, tc, batcher, field);
        let mut stats = FrameRenderStats3D {
            ui_2d_commands: batcher.finalize_batches().1.len(),
            ..Default::default()
        };
        let clear = field
            .last_weather
            .as_ref()
            .map_or([0.08, 0.12, 0.2, 1.0], |wb| wb.clear_rgba);
        let (fog_on, fog_s, fog_e, sun_dir, l_rgba) = field.last_weather.as_ref().map_or(
            (
                1_u32,
                55.0_f32,
                155.0_f32,
                [-0.577, 0.577, 0.577],
                [0.8, 0.8, 0.8, 0.25],
            ),
            |wb| {
                let fe = wb.sky.fog_end.max(wb.sky.fog_start + 1.0);
                (
                    u32::from(wb.sky.fog_enabled != 0),
                    wb.sky.fog_start,
                    fe,
                    wb.sun_direction,
                    wb.sky.light_rgba,
                )
            },
        );
        let (trn_vb, trn_ib, trn_bgs) = self.prepare_terrain(
            (ctx, pipe_2d, tc, vfs, now_ms),
            field,
            (clear, fog_s, fog_e, fog_on, sun_dir),
            &mut stats,
        );
        let (vp, eye) = (field.camera.view_proj_matrix(), field.camera.eye_pos());
        let base_msa_u = MsaDrawUniforms {
            model: mat4_identity(),
            view_proj: vp,
            light_dir_scale0: [sun_dir[0], sun_dir[1], sun_dir[2], 1.0],
            light_rgb_floor: [l_rgba[0], l_rgba[1], l_rgba[2], 0.2],
            ambient_rgb_alpha_ref: [0.32, 0.32, 0.35, 0.5],
            camera_pos_fog_start: [eye[0], eye[1], eye[2], fog_s],
            fog_rgb_fog_end: [clear[0], clear[1], clear[2], fog_e],
            flags: pack_msa_draw_flags(true, fog_on != 0, 0),
            ..Default::default()
        };
        let mut msa_draws = Vec::new();
        prep_world_and_drop_msas(
            field,
            &self.msa_pipe,
            (ctx, pipe_2d, tc, vfs, now_ms),
            &base_msa_u,
            &mut msa_draws,
        );
        stats.msa_draws = msa_draws.len();

        let skin_scene = SkinSceneUniform {
            view: field.camera.view_matrix(),
            proj: field.camera.proj_matrix(),
            light_dir: [sun_dir[0], sun_dir[1], sun_dir[2], ((now_ms % 4000) as f32) / 4000.0],
            fog_color: [clear[0], clear[1], clear[2], 1.0],
            fog_params: [fog_s, fog_e, fog_on as f32, 0.05],
        };
        self.skin_pipe.update_scene(q, &skin_scene);
        let (mut skin_draws, mut weapon_draws) = (Vec::new(), Vec::new());
        let actors_snap: Vec<FieldActor> = field.actors.iter().filter(|a| !a.hide).cloned().collect();
        for actor in &actors_snap {
            let hov = field.hovered_actor.filter(|&(id, _)| id == actor.id).map(|(_, c)| c);
            let (mut w_u, pipes) = (base_msa_u, (&mut self.skin_meshes, &self.skin_pipe, &self.msa_pipe));
            prep_field_actor(
                pipes,
                field,
                (ctx, pipe_2d, tc, vfs, now_ms),
                actor,
                hov,
                &mut w_u,
                (&mut skin_draws, &mut weapon_draws),
            );
        }
        stats.skin_part_draws = skin_draws.len();
        stats.skin_highlight_draws = skin_draws.iter().filter(|d| d.highlight_bg.is_some()).count();
        stats.msa_draws += weapon_draws.len();

        let mut fx_draws = Vec::new();
        (stats.shadow_draws, stats.weather_vertices) = prep_shadows_and_weather(
            field,
            &self.msa_pipe,
            (ctx, pipe_2d, tc, vfs, now_ms),
            &base_msa_u,
            &mut fx_draws,
        );
        let vfx_pass = prepare_vfx_pass(
            &self.vfx_pipe,
            (ctx, pipe_2d, tc, vfs, now_ms),
            field,
            ([clear[0], clear[1], clear[2]], fog_s, fog_e, fog_on),
            &mut stats,
        );

        let mut enc = dev.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut rp = begin_main_pass(&mut enc, color_view, ctx.depth_view(), clear);
            if !trn_bgs.is_empty() {
                rp.set_pipeline(self.terrain_pipe.pipeline_for(TerrainCullMode::Back));
                rp.set_vertex_buffer(0, trn_vb.slice(..));
                rp.set_index_buffer(trn_ib.slice(..), wgpu::IndexFormat::Uint32);
                for (range, u_bg, tex_bg) in &trn_bgs {
                    rp.set_bind_group(0, u_bg, &[]);
                    rp.set_bind_group(1, tex_bg, &[]);
                    rp.draw_indexed(range.clone(), 0, 0..1);
                }
            }
            record_msa_draws(&self.msa_pipe, &msa_draws, &mut rp);
            record_skin_draws(
                &self.skin_pipe,
                &self.skin_meshes,
                self.skin_pipe.scene_bind_group(),
                &skin_draws,
                &mut rp,
            );
            record_msa_draws(&self.msa_pipe, &weapon_draws, &mut rp);
            record_msa_draws(&self.msa_pipe, &fx_draws, &mut rp);
            if let Some(vp_fx) = &vfx_pass {
                record_vfx_draws(&self.vfx_pipe, vp_fx, &mut rp);
            }
            batcher.render_in_pass(dev, q, pipe_2d, tc, [w as f32, h as f32], &mut rp);
        }
        let mut cmds = encode_qol_egui_overlay(&mut self.egui_pass, ctx, &mut enc, color_view, field, &mut stats);
        cmds.push(enc.finish());
        q.submit(cmds);
        self.last_stats = stats;
        stats
    }

    fn prepare_terrain(
        &self,
        (ctx, pipe_2d, tc, vfs, now_ms): (&GpuContext, &Pipeline2D, &mut GpuTextureCache, &AssetVfs, u32),
        field: &FieldScene3D,
        (clear, fog_s, fog_e, fog_on, sun_dir): ([f32; 4], f32, f32, u32, [f32; 3]),
        stats: &mut FrameRenderStats3D,
    ) -> (wgpu::Buffer, wgpu::Buffer, Vec<PreparedTerrainBatch>) {
        let (dev, q) = (ctx.device(), ctx.queue());
        let mut trn_u = TerrainUniforms::from_camera(&field.camera);
        (trn_u.fog_color_start, trn_u.fog_end, trn_u.fog_enabled) =
            ([clear[0], clear[1], clear[2], fog_s], fog_e, fog_on);
        trn_u.light_dir_weight = [sun_dir[0], sun_dir[1], sun_dir[2], 0.65];
        self.terrain_pipe.update_uniforms(q, &trn_u);
        let (vb, ib) = self.terrain_pipe.create_mesh_buffers(dev, q, &field.last_terrain_mesh);
        let mut bgs = Vec::with_capacity(field.last_terrain_mesh.batches.len());
        for b in &field.last_terrain_mesh.batches {
            let h0 = ensure_tex(
                (ctx, pipe_2d, tc, vfs, now_ms),
                TextureCategory::Env,
                Some(b.tex0_env_idx as usize),
            );
            let h1 = ensure_tex(
                (ctx, pipe_2d, tc, vfs, now_ms),
                TextureCategory::Env,
                Some(b.tex1_env_idx as usize),
            );
            let fb = tc.get(TextureHandle::DYNAMIC_MINIMAP).and_then(|e| e.view());
            let v0 = h0.and_then(|h| tc.get(h)?.view()).or(fb);
            let v1 = h1.and_then(|h| tc.get(h)?.view()).or(v0);
            if let (Some(s0), Some(s1)) = (v0, v1) {
                let mut bu = trn_u;
                (bu.stage1_mode, bu.scroll_uv01) = (b.stage1_mode, b.scroll_uv01);
                let (_, u_bg) = self.terrain_pipe.create_draw_binding(dev, q, &bu);
                let r = b.index_start..b.index_start + b.index_count;
                bgs.push((r, u_bg, self.terrain_pipe.create_stage_bind_group(dev, s0, s1)));
                (stats.terrain_batches, stats.terrain_indices) =
                    (stats.terrain_batches + 1, stats.terrain_indices + b.index_count);
            }
        }
        (vb, ib, bgs)
    }
}
