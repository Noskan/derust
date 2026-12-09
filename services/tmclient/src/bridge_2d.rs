//! Scene-to-renderer bridge (`SceneBridge2D`) uniting `SelectServerScene`, `SelectCharScene`
//! (`CharSelectPreview3D` 3D character turntables), and `FieldScene3D` (3D world + zone BGM),
//! routing packets via `NetPump` and translating `UiDrawPrimitive`s into `DrawBatcher2D`.

#![forbid(unsafe_code)]

use std::io;
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_entities::anisound_table::AniSoundTable;
use tmclient_scene::item_look_soa::{LookTableView, SceneItemLookSoA};

pub use crate::ui_render::prim_bridge::{BatchRenderCtx, translate_primitives_to_batcher};
use crate::{
    audio::AudioEngine,
    bootstrap::ClientBootstrapData,
    build_channel_ip_grid,
    clock_input::{ClientClock, UiInputSnapshot},
    entities_render::{CharSelectPreview3D, SlotPreview3DDescriptor},
    gpu::{GpuTextureCache, textures},
    load_scene_strdef, load_ui_strings,
    net_pump::NetPump,
    pump_widget_arena,
    scenes::{
        field_3d::{FieldScene3D, load_ani_sound_table},
        select_char::default_select_char_rc_records,
        select_server::default_select_server_rc_records,
        *,
    },
    ui_render::DrawBatcher2D,
    vfs::AssetVfs,
    widgets::{ScreenRect, UiDrawPrimitive, WidgetArena, encode_rc_bin_records},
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
    pub net: Option<&'a mut NetPump>,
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
    sel_char_rc_bytes: Vec<u8>,
    look_soa: SceneItemLookSoA,
    item_soa: ItemTableSoA,
    ani_sound: AniSoundTable,
    char_preview_3d: CharSelectPreview3D,
    last_char_previews: [SlotPreview3DDescriptor; 4],
    last_emit_ms: u32,
    frame_primitives: Vec<UiDrawPrimitive>,
    unsent_outbound: Vec<Vec<u8>>,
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
        let srv_arena = vfs
            .read("UI/SelServerScene2.bin")
            .ok()
            .and_then(|b| WidgetArena::from_rc_bin(&b, ui_ref).ok())
            .unwrap_or_else(|| WidgetArena::from_records(&default_select_server_rc_records(), ui_ref));
        let sel_char_rc_bytes = vfs
            .read("UI/SelCharScene2.bin")
            .ok()
            .filter(|b| WidgetArena::from_rc_bin(b, ui_ref).is_ok())
            .unwrap_or_else(|| encode_rc_bin_records(&default_select_char_rc_records()));

        let mut srv = SelectServerScene::new(srv_arena, boot.sn_table, build_channel_ip_grid(boot), 8);
        if let Ok(htm) = vfs.read("serv00.htm") {
            srv.apply_serv_htm(0, &htm, 1);
        }
        let _ = audio.play_music(0);
        Self {
            active: ActiveSceneState::SelectServer(Box::new(srv)),
            strdef,
            ui_strings,
            sel_char_rc_bytes,
            look_soa: SceneItemLookSoA::from_aos(&boot.items),
            item_soa: boot.item_soa.clone(),
            ani_sound: load_ani_sound_table(vfs),
            char_preview_3d: CharSelectPreview3D::new(),
            last_char_previews: Default::default(),
            last_emit_ms: 0,
            frame_primitives: Vec::with_capacity(64),
            unsent_outbound: Vec::new(),
        }
    }

    /// Returns the current [`ScenePhase`] discriminant.
    #[must_use]
    pub fn phase(&self) -> ScenePhase {
        match &self.active {
            ActiveSceneState::SelectServer(_) => ScenePhase::SelectServer,
            ActiveSceneState::SelectChar(_) => ScenePhase::SelectChar,
            ActiveSceneState::EnterField(f) => ScenePhase::EnterField(Box::new(f.entered.clone())),
        }
    }

    /// Immutable access to the active scene state.
    #[must_use]
    pub const fn active_state(&self) -> &ActiveSceneState {
        &self.active
    }

    /// Mutable access to [`FieldScene3D`] when in `ScenePhase::EnterField`.
    pub fn field_scene_mut(&mut self) -> Option<&mut FieldScene3D> {
        match &mut self.active {
            ActiveSceneState::EnterField(f) => Some(f),
            _ => None,
        }
    }

    /// Immutable access to [`FieldScene3D`] when in `ScenePhase::EnterField`.
    #[must_use]
    pub fn field_scene(&self) -> Option<&FieldScene3D> {
        match &self.active {
            ActiveSceneState::EnterField(f) => Some(f),
            _ => None,
        }
    }

    /// Latest 4-slot 3D character turntable descriptors evaluated during `ScenePhase::SelectChar`.
    #[must_use]
    pub const fn char_previews_3d(&self) -> &[SlotPreview3DDescriptor; 4] {
        &self.last_char_previews
    }

    /// Loaded `AniSound4.txt` animation/sound lookup table.
    #[must_use]
    pub const fn ani_sound(&self) -> &AniSoundTable {
        &self.ani_sound
    }

    /// Last frame's emitted [`UiDrawPrimitive`] slice.
    #[must_use]
    pub fn last_primitives(&self) -> &[UiDrawPrimitive] {
        &self.frame_primitives
    }

    /// Steps input routing, scene timers, outbound packet transmission, and inbound packet decoding.
    pub fn step_frame(&mut self, snap: &UiInputSnapshot, now_ms: u32, env: &mut SceneStepEnv<'_>) -> io::Result<()> {
        let strdef = &self.strdef;
        match &mut self.active {
            ActiveSceneState::SelectServer(srv) => {
                for ev in pump_widget_arena(&mut srv.widgets, snap, now_ms, env.audio) {
                    srv.handle_widget_event(ev, now_ms, strdef);
                }
                srv.tick(now_ms);
                self.unsent_outbound.extend(srv.take_outbound_packets());
            }
            ActiveSceneState::SelectChar(chr) => {
                let evs = pump_widget_arena(&mut chr.widgets, snap, now_ms, env.audio);
                let hit_ui = !evs.is_empty();
                for ev in evs {
                    chr.handle_widget_event(ev, now_ms, strdef);
                }
                let (cx, cy) = (snap.cursor_x as f32, snap.cursor_y as f32);
                if snap.left_just_pressed && !hit_ui && chr.is_unlocked() {
                    for p in &self.last_char_previews {
                        if p.occupied && p.viewport.contains(cx, cy) {
                            let _ = chr.select_slot(p.slot_index, strdef);
                            break;
                        }
                    }
                }
                if snap.right_down && snap.mouse_dx != 0 {
                    for p in &self.last_char_previews {
                        if p.occupied && p.viewport.contains(cx, cy) {
                            self.char_preview_3d
                                .rotate_slot_by(p.slot_index, snap.mouse_dx as f32 * 0.01);
                        }
                    }
                }
                chr.tick(now_ms);
                self.unsent_outbound.extend(chr.take_outbound_packets());
            }
            ActiveSceneState::EnterField(field) => {
                field.step_frame(
                    snap,
                    env.viewport_wh,
                    env.vfs,
                    env.boot,
                    env.tex_cache,
                    env.gpu_2d,
                    now_ms,
                    env.audio,
                );
                self.unsent_outbound.extend(field.take_outbound_packets());
            }
        }
        let mut inbound = Vec::new();
        if let Some(pump) = env.net.as_deref_mut() {
            for mut pkt in core::mem::take(&mut self.unsent_outbound) {
                let _ = pump.queue_packet(&mut pkt, now_ms)?;
            }
            let _ = pump.poll()?;
            while let Some((_op, _cid, pkt)) = pump.read_next_packet() {
                inbound.push(pkt);
            }
        }
        for pkt in inbound {
            self.inject_inbound_packet(&pkt, now_ms, env);
        }
        Ok(())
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
                    if let Some(pump) = env.net.as_deref_mut() {
                        pump.set_send_keyword_queue(&h.secret_code);
                    }
                    let ui_ref = self.ui_strings.as_deref();
                    let arena = WidgetArena::from_rc_bin(&self.sel_char_rc_bytes, ui_ref)
                        .unwrap_or_else(|_| WidgetArena::from_records(&default_select_char_rc_records(), ui_ref));
                    let _ = env.audio.play_music(0);
                    self.char_preview_3d = CharSelectPreview3D::new();
                    self.active = ActiveSceneState::SelectChar(Box::new(SelectCharScene::new(arena, h)));
                }
            }
            ActiveSceneState::SelectChar(chr) => {
                if let ScenePhase::EnterField(ef) = chr.on_packet(pkt, &self.strdef) {
                    let field = FieldScene3D::enter(
                        *ef,
                        env.vfs,
                        env.boot,
                        env.audio,
                        env.tex_cache,
                        env.gpu_2d,
                        env.viewport_wh,
                        now_ms,
                    );
                    self.active = ActiveSceneState::EnterField(Box::new(field));
                }
            }
            ActiveSceneState::EnterField(field) => {
                let _ = field.on_packet(pkt, env.vfs, env.boot, now_ms, env.audio);
            }
        }
    }

    /// Emits [`UiDrawPrimitive`]s (plus `SelectChar` `Preview3D` slots) and translates 2D widgets into `batcher`.
    pub fn emit_and_batch(
        &mut self,
        batcher: &mut DrawBatcher2D,
        rc: &mut BatchRenderCtx<'_>,
        vp_wh: [u32; 2],
    ) -> usize {
        self.frame_primitives.clear();
        let dt_s = (rc.now_ms.wrapping_sub(self.last_emit_ms).min(250) as f32) * 0.001;
        self.last_emit_ms = rc.now_ms;
        let atlas = rc.cache.ui_atlas().clone();
        batcher.clear();
        match &mut self.active {
            ActiveSceneState::SelectServer(s) => {
                s.emit_draw_primitives(&atlas, &mut self.frame_primitives);
                translate_primitives_to_batcher(&self.frame_primitives, batcher, rc);
            }
            ActiveSceneState::SelectChar(c) => {
                c.emit_draw_primitives(&atlas, &mut self.frame_primitives);
                for (idx, _) in c.account.slots.iter().enumerate().filter(|(_, s)| s.occupied) {
                    let has = self
                        .frame_primitives
                        .iter()
                        .any(|p| matches!(p, UiDrawPrimitive::Preview3D { obj_index, .. } if *obj_index == idx as i32));
                    if !has {
                        self.frame_primitives.push(UiDrawPrimitive::Preview3D {
                            dst_rect: ScreenRect::new(40.0 + (idx as f32) * 180.0, 110.0, 156.0, 300.0),
                            obj_index: idx as i32,
                        });
                    }
                }
                let look = LookTableView::Soa(&self.look_soa, &self.item_soa);
                self.last_char_previews = self.char_preview_3d.sync_and_step(
                    c,
                    &self.frame_primitives,
                    look,
                    &self.ani_sound,
                    rc.now_ms,
                    if dt_s > 0.0 { dt_s } else { 0.016 },
                );
                translate_primitives_to_batcher(&self.frame_primitives, batcher, rc);
            }
            ActiveSceneState::EnterField(f) => {
                f.emit_and_batch_field_2d(vp_wh, &mut self.frame_primitives, batcher, rc);
            }
        }
        let _ = batcher.finalize_batches();
        self.frame_primitives.len()
    }
}
