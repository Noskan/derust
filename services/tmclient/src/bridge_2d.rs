//! 2D scene-to-renderer bridge (`SceneBridge2D`) translating `widgets::UiDrawPrimitive`
//! into `ui_render::DrawBatcher2D` + `Cp1252FontAtlas` + `GpuTextureCache`, wiring
//! `SelectServerScene` / `SelectCharScene` packets through `NetPump`, and triggering
//! `AudioEngine` BGM (`play_music(0)`) and UI button click SFX.

#![forbid(unsafe_code)]

use std::io;
use tmclient_assets::tex_policy::TextureCategory;

use crate::scenes::{select_char::default_select_char_rc_records, select_server::default_select_server_rc_records, *};
use crate::ui_render::{Cp1252FontAtlas, DrawBatcher2D, TextRunStyle2D, TexturedQuad2D};
use crate::{
    audio::AudioEngine, bootstrap::ClientBootstrapData, build_channel_ip_grid, clock_input::*, gpu::*,
    load_scene_strdef, load_ui_strings, net_pump::NetPump, try_upload_vfs_ui_tex, vfs::AssetVfs, widgets::*,
    wire_audio_and_ui_tables,
};

/// Default UI button click sound effect slot (`53` = `sound\click.wav`) when a button specifies `0`.
pub const DEFAULT_UI_CLICK_SFX_ID: usize = 53;

/// Active pre-game or world-entry lifecycle state managed by [`SceneBridge2D`].
#[derive(Debug)]
pub enum ActiveSceneState {
    SelectServer(Box<SelectServerScene>),
    SelectChar(Box<SelectCharScene>),
    EnterField(Box<EnteredFieldState>),
}

/// Borrowed font, texture cache, VFS, and optional GPU upload resources for 2D primitive batching.
pub struct BatchRenderCtx<'a> {
    pub font: &'a Cp1252FontAtlas,
    pub cache: &'a mut GpuTextureCache,
    pub vfs: Option<&'a AssetVfs>,
    pub gpu: textures::GpuUploadCtx<'a>,
    pub now_ms: u32,
}

/// Bridges active 2D pre-game scenes with [`InputBridge`], [`NetPump`], [`AudioEngine`], and [`DrawBatcher2D`].
pub struct SceneBridge2D {
    active: ActiveSceneState,
    strdef: StrDefTable,
    ui_strings: Option<Vec<[u8; 64]>>,
    sel_char_rc_bytes: Vec<u8>,
    frame_primitives: Vec<UiDrawPrimitive>,
    unsent_outbound: Vec<Vec<u8>>,
}

impl SceneBridge2D {
    /// Boots the 2D scene bridge from `vfs` and `boot`, wiring `audio` (`play_music(0)`) and `cache`.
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
            ActiveSceneState::EnterField(ef) => ScenePhase::EnterField(ef.clone()),
        }
    }

    /// Immutable access to the active scene state.
    #[must_use]
    pub const fn active_state(&self) -> &ActiveSceneState {
        &self.active
    }

    /// Last frame's emitted [`UiDrawPrimitive`] slice.
    #[must_use]
    pub fn last_primitives(&self) -> &[UiDrawPrimitive] {
        &self.frame_primitives
    }

    /// Steps input routing, scene timers, outbound packet transmission, and inbound packet decoding.
    pub fn step_frame(
        &mut self,
        snap: &UiInputSnapshot,
        now_ms: u32,
        clock: &mut ClientClock,
        net: Option<&mut NetPump>,
        audio: &mut AudioEngine,
    ) -> io::Result<()> {
        let strdef = &self.strdef;
        match &mut self.active {
            ActiveSceneState::SelectServer(srv) => {
                for ev in pump_arena(&mut srv.widgets, snap, now_ms, audio) {
                    srv.handle_widget_event(ev, now_ms, strdef);
                }
                srv.tick(now_ms);
                self.unsent_outbound.extend(srv.take_outbound_packets());
            }
            ActiveSceneState::SelectChar(chr) => {
                for ev in pump_arena(&mut chr.widgets, snap, now_ms, audio) {
                    chr.handle_widget_event(ev, now_ms, strdef);
                }
                chr.tick(now_ms);
                self.unsent_outbound.extend(chr.take_outbound_packets());
            }
            ActiveSceneState::EnterField(_) => {}
        }
        let Some(pump) = net else { return Ok(()) };
        for mut pkt in core::mem::take(&mut self.unsent_outbound) {
            let _ = pump.queue_packet(&mut pkt, now_ms)?;
        }
        let _ = pump.poll()?;
        while let Some((_op, _cid, pkt)) = pump.read_next_packet() {
            match &mut self.active {
                ActiveSceneState::SelectServer(srv) => {
                    if srv.on_packet(&pkt, &self.strdef) == ScenePhase::SelectChar
                        && let Some(h) = srv.take_login_handoff()
                    {
                        if h.server_tick != 0 {
                            clock.sync_server_time(h.server_tick);
                        }
                        pump.set_send_keyword_queue(&h.secret_code);
                        let ui_ref = self.ui_strings.as_deref();
                        let arena = WidgetArena::from_rc_bin(&self.sel_char_rc_bytes, ui_ref)
                            .unwrap_or_else(|_| WidgetArena::from_records(&default_select_char_rc_records(), ui_ref));
                        let _ = audio.play_music(0);
                        self.active = ActiveSceneState::SelectChar(Box::new(SelectCharScene::new(arena, h)));
                    }
                }
                ActiveSceneState::SelectChar(chr) => {
                    if let ScenePhase::EnterField(ef) = chr.on_packet(&pkt, &self.strdef) {
                        self.active = ActiveSceneState::EnterField(ef);
                    }
                }
                ActiveSceneState::EnterField(_) => {}
            }
        }
        Ok(())
    }

    /// Emits [`UiDrawPrimitive`]s from the active scene and translates them into `batcher`.
    pub fn emit_and_batch(&mut self, batcher: &mut DrawBatcher2D, rc: &mut BatchRenderCtx<'_>) -> usize {
        self.frame_primitives.clear();
        let atlas = rc.cache.ui_atlas();
        match &self.active {
            ActiveSceneState::SelectServer(s) => s.emit_draw_primitives(atlas, &mut self.frame_primitives),
            ActiveSceneState::SelectChar(c) => c.emit_draw_primitives(atlas, &mut self.frame_primitives),
            ActiveSceneState::EnterField(_) => {}
        }
        batcher.clear();
        translate_primitives_to_batcher(&self.frame_primitives, batcher, rc);
        let _ = batcher.finalize_batches();
        self.frame_primitives.len()
    }
}

fn pump_arena(
    arena: &mut WidgetArena,
    snap: &UiInputSnapshot,
    now_ms: u32,
    audio: &mut AudioEngine,
) -> Vec<WidgetEvent> {
    let (cx, cy, mut out) = (snap.cursor_x as f32, snap.cursor_y as f32, Vec::new());
    arena.on_mouse_move(cx, cy);
    if snap.left_just_pressed
        && let Some(ev) = arena.on_mouse_down(cx, cy)
    {
        play_click_sfx(arena, ev, now_ms, audio);
        out.push(ev);
    }
    if snap.left_just_released
        && let Some(ev) = arena.on_mouse_up(cx, cy)
    {
        play_click_sfx(arena, ev, now_ms, audio);
        out.push(ev);
    }
    for &b in snap
        .keys_pressed
        .iter()
        .filter(|&&k| matches!(k, 8 | 9 | 13))
        .chain(&snap.typed_cp1252)
    {
        if let Some(ev) = arena.on_char_cp1252(b) {
            out.push(ev);
        }
    }
    out
}

/// Translates renderer-agnostic [`UiDrawPrimitive`] commands into [`DrawBatcher2D`].
pub fn translate_primitives_to_batcher(
    primitives: &[UiDrawPrimitive],
    batcher: &mut DrawBatcher2D,
    rc: &mut BatchRenderCtx<'_>,
) {
    for prim in primitives {
        rc.emit(batcher, prim);
    }
}

impl BatchRenderCtx<'_> {
    fn emit(&mut self, b: &mut DrawBatcher2D, prim: &UiDrawPrimitive) {
        match prim {
            UiDrawPrimitive::SolidRect {
                dst_rect: r,
                color_argb: c,
            } => {
                b.push_solid_rect(r.x, r.y, r.width, r.height, *c, BlendMode2D::Alpha);
            }
            UiDrawPrimitive::SpriteQuad {
                texture_index,
                src_rect,
                dst_rect,
                color_argb,
            } => {
                self.emit_sprite(b, *texture_index, *src_rect, *dst_rect, *color_argb);
            }
            UiDrawPrimitive::ProgressBar {
                dst_rect: r,
                ratio,
                fill_color_argb: fc,
                bg_color_argb: bg,
                style,
                texture_set,
            } => {
                if (*bg & 0xFF00_0000) != 0 {
                    b.push_solid_rect(r.x, r.y, r.width, r.height, *bg, BlendMode2D::Alpha);
                }
                let p = ratio.clamp(0.0, 1.0);
                if p <= 0.0 {
                    return;
                }
                if *style == 2 {
                    b.push_progress_fan(r.x, r.y, r.width, r.height, p, *fc);
                    return;
                }
                let fill = if *style == 3 {
                    ScreenRect::new(r.x, r.y + r.height * (1.0 - p), r.width, r.height * p)
                } else {
                    ScreenRect::new(r.x, r.y, r.width * p, r.height)
                };
                if let Some(sq) = resolve_atlas_quad(self.cache.ui_atlas(), *texture_set, 0, fill, *fc) {
                    self.emit(b, &sq);
                } else {
                    b.push_solid_rect(fill.x, fill.y, fill.width, fill.height, *fc, BlendMode2D::Alpha);
                }
            }
            UiDrawPrimitive::TextLabel {
                dst_rect: r,
                text_cp1252,
                color_argb,
                shadow,
                align,
                check_zero,
            } => {
                let tw = self.font.measure_cp1252_width(text_cp1252, 1.0);
                let tx = match align {
                    TextAlign::Left => r.x + 2.0,
                    TextAlign::NoMargin => r.x,
                    TextAlign::Center | TextAlign::Battle => r.x + ((r.width - tw) * 0.5).max(0.0),
                    TextAlign::Right => r.x + (r.width - tw - 2.0).max(0.0),
                };
                let ty = r.y + ((r.height - self.font.line_height_px()) * 0.5).max(0.0);
                let st = TextRunStyle2D {
                    color_argb: *color_argb,
                    shade_argb: shadow.then_some(0xFF00_0000),
                    check_zero: *check_zero,
                    ..Default::default()
                };
                b.push_cp1252_text(self.font, tx, ty, text_cp1252, &st);
            }
            UiDrawPrimitive::Preview3D { .. } => {}
        }
    }

    fn emit_sprite(&mut self, b: &mut DrawBatcher2D, ti: i32, [sx, sy, sw, sh]: [i32; 4], r: ScreenRect, col: u32) {
        if ti < 0 {
            if (col & 0xFF00_0000) != 0 {
                b.push_solid_rect(r.x, r.y, r.width, r.height, col, BlendMode2D::Alpha);
            }
            return;
        }
        let handle = TextureHandle::from_category(TextureCategory::Ui, ti as u32);
        if self.cache.get(handle).is_none() {
            try_upload_vfs_ui_tex(self.cache, self.vfs, self.gpu, ti as usize, self.now_ms);
        }
        self.cache.touch(handle, self.now_ms);
        let dw = (sx.max(0) + sw.max(1)).max(256) as u32;
        let dh = (sy.max(0) + sh.max(1)).max(256) as u32;
        let (tw, th) = self.cache.dimensions(handle).unwrap_or((dw, dh));
        let (fw, fh) = (tw.max(1) as f32, th.max(1) as f32);
        let (u0, v0) = (sx as f32 / fw, sy as f32 / fh);
        let uv_rect = [u0, v0, (sx + sw) as f32 / fw, (sy + sh) as f32 / fh];
        let (dst_rect, blend_mode) = ([r.x, r.y, r.width, r.height], BlendMode2D::Alpha);
        b.push_textured_quad(&TexturedQuad2D {
            texture: handle,
            dst_rect,
            uv_rect,
            argb_color: col,
            rotation_rad: 0.0,
            blend_mode,
        });
    }
}

fn play_click_sfx(arena: &WidgetArena, ev: WidgetEvent, now_ms: u32, audio: &mut AudioEngine) {
    let WidgetEvent::ButtonClicked(id) = ev else { return };
    let sid = match arena.get(id).map(|n| &n.payload) {
        Some(ControlPayload::Button { sound_id, .. }) => *sound_id,
        _ => 0,
    };
    let c0 = DEFAULT_UI_CLICK_SFX_ID;
    if sid >= 0 {
        let (p, fb) = if sid <= 1 { (c0, 0) } else { (sid as usize, c0) };
        if audio.play_sfx(p, 0.0, 0, u64::from(now_ms)).is_none() && sid != 1 {
            let _ = audio.play_sfx(fb, 0.0, 0, u64::from(now_ms));
        }
    }
}
