//! Wave 19 Gameplay UI, `C.C` tactical combat, 3D world click/hotkey routing, `CombatVfxEvent` ->
//! `VfxSceneManager` bridge, and 2D HUD + `ItemIcon` grids + `TooltipPanel` + `TMFont3` batcher
//! integration for [`super::field_3d::FieldScene3D`].

#![forbid(unsafe_code)]

use tmclient_assets::tex_policy::TextureCategory;
use tmclient_assets::tex_set_atlas::UiTextureAtlas;
use tmclient_scene::item_look_soa::LookTableView;
use tmclient_ui::cc_macro::CHAT_BACKDROP_COLORS;
use tmclient_ui::player_menu::{PeerSnapshot, PlayerMenuContext};
use tmclient_world::GATE_STATE_OPENING;

use super::field_3d::{FieldScene3D, sample_h};
use super::new_wire_pkt;
use crate::{
    audio::AudioEngine,
    bootstrap::ClientBootstrapData,
    bridge_2d::{BatchRenderCtx, translate_primitives_to_batcher},
    clock_input::UiInputSnapshot,
    entities_render::{ActorId, FieldPacketCtx, Ray3D, actors_arena::OPCODE_ACTION_MOVE},
    gpu::{GpuTextureCache, textures::GpuUploadCtx},
    hud::{CombatStepEnv, CombatVfxEvent, GameplayUiCapture},
    try_upload_vfs_categorized_tex,
    ui_render::DrawBatcher2D,
    vfs::AssetVfs,
    vfx_render::{
        ArrowSpawnSpec, EffectFamily19, EffectSpawnSpec, FloatingDamageKind, SkillCastRequest, SwSwingSpawnSpec,
        VisualSkill24,
    },
    widgets::{ScreenRect, UiDrawPrimitive},
};

const PLAYER_MENU_ACTIONS: [(u32, u32); 5] = [(641, 0), (643, 0), (644, 0), (639, 0x26D), (642, 0)];

impl FieldScene3D {
    /// Applies Tab 4 (`QolVisualAudioSettings`) camera, chat-backdrop, weather, and audio settings.
    pub(crate) fn apply_qol_visual_audio(&mut self, prev_cam_mode: i32, prev_bg_step: u8, audio: &mut AudioEngine) {
        let in_dng = self.dungeon_zone != 0;
        if self.ui.visual_audio.camera_cycle_requested {
            self.ui.visual_audio.camera_cycle_requested = false;
            self.ui.visual_audio.visual.camera_mode = self.camera.cycle_preset(in_dng).new_mode;
        } else if self.ui.visual_audio.visual.camera_mode != prev_cam_mode {
            let want = self.ui.visual_audio.visual.camera_mode;
            for _ in 0..3 {
                if self.camera.camera_mode == want {
                    break;
                }
                let _ = self.camera.cycle_preset(in_dng);
            }
            self.ui.visual_audio.visual.camera_mode = self.camera.camera_mode;
        }
        if self.ui.visual_audio.visual.chat_backdrop_step != prev_bg_step {
            let step = self.ui.visual_audio.visual.chat_backdrop_step;
            self.ui.hud.chat.visual_opts.chat_backdrop_step = step;
            let idx = usize::from(step.saturating_sub(1)) % CHAT_BACKDROP_COLORS.len();
            self.ui.hud.chat.backdrop_color_argb = CHAT_BACKDROP_COLORS[idx];
        }
        let wc = if self.ui.visual_audio.weather_enabled {
            self.ui.hud.bars.weather
        } else {
            0
        };
        self.sky_weather.set_precipitation(wc == 1, wc == 2, 1.0);
        let mut acfg = *audio.config();
        acfg.sfx_enabled = !self.ui.visual_audio.sfx_muted;
        acfg.bgm_enabled = !self.ui.visual_audio.bgm_muted;
        acfg.sfx_gain = self.ui.visual_audio.sfx_volume.clamp(0.0, 1.0);
        acfg.bgm_gain = self.ui.visual_audio.bgm_volume.clamp(0.0, 1.0);
        if acfg != *audio.config() {
            audio.set_config(acfg);
        }
    }

    /// Steps 3D camera hotkeys/orbit, ray-picking, player context menu, world clicks, and `FieldCombatController`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn step_world_input_and_combat(
        &mut self,
        raw_snap: &UiInputSnapshot,
        mut s3: UiInputSnapshot,
        cap: GameplayUiCapture,
        viewport_wh: [u32; 2],
        boot: &ClientBootstrapData,
        now_ms: u32,
        audio: &mut AudioEngine,
    ) {
        let (vw, vh) = (viewport_wh[0].max(1) as f32, viewport_wh[1].max(1) as f32);
        let (mx, my) = (raw_snap.cursor_x as f32, raw_snap.cursor_y as f32);
        if !cap.qol_pointer && self.ui.hud.chat.player_menu.visible && raw_snap.left_just_pressed {
            self.handle_player_menu_click(mx, my, boot);
        }
        if !cap.qol_keyboard && !cap.hud_keyboard {
            if s3.keys_pressed.contains(&b'V') {
                self.ui.visual_audio.visual.camera_mode = self.camera.cycle_preset(self.dungeon_zone != 0).new_mode;
            }
            if s3.keys_pressed.contains(&b'R') {
                self.camera.set_quarter_view(!self.camera.quarter_view);
            }
        }
        if !cap.qol_pointer {
            let (dx, dy) = if raw_snap.right_down {
                (raw_snap.mouse_dx, raw_snap.mouse_dy)
            } else {
                (0, 0)
            };
            if dx != 0 || dy != 0 || s3.wheel_delta != 0 {
                self.camera.orbit_and_zoom(dx, dy, s3.wheel_delta);
            }
        }
        if !cap.qol_pointer && !cap.hud_or_grid_mouse {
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
        } else {
            (self.hovered_actor, self.hovered_drop_id, self.hovered_gate_idx) = (None, None, None);
        }

        if s3.left_just_pressed && self.ui.drag_trade.dragged.is_some() {
            s3.left_just_pressed = false;
            if self.last_ground_pick.1 {
                let gxy = [
                    self.last_ground_pick.0[0].max(0.0) as u16,
                    self.last_ground_pick.0[2].max(0.0) as u16,
                ];
                let _ = self.ui.try_drop_dragged_to_ground(gxy, boot, now_ms);
            }
        }
        if s3.right_just_pressed
            && let Some((aid, _)) = self.hovered_actor
            && (1..1000).contains(&aid.0)
            && (s3.ctrl || self.in_town)
            && let Some(pa) = self.actors.get(aid).filter(|a| !a.is_trade_mannequin)
        {
            let peer = PeerSnapshot {
                id: u32::from(aid.0),
                pos_x: pa.world_pos[0] as i32,
                pos_y: pa.world_pos[2] as i32,
                guild: pa.guild,
                guild_level: 0,
                in_party: pa.is_party,
            };
            self.ui.hud.chat.open_player_menu(peer, &pa.name, mx, my);
            s3.right_just_pressed = false;
        }
        if s3.left_just_pressed {
            if let (Some(gi), Some(w)) = (self.hovered_gate_idx, self.world_objects.as_mut()) {
                if w.set_gate_state(gi, GATE_STATE_OPENING, now_ms) == Some(true) {
                    let _ = audio.play_sfx(57, 0.0, 0, u64::from(now_ms));
                }
                s3.left_just_pressed = false;
            } else if let Some((aid, _)) = self.hovered_actor
                && self
                    .actors
                    .get(aid)
                    .is_some_and(|a| aid.0 >= 1000 && (a.score.merchant & 0x0F) != 0)
            {
                self.ui
                    .hud
                    .panels
                    .request_npc_shop(aid.0, &mut self.ui.hud.outbound_packets);
                s3.left_just_pressed = false;
            } else if self.hovered_actor.is_none() && self.hovered_drop_id.is_none() && self.last_ground_pick.1 {
                self.emit_local_ground_move(now_ms);
                s3.left_just_pressed = false;
            }
        }

        let grid = self.height_grid();
        let c_env = CombatStepEnv {
            actors: &self.actors,
            drops: &self.env_entities.ground_drops,
            hovered_actor: self.hovered_actor.map(|(id, _)| id),
            hovered_drop_id: self.hovered_drop_id,
            aim_xz: [self.last_ground_pick.0[0], self.last_ground_pick.0[2]],
            server_time_ms: now_ms,
            mob: &self.ui.hud.bars.mob_state.mob,
            items: &boot.items,
            item_soa: Some(&boot.item_soa),
            spells: &boot.spells,
            height_grid: grid,
            height_buf: &self.height_buf,
        };
        self.ui.combat.step_tick(&s3, &mut self.ui.hud.bars.cc_macro, &c_env);
        if self.ui.hud.bars.select_short_skill != self.ui.combat.scene.select_short_skill {
            self.ui.hud.bars.select_short_skill = self.ui.combat.scene.select_short_skill;
            self.ui
                .hud
                .bars
                .skill_grids
                .update_belts(&self.ui.hud.bars.short_skills, self.ui.hud.bars.select_short_skill);
        }
        let vfx_evs = self.ui.combat.drain_vfx_events();
        self.route_combat_vfx_events(&vfx_evs, now_ms, audio);

        let my_id = self.entered.client_id;
        for pkt in self.ui.take_outbound_packets() {
            if pkt.len() >= 52 && u16::from_le_bytes([pkt[4], pkt[5]]) == OPCODE_ACTION_MOVE {
                let px = f32::from(i16::from_le_bytes([pkt[12], pkt[13]]));
                let py = f32::from(i16::from_le_bytes([pkt[14], pkt[15]]));
                let ctx = FieldPacketCtx {
                    look: LookTableView::Soa(&self.look_soa, &self.item_soa),
                    ani: &self.ani_sound,
                    grid,
                    height_buf: &self.height_buf,
                    now_ms,
                    ground_h: sample_h(&self.terrain, px, py),
                };
                if u16::from_le_bytes([pkt[6], pkt[7]]) == my_id {
                    let _ = self.actors.on_packet(&pkt, &ctx);
                }
            }
            self.out_pkts.push(pkt);
        }
    }

    #[rustfmt::skip]
    fn handle_player_menu_click(&mut self, mx: f32, my: f32, boot: &ClientBootstrapData) {
        let [px, py] = self.ui.hud.chat.player_menu.anchor_xy;
        let rect = ScreenRect::new(px, py, 112.0, 100.0);
        if !rect.contains(mx, my) { self.ui.hud.chat.player_menu.visible = false; return; }
        let row = (((my - py) / 20.0).floor() as usize).min(PLAYER_MENU_ACTIONS.len() - 1);
        let Some(peer) = self.ui.hud.chat.player_menu.peer else { return };
        let my_name = self.ui.hud.bars.mob_state.mob_name;
        let sc = &self.ui.hud.bars.mob_state.mob.current_score;
        let (hp_u16, mhp_u16) = (sc.hp.clamp(0, 65_535) as u16, sc.max_hp.clamp(0, 65_535) as u16);
        let ctx = PlayerMenuContext {
            my_id: self.ui.hud.client_id, my_pos_x: self.ui.hud.bars.pos_xy[0], my_pos_y: self.ui.hud.bars.pos_xy[1],
            my_dead: sc.hp <= 0, my_skin_mesh_type: 0, my_level: sc.level, my_hp: hp_u16, my_max_hp: mhp_u16,
            my_name: &my_name, my_guild: self.ui.hud.guild, my_guild_level: self.ui.hud.guild_level,
            my_coin: self.ui.hud.bars.mob_state.coin, op_id: peer.id, max_cam_len: self.camera.max_cam_len,
            party_slot0_pending: false, trade_panel_visible: self.ui.hud.panels.visible_mask != 0,
            msgbox_visible: self.ui.hud.chat.msgbox.visible, peer: Some(peer), op_human: Some(peer),
        };
        let _ = self.ui.hud.chat.dispatch_player_menu(PLAYER_MENU_ACTIONS[row], &mut self.ui.hud.panels.trade, &ctx, &boot.strdef, &mut self.ui.hud.outbound_packets);
    }

    fn emit_local_ground_move(&mut self, now_ms: u32) {
        let Some(me) = self.actors.local_actor() else { return };
        let (px, py) = (me.world_pos[0] as i16, me.world_pos[2] as i16);
        let (tx, ty) = (self.last_ground_pick.0[0] as i16, self.last_ground_pick.0[2] as i16);
        let mut pkt = new_wire_pkt(52, OPCODE_ACTION_MOVE, me.id.0, now_ms);
        pkt[12..14].copy_from_slice(&px.to_le_bytes());
        pkt[14..16].copy_from_slice(&py.to_le_bytes());
        pkt[16..20].copy_from_slice(&(me.move_state.max_speed as i32).max(3).to_le_bytes());
        pkt[48..50].copy_from_slice(&tx.to_le_bytes());
        pkt[50..52].copy_from_slice(&ty.to_le_bytes());
        let ctx = FieldPacketCtx {
            look: LookTableView::Soa(&self.look_soa, &self.item_soa),
            ani: &self.ani_sound,
            grid: self.height_grid(),
            height_buf: &self.height_buf,
            now_ms,
            ground_h: sample_h(&self.terrain, f32::from(px), f32::from(py)),
        };
        let _ = self.actors.on_packet(&pkt, &ctx);
        self.out_pkts.push(pkt);
    }

    /// Routes [`CombatVfxEvent`]s from [`crate::hud::FieldCombatController`] into [`crate::vfx_render::VfxSceneManager`].
    #[rustfmt::skip]
    pub fn route_combat_vfx_events(&mut self, events: &[CombatVfxEvent], now_ms: u32, audio: &mut AudioEngine) {
        for ev in events {
            match *ev {
                CombatVfxEvent::SkillCast { attacker_id, primary_target_id, skill_index, skill_parm, origin_xz, target_xz } => {
                    let start = self.actors.get(ActorId(attacker_id)).map_or([origin_xz[0], sample_h(&self.terrain, origin_xz[0], origin_xz[1]) + 1.0, origin_xz[1]], |a| a.world_pos);
                    let target = (primary_target_id != 0).then(|| self.actors.get(ActorId(primary_target_id)).map(|a| a.world_pos)).flatten().unwrap_or([target_xz[0], sample_h(&self.terrain, target_xz[0], target_xz[1]) + 1.0, target_xz[1]]);
                    let rep = self.vfx.skills.cast_skill(SkillCastRequest { skill: VisualSkill24::from_skill_index(skill_index), level: i32::from(skill_parm).max(0), start_pos: start, target_pos: target, caster_id: Some(attacker_id), target_id: (primary_target_id != 0).then_some(primary_target_id), owner_xy: [start[0], start[2]], owner_height: start[1], start_ms: now_ms, fps: 60.0 }, &mut self.vfx.effects);
                    let _ = self.vfx.effects.spawn_effect(EffectSpawnSpec::new(EffectFamily19::EffectStart, start, 0xFFFF_DD88, [now_ms, 550]).with_sub_type(2));
                    for s in rep.sfx_ids { let _ = audio.play_sfx(s.max(0) as usize, 0.0, 0, u64::from(now_ms)); }
                }
                CombatVfxEvent::MeleeSwing { attacker_id, target_id, swing_tex_index, .. } => {
                    let start = self.actors.get(ActorId(attacker_id)).map_or(self.camera.focus_pos, |a| a.world_pos);
                    let target = self.actors.get(ActorId(target_id)).map_or(start, |a| a.world_pos);
                    if (target[0] - start[0]).powi(2) + (target[2] - start[2]).powi(2) > 9.0 {
                        let _ = self.vfx.effects.spawn_arrow(ArrowSpawnSpec { start_pos: [start[0], start[1] + 1.1, start[2]], target_pos: [target[0], target[1] + 1.0, target[2]], arc_height: 0.8, proj_type: 151, level: 1, start_ms: now_ms });
                        let _ = audio.play_sfx(152, 0.0, 0, u64::from(now_ms));
                    }
                    let sw = self.vfx.effects.spawn_sw_swing(SwSwingSpawnSpec { owner_id: Some(attacker_id), start_ms: now_ms, effect_tex_idx: swing_tex_index.map(|t| t as usize).or(Some(3)), ..Default::default() });
                    for step in [0.0_f32, 0.35, 0.7, 1.05] {
                        let (s, c) = step.sin_cos();
                        self.vfx.effects.push_swing_sample(sw, [start[0] + c * 0.4, start[1] + 1.0, start[2] + s * 0.4], [start[0] + c * 1.7, start[1] + 1.3, start[2] + s * 1.7]);
                    }
                    let _ = audio.play_sfx(151, 0.0, 0, u64::from(now_ms));
                }
                CombatVfxEvent::DamagePop { damage, is_critical, skill_index, world_xyz, .. } => {
                    let kind = if damage < -1 { FloatingDamageKind::Heal } else if damage <= 0 { FloatingDamageKind::Miss } else if is_critical { FloatingDamageKind::Critical } else if skill_index >= 0 { FloatingDamageKind::MagicHit } else { FloatingDamageKind::NormalHit };
                    self.vfx.damage_numbers.spawn_damage([world_xyz[0], world_xyz[1] + 2.0, world_xyz[2]], damage, kind, 0, now_ms);
                }
            }
        }
    }

    pub(crate) fn step_vfx_and_warm(
        &mut self,
        viewport_wh: [u32; 2],
        (dt_ms, now_ms): (u32, u32),
        vfs: &AssetVfs,
        tc: &mut GpuTextureCache,
        gpu: GpuUploadCtx<'_>,
        audio: &mut AudioEngine,
    ) {
        let vp = [viewport_wh[0].max(1) as f32, viewport_wh[1].max(1) as f32];
        let dt_s = (dt_ms.max(1) as f32) * 0.001;
        let actors = &self.actors;
        let vfx_out = self
            .vfx
            .step_frame(now_ms, dt_s, &self.camera, vp, Some(tc.ui_atlas()), |id| {
                actors.get(ActorId(id)).map(|a| a.world_pos)
            });
        for &s in &vfx_out.sfx_ids {
            let _ = audio.play_sfx(s.max(0) as usize, 0.0, 0, u64::from(now_ms));
        }
        for b in &vfx_out.batches {
            if let Some(ti) = b.effect_tex_idx {
                let _ = try_upload_vfs_categorized_tex(tc, Some(vfs), gpu, TextureCategory::Effect, ti, now_ms);
            }
        }
        self.last_vfx_frame = vfx_out;
    }

    /// Emits all 3D-projected nameplates, drop tags, `TMFont3` damage numbers, HUD bars/chat/panels,
    /// `ItemIcon` sheets, dragged cursor overlay, and 14-line `TooltipPanel` into `batcher`.
    pub fn emit_and_batch_field_2d(
        &mut self,
        viewport_wh: [u32; 2],
        out_prims: &mut Vec<UiDrawPrimitive>,
        batcher: &mut DrawBatcher2D,
        rc: &mut BatchRenderCtx<'_>,
    ) {
        self.emit_world_2d_overlays(viewport_wh, out_prims);
        out_prims.extend_from_slice(&self.last_vfx_frame.ui_primitives);
        let atlas: UiTextureAtlas = rc.cache.ui_atlas().clone();
        self.ui.hud.emit_draw_primitives(&atlas, viewport_wh, out_prims);
        batcher.set_layer(0);
        translate_primitives_to_batcher(out_prims, batcher, rc);
        self.ui
            .emit_grids_and_tooltips_to_batcher(viewport_wh, batcher, rc, out_prims);
    }
}
