//! Real 3D `Env/Character.trn` + `Env/Character.dat` + `SkyAndWeather3D` pre-game stage
//! and 3D-first / 2D-last GPU render pass for `TMSelectServerScene` and `TMSelectCharScene`.

#![forbid(unsafe_code)]

#[path = "pregame_cam.rs"]
pub mod cam;
pub use cam::*;

use tmclient_entities::anisound_table::AniSoundTable;
use tmclient_world::{GroundChunkSoA, SCENE_TYPE_SELECT_SERVER};

use super::field_3d_gpu::{FrameRenderStats3D, WorldRenderer3D};
use super::field_3d_prep::{PreparedMsaDraw, UploadEnv, prep_msa_instance_draws, record_msa_draws};
use super::field_3d_skin_prep::{PreviewSlotBatch, prep_preview_slot, record_skin_draws};
use super::field_3d_vfx_gpu::prep_weather_draws;
use crate::{
    camera::{Camera3D, mat4_identity},
    entities_render::SlotPreview3DDescriptor,
    gpu::{GpuContext, GpuTextureCache, Pipeline2D},
    skin_render::SkinSceneUniform,
    ui_render::DrawBatcher2D,
    vfs::AssetVfs,
    world_render::{
        FieldSceneStepInput, FieldWorldObjects, MsaDrawUniforms, MsaMeshCache, SkyAndWeather3D, StaticMsaPipeline,
        TerrainChunkManager, TerrainCullMode, TerrainFrameMesh, WeatherStepInput, begin_main_pass, pack_msa_draw_flags,
    },
};

type StagePrepOutput = (
    Camera3D,
    [f32; 4],
    ([f32; 4], f32, f32, u32, [f32; 3]),
    TerrainFrameMesh,
    MsaDrawUniforms,
    SkinSceneUniform,
    Vec<PreparedMsaDraw>,
    Vec<PreparedMsaDraw>,
);

/// Stateful pre-game 3D world stage (`Env/Character.trn` + `Env/Character.dat` + `SkyAndWeather3D`).
pub struct PregameStage3D {
    loaded: bool,
    has_stage: bool,
    pub terrain: TerrainChunkManager,
    pub world_objects: Option<FieldWorldObjects>,
    pub sky_weather: SkyAndWeather3D,
    pub demo_track: Vec<CamKeyframe>,
    pub sel_track: Vec<CamKeyframe>,
    active_weather_state: i32,
}

impl Default for PregameStage3D {
    fn default() -> Self {
        Self::new()
    }
}

impl PregameStage3D {
    /// Creates an uninitialized pre-game 3D stage (populated lazily from [`AssetVfs`]).
    #[must_use]
    pub fn new() -> Self {
        let mut sky_weather = SkyAndWeather3D::new(0x5E1C_4A20);
        sky_weather.set_weather_state(3, 0, 1);
        Self {
            loaded: false,
            has_stage: false,
            terrain: TerrainChunkManager::new(),
            world_objects: None,
            sky_weather,
            demo_track: Vec::new(),
            sel_track: Vec::new(),
            active_weather_state: 3,
        }
    }

    /// Returns `true` when `Env/Character.trn` was found and decoded from `vfs`.
    #[must_use]
    pub const fn has_world(&self) -> bool {
        self.has_stage
    }

    /// Lazily loads `Env/Character.trn`, `Env/Character.dat`, and `UI/*CamAction*.bin` from `vfs`.
    pub fn ensure_loaded(&mut self, vfs: &AssetVfs) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        let rd = |ps: &[&str]| ps.iter().find_map(|p| vfs.read(p).ok());
        if let Some(b) = rd(&["UI/DemoCamAction2.bin", "UI/CamAction.bin"]) {
            self.demo_track = parse_cam_action_bin(&b);
        }
        if let Some(b) = rd(&["UI/SelCamAction.bin"]) {
            self.sel_track = parse_cam_action_bin(&b);
        }
        if let Some(trn_b) = rd(&["Env/Character.trn", "Env/character.trn"]) {
            let mut ch = GroundChunkSoA::default();
            if ch.load_trn_bytes(&trn_b, None, false).is_ok() {
                if (ch.offset[0] - 2048.0).abs() > 1.0 || (ch.offset[1] - 2048.0).abs() > 1.0 {
                    ch.set_pos(16, 16, false);
                }
                self.terrain.center = Some(ch);
                self.has_stage = true;
            }
        }
        if let Some(dat_b) = rd(&["Env/Character.dat", "Env/character.dat"]) {
            self.world_objects = FieldWorldObjects::from_field_dat_bytes(&dat_b, 16, 16, None).ok();
        }
    }

    pub(crate) fn prepare_frame(
        &mut self,
        mode: PregameCamMode,
        msa_cache: &mut MsaMeshCache,
        msa_pipe: &StaticMsaPipeline,
        (ctx, p2d, tc, vfs, now_ms): UploadEnv<'_>,
    ) -> Option<StagePrepOutput> {
        self.ensure_loaded(vfs);
        if !self.has_stage {
            return None;
        }
        let (w, h) = ctx.dimensions();
        let want_weather = if matches!(mode, PregameCamMode::SelectChar { .. }) {
            3
        } else {
            0
        };
        if self.active_weather_state != want_weather {
            self.active_weather_state = want_weather;
            self.sky_weather.set_weather_state(want_weather, now_ms, 1);
        }
        let cam = build_pregame_camera(mode, [w, h], &self.demo_track, &self.sel_track);
        let eye = cam.eye_pos();
        let wb = self.sky_weather.step_frame(
            &WeatherStepInput {
                server_time_ms: now_ms,
                scene_type: SCENE_TYPE_SELECT_SERVER,
                focus_pos: [eye[0] + 6.0, eye[2] + 6.0],
                has_focused_obj: false,
                camera_pos: eye,
                cam_vertical_angle: cam.vertical_angle,
                cam_sight_length: cam.sight_length,
                viewport_wh: [w, h],
                ..Default::default()
            },
            None,
        );
        let clear = [
            wb.clear_rgba[0].max(0.08),
            wb.clear_rgba[1].max(0.09),
            wb.clear_rgba[2].max(0.14),
            1.0,
        ];
        let fog_s = wb.sky.fog_start.max(42.0);
        let fog_e = wb.sky.fog_end.max(fog_s + 75.0);
        let (fog_on, sun_dir, l_rgba) = (1_u32, wb.sun_direction, wb.sky.light_rgba);
        let trn_mesh = self.terrain.build_visible_mesh(&cam, SCENE_TYPE_SELECT_SERVER, now_ms);
        let base_msa = MsaDrawUniforms {
            model: mat4_identity(),
            view_proj: cam.view_proj_matrix(),
            light_dir_scale0: [sun_dir[0], sun_dir[1], sun_dir[2], 1.0],
            light_rgb_floor: [l_rgba[0].max(0.72), l_rgba[1].max(0.72), l_rgba[2].max(0.75), 0.28],
            ambient_rgb_alpha_ref: [0.38, 0.38, 0.42, 0.5],
            camera_pos_fog_start: [eye[0], eye[1], eye[2], fog_s],
            fog_rgb_fog_end: [clear[0], clear[1], clear[2], fog_e],
            flags: pack_msa_draw_flags(true, true, 0),
            ..Default::default()
        };
        let [lx, ly, lz] = crate::skin_render::SKIN_D3D_LIGHT_DIR;
        let skin_u = SkinSceneUniform {
            view: cam.view_matrix(),
            proj: cam.proj_matrix(),
            light_dir: [lx, ly, lz, ((now_ms % 4000) as f32) / 4000.0],
            fog_color: [clear[0], clear[1], clear[2], 1.0],
            fog_params: [fog_s, fog_e, 1.0, 0.5],
        };
        let (mut msa_draws, mut fx_draws) = (Vec::new(), Vec::new());
        if let Some(wo) = &mut self.world_objects {
            let step_in = FieldSceneStepInput {
                server_time_ms: now_ms,
                focus_pos: [eye[0] + 6.0, eye[2] + 6.0],
                camera_pos: eye,
                open_house: false,
                dungeon_zone: 0,
                war_clan: 0,
                spring_tree: false,
                light_rgb: [l_rgba[0].max(0.72), l_rgba[1].max(0.72), l_rgba[2].max(0.75)],
                back_light_rgb: wb.sky.back_light_rgb,
            };
            let ws = wo.step_and_collect_draws(
                &step_in,
                None,
                |mid| {
                    if mid == 1562 {
                        64.0
                    } else {
                        msa_cache.get(mid).map_or(14.0, |m| m.bounds.radius.max(8.0))
                    }
                },
                |pos, rad| cam.sphere_in_frustum(pos, rad),
            );
            prep_msa_instance_draws(
                msa_cache,
                &ws.draws,
                msa_pipe,
                (ctx, p2d, tc, vfs, now_ms),
                &base_msa,
                &mut msa_draws,
            );
        }
        let mut fx_u = base_msa;
        (fx_u.model, fx_u.ambient_rgb_alpha_ref[3], fx_u.flags) =
            (mat4_identity(), 0.0, pack_msa_draw_flags(false, true, 0));
        let (_, fx_bg) = msa_pipe.create_draw_binding(ctx.device(), ctx.queue(), &fx_u);
        let _ = prep_weather_draws(&wb, msa_pipe, (ctx, p2d, tc, vfs, now_ms), &fx_bg, &mut fx_draws);
        Some((
            cam,
            clear,
            (clear, fog_s, fog_e, fog_on, sun_dir),
            trn_mesh,
            base_msa,
            skin_u,
            msa_draws,
            fx_draws,
        ))
    }
}

impl WorldRenderer3D {
    /// Backwards-compatible wrapper around [`Self::render_pregame_frame`].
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
        let mode = if previews.is_some() {
            PregameCamMode::SelectChar {
                elapsed_ms: 3_000,
                in_create_mode: false,
                panel_open: false,
                focused_slot: None,
            }
        } else {
            PregameCamMode::SelectServer { elapsed_ms: now_ms }
        };
        self.render_pregame_frame(ctx, pipe_2d, tc, batcher, vfs, ani, mode, previews, now_ms, color_view)
    }

    /// Renders the pre-game 3D `Env/Character.trn` + `Env/Character.dat` + `SkyAndWeather3D` stage
    /// and 3D pedestal characters **FIRST**, then composites 2D UI & modal dialogs **ON TOP**.
    #[allow(clippy::too_many_arguments)]
    pub fn render_pregame_frame(
        &mut self,
        ctx: &GpuContext,
        pipe_2d: &mut Pipeline2D,
        tc: &mut GpuTextureCache,
        batcher: &mut DrawBatcher2D,
        vfs: &AssetVfs,
        ani: &AniSoundTable,
        cam_mode: PregameCamMode,
        previews: Option<&[SlotPreview3DDescriptor; 4]>,
        now_ms: u32,
        color_view: &wgpu::TextureView,
    ) -> FrameRenderStats3D {
        let ((w, h), dev, q) = (ctx.dimensions(), ctx.device(), ctx.queue());
        self.ensure_preview_assets(vfs);
        let mut stats = FrameRenderStats3D {
            ui_2d_commands: batcher.finalize_batches().1.len(),
            ..Default::default()
        };
        let stage = self.pregame_stage.prepare_frame(
            cam_mode,
            &mut self.msa_preview_cache,
            &self.msa_pipe,
            (ctx, pipe_2d, tc, vfs, now_ms),
        );
        let (mut clear, mut trn_gpu) = ([0.08, 0.10, 0.14, 1.0], None);
        if let Some((ref cam, cl, trn_env, ref trn_mesh, _, _, ref msas, _)) = stage {
            clear = cl;
            stats.msa_draws += msas.len();
            trn_gpu =
                Some(self.prepare_terrain_mesh((ctx, pipe_2d, tc, vfs, now_ms), cam, trn_mesh, trn_env, &mut stats));
        }
        let stage_cam = stage.as_ref().map(|(c, _, _, _, bm, bs, ..)| (c, bm, bs));
        let mut slot_draws: Vec<PreviewSlotBatch> = Vec::new();
        for slot in previews.into_iter().flatten().filter(|s| s.occupied) {
            let sk = (&mut self.skin_meshes, &self.skin_pipe, &mut self.preview_skels);
            let ms = (&mut self.msa_preview_cache, &self.msa_pipe, &self.preview_assembler);
            if let Some(b) = prep_preview_slot(sk, ms, (ctx, pipe_2d, tc, vfs, now_ms), ani, slot, stage_cam) {
                stats.preview_3d_draws += b.2.len() + b.3.len();
                slot_draws.push(b);
            }
        }
        let mut enc = dev.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut rp = begin_main_pass(&mut enc, color_view, ctx.depth_view(), clear);
            if let Some((ref vb, ref ib, ref bgs)) = trn_gpu
                && !bgs.is_empty()
            {
                rp.set_pipeline(self.terrain_pipe.pipeline_for(TerrainCullMode::Back));
                rp.set_vertex_buffer(0, vb.slice(..));
                rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                for (range, u_bg, tex_bg) in bgs {
                    rp.set_bind_group(0, u_bg, &[]);
                    rp.set_bind_group(1, tex_bg, &[]);
                    rp.draw_indexed(range.clone(), 0, 0..1);
                }
            }
            if let Some((_, _, _, _, _, _, ref msas, ref fxs)) = stage {
                record_msa_draws(&self.msa_pipe, msas, &mut rp);
                record_msa_draws(&self.msa_pipe, fxs, &mut rp);
            }
            for (rect, s_bg, skins, msas) in &slot_draws {
                if rect[0] + rect[2] <= w as f32 && rect[1] + rect[3] <= h as f32 {
                    rp.set_viewport(rect[0], rect[1], rect[2], rect[3], 0.0, 1.0);
                }
                record_skin_draws(&self.skin_pipe, &self.skin_meshes, s_bg, skins, &mut rp);
                record_msa_draws(&self.msa_pipe, msas, &mut rp);
            }
            rp.set_viewport(0.0, 0.0, w as f32, h as f32, 0.0, 1.0);
            batcher.render_in_pass(dev, q, pipe_2d, tc, [w as f32, h as f32], &mut rp);
        }
        q.submit(core::iter::once(enc.finish()));
        self.last_stats = stats;
        stats
    }
}
