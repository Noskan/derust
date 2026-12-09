//! Per-frame input/camera/picking, chunk streaming, world/actor/weather stepping, and 2D HUD
//! projection methods for [`super::field_3d::FieldScene3D`].

#![forbid(unsafe_code)]

use tmclient_assets::tex_policy::TextureCategory;
use tmclient_scene::item_look_soa::LookTableView;
use tmclient_world::{ATTR_ROOF_MASK, GATE_STATE_OPENING, SCENE_TYPE_FIELD, dungeon_zone_for_pos, is_in_water};

use super::field_3d::{FieldScene3D, resolve_field_bgm_track, sample_h};
use super::new_wire_pkt;
use crate::{
    audio::AudioEngine,
    clock_input::UiInputSnapshot,
    entities_render::{FieldPacketCtx, Ray3D, actors_arena::OPCODE_ACTION_MOVE},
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
    let focus_xz = [field.camera.focus_pos[0], field.camera.focus_pos[2]];
    if tex_cache.dimensions(TextureHandle::DYNAMIC_MINIMAP).is_some()
        && let Some(uv) = field.terrain.minimap_uv_rect(focus_xz, 0.6)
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
            rotation_rad: 0.0,
            blend_mode: BlendMode2D::Alpha,
        });
    }
}

impl FieldScene3D {
    pub(crate) fn stream_chunk_if_needed(
        &mut self,
        wx: f32,
        wz: f32,
        vfs: &AssetVfs,
        tc: &mut GpuTextureCache,
        gpu: GpuUploadCtx<'_>,
    ) {
        let [cx, cy] = TerrainChunkManager::chunk_coords_for_world_pos(wx, wz);
        if [cx, cy] == self.active_chunk_xy {
            return;
        }
        self.active_chunk_xy = [cx, cy];
        if self.terrain.load_center_chunk(vfs, cx, cy, true).is_err() {
            let _ = self.terrain.load_center_chunk(vfs, cx, cy, false);
        }
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            if self.terrain.attach_neighbor_chunk(vfs, cx + dx, cy + dy, true).is_err() {
                let _ = self.terrain.attach_neighbor_chunk(vfs, cx + dx, cy + dy, false);
            }
        }
        let _ = self.terrain.compose_minimap_3x3(vfs, tc, gpu);
        self.world_objects = FieldWorldObjects::load_chunk(vfs, self.cdata.as_ref(), cx, cy)
            .or_else(|_| FieldWorldObjects::load_chunk(vfs, None, cx, cy))
            .ok();
        if let Some(ch) = &self.terrain.center {
            for (dst, &h) in self.height_buf.iter_mut().zip(&ch.heights.0) {
                *dst = (h * 10.0).clamp(-126.0, 126.0) as i8;
            }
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
        if self.current_bgm_track != Some(track) {
            self.current_bgm_track = Some(track);
            let _ = audio.play_music(track);
        }
    }

    /// Steps input/camera/picking, actors, chunk streaming, sky/weather, `.msa` structures, shadows, drops, and fauna.
    #[allow(clippy::too_many_arguments)]
    pub fn step_frame(
        &mut self,
        snap: &UiInputSnapshot,
        viewport_wh: [u32; 2],
        vfs: &AssetVfs,
        tc: &mut GpuTextureCache,
        gpu_2d: GpuUploadCtx<'_>,
        now_ms: u32,
        audio: &mut AudioEngine,
    ) {
        let dt_ms = now_ms.wrapping_sub(self.last_step_ms).min(250);
        self.last_step_ms = now_ms;
        let (vw, vh) = (viewport_wh[0].max(1) as f32, viewport_wh[1].max(1) as f32);
        self.camera.set_viewport_size(vw, vh);
        if snap.keys_pressed.contains(&b'V') {
            let _ = self.camera.cycle_preset(self.dungeon_zone != 0);
        }
        if snap.keys_pressed.contains(&b'R') {
            self.camera.set_quarter_view(!self.camera.quarter_view);
        }
        let (dx, dy) = if snap.right_down {
            (snap.mouse_dx, snap.mouse_dy)
        } else {
            (0, 0)
        };
        if dx != 0 || dy != 0 || snap.wheel_delta != 0 {
            self.camera.orbit_and_zoom(dx, dy, snap.wheel_delta);
        }
        let (mx, my) = (snap.cursor_x as f32, snap.cursor_y as f32);
        let (ro, rd) = self.camera.unproject_pick_ray(mx, my, vw, vh);
        let (ray, my_g) = (Ray3D::new(ro, rd), self.actors.local_actor().map_or(0, |a| a.guild));
        self.hovered_actor = self.actors.pick_hovered_actor(&ray, my_g, self.in_town);
        self.hovered_drop_id = self.env_entities.pick_ground_drop(&ray);
        self.hovered_gate_idx = self
            .world_objects
            .as_ref()
            .and_then(|w| w.ray_pick_locked_gate(ray.origin, ray.dir));
        if let Some(c) = &self.terrain.center {
            self.last_ground_pick = self
                .camera
                .pick_ground_tile(c, mx, my, vw, vh, false, self.last_ground_pick.0);
        }
        if snap.left_just_pressed {
            self.handle_left_click(now_ms, audio);
        }
        let [lx, _, lz] = self.actors.local_actor().map_or([0.0; 3], |a| a.world_pos);
        self.stream_chunk_if_needed(lx, lz, vfs, tc, gpu_2d);
        self.sync_zone_and_bgm(lx as i32, lz as i32, audio);
        self.refresh_world_and_entities(viewport_wh, now_ms, dt_ms, audio);
        self.warm_visible_3d_assets(vfs, tc, gpu_2d, now_ms);
    }

    fn handle_left_click(&mut self, now_ms: u32, audio: &mut AudioEngine) {
        if let (Some(gi), Some(w)) = (self.hovered_gate_idx, self.world_objects.as_mut()) {
            if w.set_gate_state(gi, GATE_STATE_OPENING, now_ms) == Some(true) {
                let _ = audio.play_sfx(57, 0.0, 0, u64::from(now_ms));
            }
            return;
        }
        if self.hovered_actor.is_some() || self.hovered_drop_id.is_some() || !self.last_ground_pick.1 {
            return;
        }
        let Some(me) = self.actors.local_actor() else { return };
        let (px, py) = (me.world_pos[0] as i16, me.world_pos[2] as i16);
        let (tx, ty) = (self.last_ground_pick.0[0] as i16, self.last_ground_pick.0[2] as i16);
        let mut pkt = new_wire_pkt(52, OPCODE_ACTION_MOVE, me.id.0, now_ms);
        pkt[12..14].copy_from_slice(&px.to_le_bytes());
        pkt[14..16].copy_from_slice(&py.to_le_bytes());
        pkt[16..20].copy_from_slice(&(me.move_state.max_speed as i32).max(3).to_le_bytes());
        pkt[48..50].copy_from_slice(&tx.to_le_bytes());
        pkt[50..52].copy_from_slice(&ty.to_le_bytes());
        let gh = sample_h(&self.terrain, f32::from(px), f32::from(py));
        let ctx = FieldPacketCtx {
            look: LookTableView::Soa(&self.look_soa, &self.item_soa),
            ani: &self.ani_sound,
            grid: self.height_grid(),
            height_buf: &self.height_buf,
            now_ms,
            ground_h: gh,
        };
        let _ = self.actors.on_packet(&pkt, &ctx);
        self.out_pkts.push(pkt);
    }

    pub(crate) fn refresh_world_and_entities(
        &mut self,
        viewport_wh: [u32; 2],
        now_ms: u32,
        dt_ms: u32,
        audio: &mut AudioEngine,
    ) {
        let [lx, ly, lz] = self.actors.local_actor().map_or(self.camera.focus_pos, |a| a.world_pos);
        let in_w = self
            .terrain
            .center
            .as_ref()
            .is_some_and(|c| is_in_water([lx, lz], ly, &c.seas).is_some());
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
            .step_frame(&ctx, 0, [in_w, self.in_town], |x, z| sample_h(trn, x, z));
        for &s in &rep.sfx_to_play {
            let _ = audio.play_sfx(s.max(0) as usize, 0.0, 0, u64::from(now_ms));
        }
        self.last_actor_report = rep;
        let focus = self.actors.local_actor().map_or([lx, ly, lz], |a| a.world_pos);
        self.camera.set_focus_pos(focus);
        let cell = (focus[2] as usize / 4)
            .saturating_mul(1024)
            .saturating_add(focus[0] as usize / 4);
        self.open_house = self.attr_map.get(cell).is_some_and(|&a| (a & ATTR_ROOF_MASK) != 0);

        let (vm, eye) = (self.camera.view_matrix(), self.camera.eye_pos());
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
            cam_in_water: in_w,
            viewport_wh,
            ..Default::default()
        };
        let weather = self.sky_weather.step_frame(&w_in, Some(&self.attr_map));
        let light_rgb = [
            weather.sky.light_rgba[0],
            weather.sky.light_rgba[1],
            weather.sky.light_rgba[2],
        ];
        if let Some(w_objs) = self.world_objects.as_mut() {
            let fs_in = FieldSceneStepInput {
                server_time_ms: now_ms,
                focus_pos: [focus[0], focus[2]],
                camera_pos: eye,
                open_house: self.open_house,
                dungeon_zone: self.dungeon_zone,
                war_clan: 0,
                spring_tree: false,
                light_rgb,
                back_light_rgb: weather.sky.back_light_rgb,
            };
            let (cam, msa) = (&self.camera, &self.msa_cache);
            let so = w_objs.step_and_collect_draws(
                &fs_in,
                Some(&mut self.attr_map),
                |id| msa.get(id).map_or(3.0, |m| m.bounds.radius.max(1.5)),
                |c, r| cam.sphere_in_frustum(c, r),
            );
            for &s in &so.triggered_sounds {
                let _ = audio.play_sfx(s.max(0) as usize, 0.0, 0, u64::from(now_ms));
            }
            self.last_world_step = so;
        }
        let trn = &self.terrain;
        self.env_entities
            .rebuild_actor_shadows_and_auras(self.actors.iter(), now_ms, self.dungeon_zone, |x, z| {
                sample_h(trn, x, z)
            });
        self.env_entities
            .step_ground_drops(now_ms, (dt_ms as f32) * 0.001, self.hovered_drop_id, light_rgb);
        self.env_entities.step_ambient_fauna(now_ms, dt_ms, eye);
        self.last_terrain_mesh = self.terrain.build_visible_mesh(&self.camera, SCENE_TYPE_FIELD, now_ms);
        self.last_weather = Some(weather);
    }

    /// Emits 2D projected actor overhead HUDs, ground drop tags, and the top-right minimap coordinate bar.
    pub fn emit_draw_primitives(&self, viewport_wh: [u32; 2], out: &mut Vec<UiDrawPrimitive>) {
        let (vw, vh) = (viewport_wh[0].max(1) as f32, viewport_wh[1].max(1) as f32);
        for hud in &self.last_actor_report.overhead_huds {
            if let Some([sx, sy, nz]) = self.camera.project_world_to_screen(hud.world_head_xyz, vw, vh)
                && (0.0..=1.0).contains(&nz)
            {
                hud.emit_2d_primitives([sx, sy], out);
            }
        }
        for d in &self.env_entities.ground_drops {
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
        let [fx, _, fz] = self.camera.focus_pos;
        let mm = ScreenRect::new((vw - 140.0).max(8.0), 8.0, 132.0, 20.0);
        out.push(UiDrawPrimitive::SolidRect {
            dst_rect: mm,
            color_argb: 0xAA10_1824,
        });
        out.push(UiDrawPrimitive::TextLabel {
            dst_rect: mm,
            text_cp1252: format!("X:{} Y:{}", fx as i32, fz as i32).into_bytes(),
            color_argb: 0xFFFF_E8AA,
            shadow: true,
            align: TextAlign::Center,
            check_zero: false,
        });
    }
}
