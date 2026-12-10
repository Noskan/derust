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
    net_pump::NetPump,
    pump_widget_arena,
    scenes::{
        field_3d::{FieldScene3D, load_ani_sound_table},
        pregame_stage_3d::{
            CamKeyframe, PregameCamMode, build_fresh_server_scene, emit_select_char_frame, parse_cam_action_bin,
            selchar_cam_mode, step_select_char_input,
        },
        select_char::default_select_char_rc_records,
        select_server::BTN_SERVER_SEL_OK,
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
            frame_primitives: Vec::with_capacity(64),
            unsent_outbound: Vec::new(),
            packet_audit: BTreeMap::new(),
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
        let strdef = &self.strdef;
        let (mut connect_trigger, mut back_to_srv) = (false, false);
        match &mut self.active {
            ActiveSceneState::SelectServer(srv) => {
                srv.layout_for_viewport(env.viewport_wh);
                for ev in pump_widget_arena(&mut srv.widgets, snap, now_ms, env.audio) {
                    connect_trigger |= ev == WidgetEvent::ButtonClicked(BTN_SERVER_SEL_OK);
                    srv.handle_widget_event(ev, now_ms, strdef);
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
            }
        }
        if back_to_srv {
            *env.net = None;
            let (rc_b, ui_b) = (self.sel_srv_rc_bytes.as_deref(), self.ui_strings.as_deref());
            let srv = build_fresh_server_scene(env.vfs, env.boot, rc_b, ui_b);
            (self.scene_enter_ms, self.hovered_char_slot) = (Some(now_ms), None);
            self.active = ActiveSceneState::SelectServer(Box::new(srv));
            return Ok(());
        }
        if connect_trigger && let ActiveSceneState::SelectServer(srv) = &mut self.active {
            ensure_server_tcp(srv, env.boot, env.connect_addr, env.net, strdef);
        }
        let srv_mut = match &mut self.active {
            ActiveSceneState::SelectServer(s) => Some(s.as_mut()),
            _ => None,
        };
        let out_q = &mut self.unsent_outbound;
        for pkt in pump_scene_network(srv_mut, env.boot, env.connect_addr, env.net, out_q, now_ms, strdef)? {
            self.inject_inbound_packet(&pkt, now_ms, env);
        }
        Ok(())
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
                        env.clock.sync_server_time(h.server_tick);
                    }
                    if let Some(pump) = env.net.as_mut() {
                        pump.set_send_keyword_queue(&h.secret_code);
                    }
                    let ui_ref = self.ui_strings.as_deref();
                    let arena = WidgetArena::from_rc_bin(&self.sel_char_rc_bytes, ui_ref)
                        .unwrap_or_else(|_| WidgetArena::from_records(&default_select_char_rc_records(), ui_ref));
                    let _ = env.audio.play_music(0);
                    (self.char_preview_3d, self.hovered_char_slot, self.scene_enter_ms) =
                        (CharSelectPreview3D::new(), None, Some(now_ms));
                    let mut chr = SelectCharScene::new(arena, h);
                    chr.attach_vfs_class_assets(env.vfs);
                    chr.layout_for_viewport(env.viewport_wh);
                    self.active = ActiveSceneState::SelectChar(Box::new(chr));
                }
            }
            ActiveSceneState::SelectChar(chr) => {
                if let ScenePhase::EnterField(ef) = chr.on_packet(pkt, &self.strdef) {
                    let mut enter_ms = now_ms;
                    if let Ok(hdr) = PacketHeader::decode(pkt)
                        && hdr.tick != 0
                    {
                        env.clock.sync_server_time(hdr.tick);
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
        let _ = batcher.finalize_batches();
        self.frame_primitives.len()
    }
}
