//! Wave 19 Gameplay UI, `C.C` tactical combat, 3D world click/hotkey routing, `CombatVfxEvent` ->
//! `VfxSceneManager` bridge, and 2D HUD + `ItemIcon` grids + `TooltipPanel` + `TMFont3` batcher
//! integration for [`super::field_3d::FieldScene3D`].

#![forbid(unsafe_code)]

use tmclient_assets::tex_policy::TextureCategory;
use tmclient_assets::tex_set_atlas::UiTextureAtlas;
use tmclient_combat::movement::{mob_move, mob_stop};
use tmclient_common::combat::get_speed;
use tmclient_entities::motion_fsm::MOTION_ATTACK01;
use tmclient_scene::human_get_route::{GetRouteState, OccupiedTile, plan_get_route};
use tmclient_scene::human_route::{IVec2, Vec2f};
use tmclient_scene::item_look_soa::LookTableView;
use tmclient_ui::cc_macro::CHAT_BACKDROP_COLORS;
use tmclient_ui::field_input_router::NPC_CLICK_LOCK_MS;
use tmclient_ui::key_tracker::{CameraStepInput, ESCENE_FIELD, step_camera_orbit_and_zoom};
use tmclient_ui::panel_coordinator::{
    PNL_AUTOTRADE, PNL_CARGO, PNL_MISSION, PNL_MRMIX, PNL_SHOP, PNL_TRADE, StationPanelKind,
};
use tmclient_ui::player_menu::{PeerSnapshot, PlayerMenuContext};
use tmclient_ui::wire_packets::{
    MSG_CHALLENGE_OPCODE, MSG_QUEST_OPCODE, MSG_REQ_TRADE_LIST_OPCODE, encode_std_parm, encode_std_parm2,
};
use tmclient_world::GATE_STATE_OPENING;

use super::field_3d::{FieldScene3D, sample_h};
use crate::{
    audio::AudioEngine,
    bootstrap::ClientBootstrapData,
    bridge_2d::{BatchRenderCtx, translate_primitives_to_batcher},
    clock_input::UiInputSnapshot,
    entities_render::{
        ActorId, FieldActor, FieldPacketCtx, Ray3D,
        actors_arena::{OPCODE_ACTION_MOVE, OPCODE_ACTION_STOP},
    },
    gpu::{GpuTextureCache, textures::GpuUploadCtx},
    hud::{
        CombatStepEnv, CombatVfxEvent, GameplayUiCapture, GridContainerId, chat_modals::ChatTab,
        panels_mix::CombineNpcStation,
    },
    try_upload_vfs_categorized_tex,
    ui_render::DrawBatcher2D,
    vfs::AssetVfs,
    vfx_render::{
        ArrowSpawnSpec, EffectFamily19, EffectSpawnSpec, FloatingDamageKind, SkillCastRequest, SwSwingSpawnSpec,
        VisualSkill24,
    },
    widgets::{ScreenRect, UiDrawPrimitive},
};

const PLAYER_MENU_ACTIONS: [(u32, u32); 5] = [(641, 0), (643, 0), (644, 0), (620, 0), (642, 0)];
const DUEL_SUBMENU_ACTIONS: [(u32, u32); 4] = [(639, 0), (639, 0x26D), (639, 0x26E), (639, 0x26F)];
const GUILD_SUBMENU_ACTIONS: [(u32, u32); 5] = [(912, 0), (913, 0), (817, 0), (862, 0), (816, 0)];

impl FieldScene3D {
    /// Applies Tab 4 (`QolVisualAudioSettings`) camera, chat-backdrop, weather, and audio settings.
    pub(crate) fn apply_qol_visual_audio(&mut self, prev_cam_mode: i32, prev_bg_step: u8, audio: &mut AudioEngine) {
        let in_dng = self.dungeon_zone != 0;
        if self.ui.visual_audio.camera_cycle_requested {
            self.ui.visual_audio.camera_cycle_requested = false;
            self.ui.visual_audio.visual.camera_mode = self.camera.cycle_preset(in_dng).new_mode;
            self.cam_back_angles = [self.camera.horizon_angle, self.camera.vertical_angle];
            self.cam_want_length = self.camera.sight_length;
        } else if self.ui.visual_audio.visual.camera_mode != prev_cam_mode {
            let want = self.ui.visual_audio.visual.camera_mode;
            for _ in 0..3 {
                if self.camera.camera_mode == want {
                    break;
                }
                let _ = self.camera.cycle_preset(in_dng);
            }
            self.ui.visual_audio.visual.camera_mode = self.camera.camera_mode;
            self.cam_back_angles = [self.camera.horizon_angle, self.camera.vertical_angle];
            self.cam_want_length = self.camera.sight_length;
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
        self.sky_weather
            .set_precipitation(wc == 1, matches!(wc, 2 | 3), if wc == 3 { 1.6 } else { 1.0 });
        let mut acfg = *audio.config();
        acfg.sfx_enabled = !self.ui.visual_audio.sfx_muted;
        acfg.bgm_enabled = !self.ui.visual_audio.bgm_muted;
        acfg.sfx_gain = self.ui.visual_audio.sfx_volume.clamp(0.0, 1.0);
        acfg.bgm_gain = self.ui.visual_audio.bgm_volume.clamp(0.0, 1.0);
        if acfg != *audio.config() {
            let unmuted_bgm = acfg.bgm_enabled && !audio.config().bgm_enabled;
            audio.set_config(acfg);
            if unmuted_bgm {
                self.current_bgm_track = None;
            }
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
        // `D5-06`: Minimap LMB click-to-walk & RMB zoom toggle (`0.6x` <-> `1.5x`).
        if !cap.qol_pointer && self.ui.hud.minimap_visible {
            let mm_x = (vw - 138.0).max(8.0);
            if ScreenRect::new(mm_x, 30.0, 128.0, 128.0).contains(mx, my) {
                if raw_snap.right_just_pressed {
                    self.ui.hud.minimap_zoom = if self.ui.hud.minimap_zoom > 1.0 { 0.6 } else { 1.5 };
                } else if raw_snap.left_just_pressed {
                    let tiles_half = 64.0 * self.ui.hud.minimap_zoom.clamp(0.4, 2.0);
                    let rx = ((mx - (mm_x + 64.0)) / 60.0) * tiles_half;
                    let rz = (((30.0 + 64.0) - my) / 60.0) * tiles_half;
                    let (s45, c45) = core::f32::consts::FRAC_PI_4.sin_cos();
                    let dx = rx * c45 - rz * s45;
                    let dz = rx * s45 + rz * c45;
                    let [fx, _, fz] = self.camera.focus_pos;
                    let target = [
                        (fx + dx).round().clamp(1.0, 4094.0) as i32,
                        (fz + dz).round().clamp(1.0, 4094.0) as i32,
                    ];
                    let _ = self.trigger_local_get_route(target, 0, now_ms);
                }
            }
        }
        if !cap.qol_keyboard && !cap.hud_keyboard && core::mem::take(&mut self.ui.hud.camera_cycle_requested) {
            // `TMFieldScene_Input.cpp`: `Tab` (`0x09`) cycles camera view presets (`V`/`R` stay free for Mount/QuickSlot).
            self.ui.visual_audio.visual.camera_mode = self.camera.cycle_preset(self.dungeon_zone != 0).new_mode;
            self.cam_back_angles = [self.camera.horizon_angle, self.camera.vertical_angle];
            self.cam_want_length = self.camera.sight_length;
        }
        if !cap.qol_keyboard && !cap.hud_keyboard && core::mem::take(&mut self.ui.hud.auto_run_toggle_requested) {
            self.auto_run = !self.auto_run;
        }
        self.pk_enabled = self.ui.hud.pk_enabled;
        let suppress_rmb_action = self.step_camera_controls(raw_snap, &s3, cap, now_ms);
        if suppress_rmb_action {
            s3.right_just_released = false;
        }

        if !cap.qol_pointer && !cap.hud_or_grid_mouse {
            let (ro, rd) = self.camera.unproject_pick_ray(mx, my, vw, vh);
            let (ray, my_g) = (Ray3D::new(ro, rd), self.actors.local_actor().map_or(0, |a| a.guild));
            let active_sk = self.ui.hud.bars.select_short_skill as u8;
            let active_skill_id = if active_sk < 248 { i32::from(active_sk) } else { -1 };
            let has_glasses = self.ui.hud.bars.affect_flags.jewel_glasses != 0;
            self.hovered_actor =
                self.actors
                    .pick_hovered_actor_with_skill(&ray, my_g, self.in_town, active_skill_id, has_glasses);
            self.hovered_drop_id = self.env_entities.pick_ground_drop(&ray);
            self.hovered_gate_idx = self
                .world_objects
                .as_ref()
                .and_then(|w| w.ray_pick_locked_gate(ray.origin, ray.dir));
            self.last_ground_pick = self.pick_ground_across_terrain(mx, my, vw, vh, self.auto_run);
        } else {
            (self.hovered_actor, self.hovered_drop_id, self.hovered_gate_idx) = (None, None, None);
        }

        if s3.left_just_pressed && self.ui.drag_trade.dragged.is_some() {
            s3.left_just_pressed = false;
            self.ground_lmb_held = false;
            if self.last_ground_pick.1 {
                let gxy = [
                    self.last_ground_pick.0[0].max(0.0) as u16,
                    self.last_ground_pick.0[2].max(0.0) as u16,
                ];
                let _ = self.ui.try_drop_dragged_to_ground(gxy, boot, now_ms);
            }
        }
        if s3.right_just_released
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
                guild_level: i16::from(pa.guild_level),
                in_party: pa.is_party,
            };
            self.ui.hud.chat.open_player_menu(peer, &pa.name, mx, my);
            s3.right_just_released = false;
        }
        let is_local_dead = self.ui.hud.bars.mob_state.mob.current_score.hp <= 0
            || self
                .actors
                .local_actor()
                .is_some_and(|a| a.move_state.is_dead || a.death_state.0 != 0);
        if is_local_dead && !self.ui.hud.chat.msgbox.visible {
            let has_skill_99 = self.ui.hud.bars.short_skills.contains(&99_i8)
                || (self.ui.hud.bars.mob_state.mob.learned_skill[0] & (1_u32 << 27)) != 0
                || (self.ui.hud.bars.mob_state.mob.learned_skill[1] & (1_u32 << 3)) != 0;
            if s3.right_just_released && has_skill_99 {
                // `TMFieldScene_Input.cpp:740-754` (`D4-07`): dead RMB with Skill 99 opens Auto-Resurrection MsgBox 99!
                let raw = boot.strdef.get_bytes(99);
                let prompt = if raw.is_empty() {
                    b"Use Auto-Resurrection?".as_slice()
                } else {
                    raw
                };
                self.ui.hud.chat.open_msgbox(99, 0, prompt, None);
                s3.right_just_released = false;
            } else if s3.left_just_pressed {
                // `TMFieldScene_Input.cpp:552-566`: clicking while dead opens Revive-in-town MsgBox (code 11).
                let raw = boot.strdef.get_bytes(27);
                let prompt = if raw.is_empty() {
                    b"Return to town?".as_slice()
                } else {
                    raw
                };
                self.ui.hud.chat.open_msgbox(11, 0, prompt, None);
                self.ground_lmb_held = false;
                self.desired_walk_target = None;
                self.ui.combat.clear_manual_targets();
                s3.left_just_pressed = false;
            }
        }
        if s3.left_just_pressed {
            if let (Some(gi), Some(w)) = (self.hovered_gate_idx, self.world_objects.as_mut()) {
                let gate = w.gates().get(gi).copied();
                let next_state = gate.map_or(GATE_STATE_OPENING, |g| {
                    if g.state == tmclient_world::GATE_STATE_OPEN {
                        tmclient_world::GATE_STATE_CLOSING
                    } else {
                        GATE_STATE_OPENING
                    }
                });
                if w.set_gate_state(gi, next_state, now_ms) == Some(true) {
                    let _ = audio.play_sfx(57, 0.0, 0, u64::from(now_ms));
                }
                if let Some(g) = gate {
                    // `TMFieldScene_Items.cpp:161-166` (`D3-03`): emit `20B 0x0374` (`MSG_UpdateItem`) to server.
                    let mut pkt = crate::scenes::new_wire_pkt(20, 0x0374, self.entered.client_id, now_ms);
                    pkt[12..16].copy_from_slice(&i32::from(g.gate_id).to_le_bytes());
                    pkt[16..18].copy_from_slice(&i16::from(next_state).to_le_bytes());
                    self.out_pkts.push(pkt);
                }
                self.ground_lmb_held = false;
                self.desired_walk_target = None;
                self.ui.combat.clear_manual_targets();
                s3.left_just_pressed = false;
            } else if let Some((aid, _)) = self.hovered_actor
                && self.actors.get(aid).is_some_and(|a| self.is_interactive_npc(a))
            {
                let _ = self.dispatch_npc_click(aid, boot, now_ms);
                self.ground_lmb_held = false;
                self.desired_walk_target = None;
                self.ui.combat.clear_manual_targets();
                s3.left_just_pressed = false;
            } else if self.hovered_actor.is_none() && self.hovered_drop_id.is_none() && self.last_ground_pick.1 {
                let target = [self.last_ground_pick.0[0] as i32, self.last_ground_pick.0[2] as i32];
                self.auto_run = false;
                // `D3-09` (`TMFieldScene_Input.cpp:692-734`): stand up from Sit/Punish motion on ground click!
                if let Some(me) = self.actors.local_actor_mut()
                    && matches!(me.motion, 4 | 5 | 41)
                {
                    me.motion = 1;
                }
                self.ground_lmb_held = true;
                self.ground_lmb_down_ms = now_ms;
                self.desired_walk_target = Some(target);
                self.ui.combat.clear_manual_targets();
                let _ = self.trigger_local_get_route(target, 0, now_ms);
                s3.left_just_pressed = false;
            } else {
                self.ground_lmb_held = false;
                self.desired_walk_target = None;
            }
        } else if self.ground_lmb_held && raw_snap.left_down && !cap.qol_pointer && !cap.hud_or_grid_mouse {
            self.step_held_ground_walk(now_ms);
        }

        if self.ground_lmb_held && (!raw_snap.left_down || raw_snap.left_just_released) {
            self.finish_held_ground_walk(now_ms);
        } else if !self.ground_lmb_held {
            if self.auto_run
                && !is_local_dead
                && let Some(me) = self.actors.local_actor()
            {
                let ang = self.camera.horizon_angle;
                let tx = (me.world_pos[0] + ang.cos() * 10.0).round() as i32;
                let tz = (me.world_pos[2] + ang.sin() * 10.0).round() as i32;
                self.desired_walk_target = Some([tx, tz]);
            }
            self.step_move_continuation(now_ms);
        }

        // Sync world/guild/PK/coin and affect flags (`cant_attk`, `cant_move`, `skill_black`, `dilpunch_jewel`)
        // into `FieldCombatController` before stepping combat.
        let my_sanc = self.actors.local_actor().map_or(0, |a| {
            let s = &a.resolved_equip.sanc_info.sanc;
            i32::from(s[1..=5].iter().all(|&v| v >= 9)) * 9
        });
        let aff = self.ui.hud.bars.affect_flags;
        self.ui.combat.sync_world_and_affect_state(
            self.ui.hud.bars.mob_state.coin,
            self.castle_war,
            self.pk_enabled,
            self.war_guild,
            self.ally_guild,
            my_sanc,
            &aff,
        );
        // `D4-04`, `D4-06`, `D4-15`, `D4-16`: sync auto-attack (`Y`), `auto_skill_num` (`-`), `PNL_INVEN` F1..F4 guard,
        // local affects for `step_game_auto_upkeep`, and QoL loot filter into `FieldCombatController`.
        self.ui.combat.scene.auto_attack = i8::from(self.ui.hud.auto_target_enabled);
        self.ui.combat.scene.auto_skill_num = i32::from(self.ui.hud.auto_skill_num);
        self.ui.combat.inv_open = self.ui.hud.panels.is_visible(tmclient_ui::panel_coordinator::PNL_INVEN);
        self.ui.combat.loot_filter_mask = self
            .ui
            .qol
            .engine
            .loot_enabled
            .then_some(self.ui.qol.engine.loot_category_mask);
        for (dst, src) in self.ui.combat.my_affects.iter_mut().zip(&self.ui.hud.bars.st_affect) {
            *dst = tmclient_scene::human_affects::AffectEntry {
                affect_type: src.affect_type,
                value: src.value,
                level: src.level,
                time: src.time,
            };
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
        // `D4-13` (`TMFieldScene_Combat.cpp:251-256`): Huntress Skill 84 (`Alchemist Mix`) toggles mix panel!
        if core::mem::take(&mut self.ui.combat.scene.toggle_mix_panel) {
            let show = !self.ui.hud.panels.is_visible(tmclient_ui::panel_coordinator::PNL_MRMIX);
            if show {
                let _ = self.ui.hud.panels.open_mix_npc(
                    (0, self.ui.hud.bars.pos_xy[0], self.ui.hud.bars.pos_xy[1]),
                    true,
                    &mut self.ui.hud.outbound_packets,
                );
            } else {
                let _ = self.ui.hud.panels.set_station_panel(
                    tmclient_ui::panel_coordinator::StationPanelKind::MrItemMix,
                    false,
                    &mut self.ui.hud.outbound_packets,
                );
            }
        }
        let (chat_idxs, panel_idx) = self.ui.combat.drain_combat_notices();
        for idx in chat_idxs {
            let txt = boot.strdef.get_bytes(idx);
            if !txt.is_empty() {
                self.ui.hud.chat.append_chat(ChatTab::All, txt, 0xFFFF_AA44, now_ms);
            }
        }
        if let Some((idx, dur)) = panel_idx {
            let txt = boot.strdef.get_bytes(idx);
            if !txt.is_empty() {
                self.ui.hud.chat.panel_notice = Some((txt.to_vec(), now_ms.wrapping_add(dur.max(1_000))));
            }
        }
        let belt_page = usize::from(self.ui.hud.bars.cc_macro.skill_belt_page != 0);
        let cd = self.ui.combat.belt_cooldown_fractions(belt_page, &boot.spells, now_ms);
        self.ui.hud.bars.belt_cooldown_frac = cd;
        self.ui.grids.belt_cooldown_frac = cd;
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
            if pkt.len() >= 52
                && matches!(
                    u16::from_le_bytes([pkt[4], pkt[5]]),
                    OPCODE_ACTION_MOVE | OPCODE_ACTION_STOP
                )
            {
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
                    let _ = self.actors.take_local_action_sync();
                }
            }
            self.out_pkts.push(pkt);
        }
    }

    #[rustfmt::skip]
    fn handle_player_menu_click(&mut self, mx: f32, my: f32, boot: &ClientBootstrapData) {
        let [px, py] = self.ui.hud.chat.player_menu.anchor_xy;
        let main_rect = ScreenRect::new(px, py, 112.0, 120.0);
        let duel_rect = ScreenRect::new(px + 114.0, py + 80.0, 92.0, 80.0);
        let guild_rect = ScreenRect::new(px + 114.0, py + 100.0, 96.0, 100.0);
        let action = if self.ui.hud.chat.player_menu.duel_submenu && duel_rect.contains(mx, my) {
            let row = (((my - (py + 80.0)) / 20.0).floor() as usize).min(DUEL_SUBMENU_ACTIONS.len() - 1);
            DUEL_SUBMENU_ACTIONS[row]
        } else if self.ui.hud.chat.player_menu.guild_submenu && guild_rect.contains(mx, my) {
            let row = (((my - (py + 100.0)) / 20.0).floor() as usize).min(GUILD_SUBMENU_ACTIONS.len() - 1);
            GUILD_SUBMENU_ACTIONS[row]
        } else if main_rect.contains(mx, my) {
            if my < py + 20.0 { return; }
            let row = (((my - (py + 20.0)) / 20.0).floor() as usize).min(PLAYER_MENU_ACTIONS.len() - 1);
            if PLAYER_MENU_ACTIONS[row].0 == 620 {
                self.ui.hud.chat.player_menu.duel_submenu = !self.ui.hud.chat.player_menu.duel_submenu;
                self.ui.hud.chat.player_menu.guild_submenu = false;
                return;
            }
            PLAYER_MENU_ACTIONS[row]
        } else {
            self.ui.hud.chat.player_menu.visible = false;
            return;
        };
        let Some(peer) = self.ui.hud.chat.player_menu.peer else { return };
        let my_name = self.ui.hud.bars.mob_state.mob_name;
        let sc = &self.ui.hud.bars.mob_state.mob.current_score;
        let (hp_u16, mhp_u16) = (sc.hp.clamp(0, 65_535) as u16, sc.max_hp.clamp(0, 65_535) as u16);
        let ctx = PlayerMenuContext {
            my_id: self.ui.hud.client_id, my_pos_x: self.ui.hud.bars.pos_xy[0], my_pos_y: self.ui.hud.bars.pos_xy[1],
            my_dead: sc.hp <= 0, my_skin_mesh_type: 0, my_level: sc.level, my_hp: hp_u16, my_max_hp: mhp_u16,
            my_name: &my_name, my_guild: self.ui.hud.guild, my_guild_level: self.ui.hud.guild_level,
            my_coin: self.ui.hud.bars.mob_state.coin, op_id: peer.id, max_cam_len: self.camera.max_cam_len,
            party_slot0_pending: false, trade_panel_visible: self.ui.hud.panels.is_visible(PNL_TRADE),
            msgbox_visible: self.ui.hud.chat.msgbox.visible, peer: Some(peer), op_human: Some(peer),
        };
        let _ = self.ui.hud.chat.dispatch_player_menu(action, &mut self.ui.hud.panels.trade, &ctx, &boot.strdef, &mut self.ui.hud.outbound_packets);
    }

    /// Drives WYD camera orbit (`MMB`, `Alt+RMB`, and plain `RMB` drag `>= 5px`) and wheel zoom via
    /// `tmclient_ui::key_tracker::step_camera_orbit_and_zoom`. Returns `true` when `right_just_released`
    /// should be suppressed from casting a skill or opening the player menu (dragged or started over UI).
    fn step_camera_controls(
        &mut self,
        raw_snap: &UiInputSnapshot,
        s3: &UiInputSnapshot,
        cap: GameplayUiCapture,
        now_ms: u32,
    ) -> bool {
        let over_ui = cap.qol_pointer || cap.hud_or_grid_mouse;
        if !over_ui {
            if raw_snap.right_just_pressed {
                self.cam_orbit_origin = Some([raw_snap.cursor_x, raw_snap.cursor_y]);
                self.cam_orbit_rmb_dragged = false;
                self.cam_orbit_active_in_world = true;
            }
            if raw_snap.middle_down && !self.cam_orbit_active_in_world {
                self.cam_orbit_active_in_world = true;
            }
        }
        if raw_snap.right_down
            && let Some([ox, oy]) = self.cam_orbit_origin
            && ((raw_snap.cursor_x - ox).abs().max((raw_snap.cursor_y - oy).abs()) >= 5 || raw_snap.alt)
        {
            self.cam_orbit_rmb_dragged = true;
        }
        let orbit_drag = self.cam_orbit_active_in_world
            && (raw_snap.middle_down
                || (raw_snap.alt && raw_snap.right_down)
                || (raw_snap.right_down && self.cam_orbit_rmb_dragged));
        let wheel = if !over_ui && (s3.wheel_delta != 0 || (raw_snap.alt && !raw_snap.right_down)) {
            if raw_snap.mouse_sample.wheel != 0 {
                raw_snap.mouse_sample.wheel
            } else {
                s3.wheel_delta
            }
        } else {
            0
        };
        if orbit_drag || wheel != 0 {
            let (dx, dy) = if raw_snap.mouse_sample.dx != 0 || raw_snap.mouse_sample.dy != 0 {
                (raw_snap.mouse_sample.dx, raw_snap.mouse_sample.dy)
            } else {
                (raw_snap.mouse_dx, raw_snap.mouse_dy)
            };
            let local = self.actors.local_actor();
            let (has_me, mount, con_stat, mount_smt, mount_idx) = match local {
                Some(a) => (
                    1_u8,
                    a.resolved_equip.mount.mounted,
                    i32::from(a.score.con_stat),
                    a.resolved_equip.mount.skin_mesh_type,
                    a.resolved_equip.mount.mount_index,
                ),
                None => (0, 0, 0, 0, 0),
            };
            let inp = CameraStepInput {
                scene_type: ESCENE_FIELD,
                play_demo: -1,
                mount,
                has_my_human: has_me,
                has_ground: u8::from(self.terrain.center.is_some()),
                alt_down: u8::from(raw_snap.alt),
                btn1_down: u8::from(raw_snap.right_down && orbit_drag),
                btn2_down: u8::from(orbit_drag),
                con_stat,
                mount_skin_mesh_type: mount_smt,
                mount_index: mount_idx,
                pad: 0,
                quater_view: i32::from(self.camera.quarter_view),
                earth_level: 0,
                dx,
                dy,
                wheel,
                server_time: now_ms,
                set_time: 0,
                vertical_angle: self.camera.vertical_angle,
                horizon_angle: self.camera.horizon_angle,
                back_vertical_angle: self.cam_back_angles[1],
                back_horizon_angle: self.cam_back_angles[0],
                sight_length: self.camera.sight_length,
                want_length: self.cam_want_length,
                max_cam_len: self.camera.max_cam_len,
            };
            let out = step_camera_orbit_and_zoom(&inp);
            self.camera.vertical_angle = out.vertical_angle;
            self.camera.horizon_angle = out.horizon_angle;
            self.camera.sight_length = out.sight_length;
            self.camera.min_close = out.min_close;
            self.cam_back_angles = [out.back_horizon_angle, out.back_vertical_angle];
            self.cam_want_length = out.want_length;
        }
        let mut suppress_rmb_action = false;
        if raw_snap.right_just_released {
            suppress_rmb_action = self.cam_orbit_rmb_dragged || self.cam_orbit_origin.is_none();
            self.cam_orbit_origin = None;
            self.cam_orbit_rmb_dragged = false;
            if !raw_snap.middle_down {
                self.cam_orbit_active_in_world = false;
            }
        } else if !raw_snap.right_down && !raw_snap.middle_down {
            self.cam_orbit_origin = None;
            self.cam_orbit_rmb_dragged = false;
            self.cam_orbit_active_in_world = false;
        }
        suppress_rmb_action
    }

    /// Ray-picks across `terrain.center` AND all loaded `terrain.neighbors`, preferring hits within
    /// `|focus_y - pick_y| < 4.0` (`D3-08`) and returning the hit closest to the camera eye.
    fn pick_ground_across_terrain(&self, mx: f32, my: f32, vw: f32, vh: f32, auto_run: bool) -> ([f32; 3], bool) {
        let (eye, fy) = (self.camera.eye_pos(), self.camera.focus_pos[1]);
        let mut best_near_y: Option<([f32; 3], f32)> = None;
        let mut best_any: Option<([f32; 3], f32)> = None;
        for ch in core::iter::once(&self.terrain.center)
            .chain(&self.terrain.neighbors)
            .flatten()
        {
            let (pos, ok) = self
                .camera
                .pick_ground_tile(ch, mx, my, vw, vh, auto_run, self.last_ground_pick.0);
            if ok {
                let d2 = (pos[0] - eye[0]).powi(2) + (pos[1] - eye[1]).powi(2) + (pos[2] - eye[2]).powi(2);
                if (pos[1] - fy).abs() < 4.0 && best_near_y.is_none_or(|(_, bd2)| d2 < bd2) {
                    best_near_y = Some((pos, d2));
                }
                if best_any.is_none_or(|(_, bd2)| d2 < bd2) {
                    best_any = Some((pos, d2));
                }
            }
        }
        best_near_y
            .or(best_any)
            .map_or((self.last_ground_pick.0, false), |(p, _)| (p, true))
    }

    /// Runs `TMHuman::GetRoute` (`plan_get_route`) to synthesize a server-valid 52-byte `MSG_Action`
    /// (`effect = 0`, real `speed = get_speed(&score)`, valid 24-byte `route`, <= 12 tiles inside `VIEWGRID`).
    pub fn trigger_local_get_route(&mut self, target: [i32; 2], b_stop: i32, now_ms: u32) -> bool {
        // `D4-10` (`TMFieldScene_Input.cpp:681`): never send movement packets while stunned/rooted (`cant_move`).
        if self.ui.hud.bars.affect_flags.cant_move != 0 {
            return false;
        }
        let Some(me_id) = self.actors.local_actor_id else {
            return false;
        };
        let occupied_tiles: Vec<OccupiedTile> = self
            .actors
            .iter()
            .filter(|a| a.id != me_id && !a.move_state.is_dead && a.death_state.0 == 0)
            .map(|a| {
                let end = a.move_state.route_table[47];
                OccupiedTile {
                    x: end.x as i32,
                    y: end.y as i32,
                    alive: true,
                }
            })
            .collect();
        let grid = self.height_grid();
        let (speed, pos, max_speed, progress_rate, last_route_index, cur_target_pos, mut route_bytes, mut route_table) = {
            let Some(me) = self.actors.local_actor() else {
                return false;
            };
            if me.move_state.is_dead || me.death_state.0 != 0 {
                return false;
            }
            let mut rt = me.move_state.route_table;
            let mut lri = me.move_state.last_route_index;
            if me.move_state.max_route_index == 0 {
                rt[0] = Vec2f {
                    x: me.world_pos[0],
                    y: me.world_pos[2],
                };
                lri = 0;
            }
            let base_spd = get_speed(&me.score);
            let eff_spd = if self.ui.hud.run_mode {
                base_spd
            } else {
                base_spd.min(2)
            };
            (
                eff_spd,
                Vec2f {
                    x: me.world_pos[0],
                    y: me.world_pos[2],
                },
                eff_spd.max(1) as f32,
                me.move_state.progress_rate,
                lri,
                me.move_state.target_pos,
                me.move_state.route_bytes,
                rt,
            )
        };
        let mut last_send_target_pos = IVec2 {
            x: self.ui.combat.caster.last_send_target_pos[0],
            y: self.ui.combat.caster.last_send_target_pos[1],
        };
        let mut last_move_stop = self.ui.combat.caster.last_move_stop;
        let mut old_move_packet_time = self.ui.combat.caster.old_move_packet_time;
        let mut vec_my_next = IVec2 {
            x: self.ui.combat.scene.vec_my_next[0],
            y: self.ui.combat.scene.vec_my_next[1],
        };
        let mut move_stop = self.ui.combat.scene.move_stop;
        let mut last_stop_opcode = self.ui.combat.scene.last_stop_opcode;

        let outcome = {
            let mut st = GetRouteState {
                entity_id: me_id.0,
                is_my_human: true,
                scene_type: 3,
                pos,
                max_speed,
                my_human_speed: speed,
                progress_rate,
                last_route_index,
                route_bytes: &mut route_bytes,
                route_table: &mut route_table,
                cur_target_pos,
                last_send_target_pos: &mut last_send_target_pos,
                last_move_stop: &mut last_move_stop,
                old_move_packet_time: &mut old_move_packet_time,
                vec_my_next: &mut vec_my_next,
                move_stop: &mut move_stop,
                last_stop_opcode: &mut last_stop_opcode,
            };
            plan_get_route(
                &mut st,
                IVec2 {
                    x: target[0],
                    y: target[1],
                },
                b_stop,
                now_ms,
                false,
                grid,
                &self.height_buf,
                &occupied_tiles,
                |x, y| self.sample_terrain_mask(x, y),
                false,
            )
        };

        self.ui.combat.caster.last_send_target_pos = [last_send_target_pos.x, last_send_target_pos.y];
        self.ui.combat.caster.last_move_stop = last_move_stop;
        self.ui.combat.caster.old_move_packet_time = old_move_packet_time;
        self.ui.combat.scene.vec_my_next = [vec_my_next.x, vec_my_next.y];
        self.ui.combat.scene.move_stop = move_stop;
        self.ui.combat.scene.last_stop_opcode = last_stop_opcode;

        let pkt52 = if let Some(pkt52) = outcome.wire_packet {
            self.pending_move_stop_pkt = None;
            self.out_pkts.push(pkt52.to_vec());
            pkt52
        } else if let Some(act) = outcome.self_action_event {
            // `D3-05` (`TMHuman_Combat.cpp:1122-1345`, `FrameMove_SendMoveStop`): apply rapid click
            // `< 1000 ms` locally immediately for crisp kiting AND queue deferred wire flush!
            let eff_speed = if self.ui.hud.run_mode {
                act.speed
            } else {
                act.speed.min(2)
            };
            let op = if b_stop != 0 {
                tmclient_combat::packets::OPCODE_ACTION_STOP
            } else {
                tmclient_combat::packets::OPCODE_ACTION
            };
            let deferred = tmclient_combat::packets::encode_msg_action(
                me_id.0,
                op,
                act.pos_x as i16,
                act.pos_y as i16,
                act.effect,
                eff_speed,
                &act.route,
                act.target_x as u16,
                act.target_y as u16,
            );
            self.pending_move_stop_pkt = Some((deferred, old_move_packet_time.wrapping_add(1_005)));
            deferred
        } else {
            return false;
        };
        let px = f32::from(i16::from_le_bytes([pkt52[12], pkt52[13]]));
        let py = f32::from(i16::from_le_bytes([pkt52[14], pkt52[15]]));
        let ctx = FieldPacketCtx {
            look: LookTableView::Soa(&self.look_soa, &self.item_soa),
            ani: &self.ani_sound,
            grid,
            height_buf: &self.height_buf,
            now_ms,
            ground_h: sample_h(&self.terrain, px, py),
        };
        let _ = self.actors.on_packet(&pkt52, &ctx);
        let _ = self.actors.take_local_action_sync();
        true
    }

    fn sync_local_caster_for_movement(&mut self) {
        if let Some(me) = self.actors.local_actor() {
            self.ui.combat.caster.id = u32::from(me.id.0);
            self.ui.combat.caster.pos = [me.world_pos[0], me.world_pos[2]];
            self.ui.combat.caster.sliding = me.move_state.sliding != 0;
            self.ui.combat.caster.progress_rate = me.move_state.progress_rate;
            let base_spd = get_speed(&me.score);
            self.ui.combat.scene.human_speed = if self.ui.hud.run_mode {
                base_spd
            } else {
                base_spd.min(2)
            };
            self.ui.combat.scene.has_ground = self.terrain.center.is_some();
            self.ui.combat.scene.app_active = true;
            self.ui.combat.scene.cargo_visible = self.ui.hud.panels.is_visible(PNL_CARGO);
        }
    }

    fn step_held_ground_walk(&mut self, now_ms: u32) {
        if !self.last_ground_pick.1 {
            return;
        }
        self.sync_local_caster_for_movement();
        let (_, should_route) = mob_move(
            &mut self.ui.combat.caster,
            &mut self.ui.combat.scene,
            self.last_ground_pick.0,
            now_ms,
        );
        let next = self.ui.combat.scene.vec_my_next;
        self.desired_walk_target = Some(next);
        if should_route {
            let _ = self.trigger_local_get_route(next, 0, now_ms);
        }
    }

    fn finish_held_ground_walk(&mut self, now_ms: u32) {
        let held_ms = now_ms.wrapping_sub(self.ground_lmb_down_ms);
        self.ground_lmb_held = false;
        if held_ms <= 1_000 {
            return;
        }
        self.desired_walk_target = None;
        self.sync_local_caster_for_movement();
        let grid = self.height_grid();
        let aim = [self.last_ground_pick.0[0], self.last_ground_pick.0[2]];
        let terrain = &self.terrain;
        mob_stop(
            &mut self.ui.combat.caster,
            &mut self.ui.combat.scene,
            aim,
            now_ms,
            grid,
            &self.height_buf,
            |p| {
                let (wx, wz) = (p[0] as i32, p[1] as i32);
                for ch in core::iter::once(&terrain.center).chain(&terrain.neighbors).flatten() {
                    let (lx, ly) = (wx - ch.offset[0] as i32, wz - ch.offset[1] as i32);
                    if (0..128).contains(&lx) && (0..128).contains(&ly) {
                        return i32::from(ch.mask_data[ly as usize][lx as usize]);
                    }
                }
                0
            },
        );
    }

    fn step_move_continuation(&mut self, now_ms: u32) {
        if let Some((pkt52, due_ms)) = self.pending_move_stop_pkt
            && now_ms.wrapping_sub(due_ms) < 0x8000_0000
        {
            self.pending_move_stop_pkt = None;
            self.ui.combat.caster.old_move_packet_time = now_ms;
            let tx = i32::from(u16::from_le_bytes([pkt52[48], pkt52[49]]));
            let ty = i32::from(u16::from_le_bytes([pkt52[50], pkt52[51]]));
            self.ui.combat.caster.last_send_target_pos = [tx, ty];
            self.out_pkts.push(pkt52.to_vec());
        }
        let Some(dest) = self.desired_walk_target else {
            return;
        };
        let Some((cx, cy, max_idx, last_idx, prog)) = self.actors.local_actor().map(|a| {
            (
                a.world_pos[0] as i32,
                a.world_pos[2] as i32,
                a.move_state.max_route_index,
                a.move_state.last_route_index,
                a.move_state.progress_rate,
            )
        }) else {
            self.desired_walk_target = None;
            return;
        };
        if cx == dest[0] && cy == dest[1] && max_idx == 0 {
            self.desired_walk_target = None;
            return;
        }
        let near_end = max_idx == 0 || (last_idx + 1 >= max_idx && prog >= 0.5);
        if near_end {
            let sent = self.trigger_local_get_route(dest, 0, now_ms);
            if !sent && max_idx == 0 && now_ms.wrapping_sub(self.ui.combat.caster.old_move_packet_time) > 1_100 {
                self.desired_walk_target = None;
            }
        }
    }

    /// Routes [`CombatVfxEvent`]s from [`crate::hud::FieldCombatController`] into [`crate::vfx_render::VfxSceneManager`]
    /// and triggers immediate attacker yaw + swing/cast animations on [`FieldActorsArena`].
    #[rustfmt::skip]
    pub fn route_combat_vfx_events(&mut self, events: &[CombatVfxEvent], now_ms: u32, audio: &mut AudioEngine) {
        let grid = self.height_grid();
        for ev in events {
            match *ev {
                CombatVfxEvent::SkillCast { attacker_id, primary_target_id, skill_index, skill_parm, origin_xz, target_xz } => {
                    let start = self.actors.get(ActorId(attacker_id)).map_or([origin_xz[0], sample_h(&self.terrain, origin_xz[0], origin_xz[1]) + 1.0, origin_xz[1]], |a| a.world_pos);
                    let target = (primary_target_id != 0).then(|| self.actors.get(ActorId(primary_target_id)).map(|a| a.world_pos)).flatten().unwrap_or([target_xz[0], sample_h(&self.terrain, target_xz[0], target_xz[1]) + 1.0, target_xz[1]]);
                    let ctx = FieldPacketCtx { look: LookTableView::Soa(&self.look_soa, &self.item_soa), ani: &self.ani_sound, grid, height_buf: &self.height_buf, now_ms, ground_h: start[1] };
                    self.actors.trigger_attack_animation(ActorId(attacker_id), [target[0], target[2]], MOTION_ATTACK01, &ctx);
                    let rep = self.vfx.skills.cast_skill(SkillCastRequest { skill: VisualSkill24::from_skill_index(skill_index), level: i32::from(skill_parm).max(0), start_pos: start, target_pos: target, caster_id: Some(attacker_id), target_id: (primary_target_id != 0).then_some(primary_target_id), owner_xy: [start[0], start[2]], owner_height: start[1], start_ms: now_ms, fps: 60.0 }, &mut self.vfx.effects);
                    let _ = self.vfx.effects.spawn_effect(EffectSpawnSpec::new(EffectFamily19::EffectStart, start, 0xFFFF_DD88, [now_ms, 550]).with_sub_type(2));
                    for s in rep.sfx_ids { let _ = audio.play_sfx(s.max(0) as usize, 0.0, 0, u64::from(now_ms)); }
                }
                CombatVfxEvent::MeleeSwing { attacker_id, target_id, motion, swing_tex_index, .. } => {
                    let start = self.actors.get(ActorId(attacker_id)).map_or(self.camera.focus_pos, |a| a.world_pos);
                    let target = self.actors.get(ActorId(target_id)).map_or(start, |a| a.world_pos);
                    let ctx = FieldPacketCtx { look: LookTableView::Soa(&self.look_soa, &self.item_soa), ani: &self.ani_sound, grid, height_buf: &self.height_buf, now_ms, ground_h: start[1] };
                    self.actors.trigger_attack_animation(ActorId(attacker_id), [target[0], target[2]], i32::from(motion), &ctx);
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
                    let kind = if damage == -3 || damage == -4 || damage == 0 { FloatingDamageKind::Miss } else if damage <= -6 { FloatingDamageKind::Heal } else if is_critical { FloatingDamageKind::Critical } else if skill_index >= 0 { FloatingDamageKind::MagicHit } else { FloatingDamageKind::NormalHit };
                    self.vfx.damage_numbers.spawn_damage([world_xyz[0], world_xyz[1] + 2.0, world_xyz[2]], damage.abs(), kind, 0, now_ms);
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
        // `D7-03`: spawn ground ripple billboards for `TMRain` splashes produced this frame.
        if let Some(wb) = self.last_weather.as_ref() {
            for &sp in wb.rain_splashes.iter().take(8) {
                let wy = sample_h(&self.terrain, sp[0], sp[2]) + 0.04;
                self.vfx.effects.spawn_effect(
                    crate::vfx_render::EffectSpawnSpec::new(
                        crate::vfx_render::EffectFamily19::BillBoard2,
                        [sp[0], wy, sp[2]],
                        0x88BB_DDFF,
                        [now_ms, 280],
                    )
                    .with_scale([0.35, 1.0, 0.35])
                    .with_tex(Some(2)),
                );
            }
        }
        let vp = [viewport_wh[0].max(1) as f32, viewport_wh[1].max(1) as f32];
        let dt_s = (dt_ms as f32) * 0.001;
        let actors = &self.actors;
        // `D7-17`: pass real `(world_pos, yaw_rad, mounted)` into `effects.step_all`!
        let vfx_out = self
            .vfx
            .step_frame_with_actor_pose(now_ms, dt_s, &self.camera, vp, Some(tc.ui_atlas()), |id| {
                actors
                    .get(ActorId(id))
                    .map(|a| (a.world_pos, a.yaw_rad, a.resolved_equip.mount.mounted > 0))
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

    /// Returns `true` when `a` is an interactive NPC or player AutoTrade mannequin (`CheckMerchant`,
    /// `TMFieldScene_Input.cpp:1070-1150`) that should open UI/dialogs instead of triggering combat.
    #[must_use]
    pub fn is_interactive_npc(&self, a: &FieldActor) -> bool {
        if a.is_trade_mannequin || a.trade_desc[0] != 0 {
            return true;
        }
        if a.id.0 < 1000 {
            return false;
        }
        let m = a.score.merchant & 0x0F;
        let head = a.resolved_equip.head_index;
        let [cx, cy] = self.active_chunk_xy;
        matches!(m, 1..=4 | 6..=15)
            || matches!(head, 54..=57 | 68)
            || (head == 67 && matches!((cx, cy), (16, 16) | (13, 13) | (28, 24)))
            || (head == 66 && (cx, cy) == (25, 13))
            || (head == 51 && (cx, cy) == (16, 16))
    }

    /// Full WYD 7662 NPC click dispatcher (`TMFieldScene_Input.cpp:902-1068, 2035-2282`):
    /// handles AutoTrade mannequins (`0x0398`), Shops (`0x027B`), local Cargo (`PNL_CARGO`),
    /// SkillMaster (`0x027B` / Sephirot MsgBox `1742`), Mission/Mix/Combine stations (`head 54..=68`),
    /// Quest/Trainer/King/Teleport NPCs (`0x028B` + confirmation modals), and Challenge NPCs (`0x028E`).
    pub fn dispatch_npc_click(&mut self, aid: ActorId, boot: &ClientBootstrapData, now_ms: u32) -> bool {
        if self.ui.hud.panels.is_visible(PNL_AUTOTRADE) {
            return true;
        }
        let last = self.ui.hud.panels.last_npc_click_ms;
        if last != 0 && now_ms.wrapping_sub(last) < NPC_CLICK_LOCK_MS {
            return true;
        }
        let Some(a) = self.actors.get(aid) else {
            return false;
        };
        let (is_mannequin, trade_desc0, m_raw, head, npc_wx, npc_wy, npc_mantua) = (
            a.is_trade_mannequin,
            a.trade_desc[0],
            a.score.merchant,
            a.resolved_equip.head_index,
            a.world_pos[0] as i32,
            a.world_pos[2] as i32,
            a.resolved_equip.mantua,
        );
        let m = m_raw & 0x0F;
        let my_id = self.ui.hud.client_id;
        let [cx, cy] = self.active_chunk_xy;

        // 0. Player AutoTrade storefront mannequin (`0x0398` `MSG_ReqTradeList`).
        if is_mannequin || trade_desc0 != 0 {
            let mut pkt = encode_std_parm(MSG_REQ_TRADE_LIST_OPCODE, my_id, i32::from(aid.0));
            pkt[0..2].copy_from_slice(&16_u16.to_le_bytes());
            self.ui.hud.outbound_packets.push(pkt.to_vec());
            self.ui.hud.panels.last_npc_click_ms = now_ms;
            return true;
        }
        if aid.0 < 1000 {
            return false;
        }

        // 1. Standard NPC Shop (`merchant & 0xF == 1` -> `0x027B` `MSG_REQShopList`).
        if m == 1 {
            if !self.ui.hud.panels.is_visible(PNL_SHOP) {
                self.ui.hud.panels.merchant_id = aid.0;
                self.ui.grids.shop_grid.merchant_id = u32::from(aid.0);
                self.ui
                    .hud
                    .panels
                    .request_npc_shop(aid.0, &mut self.ui.hud.outbound_packets);
                self.ui.hud.panels.last_npc_click_ms = now_ms;
            }
            return true;
        }

        // 2. Cargo / Bank Keeper (`merchant & 0xF == 2`, `head != 51` -> open `PNL_CARGO` locally, NO `0x027B`).
        if m == 2 && head != 51 {
            if !self.ui.hud.panels.is_visible(PNL_CARGO) {
                let _ = self
                    .ui
                    .hud
                    .panels
                    .set_commerce_panel(PNL_CARGO, true, &mut self.ui.hud.outbound_packets);
                self.ui.hud.panels.cargo_id = aid.0;
                self.ui.hud.panels.last_npc_click_ms = now_ms;
                self.ui.sync_panels_and_belt(boot, true);
                self.ui.hud.sync_panel_widgets();
            }
            return true;
        }

        // 3. Skill Master (`merchant & 0xF == 3`, e.g. server `Merchant == 19`).
        if m == 3 {
            if self.ui.hud.bars.mob_state.mob.equip[10].index == 1742 && !self.ui.hud.chat.msgbox.visible {
                let prompt = boot.strdef.get_bytes(152);
                self.ui.hud.chat.open_msgbox(
                    1742,
                    u32::from(aid.0),
                    if prompt.is_empty() {
                        b"Confirm Sephirot?".as_slice()
                    } else {
                        prompt
                    },
                    None,
                );
                let mut pkt = encode_std_parm2(MSG_QUEST_OPCODE, my_id, i32::from(aid.0), 0);
                pkt[0..2].copy_from_slice(&20_u16.to_le_bytes());
                self.ui.hud.outbound_packets.push(pkt.to_vec());
                self.ui.hud.panels.last_npc_click_ms = now_ms;
                return true;
            }
            if !self.ui.hud.panels.is_visible(PNL_SHOP) {
                self.ui.hud.panels.skill_master_id = aid.0;
                self.ui.hud.panels.merchant_id = aid.0;
                self.ui.grids.skill_master_grid.merchant_id = u32::from(aid.0);
                self.ui
                    .hud
                    .panels
                    .request_npc_shop(aid.0, &mut self.ui.hud.outbound_packets);
                self.ui.hud.panels.last_npc_click_ms = now_ms;
            }
            return true;
        }

        // 4. Armia Guild/Castle Keeper (`head == 51` at `(2148..=2156, 2067..=2076)` in chunk `(16, 16)`).
        if head == 51 && cx == 16 && cy == 16 && (2148..=2156).contains(&npc_wx) && (2067..=2076).contains(&npc_wy) {
            if !self.ui.hud.chat.msgbox.visible {
                let prompt = boot.strdef.get_bytes(437);
                self.ui.hud.chat.open_msgbox(
                    51,
                    u32::from(aid.0),
                    if prompt.is_empty() {
                        b"Enter?".as_slice()
                    } else {
                        prompt
                    },
                    None,
                );
            }
            self.ui.hud.panels.last_npc_click_ms = now_ms;
            return true;
        }

        // 5. Mission NPC (`head == 67` in Armia chunk `(16, 16)`).
        if head == 67 && cx == 16 && cy == 16 {
            let next = !self.ui.hud.panels.is_visible(PNL_MISSION);
            let _ = self.ui.hud.panels.set_station_panel(
                StationPanelKind::MissionCombine,
                next,
                &mut self.ui.hud.outbound_packets,
            );
            self.ui.hud.panels.last_npc_click_ms = now_ms;
            self.ui.sync_panels_and_belt(boot, true);
            self.ui.hud.sync_panel_widgets();
            return true;
        }

        // 6. Mix / Combine NPCs (`MouseClick_MixNPC`, `TMFieldScene_Input.cpp:2035-2115`).
        if self.try_dispatch_mix_npc(aid.0, head, m, cx, cy, boot, now_ms) {
            return true;
        }

        // 7. Quest / Trainer / King / Teleport NPCs (`merchant & 0xF == 4 || 8..=15`).
        if m == 4 || (8..=15).contains(&m) {
            self.dispatch_quest_npc(aid.0, m_raw, head, npc_mantua, cx, cy, boot, now_ms);
            return true;
        }

        // 8. Challenge / Event NPCs (`merchant & 0xF in 6..=7` -> `0x028E` `MSG_Challange`).
        if matches!(m, 6 | 7) {
            self.ui.hud.panels.challenge_tid = u32::from(aid.0);
            let mut pkt = encode_std_parm(MSG_CHALLENGE_OPCODE, my_id, i32::from(aid.0));
            pkt[0..2].copy_from_slice(&16_u16.to_le_bytes());
            self.ui.hud.outbound_packets.push(pkt.to_vec());
            self.ui.hud.panels.last_npc_click_ms = now_ms;
            return true;
        }

        false
    }

    #[allow(clippy::too_many_arguments)]
    fn try_dispatch_mix_npc(
        &mut self,
        npc_id: u16,
        head: i16,
        m_nibble: u8,
        cx: i32,
        cy: i32,
        boot: &ClientBootstrapData,
        now_ms: u32,
    ) -> bool {
        let sk87 = (self.ui.hud.bars.mob_state.mob.learned_skill[0] & (1_u32 << 15)) != 0;
        let mix_key: Option<(u32, i32, i32)> = match (head, cx, cy) {
            (67, 13, 13) => Some((67, 13, 13)),
            (67, 28, 24) if npc_id != 1033 => Some((67, 28, 24)),
            (54, 19, 13) => Some((54, 19, 13)),
            (55, _, _) => Some((55, 19, 13)),
            (56, _, _) => Some((56, 19, 13)),
            (66, 25, 13) => Some((66, 25, 13)),
            (68, 19, 15) => {
                self.ui.hud.panels.combine_mode = 1;
                Some((68, 19, 15))
            }
            (67, 25, 13) if m_nibble == 8 => Some((67, 25, 13)),
            _ => None,
        };
        if let Some(key) = mix_key {
            let show = !self.ui.hud.panels.is_visible(PNL_MRMIX);
            if show {
                let carry = self.ui.hud.bars.mob_state.mob.carry;
                self.ui
                    .hud
                    .panels
                    .sync_carry_and_cargo(&carry, &self.ui.cargo_items, self.ui.hud.client_id);
                let _ = self
                    .ui
                    .hud
                    .panels
                    .open_mix_npc(key, sk87, &mut self.ui.hud.outbound_packets);
                let mh = self.ui.tooltips.help.mix_help();
                for (slot, maybe_it) in self.ui.hud.panels.mix_session.result_slot_items.iter().enumerate() {
                    if let Some(g) = self.ui.grids.mrmix_results.get_mut(slot) {
                        g.empty();
                    }
                    if let Some(it) = maybe_it {
                        let _ = self.ui.grids.place_resolved_item(
                            GridContainerId::MrMixResult(slot),
                            *it,
                            (0, 0),
                            &boot.items,
                            mh,
                        );
                    }
                }
            } else {
                let _ = self.ui.hud.panels.set_station_panel(
                    StationPanelKind::MrItemMix,
                    false,
                    &mut self.ui.hud.outbound_packets,
                );
            }
            self.ui.hud.panels.last_npc_click_ms = now_ms;
            self.ui.sync_panels_and_belt(boot, true);
            self.ui.hud.sync_panel_widgets();
            return true;
        }
        // `TMFieldScene_Input.cpp:2063-2071`, `TMFieldScene_Panels.cpp:522` (`D4-08`):
        // NPC `head == 54` at `(25, 13)` is Compositor (`0x03A6`, `GeneralAnct`), NOT Aylin (`0x03B5`)!
        let station: Option<(CombineNpcStation, i32)> = match (head, cx, cy) {
            (54, 25, 13) => Some((CombineNpcStation::GeneralAnct, 1)),
            (54, _, _) => Some((CombineNpcStation::Aylin, 1)),
            (57, _, _) => Some((CombineNpcStation::Ehre, 0)),
            (58, _, _) => Some((CombineNpcStation::Agatha, 0)),
            (59, _, _) => Some((CombineNpcStation::Shany, 0)),
            (60, _, _) => Some((CombineNpcStation::GeneralAnct, 2)), // Lindy
            (61, _, _) => Some((CombineNpcStation::Odin, 0)),
            (68, _, _) => Some((CombineNpcStation::TinyCombine4, 0)),
            _ => None,
        };
        if let Some((st, mode)) = station {
            self.ui
                .hud
                .panels
                .open_combine_station(st, mode, &mut self.ui.hud.outbound_packets);
            self.ui.hud.panels.last_npc_click_ms = now_ms;
            self.ui.sync_panels_and_belt(boot, true);
            self.ui.hud.sync_panel_widgets();
            return true;
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch_quest_npc(
        &mut self,
        npc_id: u16,
        m_raw: u8,
        head: i16,
        npc_mantua: i8,
        cx: i32,
        cy: i32,
        boot: &ClientBootstrapData,
        now_ms: u32,
    ) {
        let m = m_raw & 0x0F;
        let my_id = self.ui.hud.client_id;
        let my_mantua = self.actors.local_actor().map_or(0, |a| a.resolved_equip.mantua);
        if m == 15 && !self.in_town {
            if npc_mantua > 0 && my_mantua > 0 && npc_mantua != my_mantua && my_mantua != 3 {
                return;
            }
            let eq10 = self.ui.hud.bars.mob_state.mob.equip[10].index;
            let eq11 = self.ui.hud.bars.mob_state.mob.equip[11].index;
            if eq10 == 1742 && !(1760..=1763).contains(&eq11) {
                let t = boot.strdef.get_bytes(241);
                if !t.is_empty() {
                    self.ui.hud.chat.panel_notice = Some((t.to_vec(), now_ms.wrapping_add(4_000)));
                }
                return;
            }
        }
        let open_confirm = |hud: &mut crate::hud::FieldHudController, code: u32, str_idx: usize| {
            if !hud.chat.msgbox.visible {
                let p = boot.strdef.get_bytes(str_idx);
                hud.chat.open_msgbox(
                    code,
                    u32::from(npc_id),
                    if p.is_empty() { b"Confirm?".as_slice() } else { p },
                    None,
                );
            }
        };
        if m == 13 {
            open_confirm(&mut self.ui.hud, 13, 131);
            self.ui.hud.panels.last_npc_click_ms = now_ms;
            return;
        }
        if m == 14 {
            let carry = &self.ui.hud.bars.mob_state.mob.carry;
            let has_lifestone = carry.windows(2).any(|w| w[0].index == 1740 && w[1].index == 1741);
            let sapphires = carry.iter().filter(|it| it.index == 697).count();
            if has_lifestone && sapphires >= 20 && self.ui.hud.bars.mob_state.mob.current_score.level >= 299 {
                open_confirm(&mut self.ui.hud, 233, 233);
                self.ui.hud.panels.last_npc_click_ms = now_ms;
                return;
            }
        }
        if matches!(m, 10 | 15) {
            let str_idx = if head == 51 && cx == 16 && cy == 16 { 404 } else { 152 };
            open_confirm(&mut self.ui.hud, u32::from(m), str_idx);
            self.ui.hud.panels.last_npc_click_ms = now_ms;
            return;
        }
        if m == 4 && head == 271 {
            open_confirm(&mut self.ui.hud, 271, 348);
            self.ui.hud.panels.last_npc_click_ms = now_ms;
            return;
        }
        if m == 9 && head == 51 {
            self.ui.hud.chat.open_input_coin(7, boot.strdef.get_bytes(136), None);
        } else if head == 58 && (m == 11 || m_raw == 76) {
            open_confirm(&mut self.ui.hud, 58, 152);
            self.ui.hud.panels.last_npc_click_ms = now_ms;
            return;
        }
        let mut pkt = encode_std_parm2(MSG_QUEST_OPCODE, my_id, i32::from(npc_id), 0);
        pkt[0..2].copy_from_slice(&20_u16.to_le_bytes());
        self.ui.hud.outbound_packets.push(pkt.to_vec());
        self.ui.hud.panels.last_npc_click_ms = now_ms;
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
        let atlas: UiTextureAtlas = rc.cache.ui_atlas().clone();
        self.emit_world_2d_overlays(&atlas, viewport_wh, out_prims);
        out_prims.extend_from_slice(&self.last_vfx_frame.ui_primitives);
        self.ui.hud.emit_draw_primitives(&atlas, viewport_wh, out_prims);
        batcher.set_layer(0);
        translate_primitives_to_batcher(out_prims, batcher, rc);
        self.ui
            .emit_grids_and_tooltips_to_batcher(viewport_wh, batcher, rc, out_prims);
    }
}
