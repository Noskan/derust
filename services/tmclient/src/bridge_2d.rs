//! Scene-to-renderer bridge (`SceneBridge2D`) uniting `SelectServerScene`, `SelectCharScene`
//! (`CharSelectPreview3D` + 3D world pedestals), and `FieldScene3D` (3D world + zone BGM),
//! routing packets via `NetPump` and translating `UiDrawPrimitive`s into `DrawBatcher2D`.

#![forbid(unsafe_code)]

use std::{collections::BTreeMap, io};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_entities::anisound_table::AniSoundTable;
use tmclient_net::header::PacketHeader;
use tmclient_scene::item_look_soa::{LookTableView, SceneItemLookSoA};

pub use crate::ui_render::prim_bridge::{BatchRenderCtx, translate_primitives_to_batcher};
use crate::{
    audio::AudioEngine,
    bootstrap::ClientBootstrapData,
    clock_input::{ClientClock, UiInputSnapshot},
    entities_render::{CharSelectPreview3D, SlotPreview3DDescriptor},
    gpu::{GpuTextureCache, textures},
    load_scene_strdef, load_ui_strings,
    net_pump::{KEEPALIVE_INTERVAL_MS, MSG_PING_OPCODE, NetPump},
    pump_widget_arena,
    scenes::{
        field_3d::{FieldScene3D, load_ani_sound_table},
        pregame_stage_3d::{
            CamKeyframe, PregameCamMode, build_fresh_server_scene, emit_select_char_frame, parse_cam_action_bin,
            selchar_cam_mode, step_select_char_input,
        },
        select_char::default_select_char_rc_records,
        select_server::{BTN_LOGIN_CANCEL, BTN_SERVER_SEL_EXIT},
        select_server_layout::{ensure_server_tcp, pump_scene_network},
        *,
    },
    ui_render::DrawBatcher2D,
    vfs::AssetVfs,
    widgets::{UiDrawPrimitive, WidgetArena, WidgetEvent, encode_rc_bin_records},
    wire_audio_and_ui_tables,
};

/// Default UI button click sound effect slot (`53` = `sound\click.wav`) when a button specifies `0`.
pub const DEFAULT_UI_CLICK_SFX_ID: usize = 53;

/// Active pre-game or 3D world lifecycle state managed by [`SceneBridge2D`].
#[derive(Debug)]
pub enum ActiveSceneState {
    SelectServer(Box<SelectServerScene>),
    SelectChar(Box<SelectCharScene>),
    EnterField(Box<FieldScene3D>),
}

/// Borrowed engine resources passed into [`SceneBridge2D::step_frame`] and [`SceneBridge2D::inject_inbound_packet`].
pub struct SceneStepEnv<'a> {
    pub vfs: &'a AssetVfs,
    pub boot: &'a ClientBootstrapData,
    pub clock: &'a mut ClientClock,
    pub net: &'a mut Option<NetPump>,
    pub connect_addr: Option<&'a str>,
    pub audio: &'a mut AudioEngine,
    pub tex_cache: &'a mut GpuTextureCache,
    pub gpu_2d: textures::GpuUploadCtx<'a>,
    pub viewport_wh: [u32; 2],
}

/// Bridges 2D pre-game scenes, `CharSelectPreview3D`, and `FieldScene3D` with input, network, audio, and batching.
pub struct SceneBridge2D {
    active: ActiveSceneState,
    strdef: StrDefTable,
    ui_strings: Option<Vec<[u8; 64]>>,
    sel_srv_rc_bytes: Option<Vec<u8>>,
    sel_char_rc_bytes: Vec<u8>,
    look_soa: SceneItemLookSoA,
    item_soa: ItemTableSoA,
    ani_sound: AniSoundTable,
    char_preview_3d: CharSelectPreview3D,
    last_char_previews: [SlotPreview3DDescriptor; 4],
    cam_tracks: (Vec<CamKeyframe>, Vec<CamKeyframe>),
    stage_has_world: bool,
    hovered_char_slot: Option<usize>,
    scene_enter_ms: Option<u32>,
    last_emit_ms: u32,
    last_net_activity_ms: Option<u32>,
    last_account_handoff: Option<AccountLoginPayload>,
    quit_requested: bool,
    custom_cursor_enabled: bool,
    custom_cursor_drawn: bool,
    cursor_xy: [f32; 2],
    frame_primitives: Vec<UiDrawPrimitive>,
    unsent_outbound: Vec<Vec<u8>>,
    packet_audit: BTreeMap<u16, (usize, usize, usize)>,
}

impl SceneBridge2D {
    /// Boots the scene bridge from `vfs` and `boot`, wiring `audio` (`play_music(0)`) and `cache`.
    #[must_use]
    pub fn boot(
        vfs: &AssetVfs,
        boot: &ClientBootstrapData,
        audio: &mut AudioEngine,
        cache: &mut GpuTextureCache,
    ) -> Self {
        wire_audio_and_ui_tables(vfs, audio, cache);
        let (strdef, ui_strings) = (load_scene_strdef(vfs), load_ui_strings(vfs));
        let ui_ref = ui_strings.as_deref();
        let sel_srv_rc_bytes = vfs
            .read("UI/SelServerScene2.bin")
            .ok()
            .filter(|b| WidgetArena::from_rc_bin(b, ui_ref).is_ok());
        let sel_char_rc_bytes = vfs
            .read("UI/SelCharScene2.bin")
            .ok()
            .filter(|b| WidgetArena::from_rc_bin(b, ui_ref).is_ok())
            .unwrap_or_else(|| encode_rc_bin_records(&default_select_char_rc_records()));
        let srv = build_fresh_server_scene(vfs, boot, sel_srv_rc_bytes.as_deref(), ui_ref);
        let demo_tr = ["UI/DemoCamAction2.bin", "UI/CamAction.bin"]
            .into_iter()
            .find_map(|p| vfs.read(p).ok())
            .map_or_else(Vec::new, |b| parse_cam_action_bin(&b));
        let sel_tr = vfs
            .read("UI/SelCamAction.bin")
            .map_or_else(|_| Vec::new(), |b| parse_cam_action_bin(&b));
        let stage_has_world = vfs.exists("Env/Character.trn") || vfs.exists("Env/character.trn");
        let _ = audio.play_music(0);
        Self {
            active: ActiveSceneState::SelectServer(Box::new(srv)),
            strdef,
            ui_strings,
            sel_srv_rc_bytes,
            sel_char_rc_bytes,
            look_soa: SceneItemLookSoA::from_aos(&boot.items),
            item_soa: boot.item_soa.clone(),
            ani_sound: load_ani_sound_table(vfs),
            char_preview_3d: CharSelectPreview3D::new(),
            last_char_previews: Default::default(),
            cam_tracks: (demo_tr, sel_tr),
            stage_has_world,
            hovered_char_slot: None,
            scene_enter_ms: None,
            last_emit_ms: 0,
            last_net_activity_ms: None,
            last_account_handoff: None,
            quit_requested: false,
            custom_cursor_enabled: false,
            custom_cursor_drawn: false,
            cursor_xy: [-100.0, -100.0],
            frame_primitives: Vec::with_capacity(64),
            unsent_outbound: Vec::new(),
            packet_audit: BTreeMap::new(),
        }
    }

    /// Returns `true` when the user clicked Exit / Quit Game or the server confirmed `MSG_SysQuit` (`0x03AE`).
    #[must_use]
    pub const fn quit_requested(&self) -> bool {
        self.quit_requested
    }

    /// Enables or disables rendering the custom WYD cursor sprite (`SetIndex: 0`) on the top 2D layer (`D5-04`).
    pub fn set_custom_cursor_enabled(&mut self, enabled: bool) {
        self.custom_cursor_enabled = enabled;
    }

    /// Returns `true` when the custom WYD cursor sprite (`SetIndex: 0`) was rendered on the last frame.
    #[must_use]
    pub const fn uses_custom_cursor_sprite(&self) -> bool {
        self.custom_cursor_enabled && self.custom_cursor_drawn
    }

    /// Returns the active WYD semantic cursor style (`Hand`, `AttackSword`, `Pickup`, `NpcTalk`).
    #[must_use]
    pub fn active_cursor_kind(&self) -> crate::widgets::WydCursorKind {
        match &self.active {
            ActiveSceneState::EnterField(f) => f.active_cursor_kind(),
            _ => crate::widgets::WydCursorKind::Hand,
        }
    }

    #[must_use]
    pub fn phase(&self) -> ScenePhase {
        match &self.active {
            ActiveSceneState::SelectServer(_) => ScenePhase::SelectServer,
            ActiveSceneState::SelectChar(_) => ScenePhase::SelectChar,
            ActiveSceneState::EnterField(f) => ScenePhase::EnterField(Box::new(f.entered.clone())),
        }
    }

    #[must_use]
    pub const fn active_state(&self) -> &ActiveSceneState {
        &self.active
    }

    pub fn field_scene_mut(&mut self) -> Option<&mut FieldScene3D> {
        match &mut self.active {
            ActiveSceneState::EnterField(f) => Some(f),
            _ => None,
        }
    }

    #[must_use]
    pub fn field_scene(&self) -> Option<&FieldScene3D> {
        match &self.active {
            ActiveSceneState::EnterField(f) => Some(f),
            _ => None,
        }
    }

    #[must_use]
    pub const fn char_previews_3d(&self) -> &[SlotPreview3DDescriptor; 4] {
        &self.last_char_previews
    }

    #[must_use]
    pub const fn ani_sound(&self) -> &AniSoundTable {
        &self.ani_sound
    }

    #[must_use]
    pub fn last_primitives(&self) -> &[UiDrawPrimitive] {
        &self.frame_primitives
    }

    /// Inbound `EnterField` packet audit telemetry (`opcode -> (total_count, handled_count, last_len)`).
    #[must_use]
    pub const fn field_packet_audit(&self) -> &BTreeMap<u16, (usize, usize, usize)> {
        &self.packet_audit
    }

    #[must_use]
    pub fn pregame_cam_mode(&self, now_ms: u32) -> PregameCamMode {
        let elapsed_ms = self.scene_enter_ms.map_or(0, |t0| now_ms.wrapping_sub(t0));
        match &self.active {
            ActiveSceneState::SelectChar(c) => selchar_cam_mode(c, elapsed_ms),
            _ => PregameCamMode::SelectServer { elapsed_ms },
        }
    }

    /// Steps input routing, scene timers, automatic TCP connect/reconnect, and packet I/O.
    pub fn step_frame(&mut self, snap: &UiInputSnapshot, now_ms: u32, env: &mut SceneStepEnv<'_>) -> io::Result<()> {
        let _ = *self.scene_enter_ms.get_or_insert(now_ms);
        self.cursor_xy = [snap.cursor_x as f32, snap.cursor_y as f32];
        let strdef = &self.strdef;
        let mut connect_trigger = false;
        let mut back_to_srv = false;
        let mut drop_login_socket = false;
        match &mut self.active {
            ActiveSceneState::SelectServer(srv) => {
                srv.layout_for_viewport(env.viewport_wh);
                for ev in pump_widget_arena(&mut srv.widgets, snap, now_ms, env.audio) {
                    if ev == WidgetEvent::ButtonClicked(BTN_LOGIN_CANCEL) {
                        drop_login_socket = true;
                    } else if ev == WidgetEvent::ButtonClicked(BTN_SERVER_SEL_EXIT) {
                        self.quit_requested = true;
                    }
                    srv.handle_widget_event(ev, now_ms, strdef);
                }
                if snap.keys_pressed.contains(&0x1B)
                    && srv
                        .widgets
                        .get(crate::scenes::select_server::PANEL_LOGIN_BOX)
                        .is_some_and(|n| n.visible)
                {
                    drop_login_socket = true;
                    srv.handle_widget_event(WidgetEvent::ButtonClicked(BTN_LOGIN_CANCEL), now_ms, strdef);
                }
                srv.tick(now_ms);
                let out = srv.take_outbound_packets();
                connect_trigger |= !out.is_empty();
                self.unsent_outbound.extend(out);
            }
            ActiveSceneState::SelectChar(chr) => {
                let (out, back) = step_select_char_input(
                    chr,
                    (snap, env.viewport_wh, now_ms),
                    (strdef, env.audio),
                    (
                        &self.last_char_previews,
                        &mut self.char_preview_3d,
                        &mut self.hovered_char_slot,
                    ),
                );
                self.unsent_outbound.extend(out);
                back_to_srv = back;
            }
            ActiveSceneState::EnterField(field) => {
                let (vp, vfs, boot, tc, g2, aud) = (
                    env.viewport_wh,
                    env.vfs,
                    env.boot,
                    &mut *env.tex_cache,
                    env.gpu_2d,
                    &mut *env.audio,
                );
                field.step_frame(snap, vp, vfs, boot, tc, g2, now_ms, aud);
                self.unsent_outbound.extend(field.take_outbound_packets());
                if field.ui.hud.quit_requested {
                    self.quit_requested = true;
                }
            }
        }
        if drop_login_socket {
            *env.net = None;
            self.unsent_outbound.clear();
            self.last_net_activity_ms = None;
        }
        if back_to_srv {
            self.transition_to_select_server(None, now_ms, env);
            return Ok(());
        }
        if connect_trigger && let ActiveSceneState::SelectServer(srv) = &mut self.active {
            ensure_server_tcp(srv, env.boot, env.connect_addr, env.net, strdef);
            if env.net.is_some() {
                self.last_net_activity_ms = Some(now_ms);
            }
        }
        // Keepalive heartbeat (`MSG_Ping` 0x03A0, 12B every 250s) in SelectChar / EnterField (`TMFieldScene.cpp:79-85`).
        if !matches!(self.active, ActiveSceneState::SelectServer(_)) && env.net.is_some() {
            if !self.unsent_outbound.is_empty() {
                self.last_net_activity_ms = Some(now_ms);
            } else {
                let last_ms = *self.last_net_activity_ms.get_or_insert(now_ms);
                if now_ms.wrapping_sub(last_ms) >= KEEPALIVE_INTERVAL_MS {
                    let cid = match &self.active {
                        ActiveSceneState::EnterField(f) => f.entered.client_id,
                        _ => 0,
                    };
                    self.unsent_outbound
                        .push(new_wire_pkt(12, MSG_PING_OPCODE, cid, now_ms));
                    self.last_net_activity_ms = Some(now_ms);
                }
            }
        }
        let srv_mut = match &mut self.active {
            ActiveSceneState::SelectServer(s) => Some(s.as_mut()),
            _ => None,
        };
        let out_q = &mut self.unsent_outbound;
        let outcome = pump_scene_network(srv_mut, env.boot, env.connect_addr, env.net, out_q, now_ms, strdef);
        for pkt in outcome.inbound {
            self.inject_inbound_packet(&pkt, now_ms, env);
        }
        if outcome.disconnected && !matches!(self.active, ActiveSceneState::SelectServer(_)) {
            let msg = self.strdef.get_bytes(13).to_vec();
            let notice = if msg.is_empty() {
                b"Conexao perdida com o servidor.".as_slice()
            } else {
                msg.as_slice()
            };
            self.transition_to_select_server(Some(notice), now_ms, env);
        }
        Ok(())
    }

    fn transition_to_select_server(&mut self, status_msg: Option<&[u8]>, now_ms: u32, env: &mut SceneStepEnv<'_>) {
        *env.net = None;
        self.unsent_outbound.clear();
        self.last_net_activity_ms = None;
        let (rc_b, ui_b) = (self.sel_srv_rc_bytes.as_deref(), self.ui_strings.as_deref());
        let mut srv = build_fresh_server_scene(env.vfs, env.boot, rc_b, ui_b);
        if let Some(msg) = status_msg {
            srv.set_status(msg);
        }
        let _ = env.audio.play_music(0);
        (self.scene_enter_ms, self.hovered_char_slot) = (Some(now_ms), None);
        self.active = ActiveSceneState::SelectServer(Box::new(srv));
    }

    fn transition_to_select_char(&mut self, account: AccountLoginPayload, now_ms: u32, env: &mut SceneStepEnv<'_>) {
        let ui_ref = self.ui_strings.as_deref();
        let arena = WidgetArena::from_rc_bin(&self.sel_char_rc_bytes, ui_ref)
            .unwrap_or_else(|_| WidgetArena::from_records(&default_select_char_rc_records(), ui_ref));
        let _ = env.audio.play_music(0);
        (self.char_preview_3d, self.hovered_char_slot, self.scene_enter_ms) =
            (CharSelectPreview3D::new(), None, Some(now_ms));
        self.last_account_handoff = Some(account.clone());
        let mut chr = SelectCharScene::new(arena, account);
        chr.attach_vfs_class_assets(env.vfs);
        chr.layout_for_viewport(env.viewport_wh);
        self.active = ActiveSceneState::SelectChar(Box::new(chr));
    }

    /// Drains any outbound wire packets queued by scenes while no live TCP socket is attached.
    pub fn drain_unsent_outbound(&mut self) -> Vec<Vec<u8>> {
        core::mem::take(&mut self.unsent_outbound)
    }

    /// Processes an inbound server packet directly across `SelectServer -> SelectChar -> EnterField`.
    pub fn inject_inbound_packet(&mut self, pkt: &[u8], now_ms: u32, env: &mut SceneStepEnv<'_>) {
        match &mut self.active {
            ActiveSceneState::SelectServer(srv) => {
                if srv.on_packet(pkt, &self.strdef) == ScenePhase::SelectChar
                    && let Some(h) = srv.take_login_handoff()
                {
                    if h.server_tick != 0 {
                        env.clock.sync_server_time_smoothed(h.server_tick);
                    }
                    if let Some(pump) = env.net.as_mut() {
                        pump.set_send_keyword_queue(&h.secret_code);
                    }
                    self.last_net_activity_ms = Some(now_ms);
                    self.transition_to_select_char(h, now_ms, env);
                }
            }
            ActiveSceneState::SelectChar(chr) => {
                if let ScenePhase::EnterField(ef) = chr.on_packet(pkt, &self.strdef) {
                    self.last_account_handoff = Some(chr.account.clone());
                    let mut enter_ms = now_ms;
                    if let Ok(hdr) = PacketHeader::decode(pkt)
                        && hdr.tick != 0
                    {
                        env.clock.sync_server_time_smoothed(hdr.tick);
                        enter_ms = hdr.tick;
                    }
                    let field = FieldScene3D::enter(
                        *ef,
                        env.vfs,
                        env.boot,
                        env.audio,
                        env.tex_cache,
                        env.gpu_2d,
                        env.viewport_wh,
                        enter_ms,
                    );
                    self.active = ActiveSceneState::EnterField(Box::new(field));
                }
            }
            ActiveSceneState::EnterField(field) => {
                if let Ok(hdr) = PacketHeader::decode(pkt) {
                    if hdr.msg_type == MSG_CNF_CHARACTER_LOGOUT_OPCODE {
                        let account = build_updated_account_from_field(self.last_account_handoff.as_ref(), field);
                        self.transition_to_select_char(account, now_ms, env);
                        return;
                    }
                    if hdr.msg_type == MSG_SET_HP_MODE_OPCODE && pkt.len() >= 20 {
                        let mode = i32::from_le_bytes([pkt[16], pkt[17], pkt[18], pkt[19]]);
                        if mode != 22 {
                            if mode / 10 == 1 {
                                let account =
                                    build_updated_account_from_field(self.last_account_handoff.as_ref(), field);
                                self.transition_to_select_char(account, now_ms, env);
                            } else {
                                let msg = self.strdef.get_bytes(13).to_vec();
                                let notice = if msg.is_empty() {
                                    b"Desconectado do servidor.".as_slice()
                                } else {
                                    msg.as_slice()
                                };
                                self.transition_to_select_server(Some(notice), now_ms, env);
                            }
                            return;
                        }
                    }
                    if hdr.msg_type == MSG_SYS_QUIT_OPCODE {
                        self.quit_requested = true;
                        return;
                    }
                }
                let handled =
                    field.on_packet_with_gpu(pkt, env.vfs, env.boot, env.tex_cache, env.gpu_2d, now_ms, env.audio);
                if let Ok(hdr) = PacketHeader::decode(pkt) {
                    let e = self.packet_audit.entry(hdr.msg_type).or_insert((0, 0, 0));
                    e.0 += 1;
                    e.1 += usize::from(handled);
                    e.2 = pkt.len();
                }
            }
        }
    }

    /// Emits [`UiDrawPrimitive`]s (plus `SelectChar` 3D pedestal plaques) and batches 2D widgets.
    pub fn emit_and_batch(
        &mut self,
        batcher: &mut DrawBatcher2D,
        rc: &mut BatchRenderCtx<'_>,
        vp_wh: [u32; 2],
    ) -> usize {
        self.frame_primitives.clear();
        let _ = *self.scene_enter_ms.get_or_insert(rc.now_ms);
        let dt_s = (rc.now_ms.wrapping_sub(self.last_emit_ms).min(250) as f32) * 0.001;
        self.last_emit_ms = rc.now_ms;
        let atlas = rc.cache.ui_atlas().clone();
        batcher.clear();
        let cam_mode = self.pregame_cam_mode(rc.now_ms);
        match &mut self.active {
            ActiveSceneState::SelectServer(s) => {
                s.layout_for_viewport(vp_wh);
                s.emit_draw_primitives(&atlas, &mut self.frame_primitives);
                translate_primitives_to_batcher(&self.frame_primitives, batcher, rc);
            }
            ActiveSceneState::SelectChar(c) => {
                let look = LookTableView::Soa(&self.look_soa, &self.item_soa);
                emit_select_char_frame(
                    c,
                    (&mut self.char_preview_3d, &mut self.last_char_previews),
                    (look, &self.ani_sound, &self.cam_tracks),
                    (self.stage_has_world, self.hovered_char_slot),
                    (cam_mode, vp_wh, rc.now_ms, dt_s),
                    (&atlas, &mut self.frame_primitives),
                );
                translate_primitives_to_batcher(&self.frame_primitives, batcher, rc);
            }
            ActiveSceneState::EnterField(f) => {
                f.emit_and_batch_field_2d(vp_wh, &mut self.frame_primitives, batcher, rc)
            }
        }
        // Render WYD `SCursor` sprite (`SetIndex: 0`, `32x32`) on topmost 2D layer when enabled (`D5-04`).
        self.custom_cursor_drawn = false;
        let [cx, cy] = self.cursor_xy;
        if self.custom_cursor_enabled
            && cx >= 0.0
            && cy >= 0.0
            && let Some(quad) = crate::widgets::resolve_atlas_quad(
                &atlas,
                0,
                self.active_cursor_kind() as usize,
                crate::widgets::ScreenRect::new(cx, cy, 32.0, 32.0),
                0xFFFF_FFFF,
            )
        {
            batcher.set_layer(7);
            translate_primitives_to_batcher(&[quad], batcher, rc);
            batcher.set_layer(0);
            self.custom_cursor_drawn = true;
        }
        self.frame_primitives.len()
    }
}

fn build_updated_account_from_field(cached: Option<&AccountLoginPayload>, field: &FieldScene3D) -> AccountLoginPayload {
    let mut acc = cached.cloned().unwrap_or_else(|| AccountLoginPayload {
        secret_code: field.entered.secret_code,
        account_name: field.entered.account_name,
        cargo: field.entered.cargo.clone(),
        cargo_coin: field.ui.hud.bars.cargo_coin,
        ..AccountLoginPayload::default()
    });
    acc.cargo_coin = field.ui.hud.bars.cargo_coin;
    let slot_idx = usize::from(field.entered.slot);
    if let Some(slot) = acc.slots.get_mut(slot_idx) {
        slot.occupied = true;
        slot.name = field.entered.mob_name;
        slot.score = field.ui.hud.bars.mob_state.mob.current_score;
        slot.equip = field.ui.hud.bars.mob_state.mob.equip;
        slot.guild = field.ui.hud.guild;
        slot.coin = field.ui.hud.bars.mob_state.coin;
        slot.exp = field.ui.hud.bars.mob_state.exp;
    }
    acc
}
