//! Unified `wgpu 30` 3D + VFX + 2D + `egui` world and character-preview renderer (`WorldRenderer3D`)
//! uniting `TerrainPipeline`, `StaticMsaPipeline`, `SkinnedMshPipeline`, `VfxBillboardPipeline`,
//! `PregameStage3D`, `DrawBatcher2D`, and `EguiWgpuPass` (`[F5]` `QolEguiHub`).

#![forbid(unsafe_code)]

use tmclient_assets::tex_policy::TextureCategory;

use super::field_3d::FieldScene3D;
use super::field_3d_gpu_pool::WorldGpuFramePool;
use super::field_3d_prep::{
    partition_and_sort_msa_draws, prep_shadows_and_weather, prep_world_and_drop_msas, record_msa_draws,
};
use super::field_3d_skin_prep::{prep_field_actor, record_skin_draws_filtered};
use super::field_3d_step::push_minimap_hud_quad;
use super::field_3d_vfx_gpu::{
    encode_qol_egui_overlay, prep_bone_aura_draws, prepare_vfx_pass, push_sun_flare_quads, record_vfx_draws,
};
use super::pregame_stage_3d::{PregameStage3D, prep_skydome_draw};
use crate::world_render::{begin_main_pass, ensure_tex};
pub use crate::world_render::{
    build_skin_root_matrix, ensure_skeleton_slot, resolve_clip_index, resolve_weapon_anim_index,
};
use crate::{
    bridge_2d::BatchRenderCtx,
    camera::{Camera3D, mat4_identity},
    gpu::{GpuContext, GpuTextureCache, Pipeline2D, TextureHandle},
    hud::EguiWgpuPass,
    skin_render::{HumanVisualAssembler, SkeletonAnimCache, SkinMeshGpuCache, SkinSceneUniform, SkinnedMshPipeline},
    ui_render::{Cp1252FontAtlas, DrawBatcher2D},
    vfs::AssetVfs,
    vfx_render::VfxBillboardPipeline,
    world_render::{
        MsaDrawUniforms, MsaMeshCache, StaticMsaPipeline, TerrainCullMode, TerrainFrameMesh, TerrainPipeline,
        TerrainUniforms, pack_msa_draw_flags,
    },
};

pub(crate) type PreparedTerrainBatch = (core::ops::Range<u32>, wgpu::BindGroup, wgpu::BindGroup);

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
    pub gpu_buffers_created: usize,
    pub gpu_bind_groups_created: usize,
}

/// Compiled 3D + VFX + 2D + `egui` `wgpu` renderer owning all 5 WGSL pipelines, `PregameStage3D`, and `EguiWgpuPass`.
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
    pub pregame_stage: PregameStage3D,
    pub(crate) gpu_pool: WorldGpuFramePool,
    fallback_font: Cp1252FontAtlas,
    preview_ready: bool,
    pub scale_factor: f32,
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
            pregame_stage: PregameStage3D::new(),
            gpu_pool: WorldGpuFramePool::new(),
            fallback_font: Cp1252FontAtlas::new_bitmap_fallback(),
            preview_ready: false,
            scale_factor: 1.0,
            last_stats: FrameRenderStats3D::default(),
        }
    }

    /// Replaces the fallback 2D font atlas with the active engine font atlas (TTF or bitmap).
    pub fn set_font_atlas(&mut self, font: Cp1252FontAtlas) {
        self.fallback_font = font;
    }

    /// Updates the display DPI scale factor used to map logical 2D UI coordinates onto physical swapchain pixels.
    pub fn set_scale_factor(&mut self, scale_factor: f32) {
        if scale_factor.is_finite() && scale_factor > 0.0 {
            self.scale_factor = scale_factor.clamp(0.5, 4.0);
        }
    }

    /// Converts physical swapchain dimensions `(w, h)` into logical UI dimensions `[lw, lh]`.
    #[must_use]
    pub fn logical_viewport(&self, (w, h): (u32, u32)) -> [u32; 2] {
        let sf = if self.scale_factor.is_finite() && self.scale_factor > 0.0 {
            self.scale_factor
        } else {
            1.0
        };
        [
            ((w as f32) / sf).round().max(1.0) as u32,
            ((h as f32) / sf).round().max(1.0) as u32,
        ]
    }

    pub(crate) fn ensure_preview_assets(&mut self, vfs: &AssetVfs) {
        if !self.preview_ready {
            self.preview_ready = true;
            self.preview_assembler = HumanVisualAssembler::from_vfs(vfs);
            self.msa_preview_cache = MsaMeshCache::from_vfs(vfs).unwrap_or_default();
            if let Ok(sk) = SkeletonAnimCache::from_vfs_slots(vfs, &[0, 1, 85]) {
                self.preview_skels = sk;
            }
        }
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
        let [lw, lh] = self.logical_viewport((w, h));
        if batcher.is_empty() {
            let mut scratch = Vec::new();
            let mut rc = BatchRenderCtx {
                font: &self.fallback_font,
                cache: tc,
                vfs: Some(vfs),
                gpu: Some((dev, q, pipe_2d)),
                now_ms,
            };
            field.emit_and_batch_field_2d([lw, lh], &mut scratch, batcher, &mut rc);
        }
        push_sun_flare_quads(
            field.last_weather.as_ref(),
            field.dungeon_zone,
            &field.last_vfx_frame.screen_quads_2d,
            (ctx, pipe_2d, tc, vfs, now_ms),
            batcher,
        );
        push_minimap_hud_quad(lw, tc, batcher, field);
        self.gpu_pool.begin_frame(tc.view_generation());
        let mut stats = FrameRenderStats3D::default();
        let clear = field
            .last_weather
            .as_ref()
            .map_or([0.08, 0.12, 0.2, 1.0], |wb| wb.clear_rgba);
        let (fog_on, fog_s, fog_e, sun_dir, l_rgba, sky_tex) = field.last_weather.as_ref().map_or(
            (
                1_u32,
                55.0_f32,
                155.0_f32,
                [-0.577, 0.577, 0.577],
                [0.8, 0.8, 0.8, 0.25],
                65_usize,
            ),
            |wb| {
                let fe = wb.sky.fog_end.max(wb.sky.fog_start + 1.0);
                (
                    u32::from(wb.sky.fog_enabled != 0),
                    wb.sky.fog_start,
                    fe,
                    wb.sun_direction,
                    wb.sky.light_rgba,
                    wb.sky.tex_index.max(0) as usize,
                )
            },
        );
        let (trn_vb, trn_ib, trn_bgs) = self.prepare_terrain_mesh(
            (ctx, pipe_2d, tc, vfs, now_ms),
            &field.camera,
            &field.last_terrain_mesh,
            (clear, fog_s, fog_e, fog_on, sun_dir, l_rgba),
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
        // `D7-03`: Sky Dome (`TMSky` mesh `1`, outdoors / castle / snow zones `0 | 3 | 4`).
        let sky_draw = matches!(field.dungeon_zone, 0 | 3 | 4)
            .then(|| {
                prep_skydome_draw(
                    &mut field.msa_cache,
                    &self.msa_pipe,
                    (ctx, pipe_2d, tc, vfs, now_ms),
                    &base_msa_u,
                    eye,
                    sky_tex,
                    (&mut self.gpu_pool, &mut stats),
                )
            })
            .flatten();
        let mut msa_draws = Vec::new();
        prep_world_and_drop_msas(
            field,
            &self.msa_pipe,
            (ctx, pipe_2d, tc, vfs, now_ms),
            &base_msa_u,
            &mut msa_draws,
            (&mut self.gpu_pool, &mut stats),
        );
        stats.msa_draws = msa_draws.len();

        // `D7-16`: drive skin lighting from `TMSky` day/night sun direction and light color.
        let sl_len = (sun_dir[0] * sun_dir[0] + sun_dir[1] * sun_dir[1] + sun_dir[2] * sun_dir[2]).sqrt();
        let [lx, ly, lz] = if sl_len > 1e-4 {
            [sun_dir[0] / sl_len, sun_dir[1] / sl_len, sun_dir[2] / sl_len]
        } else {
            crate::skin_render::SKIN_D3D_LIGHT_DIR
        };
        let skin_light_rgb = [l_rgba[0], l_rgba[1], l_rgba[2]];
        let skin_scene = SkinSceneUniform {
            view: field.camera.view_matrix(),
            proj: field.camera.proj_matrix(),
            light_dir: [lx, ly, lz, ((now_ms % 4000) as f32) / 4000.0],
            fog_color: [clear[0], clear[1], clear[2], 1.0],
            fog_params: [fog_s, fog_e, fog_on as f32, 0.5],
        };
        self.skin_pipe.update_scene(q, &skin_scene);
        let (mut skin_draws, mut weapon_draws, mut aura_quads) = (Vec::new(), Vec::new(), Vec::new());
        {
            let FieldScene3D {
                actors,
                assembler,
                skel_cache,
                ani_sound,
                msa_cache,
                hovered_actor,
                last_actor_report,
                ..
            } = field;
            for actor in actors.iter_mut().filter(|a| !a.hide) {
                let hov = (*hovered_actor).filter(|&(id, _)| id == actor.id).map(|(_, c)| c);
                let (mut w_u, pipes) = (base_msa_u, (&mut self.skin_meshes, &self.skin_pipe, &self.msa_pipe));
                prep_field_actor(
                    pipes,
                    (assembler, skel_cache, ani_sound, msa_cache),
                    (ctx, pipe_2d, tc, vfs, now_ms),
                    actor,
                    &last_actor_report.aura_attachments,
                    skin_light_rgb,
                    hov,
                    &mut w_u,
                    (&mut skin_draws, &mut weapon_draws, &mut aura_quads),
                    (&mut self.gpu_pool, &mut stats),
                );
            }
        }
        stats.skin_part_draws = skin_draws.len();
        stats.skin_highlight_draws = skin_draws.iter().filter(|d| d.highlight_bg.is_some()).count();
        stats.msa_draws += weapon_draws.len();

        // `D7-04`: split opaque `.msa` (before skins) vs back-to-front sorted transparent/additive `.msa` (after skins).
        msa_draws.extend(weapon_draws);
        let (opaque_msa_draws, transparent_msa_draws) = partition_and_sort_msa_draws(msa_draws);

        let (mut shadow_draws, mut weather_draws) = (Vec::new(), Vec::new());
        (stats.shadow_draws, stats.weather_vertices) = prep_shadows_and_weather(
            field,
            &self.msa_pipe,
            (ctx, pipe_2d, tc, vfs, now_ms),
            &base_msa_u,
            &mut shadow_draws,
            &mut weather_draws,
            (&mut self.gpu_pool, &mut stats),
        );
        // `D7-07`: emit evaluated bone-anchored aura billboards (eye fire, soul orbs, `+9..+15` enchants, mount hoof fire).
        if !aura_quads.is_empty() {
            let vm = field.camera.view_matrix();
            let cam_axes = ([vm[0][0], vm[1][0], vm[2][0]], [vm[0][1], vm[1][1], vm[2][1]]);
            let mut au = base_msa_u;
            (au.model, au.ambient_rgb_alpha_ref[3], au.flags) =
                (mat4_identity(), 0.0, pack_msa_draw_flags(false, fog_on != 0, 0));
            let aura_bg = self.gpu_pool.write_msa_uniform(dev, q, &self.msa_pipe, &au, &mut stats);
            prep_bone_aura_draws(
                &aura_quads,
                cam_axes,
                &self.msa_pipe,
                (ctx, pipe_2d, tc, vfs, now_ms),
                &aura_bg,
                &mut weather_draws,
                (&mut self.gpu_pool, &mut stats),
            );
        }
        let vfx_pass = prepare_vfx_pass(
            &self.vfx_pipe,
            (ctx, pipe_2d, tc, vfs, now_ms),
            field,
            ([clear[0], clear[1], clear[2]], fog_s, fog_e, fog_on),
            &mut self.gpu_pool,
            &mut stats,
        );

        let mut enc = dev.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut rp = begin_main_pass(&mut enc, color_view, ctx.depth_view(), clear);
            if let Some(sky) = sky_draw.as_ref() {
                record_msa_draws(&self.msa_pipe, core::slice::from_ref(sky), &mut rp);
            }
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
            // `D7-04` & `D7-19`: Opaque `.msa` -> `TMShade` ground shadows -> Opaque Skins ->
            // Translucent Skins -> Back-to-front Transparent `.msa` -> Weather & Bone Auras -> VFX -> 2D HUD.
            record_msa_draws(&self.msa_pipe, &opaque_msa_draws, &mut rp);
            record_msa_draws(&self.msa_pipe, &shadow_draws, &mut rp);
            record_skin_draws_filtered(
                &self.skin_pipe,
                &self.skin_meshes,
                self.skin_pipe.scene_bind_group(),
                &skin_draws,
                Some(false),
                &mut rp,
            );
            record_skin_draws_filtered(
                &self.skin_pipe,
                &self.skin_meshes,
                self.skin_pipe.scene_bind_group(),
                &skin_draws,
                Some(true),
                &mut rp,
            );
            record_msa_draws(&self.msa_pipe, &transparent_msa_draws, &mut rp);
            record_msa_draws(&self.msa_pipe, &weather_draws, &mut rp);
            if let Some(vp_fx) = &vfx_pass {
                record_vfx_draws(&self.vfx_pipe, vp_fx, &mut rp);
            }
            batcher.render_in_pass(dev, q, pipe_2d, tc, [lw as f32, lh as f32], &mut rp);
            stats.ui_2d_commands = batcher.command_count();
        }
        let mut cmds = encode_qol_egui_overlay(&mut self.egui_pass, ctx, &mut enc, color_view, field, &mut stats);
        cmds.push(enc.finish());
        q.submit(cmds);
        self.last_stats = stats;
        stats
    }

    pub(crate) fn prepare_terrain_mesh(
        &mut self,
        (ctx, pipe_2d, tc, vfs, now_ms): (&GpuContext, &Pipeline2D, &mut GpuTextureCache, &AssetVfs, u32),
        cam: &Camera3D,
        mesh: &TerrainFrameMesh,
        (clear, fog_s, fog_e, fog_on, sun_dir, l_rgba): ([f32; 4], f32, f32, u32, [f32; 3], [f32; 4]),
        stats: &mut FrameRenderStats3D,
    ) -> (wgpu::Buffer, wgpu::Buffer, Vec<PreparedTerrainBatch>) {
        let (dev, q) = (ctx.device(), ctx.queue());
        let mut trn_u = TerrainUniforms::from_camera(cam);
        (trn_u.fog_color_start, trn_u.fog_end, trn_u.fog_enabled) =
            ([clear[0], clear[1], clear[2], fog_s], fog_e, fog_on);
        trn_u.light_dir_weight = [sun_dir[0], sun_dir[1], sun_dir[2], 0.65];
        // `D7-12`: propagate `TMSky` day/night directional light color & ambient floor to terrain shader.
        trn_u.light_color_ambient = [
            l_rgba[0].clamp(0.25, 1.25),
            l_rgba[1].clamp(0.25, 1.25),
            l_rgba[2].clamp(0.25, 1.25),
            l_rgba[3].clamp(0.18, 0.45),
        ];
        self.terrain_pipe.update_uniforms(q, &trn_u);
        let vb = self
            .gpu_pool
            .terrain_vb
            .write_bytes(dev, q, bytemuck::cast_slice(&mesh.vertices), stats);
        let ib = self
            .gpu_pool
            .terrain_ib
            .write_bytes(dev, q, bytemuck::cast_slice(&mesh.indices), stats);
        let mut bgs = Vec::with_capacity(mesh.batches.len());
        for b in &mesh.batches {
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
            let h0_eff = h0
                .filter(|h| tc.get(*h).and_then(|e| e.view()).is_some())
                .unwrap_or(TextureHandle::DYNAMIC_MINIMAP);
            let h1_eff = h1
                .filter(|h| tc.get(*h).and_then(|e| e.view()).is_some())
                .unwrap_or(h0_eff);
            if let Some(tex_bg) = self
                .gpu_pool
                .terrain_tex_bg(dev, &self.terrain_pipe, tc, h0_eff, h1_eff, stats)
            {
                let mut bu = trn_u;
                (bu.stage1_mode, bu.scroll_uv01) = (b.stage1_mode, b.scroll_uv01);
                let u_bg = self
                    .gpu_pool
                    .write_terrain_uniform(dev, q, &self.terrain_pipe, &bu, stats);
                let r = b.index_start..b.index_start + b.index_count;
                bgs.push((r, u_bg, tex_bg));
                (stats.terrain_batches, stats.terrain_indices) =
                    (stats.terrain_batches + 1, stats.terrain_indices + b.index_count);
            }
        }
        (vb, ib, bgs)
    }
}
