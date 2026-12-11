//! Per-frame input/camera/picking, chunk streaming, world/actor/weather stepping, and 2D HUD
//! projection methods for [`super::field_3d::FieldScene3D`].

#![forbid(unsafe_code)]

use tmclient_assets::tex_policy::TextureCategory;
use tmclient_assets::tex_set_atlas::UiTextureAtlas;
use tmclient_scene::item_look_soa::LookTableView;
use tmclient_world::{ATTR_ROOF_MASK, SCENE_TYPE_FIELD, dungeon_zone_for_pos, is_in_water};

use super::field_3d::{FieldScene3D, HEIGHT_BUF_DIM, resolve_field_bgm_track, sample_h};
use crate::{
    audio::AudioEngine,
    bootstrap::ClientBootstrapData,
    clock_input::UiInputSnapshot,
    entities_render::FieldPacketCtx,
    gpu::{BlendMode2D, GpuTextureCache, TextureHandle, textures::GpuUploadCtx},
    try_upload_vfs_categorized_tex,
    ui_render::{DrawBatcher2D, TexturedQuad2D},
    vfs::AssetVfs,
    widgets::{ScreenRect, TextAlign, UiDrawPrimitive},
    world_render::{FieldSceneStepInput, FieldWorldObjects, TerrainChunkManager, WeatherStepInput},
};

pub(crate) fn push_minimap_hud_quad(
    w: u32,
    tex_cache: &GpuTextureCache,
    batcher: &mut DrawBatcher2D,
    field: &FieldScene3D,
) {
    if !field.ui.hud.minimap_visible {
        return;
    }
    let focus_xz = [field.camera.focus_pos[0], field.camera.focus_pos[2]];
    let zoom = field.ui.hud.minimap_zoom.clamp(0.4, 2.0);
    if tex_cache.dimensions(TextureHandle::DYNAMIC_MINIMAP).is_some()
        && let Some(uv) = field.terrain.minimap_uv_rect(focus_xz, zoom)
    {
        let inv = 1.0 / 512.0;
        let uv_rect = [
            uv.start_x as f32 * inv,
            uv.start_y as f32 * inv,
            (uv.start_x + uv.width) as f32 * inv,
            (uv.start_y + uv.height) as f32 * inv,
        ];
        batcher.set_layer(1);
        batcher.push_textured_quad(&TexturedQuad2D {
            texture: TextureHandle::DYNAMIC_MINIMAP,
            dst_rect: [(w as f32 - 138.0).max(8.0), 30.0, 128.0, 128.0],
            uv_rect,
            argb_color: 0xDDFF_FFFF,
            rotation_rad: -core::f32::consts::FRAC_PI_4,
            blend_mode: BlendMode2D::Alpha,
        });
    }
}

impl FieldScene3D {
    /// Streams center + 4 adjacent `.trn` chunks, world `.dat` objects, and rebuilds the stitched
    /// `384x384` `height_buf` with `Env/AttributeMap.dat` (`bit 0x02 => 127`) stamped onto it.
    pub(crate) fn stream_chunk_terrain_and_world(&mut self, wx: f32, wz: f32, vfs: &AssetVfs) -> bool {
        let [cx, cy] = TerrainChunkManager::chunk_coords_for_world_pos(wx, wz);
        if [cx, cy] == self.active_chunk_xy {
            return false;
        }
        self.active_chunk_xy = [cx, cy];
        if self.terrain.load_center_chunk(vfs, cx, cy, true).is_err() {
            let _ = self.terrain.load_center_chunk(vfs, cx, cy, false);
        }
        self.world_objects = FieldWorldObjects::load_chunk(vfs, self.cdata.as_ref(), cx, cy)
            .or_else(|_| FieldWorldObjects::load_chunk(vfs, None, cx, cy))
            .ok();
        self.neighbor_world_objects = [None, None, None, None];
        for (slot, (dx, dy)) in [(-1, 0), (1, 0), (0, -1), (0, 1)].into_iter().enumerate() {
            // `TMScene_Ground.cpp:40-71`: only attach neighbor chunks permitted by `attach_enable`.
            if !self.terrain.is_neighbor_attach_enabled(dx, dy) {
                continue;
            }
            let attached = self
                .terrain
                .attach_neighbor_chunk(vfs, cx + dx, cy + dy, true)
                .or_else(|_| self.terrain.attach_neighbor_chunk(vfs, cx + dx, cy + dy, false))
                .ok()
                .flatten()
                .is_some();
            if attached {
                self.neighbor_world_objects[slot] =
                    FieldWorldObjects::load_chunk(vfs, self.cdata.as_ref(), cx + dx, cy + dy)
                        .or_else(|_| FieldWorldObjects::load_chunk(vfs, None, cx + dx, cy + dy))
                        .ok();
            }
        }
        // `D3-02` & `D3-06`: stamp `object.bin` masks (`TMObject::RegisterMask`) onto center & neighbor
        // chunks (bridges, stairs, pillars) and populate `TMSea` water patches + `chunk.seas` rects!
        self.sky_weather.clear_sea_patches();
        if let (Some(w), Some(ch)) = (self.world_objects.as_ref(), self.terrain.center.as_mut()) {
            if let Some(masks) = self.msa_cache.object_masks() {
                w.stamp_object_masks(masks, ch);
            }
            let mut sea_slot = 0_usize;
            for (origin, gx, gy) in w.collect_sea_patches() {
                let _ = self.sky_weather.add_sea_patch(origin, gx, gy, 0x8838_78B8);
                if sea_slot < ch.seas.len() {
                    ch.seas[sea_slot] = Some(tmclient_world::SeaRect {
                        left: origin[0] as i32,
                        top: origin[2] as i32,
                        right: origin[0] as i32 + gx * 2,
                        bottom: origin[2] as i32 + gy * 2,
                        height: origin[1],
                        wave_delta: 0.0,
                    });
                    sea_slot += 1;
                }
            }
        }
        for slot in 0..4 {
            if let (Some(w), Some(ch)) = (
                self.neighbor_world_objects[slot].as_ref(),
                self.terrain.neighbors[slot].as_mut(),
            ) {
                if let Some(masks) = self.msa_cache.object_masks() {
                    w.stamp_object_masks(masks, ch);
                }
                let mut sea_slot = 0_usize;
                for (origin, gx, gy) in w.collect_sea_patches() {
                    let _ = self.sky_weather.add_sea_patch(origin, gx, gy, 0x8838_78B8);
                    if sea_slot < ch.seas.len() {
                        ch.seas[sea_slot] = Some(tmclient_world::SeaRect {
                            left: origin[0] as i32,
                            top: origin[2] as i32,
                            right: origin[0] as i32 + gx * 2,
                            bottom: origin[2] as i32 + gy * 2,
                            height: origin[1],
                            wave_delta: 0.0,
                        });
                        sea_slot += 1;
                    }
                }
            }
        }
        // `TMFieldScene_FrameMove.cpp:90-106`: Noatun Castle War zone auto-detection.
        if (8..=9).contains(&cx) && (15..=16).contains(&cy) {
            self.castle_war = true;
        }
        self.camera.max_cam_len = if cy > 25 { 11.0 } else { 15.0 };
        self.camera.sight_length = self
            .camera
            .sight_length
            .clamp(self.camera.min_close, self.camera.max_cam_len);
        if let Some(w) = self.world_objects.as_ref() {
            self.env_entities.populate_ambient_from_field_records(w.records());
        }
        self.rebuild_height_buf();
        true
    }

    /// Rebuilds the stitched `384x384` `height_buf` across center + loaded neighbor chunks and
    /// applies `Env/AttributeMap.dat` impassable bit `0x02` (`127`, `BASE_ApplyAttribute`).
    pub(crate) fn rebuild_height_buf(&mut self) {
        let needed = HEIGHT_BUF_DIM * HEIGHT_BUF_DIM;
        if self.height_buf.len() != needed {
            self.height_buf.resize(needed, 127);
        }
        self.height_buf.fill(127);
        let grid = self.height_grid();
        for ch in core::iter::once(&self.terrain.center)
            .chain(&self.terrain.neighbors)
            .flatten()
        {
            let ox = ch.offset[0] as i32 - grid.pos_x;
            let oy = ch.offset[1] as i32 - grid.pos_y;
            if ox < 0 || oy < 0 {
                continue;
            }
            let (ox, oy) = (ox as usize, oy as usize);
            if ox + 128 > HEIGHT_BUF_DIM || oy + 128 > HEIGHT_BUF_DIM {
                continue;
            }
            for (r, src_row) in ch.mask_data.iter().enumerate() {
                let start = (oy + r) * HEIGHT_BUF_DIM + ox;
                self.height_buf[start..start + 128].copy_from_slice(src_row);
            }
        }
        // Apply `AttributeMap.dat` bit `0x02` (unwalkable walls/buildings/closed gates) matching
        // `tmclient_common::world::apply_attribute`.
        if self.attr_map.len() >= 1024 * 1024 {
            for dy in 0..HEIGHT_BUF_DIM {
                let y = grid.pos_y + dy as i32;
                let attr_row_base = (((y >> 2) & 0x3FF) as usize) * 1024;
                let row_start = dy * HEIGHT_BUF_DIM;
                let dst_row = &mut self.height_buf[row_start..row_start + HEIGHT_BUF_DIM];
                let mut dx = 0_usize;
                while dx < HEIGHT_BUF_DIM {
                    let x = grid.pos_x + dx as i32;
                    let step = (4 - ((x & 3) as usize)).min(HEIGHT_BUF_DIM - dx);
                    // Bit `0x02` = wall/building obstacle, bit `0x04` = closed/locked `TMGate` (`D3-03`).
                    if (self.attr_map[attr_row_base + (((x >> 2) & 0x3FF) as usize)] & 0x06) != 0 {
                        dst_row[dx..dx + step].fill(127);
                    }
                    dx += step;
                }
            }
        }
    }

    /// Reads raw `.trn` `mask_data` height (decimeters) across center + neighbor chunks (`TMGround::GetMask`).
    #[must_use]
    pub(crate) fn sample_terrain_mask(&self, wx: i32, wz: i32) -> i32 {
        for ch in core::iter::once(&self.terrain.center)
            .chain(&self.terrain.neighbors)
            .flatten()
        {
            let lx = wx - ch.offset[0] as i32;
            let ly = wz - ch.offset[1] as i32;
            if (0..128).contains(&lx) && (0..128).contains(&ly) {
                return i32::from(ch.mask_data[ly as usize][lx as usize]);
            }
        }
        0
    }

    pub(crate) fn stream_chunk_if_needed(
        &mut self,
        wx: f32,
        wz: f32,
        vfs: &AssetVfs,
        tc: &mut GpuTextureCache,
        gpu: GpuUploadCtx<'_>,
    ) {
        if self.stream_chunk_terrain_and_world(wx, wz, vfs) {
            let _ = self.terrain.compose_minimap_3x3(vfs, tc, gpu);
        }
    }

    #[rustfmt::skip]
    pub(crate) fn warm_visible_3d_assets(&mut self, vfs: &AssetVfs, tc: &mut GpuTextureCache, gpu: GpuUploadCtx<'_>, now_ms: u32) {
        for b in &self.last_terrain_mesh.batches {
            let _ = try_upload_vfs_categorized_tex(tc, Some(vfs), gpu, TextureCategory::Env, b.tex0_env_idx as usize, now_ms);
            let _ = try_upload_vfs_categorized_tex(tc, Some(vfs), gpu, TextureCategory::Env, b.tex1_env_idx as usize, now_ms);
        }
        for inst in &self.last_world_step.draws {
            if let Ok(m) = self.msa_cache.ensure_loaded(inst.mesh_id, vfs, tc, gpu.map(|(d, q, _)| (d, q))) {
                let cat = if m.is_effect_namespace { TextureCategory::Effect } else { TextureCategory::Model };
                for ti in m.texture_indices.iter().copied().flatten() {
                    let _ = try_upload_vfs_categorized_tex(tc, Some(vfs), gpu, cat, (ti as i32 + inst.texture_offset).max(0) as usize, now_ms);
                }
            }
        }
    }

    pub(crate) fn sync_zone_and_bgm(&mut self, wx: i32, wz: i32, audio: &mut AudioEngine) {
        self.dungeon_zone = self
            .terrain
            .center
            .as_ref()
            .map_or_else(|| dungeon_zone_for_pos(wx, wz, false), |c| c.dungeon);
        let (track, town) = resolve_field_bgm_track(wx, wz, self.dungeon_zone, self.castle_war);
        self.in_town = town;
        // `D7-10`: if BGM was muted (clearing `audio.bgm().current_track()`) and then unmuted,
        // `self.current_bgm_track` would stay stale unless we check `audio.bgm().current_track().is_none()`.
        if !audio.config().bgm_enabled {
            self.current_bgm_track = None;
        } else if self.current_bgm_track != Some(track) || audio.bgm().current_track().is_none() {
            self.current_bgm_track = Some(track);
            let _ = audio.play_music(track);
        }
    }

    /// Steps QoL `egui` -> HUD/grids -> 3D camera/picking/combat -> actors -> chunk streaming -> VFX -> weather/shadows.
    #[allow(clippy::too_many_arguments)]
    pub fn step_frame(
        &mut self,
        snap: &UiInputSnapshot,
        viewport_wh: [u32; 2],
        vfs: &AssetVfs,
        boot: &ClientBootstrapData,
        tc: &mut GpuTextureCache,
        gpu_2d: GpuUploadCtx<'_>,
        now_ms: u32,
        audio: &mut AudioEngine,
    ) {
        let dt_ms = now_ms.wrapping_sub(self.last_step_ms).min(250);
        self.last_step_ms = now_ms;
        self.alt_labels_held = snap.alt;
        let (vw, vh) = (viewport_wh[0].max(1) as f32, viewport_wh[1].max(1) as f32);
        self.camera.set_viewport_size(vw, vh);

        let [px, _, pz] = self.actors.local_actor().map_or(self.camera.focus_pos, |a| a.world_pos);
        let (prev_cam, prev_bg) = (
            self.ui.visual_audio.visual.camera_mode,
            self.ui.visual_audio.visual.chat_backdrop_step,
        );
        let (cap, s3) = self.ui.step_qol_and_hud(
            snap,
            viewport_wh,
            [px as i32, pz as i32],
            self.dungeon_zone != 0,
            boot,
            now_ms,
        );
        self.apply_qol_visual_audio(prev_cam, prev_bg, audio);
        if let Some(sfx) = self.ui.hud.last_pickup_sfx.take() {
            let _ = audio.play_sfx(sfx.max(0) as usize, 0.0, 0, u64::from(now_ms));
        }
        self.step_world_input_and_combat(snap, s3, cap, viewport_wh, boot, now_ms, audio);

        let [lx, _, lz] = self.actors.local_actor().map_or([0.0; 3], |a| a.world_pos);
        self.stream_chunk_if_needed(lx, lz, vfs, tc, gpu_2d);
        self.sync_zone_and_bgm(lx as i32, lz as i32, audio);
        self.refresh_world_and_entities(viewport_wh, now_ms, dt_ms, audio);
        self.step_vfx_and_warm(viewport_wh, (dt_ms, now_ms), vfs, tc, gpu_2d, audio);
        self.warm_visible_3d_assets(vfs, tc, gpu_2d, now_ms);
    }

    pub(crate) fn refresh_world_and_entities(
        &mut self,
        viewport_wh: [u32; 2],
        now_ms: u32,
        dt_ms: u32,
        audio: &mut AudioEngine,
    ) {
        let [lx, ly, lz] = self.actors.local_actor().map_or(self.camera.focus_pos, |a| a.world_pos);
        let (in_w, walk_surface) = self.terrain.center.as_ref().map_or((false, 0_i32), |c| {
            let iw = is_in_water([lx, lz], ly, &c.seas).is_some();
            let tx = (((lx - c.offset[0]) as i32) >> 1).clamp(0, 63) as usize;
            let tz = (((lz - c.offset[1]) as i32) >> 1).clamp(0, 63) as usize;
            let tile = c.tile_indices.get(tz * 64 + tx).copied().unwrap_or(0);
            let surf = match tile {
                t if t >= 200 => 3, // stone / dungeon
                t if t >= 120 => 2, // snow / sand
                t if t >= 40 => 1,  // dirt / road
                _ => 0,             // grass
            };
            (iw, surf)
        });
        let (grid, trn) = (self.height_grid(), &self.terrain);
        let ctx = FieldPacketCtx {
            look: LookTableView::Soa(&self.look_soa, &self.item_soa),
            ani: &self.ani_sound,
            grid,
            height_buf: &self.height_buf,
            now_ms,
            ground_h: ly,
        };
        let rep = self
            .actors
            .step_frame(&ctx, walk_surface, [in_w, self.in_town], |x, z| sample_h(trn, x, z));
        // `D7-18`: apply 3D distance attenuation (`attenuate_3d_sfx_volume_cb`) & stereo pan to actor SFX!
        let (eye_sfx, vm_sfx) = (self.camera.eye_pos(), self.camera.view_matrix());
        let cam_right = [vm_sfx[0][0], vm_sfx[1][0], vm_sfx[2][0]];
        for &(s, emitter) in &rep.sfx_events_3d {
            if let Some(vol_cb) = crate::audio::attenuate_3d_sfx_volume_cb(0, eye_sfx, emitter, 6.0, 34.0) {
                let dx = emitter[0] - eye_sfx[0];
                let dy = emitter[1] - eye_sfx[1];
                let dz = emitter[2] - eye_sfx[2];
                let pan = ((dx * cam_right[0] + dy * cam_right[1] + dz * cam_right[2]) / 16.0).clamp(-1.0, 1.0);
                let _ = audio.play_sfx(s.max(0) as usize, pan, vol_cb, u64::from(now_ms));
            }
        }
        // `D7-18`: ambient outdoor weather SFX (rain `101`, snow/wind `113`) throttled to 4s loops.
        if self.dungeon_zone == 0
            && self.ui.visual_audio.weather_enabled
            && now_ms.wrapping_sub(self.last_weather_sfx_ms) >= 4_000
        {
            let amb_sfx = match self.ui.hud.bars.weather {
                1 => Some(101_usize),
                2 | 3 => Some(113_usize),
                _ => None,
            };
            if let Some(sid) = amb_sfx {
                self.last_weather_sfx_ms = now_ms;
                let _ = audio.play_sfx(sid, 0.0, -600, u64::from(now_ms));
            }
        }
        self.last_actor_report = rep;
        let mounted = self
            .actors
            .local_actor()
            .is_some_and(|a| a.resolved_equip.mount.mounted > 0);
        self.camera.cam_height = if mounted { 0.85 } else { 0.33 };
        let focus = self.actors.local_actor().map_or([lx, ly, lz], |a| a.world_pos);
        self.camera.set_focus_pos(focus);
        let trn_cam = &self.terrain;
        self.camera
            .clamp_eye_above_ground(self.cam_want_length, |x, z| trn_cam.sample_height(x, z));
        let cell = (focus[2] as usize / 4)
            .saturating_mul(1024)
            .saturating_add(focus[0] as usize / 4);
        self.open_house =
            self.ui.visual_audio.roof_alpha_fade && self.attr_map.get(cell).is_some_and(|&a| (a & ATTR_ROOF_MASK) != 0);

        let (vm, eye) = (self.camera.view_matrix(), self.camera.eye_pos());
        // `TMCamera.cpp:267` (`D3-06`): check camera submersion using camera eye position across center + neighbors.
        let cam_in_water = core::iter::once(&self.terrain.center)
            .chain(&self.terrain.neighbors)
            .flatten()
            .any(|c| is_in_water([eye[0], eye[2]], eye[1], &c.seas).is_some());
        let (vw_f, vh_f) = (viewport_wh[0].max(1) as f32, viewport_wh[1].max(1) as f32);
        let sun_world = [focus[0] - 45.0, focus[1] + 55.0, focus[2] + 45.0];
        let sun_screen_proj = self
            .camera
            .project_world_to_screen(sun_world, vw_f, vh_f)
            .unwrap_or([-100.0, -100.0, -1.0]);
        let w_in = WeatherStepInput {
            server_time_ms: now_ms,
            dungeon_zone: self.dungeon_zone,
            scene_type: SCENE_TYPE_FIELD,
            focus_pos: [focus[0], focus[2]],
            focus_height: focus[1],
            has_focused_obj: self.actors.local_actor_id.is_some(),
            camera_pos: eye,
            camera_right: [vm[0][0], vm[1][0], vm[2][0]],
            camera_up: [vm[0][1], vm[1][1], vm[2][1]],
            cam_vertical_angle: self.camera.vertical_angle,
            cam_sight_length: self.camera.sight_length,
            cam_in_water,
            sun_screen_proj,
            viewport_wh,
        };
        let weather = self.sky_weather.step_frame(&w_in, Some(&self.attr_map));
        let light_rgb = [
            weather.sky.light_rgba[0],
            weather.sky.light_rgba[1],
            weather.sky.light_rgba[2],
        ];
        let mut combined_world = crate::world_render::FieldSceneStepOutput::default();
        let fs_in = FieldSceneStepInput {
            server_time_ms: now_ms,
            focus_pos: [focus[0], focus[2]],
            camera_pos: eye,
            open_house: self.open_house,
            dungeon_zone: self.dungeon_zone,
            war_clan: self.war_clan as i8,
            spring_tree: (80..=170).contains(&self.ui.hud.bars.cur_days),
            light_rgb,
            back_light_rgb: weather.sky.back_light_rgb,
        };
        let (cam, msa) = (&self.camera, &self.msa_cache);
        let roof_cap = self.ui.visual_audio.roof_fade_opacity;
        for w_objs in core::iter::once(&mut self.world_objects)
            .chain(&mut self.neighbor_world_objects)
            .flatten()
        {
            w_objs.roof_fade_opacity = roof_cap;
            let so = w_objs.step_and_collect_draws(
                &fs_in,
                Some(&mut self.attr_map),
                |id| msa.get(id).map_or(3.0, |m| m.bounds.radius.max(1.5)),
                |c, r| cam.sphere_in_frustum(c, r),
            );
            for &s in &so.triggered_sounds {
                // `D3-15`: throttle ambient waterfall SFX `6` to 3s loop cadence instead of every-frame spam.
                if s == 6 {
                    if now_ms.wrapping_sub(self.last_waterfall_sfx_ms) < 3_000 {
                        continue;
                    }
                    self.last_waterfall_sfx_ms = now_ms;
                }
                let _ = audio.play_sfx(s.max(0) as usize, 0.0, 0, u64::from(now_ms));
            }
            combined_world.draws.extend(so.draws);
            combined_world.culled_count += so.culled_count;
            combined_world.waterfall_spawns += so.waterfall_spawns;
            combined_world.leaf_spawns += so.leaf_spawns;
            combined_world.triggered_sounds.extend(so.triggered_sounds);
        }
        self.last_world_step = combined_world;
        let trn = &self.terrain;
        self.env_entities
            .rebuild_actor_shadows_and_auras(self.actors.iter(), now_ms, self.dungeon_zone, |x, z| {
                sample_h(trn, x, z)
            });
        self.env_entities.expire_distant_drops([focus[0], focus[2]], 18.0);
        self.env_entities
            .step_ground_drops(now_ms, (dt_ms as f32) * 0.001, self.hovered_drop_id, light_rgb);
        self.env_entities.step_ambient_fauna(now_ms, dt_ms, eye);
        let local_bub = self.ui.hud.chat.last_local_bubble.take();
        if let Some((txt, exp)) = local_bub
            && let Some(lid) = self.actors.local_actor_id
        {
            self.actors.set_actor_chat_bubble(lid, &txt, exp);
        }
        self.last_terrain_mesh = self.terrain.build_visible_mesh(&self.camera, SCENE_TYPE_FIELD, now_ms);
        self.last_weather = Some(weather);
    }

    /// Resolves the active WYD cursor sprite kind (`SetIndex: 0`) from current hover state (`D5-04`).
    #[must_use]
    pub fn active_cursor_kind(&self) -> crate::widgets::WydCursorKind {
        use crate::widgets::WydCursorKind;
        let [mx, my] = self.ui.last_cursor_xy;
        if self.ui.drag_trade.dragged.is_some()
            || self.ui.hud.wants_mouse_at(mx, my)
            || self.ui.qol.wants_pointer_input()
        {
            return WydCursorKind::Hand;
        }
        if let Some((aid, _)) = self.hovered_actor
            && let Some(a) = self.actors.get(aid)
            && !a.is_local_player
        {
            let is_npc = a.is_trade_mannequin
                || (!a.id.is_player()
                    && tmclient_entities::human_lifecycle::is_merchant_entity(
                        a.score.merchant,
                        a.resolved_equip.head_index,
                    ));
            if is_npc {
                return WydCursorKind::NpcTalk;
            }
            let hostile = !a.is_party && (!a.id.is_player() || self.pk_enabled || a.chaos_level < 10);
            if hostile {
                return WydCursorKind::AttackSword;
            }
        }
        if self.hovered_drop_id.is_some() {
            return WydCursorKind::Pickup;
        }
        WydCursorKind::Hand
    }

    /// Emits 2D projected actor overhead HUDs, top-center Target HP Bar + Target Affects (`90368`),
    /// ground drop tags, and the top-right minimap coordinate bar.
    pub(crate) fn emit_world_2d_overlays(
        &self,
        atlas: &UiTextureAtlas,
        viewport_wh: [u32; 2],
        out: &mut Vec<UiDrawPrimitive>,
    ) {
        let (vw, vh) = (viewport_wh[0].max(1) as f32, viewport_wh[1].max(1) as f32);
        let show_all_names = self.ui.hud.name_labels_visible;
        let hovered_id = self.hovered_actor.map(|(id, _)| id);
        let active_target = self
            .ui
            .combat
            .locked_target_id
            .or_else(|| {
                (self.ui.combat.auto_target_id != 0)
                    .then_some(crate::entities_render::ActorId(self.ui.combat.auto_target_id as u16))
            })
            .or(hovered_id);
        for hud in &self.last_actor_report.overhead_huds {
            let keep = show_all_names
                || !hud.chat_bubble_cp1252.is_empty()
                || !hud.trade_title_cp1252.is_empty()
                || Some(hud.actor_id) == hovered_id
                || Some(hud.actor_id) == active_target;
            if keep
                && let Some([sx, sy, nz]) = self.camera.project_world_to_screen(hud.world_head_xyz, vw, vh)
                && (0.0..=1.0).contains(&nz)
            {
                hud.emit_2d_primitives([sx, sy], out);
            }
        }
        // Top-center Target HP Bar + Nameplate + Target Affects (`TMHuman.cpp:355-368`, `TMFieldScene.cpp:587-621`).
        if let Some(tid) = active_target
            && let Some(t) = self.actors.get(tid)
            && !t.is_local_player
        {
            let rh = (vh / 600.0).max(0.8);
            let bar_w = 204.0_f32;
            let bar_h = 18.0_f32;
            let bx = (vw - bar_w) * 0.5;
            let by = (26.0 * rh).clamp(16.0, 48.0);
            let (hp, mhp) = if t.big_hp.1 > 0 {
                (t.big_hp.0 as i32, t.big_hp.1.max(1) as i32)
            } else {
                (t.score.hp.max(0), t.score.max_hp.max(1))
            };
            let ratio = (hp as f32 / mhp as f32).clamp(0.0, 1.0);
            let ally = t.is_party
                || t.is_trade_mannequin
                || (!t.id.is_player()
                    && tmclient_entities::human_lifecycle::is_merchant_entity(
                        t.score.merchant,
                        t.resolved_equip.head_index,
                    ));
            out.push(UiDrawPrimitive::SolidRect {
                dst_rect: ScreenRect::new(bx - 2.0, by - 2.0, bar_w + 4.0, bar_h + 4.0),
                color_argb: 0xCC10_141E,
            });
            out.push(UiDrawPrimitive::ProgressBar {
                dst_rect: ScreenRect::new(bx, by, bar_w, bar_h),
                ratio,
                fill_color_argb: if ally { 0xFF28_B844 } else { 0xFFC8_2222 },
                bg_color_argb: 0xAA26_1A1A,
                style: 1,
                texture_set: -1,
            });
            let nm = crate::widgets::trim_nul_bytes(&t.name);
            let title = if t.score.level > 0 {
                format!("{} [Lv.{}]", crate::bootstrap::cp1252_to_string(nm), t.score.level)
            } else {
                crate::bootstrap::cp1252_to_string(nm)
            };
            out.push(UiDrawPrimitive::TextLabel {
                dst_rect: ScreenRect::new(bx, by, bar_w, bar_h),
                text_cp1252: crate::ui_render::utf8_to_cp1252(&title),
                color_argb: 0xFFFF_FFAA,
                shadow: true,
                align: TextAlign::Center,
                check_zero: false,
            });
            let mut slot_i = 0_usize;
            for &raw_aff in &t.affect {
                let aff_ty = (raw_aff >> 8) as usize;
                if aff_ty == 0 {
                    continue;
                }
                let col = slot_i % 10;
                let row = slot_i / 10;
                if row >= 2 {
                    break;
                }
                let ax = bx + (col as f32) * 20.0;
                let ay = by + bar_h + 4.0 + (row as f32) * 20.0;
                let icon_r = ScreenRect::new(ax, ay, 18.0, 18.0);
                let tex = tmclient_scene::item_look_soa::affect_skill_type_at(aff_ty);
                if let Some(q) = (tex >= 0)
                    .then(|| crate::widgets::resolve_atlas_quad(atlas, 199, tex as usize, icon_r, 0xFFFF_FFFF))
                    .flatten()
                {
                    out.push(q);
                } else {
                    out.push(UiDrawPrimitive::SolidRect {
                        dst_rect: icon_r,
                        color_argb: 0xCC2C_68A8,
                    });
                }
                slot_i += 1;
            }
        }
        // `D3-11`: gate ground drop labels behind `Alt` key held OR mouse hover (`hovered_drop_id`).
        for d in &self.env_entities.ground_drops {
            if !self.alt_labels_held && self.hovered_drop_id != Some(d.item_id) {
                continue;
            }
            let p = [d.world_pos[0], d.world_pos[1] + 0.45, d.world_pos[2]];
            if !d.label_text.is_empty()
                && let Some([sx, sy, nz]) = self.camera.project_world_to_screen(p, vw, vh)
                && (0.0..=1.0).contains(&nz)
            {
                out.push(UiDrawPrimitive::TextLabel {
                    dst_rect: ScreenRect::new(sx - 64.0, sy - 14.0, 128.0, 14.0),
                    text_cp1252: d.label_text.as_bytes().to_vec(),
                    color_argb: d.classify.label_color_argb | 0xFF00_0000,
                    shadow: true,
                    align: TextAlign::Center,
                    check_zero: false,
                });
            }
        }
        // `D5-06`: Minimap header (zone + X/Y + zoom), rotated player arrow, and party/NPC/gate/enemy blips.
        if self.ui.hud.minimap_visible {
            let [fx, _, fz] = self.camera.focus_pos;
            let (wx_i, wz_i) = (fx as i32, fz as i32);
            let zone_lbl = match (wx_i >> 7, wz_i >> 7) {
                (16, 16) => "Armia",
                (19, 13) => "Azran",
                (19, 15) => "Erion",
                (8..=9, 15..=16) => "Noatun",
                (28, 24) => "Nippleheim",
                (_, cy) if cy > 25 => "Dungeon",
                _ if self.in_town => "Town",
                _ => "Field",
            };
            let zoom_tag = if self.ui.hud.minimap_zoom > 1.0 { "Z2" } else { "Z1" };
            let mm_x = (vw - 138.0).max(8.0);
            let mm = ScreenRect::new(mm_x - 2.0, 8.0, 132.0, 20.0);
            out.push(UiDrawPrimitive::SolidRect {
                dst_rect: mm,
                color_argb: 0xBB10_1824,
            });
            out.push(UiDrawPrimitive::TextLabel {
                dst_rect: mm,
                text_cp1252: format!("{zone_lbl} {wx_i},{wz_i} [{zoom_tag}]").into_bytes(),
                color_argb: 0xFFFF_E8AA,
                shadow: true,
                align: TextAlign::Center,
                check_zero: false,
            });
            // Minimap border frame (`128x128` at `(mm_x, 30.0)`) + entity/gate blips + player direction arrow.
            let (cx, cy) = (mm_x + 64.0, 30.0 + 64.0);
            let tiles_half = 64.0 * self.ui.hud.minimap_zoom.clamp(0.4, 2.0);
            let (s45, c45) = (-core::f32::consts::FRAC_PI_4).sin_cos();
            let project_blip = |tx: f32, tz: f32| -> Option<[f32; 2]> {
                let (dx, dz) = (tx - fx, tz - fz);
                let rx = dx * c45 - dz * s45;
                let rz = dx * s45 + dz * c45;
                let sx = cx + (rx / tiles_half) * 60.0;
                let sy = cy - (rz / tiles_half) * 60.0;
                ((mm_x + 3.0..=mm_x + 125.0).contains(&sx) && (33.0..=155.0).contains(&sy)).then_some([sx, sy])
            };
            for a in self.actors.iter().filter(|a| !a.hide && !a.is_local_player) {
                if let Some([bx, by]) = project_blip(a.world_pos[0], a.world_pos[2]) {
                    let is_npc = a.is_trade_mannequin
                        || (!a.id.is_player()
                            && tmclient_entities::human_lifecycle::is_merchant_entity(
                                a.score.merchant,
                                a.resolved_equip.head_index,
                            ));
                    let col = if a.is_party {
                        0xFF44_FFFF
                    } else if is_npc {
                        0xFF44_FF66
                    } else if a.id.is_player() {
                        0xFFFF_EE55
                    } else {
                        0xFFFF_4444
                    };
                    out.push(UiDrawPrimitive::SolidRect {
                        dst_rect: ScreenRect::new(bx - 2.0, by - 2.0, 4.0, 4.0),
                        color_argb: col,
                    });
                }
            }
            if let Some(w) = self.world_objects.as_ref() {
                for g in w.gates() {
                    if let Some([bx, by]) = project_blip(g.world_pos[0], g.world_pos[2]) {
                        out.push(UiDrawPrimitive::SolidRect {
                            dst_rect: ScreenRect::new(bx - 2.0, by - 2.0, 5.0, 5.0),
                            color_argb: 0xFFFF_AA22,
                        });
                    }
                }
            }
            // Local player center dot + heading pip rotated by `yaw - 45°`.
            let yaw = self.actors.local_actor().map_or(0.0, |a| a.yaw_rad);
            let (hs, hc) = (yaw - core::f32::consts::FRAC_PI_4).sin_cos();
            out.push(UiDrawPrimitive::SolidRect {
                dst_rect: ScreenRect::new(cx - 2.5, cy - 2.5, 5.0, 5.0),
                color_argb: 0xFFFF_FFFF,
            });
            out.push(UiDrawPrimitive::SolidRect {
                dst_rect: ScreenRect::new(cx + hc * 5.0 - 1.5, cy - hs * 5.0 - 1.5, 3.0, 3.0),
                color_argb: 0xFF33_EEFF,
            });
        }
    }

    /// Emits all world 2D overlays, `TMFont3` floating damage numbers, HUD bars/chat/panels, and tooltip primitives.
    pub fn emit_draw_primitives(
        &mut self,
        atlas: &UiTextureAtlas,
        viewport_wh: [u32; 2],
        out: &mut Vec<UiDrawPrimitive>,
    ) {
        self.emit_world_2d_overlays(atlas, viewport_wh, out);
        out.extend_from_slice(&self.last_vfx_frame.ui_primitives);
        self.ui.hud.emit_draw_primitives(atlas, viewport_wh, out);
        let _ = self.ui.tooltips.emit_draw_primitives(
            [viewport_wh[0].max(1) as f32, viewport_wh[1].max(1) as f32],
            None,
            out,
        );
    }
}
