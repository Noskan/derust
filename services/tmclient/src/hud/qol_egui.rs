//! Native `egui 0.36.2` `[F5]` Quality-of-Life Hub (`QolEguiHub`) replacing C++ Dear ImGui
//! `client/src/ui/QolHub.cpp` in `100%` Safe Rust (`#![forbid(unsafe_code)]`, **Wave 19 Part C**).

#![forbid(unsafe_code)]

use egui::{
    Button, Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, ProgressBar, RadioButton, RawInput, Slider,
};
use tmclient_gameplay::qol_catalog::{
    CATEGORY_FULL_NAMES, GRADE_LABELS, LOOT_CATEGORIES, LOOT_HELP, LOOT_PRESET_LABELS, MSG_QOL_LOOT_FILTER_OPCODE,
    QUALITY_LABELS, QolCatalogSoA,
};
use tmclient_gameplay::qol_engine::{MSG_QOL_LOOT_FILTER_BYTES, PlayerSnapshot, QolEngine};
use tmclient_gameplay::qol_format::{format_grade_summary, format_quality_summary, format_uint_with_dots};
use tmclient_gameplay::qol_packets::decode_loot_filter_packet;
use tmclient_ui::cc_macro::{CcMacroState, CcUiSync, VisualOptionsState};

use crate::{bootstrap::cp1252_to_string, clock_input::UiInputSnapshot};

/// Win32 virtual key code for `[F5]` (`VK_F5 = 0x74`), toggling the QoL Hub overlay.
pub const VK_F5: u8 = 0x74;

/// Active tab inside [`QolEguiHub`].
#[rustfmt::skip]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QolTab {
    /** Tab 1 — Central de Teleporte (28 destinations + 64-bit ASCII bloom filter). */ #[default] Teleport,
    /** Tab 2 — Filtro de Drop & Auto-Venda (`QolLootFilter.cfg` + `0x03F1` sync). */ LootFilter,
    /** Tab 3 — Controle de Combate (`C.C` 1:1 shared `CcMacroState`). */ CombatControl,
    /** Tab 4 — Opções & Visual (camera, roof alpha fade, weather, VFX, SFX/BGM). */ VisualOptions,
}

/// Shared visual, roof-fade, weather, and audio state edited by **Tab 4 — Opções & Visual**.
#[rustfmt::skip]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QolVisualAudioSettings {
    /** Core classic HUD visual options (`camera_mode`, `show_effects`, `draw_fps`, `chat_back_light`). */ pub visual: VisualOptionsState,
    /** True when player is inside a dungeon (`camera_mode == 1` locked). */ pub in_dungeon: bool,
    /** Enables roof-fade alpha attenuation above the local character. */ pub roof_alpha_fade: bool,
    /** Target roof opacity (`0.15..=1.0`) when `roof_alpha_fade` is active. */ pub roof_fade_opacity: f32,
    /** Enables field rain/snow weather particle simulation. */ pub weather_enabled: bool,
    /** Mutes positional/UI SFX playback. */ pub sfx_muted: bool,
    /** Master SFX gain (`0.0..=1.0`). */ pub sfx_volume: f32,
    /** Mutes streaming BGM playback. */ pub bgm_muted: bool,
    /** Master BGM gain (`0.0..=1.0`). */ pub bgm_volume: f32,
    /** Set when the user clicks "Alternar Câmera" in Tab 4. */ pub camera_cycle_requested: bool,
}

impl Default for QolVisualAudioSettings {
    #[rustfmt::skip]
    fn default() -> Self {
        Self { visual: VisualOptionsState::default(), in_dungeon: false, roof_alpha_fade: true, roof_fade_opacity: 0.35, weather_enabled: true, sfx_muted: false, sfx_volume: 1.0, bgm_muted: false, bgm_volume: 1.0, camera_cycle_requested: false }
    }
}

/// Per-frame tessellated primitives, texture deltas, packets, and config sync outputs of [`QolEguiHub`].
#[rustfmt::skip]
#[derive(Clone, Debug, Default)]
pub struct QolFrameOutput {
    /** Clipped triangle meshes ready for [`super::egui_gpu::EguiWgpuPass`]. */ pub primitives: Vec<egui::ClippedPrimitive>,
    /** Font and UI texture uploads/frees produced by `egui`. */ pub textures_delta: egui::TexturesDelta,
    /** Effective DPI scale factor (`pixels_per_point`). */ pub pixels_per_point: f32,
    /** Outbound `16B` `MSG_QOL_TELEPORT` (`0x02F0`) and `28B` `MSG_QOL_LOOT_FILTER` (`0x03F1`) packets. */ pub outbound_packets: Vec<Vec<u8>>,
    /** Newly serialized `QolLootFilter.cfg` text whenever Tab 2 mutates filter settings. */ pub saved_loot_cfg: Option<String>,
    /** Latest `CcUiSync` snapshot whenever Tab 3 mutates [`CcMacroState`]. */ pub cc_sync: Option<CcUiSync>,
}

impl Drop for QolFrameOutput {
    #[rustfmt::skip]
    fn drop(&mut self) { self.textures_delta.clear(); }
}

/// Pure-Rust `egui 0.36.2` `[F5]` Quality-of-Life Hub with zero C/X11/clipboard platform dependencies.
#[rustfmt::skip]
#[derive(Clone, Default)]
pub struct QolEguiHub {
    /** Headless-safe `egui::Context` driving layout and tessellation. */ pub ctx: egui::Context,
    /** Pure domain state machine (`QolEngine`) for teleport & loot filter. */ pub engine: QolEngine,
    /** Cache-aligned `QolCatalogSoA` with 64-bit ASCII bloom masks for all 28 destinations. */ pub catalog_soa: QolCatalogSoA,
    /** Currently selected QoL Hub tab. */ pub active_tab: QolTab,
    pixels_per_point: f32,
    prev_buttons: [bool; 3],
    wants_pointer: bool,
    wants_keyboard: bool,
    last_frame_ms: u32,
    smoothed_fps: f32,
}

impl QolEguiHub {
    /// Creates a new [`QolEguiHub`] with dark theme and initialized [`QolCatalogSoA`].
    #[must_use]
    #[rustfmt::skip]
    pub fn new() -> Self { Self::with_loot_config(None) }

    /// Creates a [`QolEguiHub`] initialized from optional `QolLootFilter.cfg` contents.
    #[must_use]
    #[rustfmt::skip]
    pub fn with_loot_config(cfg_contents: Option<&str>) -> Self {
        let mut hub = Self { pixels_per_point: 1.0, ..Self::default() };
        hub.ctx.set_theme(egui::Theme::Dark);
        hub.engine.init_with_config(cfg_contents);
        hub
    }
    /// Sets the window HiDPI scale factor (`pixels_per_point`) used for `egui` tessellation.
    pub fn set_pixels_per_point(&mut self, ppp: f32) {
        if ppp.is_finite() && ppp > 0.0 {
            self.pixels_per_point = ppp.clamp(0.5, 4.0);
        }
    }
    /// Returns `true` when the `[F5]` QoL Hub window is currently open.
    #[must_use]
    #[rustfmt::skip]
    pub const fn is_visible(&self) -> bool { self.engine.visible }
    /// Explicitly opens or closes the `[F5]` QoL Hub window.
    #[rustfmt::skip]
    pub fn set_visible(&mut self, visible: bool) {
        self.engine.visible = visible;
        (self.wants_pointer, self.wants_keyboard) = (self.wants_pointer && visible, self.wants_keyboard && visible);
    }
    /// Returns `true` when the `egui` hub (or top-right `[F5]` pill) is hovering or capturing pointer input.
    #[must_use]
    #[rustfmt::skip]
    pub const fn wants_pointer_input(&self) -> bool { self.wants_pointer }
    /// Returns `true` when an `egui` text field owns keyboard focus.
    #[must_use]
    #[rustfmt::skip]
    pub const fn wants_keyboard_input(&self) -> bool { self.engine.visible && self.wants_keyboard }
    /// Latest smoothed frame rate reported by the QoL HUD (`D5-11`).
    #[must_use]
    pub const fn smoothed_fps(&self) -> f32 {
        self.smoothed_fps
    }

    /// Decodes and applies inbound `0x03F1` (`MSG_QOL_LOOT_FILTER`, `28` bytes) server sync packets.
    #[rustfmt::skip]
    pub fn on_packet(&mut self, pkt: &[u8]) -> bool {
        pkt.len() >= MSG_QOL_LOOT_FILTER_BYTES && u16::from_le_bytes([pkt[4], pkt[5]]) == MSG_QOL_LOOT_FILTER_OPCODE
            && decode_loot_filter_packet(pkt).map(|d| self.engine.on_packet_loot_filter(&d)).is_some()
    }

    /// Translates [`UiInputSnapshot`] (`[F5]` `0x74` toggle, cursor, buttons, wheel, keys, CP1252 chars) into [`RawInput`].
    #[rustfmt::skip]
    pub fn build_raw_input(&mut self, s: &UiInputSnapshot, vp: [u32; 2], now_ms: u32) -> RawInput {
        self.engine.init_with_config(None);
        if s.keys_pressed.contains(&VK_F5) {
            self.set_visible(!self.engine.visible);
        } else if self.engine.visible && !self.wants_keyboard && s.keys_pressed.contains(&0x1B) {
            self.set_visible(false);
        }
        let pos = egui::pos2(s.cursor_x as f32, s.cursor_y as f32);
        let mut mods = Modifiers::NONE;
        (mods.alt, mods.ctrl, mods.shift, mods.command) = (s.alt, s.ctrl, s.shift, s.ctrl);
        let mut ev = vec![Event::PointerMoved(pos)];
        let pbtns = [PointerButton::Primary, PointerButton::Secondary, PointerButton::Middle];
        let (down, jp, jr) = ([s.left_down, s.right_down, s.middle_down], [s.left_just_pressed, s.right_just_pressed, false], [s.left_just_released, s.right_just_released, false]);
        for (i, (&button, prev)) in pbtns.iter().zip(&mut self.prev_buttons).enumerate() {
            if jp[i] || (!*prev && down[i]) { ev.push(Event::PointerButton { pos, button, pressed: true, modifiers: mods }); }
            if jr[i] || (*prev && !down[i]) { ev.push(Event::PointerButton { pos, button, pressed: false, modifiers: mods }); }
            *prev = down[i];
        }
        if s.wheel_delta != 0 {
            let dy = s.wheel_delta as f32 / if s.wheel_delta.abs() >= 60 { 120.0 } else { 1.0 };
            ev.push(Event::MouseWheel { unit: MouseWheelUnit::Line, delta: egui::vec2(0.0, dy), phase: egui::TouchPhase::Move, modifiers: mods });
        }
        for (&vk, pressed) in s.keys_pressed.iter().map(|k| (k, true)).chain(s.keys_released.iter().map(|k| (k, false))) {
            if let Some(key) = map_vk_to_egui_key(vk) {
                ev.push(Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: mods });
            }
        }
        let mut txt = s.typed_cp1252.clone();
        txt.retain(|&b| b >= 0x20 && b != 0x7F);
        if !txt.is_empty() { ev.push(Event::Text(cp1252_to_string(&txt))); }
        let sz = egui::vec2(vp[0].max(1) as f32, vp[1].max(1) as f32);
        let mut raw = RawInput::default();
        (raw.screen_rect, raw.time, raw.events) = (Some(egui::Rect::from_min_size(Pos2::ZERO, sz)), Some(f64::from(now_ms) * 0.001), ev);
        raw
    }

    /// Runs one deterministic `egui` QoL Hub frame over [`QolEngine`], [`CcMacroState`], and [`QolVisualAudioSettings`].
    #[allow(clippy::too_many_arguments)]
    #[rustfmt::skip]
    pub fn step_frame(&mut self, snap: &UiInputSnapshot, vp: [u32; 2], now_ms: u32, player: &PlayerSnapshot, pos_xy: (i32, i32), cc: &mut CcMacroState, va: &mut QolVisualAudioSettings) -> QolFrameOutput {
        let dt_ms = now_ms.wrapping_sub(self.last_frame_ms);
        if self.last_frame_ms != 0 && dt_ms > 0 && dt_ms < 2_000 {
            let inst_fps = 1000.0 / (dt_ms as f32);
            self.smoothed_fps = if self.smoothed_fps <= 1.0 { inst_fps } else { self.smoothed_fps * 0.85 + inst_fps * 0.15 };
        }
        self.last_frame_ms = now_ms;
        let ppp = if self.pixels_per_point.is_finite() && self.pixels_per_point > 0.0 { self.pixels_per_point } else { 1.0 };
        let (mut out, raw_input) = (QolFrameOutput::default(), self.build_raw_input(snap, vp, now_ms));
        out.pixels_per_point = ppp;
        if let Some(pkt28) = self.engine.update_periodic(player.char_id, player.char_id != 0) { out.outbound_packets.push(pkt28.to_vec()); }
        self.ctx.set_pixels_per_point(ppp);
        let (ctx, mut open) = (self.ctx.clone(), self.engine.visible);
        let (vw, vh) = (vp[0].max(320) as f32, vp[1].max(240) as f32);
        let win_w = 660.0_f32.min((vw - 24.0).max(320.0));
        let win_h = 430.0_f32.min((vh - 24.0).max(240.0));
        let win_pos = [((vw - win_w) * 0.5).max(8.0), ((vh - win_h) * 0.5).max(8.0)];
        let fps_val = self.smoothed_fps.round().max(0.0) as u32;
        let full = ctx.run_ui(raw_input, |root_ui| {
            // `D5-11`: top-right clickable `[F5] QoL` pill when closed + live FPS overlay when `draw_fps` is on.
            if !open {
                let pill_x = (vw - 232.0).max(8.0);
                egui::Area::new(egui::Id::new("qol_f5_pill"))
                    .fixed_pos([pill_x, 8.0])
                    .default_size([136.0, 24.0])
                    .show(root_ui.ctx(), |ui| {
                        if ui.is_sizing_pass() { ui.ctx().request_discard("qol_pill_sizing"); }
                        ui.horizontal(|ui| {
                            if ui.small_button("[F5] QoL").clicked() { open = true; }
                            if va.visual.draw_fps {
                                ui.label(format!("FPS:{fps_val}"));
                            }
                        });
                    });
            } else {
                if va.visual.draw_fps {
                    egui::Area::new(egui::Id::new("qol_fps_badge"))
                        .fixed_pos([(vw - 210.0).max(8.0), 8.0])
                        .default_size([72.0, 22.0])
                        .show(root_ui.ctx(), |ui| {
                            if ui.is_sizing_pass() { ui.ctx().request_discard("qol_fps_sizing"); }
                            ui.label(format!("FPS:{fps_val}"));
                        });
                }
                egui::Window::new("Hub de Qualidade de Vida [F5]").open(&mut open).fade_in(false).fade_out(false).default_pos(win_pos).default_size([win_w, win_h]).constrain(true).collapsible(false).show(root_ui.ctx(), |ui| {
                    if ui.is_sizing_pass() { ui.ctx().request_discard("qol_sizing"); }
                    ui.horizontal(|ui| {
                        for (t, l) in [(QolTab::Teleport, "Central de Teleporte"), (QolTab::LootFilter, "Filtro de Drop & Auto-Venda"), (QolTab::CombatControl, "Controle de Combate (C.C)"), (QolTab::VisualOptions, "Opções & Visual")] {
                            ui.selectable_value(&mut self.active_tab, t, l);
                        }
                    });
                    ui.separator();
                    match self.active_tab {
                        QolTab::Teleport => self.ui_teleport_tab(ui, player, now_ms, &mut out),
                        QolTab::LootFilter => self.ui_loot_tab(ui, player, &mut out),
                        QolTab::CombatControl => Self::ui_cc_tab(ui, pos_xy, cc, &mut out),
                        QolTab::VisualOptions => Self::ui_visual_tab(ui, va),
                    }
                });
            }
        });
        self.engine.visible = open;
        (self.wants_pointer, self.wants_keyboard) = (self.ctx.egui_wants_pointer_input(), self.engine.visible && self.ctx.egui_wants_keyboard_input());
        (out.pixels_per_point, out.textures_delta, out.primitives) = (full.pixels_per_point, full.textures_delta, self.ctx.tessellate(full.shapes, full.pixels_per_point));
        out
    }

    #[rustfmt::skip]
    fn ui_teleport_tab(&mut self, ui: &mut egui::Ui, player: &PlayerSnapshot, now_ms: u32, out: &mut QolFrameOutput) {
        ui.horizontal(|ui| {
            ui.label("Buscar:");
            let mut q = self.engine.search_query.clone();
            if ui.text_edit_singleline(&mut q).changed() { self.engine.set_search(&q); }
            if !self.engine.search_query.is_empty() && ui.small_button("Limpar").clicked() { self.engine.set_search(""); }
        });
        ui.horizontal(|ui| {
            for (c, l) in [(-1, "Todos"), (0, "Cidades"), (1, "Quests"), (2, "Caça"), (3, "Dungeons/Bosses")] {
                ui.selectable_value(&mut self.engine.category_filter, c, l);
            }
        });
        let (mut rows, mut tp_req) = ([(0_u16, 0_u8); 28], None);
        let count = self.engine.filter_and_select_into(None, Some(&self.catalog_soa), &mut rows);
        egui::ScrollArea::vertical().max_height(170.0).show(ui, |ui| {
            for &(id, sel) in &rows[..count] {
                if let Some(d) = self.catalog_soa.destination_by_id(id) {
                    let ok = self.engine.can_teleport_to(Some(d), player, now_ms).allowed;
                    let r = ui.selectable_label(sel != 0, format!("{}  [{}]", d.name, d.badge));
                    if r.clicked() { self.engine.selected_dest_id = d.id; }
                    if r.double_clicked() && ok { tp_req = Some(d.id); }
                }
            }
        });
        if let Some(d) = (count > 0).then(|| self.catalog_soa.destination_by_id(self.engine.selected_dest_id)).flatten() {
            let cn = CATEGORY_FULL_NAMES.get(d.category as usize).copied().unwrap_or("");
            let xy = if d.dynamic_kingdom { "Dinâmicas (Reino)".into() } else { format!("{}, {}", d.x, d.y) };
            ui.strong(format!("{} — {cn} ({xy})", d.name));
            ui.label(format!("{} {}", d.desc_line1, d.desc_line2));
            let chk = self.engine.can_teleport_to_id(d.id, player, now_ms);
            ui.label(&chk.reason);
            if chk.cooldown_permille >= 0 { ui.add(ProgressBar::new(chk.cooldown_permille as f32 / 1000.0)); }
            if ui.add_enabled(chk.allowed, Button::new("TELEPORTAR")).clicked() { tp_req = Some(d.id); }
        }
        if let Some(p) = tp_req.and_then(|id| self.engine.try_teleport_id(id, player, now_ms, Some(&self.catalog_soa))) {
            out.outbound_packets.push(p.to_vec());
        }
    }

    #[rustfmt::skip]
    fn ui_loot_tab(&mut self, ui: &mut egui::Ui, player: &PlayerSnapshot, out: &mut QolFrameOutput) {
        let (e, mut mut_cfg, mut flags) = (&mut self.engine, false, 0_u8);
        ui.horizontal(|ui| {
            mut_cfg |= ui.checkbox(&mut e.loot_enabled, "Ativar Filtro de Drop & Auto-Venda").changed();
            for (idx, &lbl) in LOOT_PRESET_LABELS.iter().enumerate() {
                mut_cfg |= ui.small_button(lbl).clicked() && e.apply_loot_preset(idx as i32);
            }
        });
        ui.horizontal_wrapped(|ui| {
            for cat in &LOOT_CATEGORIES {
                let mut keep = (e.loot_category_mask & cat.bit) != 0;
                if ui.checkbox(&mut keep, cat.label).changed() {
                    e.loot_category_mask = (e.loot_category_mask & !cat.bit) | if keep { cat.bit } else { 0 };
                    (e.loot_focus_idx, mut_cfg) = (cat.help_idx, true);
                }
            }
        });
        for (labels, mask, fi) in [(&GRADE_LABELS[..], &mut e.loot_grade_mask, 8), (&QUALITY_LABELS[..], &mut e.loot_quality_mask, 9)] {
            if ui.horizontal_wrapped(|u| toggle_u8(u, labels, mask)).inner { (e.loot_focus_idx, mut_cfg) = (fi, true); }
        }
        let help = &LOOT_HELP[e.loot_focus_idx.min(LOOT_HELP.len() - 1)];
        ui.label(format!("{} | {} — {}: {}", format_grade_summary(e.loot_grade_mask), format_quality_summary(e.loot_quality_mask), help.title, help.desc));
        ui.label(format!("Filtrados: {} | Gold: +{}", format_uint_with_dots(e.loot_sold_count), format_uint_with_dots(e.loot_gold_earned)));
        if ui.add_enabled(e.loot_sold_count > 0 || e.loot_gold_earned > 0, Button::new("ZERAR ESTATÍSTICAS")).clicked() {
            (e.loot_sold_count, e.loot_gold_earned, flags, mut_cfg) = (0, 0, 1, true);
        }
        if mut_cfg {
            (e.loot_has_local_config, out.saved_loot_cfg) = (true, Some(e.serialize_config_str()));
            if let Some(pkt28) = e.build_loot_sync_packet(player.char_id, flags) { out.outbound_packets.push(pkt28.to_vec()); }
        }
    }

    #[rustfmt::skip]
    fn ui_cc_tab(ui: &mut egui::Ui, pos_xy: (i32, i32), cc: &mut CcMacroState, out: &mut QolFrameOutput) {
        ui.horizontal(|ui| {
            for (m, lbl) in [(0, "Off"), (1, "Físico"), (2, "Skill"), (3, "Loot")] {
                if ui.radio(cc.game_auto == m, lbl).clicked() { out.cc_sync = Some(cc.set_game_auto(m, Some(pos_xy), false)); }
            }
        });
        ui.horizontal(|ui| {
            for (p, lbl) in [(0, "Livre"), (1, "Área com Âncora"), (2, "Fixo")] {
                if ui.radio(cc.position_mode == p, lbl).clicked() { out.cc_sync = Some(cc.set_position_mode(p, Some(pos_xy), true)); }
            }
            if cc.position_mode == 1 && ui.small_button(format!("Âncora ({}, {})", cc.anchor_x, cc.anchor_y)).clicked() {
                out.cc_sync = Some(cc.set_position_mode(1, Some(pos_xy), true));
            }
        });
        ui.horizontal(|u| {
            for (pm, l) in [(0, "Todos"), (1, "HP"), (2, "MP"), (3, "HP+MP")] {
                if u.selectable_label(cc.potion_mode == pm, l).clicked() { cc.potion_mode = pm; }
            }
            for (pg, l) in [(0, "Barra 1"), (1, "Barra 2")] {
                if u.selectable_label(cc.skill_belt_page == pg, l).clicked() { cc.set_skill_belt_page(pg); }
            }
        });
        let (mut hp, mut mt) = (cc.hp_threshold, cc.mount_threshold);
        if ui.add(Slider::new(&mut hp, 0..=90).text("HP %")).changed() { out.cc_sync = Some(cc.set_hp_threshold(hp, b"Auto HP OFF", b"Auto HP %d%%")); }
        ui.horizontal(|ui| {
            for (pct, lbl) in [(30, "30%"), (50, "50%"), (70, "70%")] {
                if ui.small_button(lbl).clicked() { out.cc_sync = Some(cc.set_hp_threshold(pct, b"Auto HP OFF", b"Auto HP %d%%")); }
            }
            let toggle_lbl = if cc.game_auto == 0 { "Iniciar C.C" } else { "Parar C.C" };
            if ui.button(toggle_lbl).clicked() {
                let next = if cc.game_auto == 0 { 2 } else { 0 };
                out.cc_sync = Some(cc.set_game_auto(next, Some(pos_xy), false));
            }
        });
        if ui.add(Slider::new(&mut mt, 0..=90).text("Montaria %")).changed() { out.cc_sync = Some(cc.set_mount_threshold(mt, b"Auto Mount OFF", b"Auto Mount %d%%")); }
    }

    #[rustfmt::skip]
    fn ui_visual_tab(ui: &mut egui::Ui, cfg: &mut QolVisualAudioSettings) {
        ui.horizontal(|ui| {
            if ui.small_button("Preset: Qualidade").clicked() {
                (cfg.roof_alpha_fade, cfg.weather_enabled, cfg.visual.show_effects, cfg.visual.hide_effect) = (true, true, true, false);
            }
            if ui.small_button("Preset: Guerra (FPS)").clicked() {
                (cfg.roof_alpha_fade, cfg.weather_enabled, cfg.visual.show_effects, cfg.visual.hide_effect, cfg.visual.draw_fps) = (true, false, false, true, true);
            }
        });
        ui.horizontal(|ui| {
            for (m, lbl) in [(0, "Câmera 1"), (1, "Câmera 2"), (2, "Câmera 3")] {
                if ui.add_enabled(!(cfg.in_dungeon && m == 1), RadioButton::new(cfg.visual.camera_mode == m, lbl)).clicked() { cfg.visual.camera_mode = m; }
            }
            if ui.small_button("Alternar Câmera").clicked() {
                let n = (cfg.visual.camera_mode + 1) % 3;
                (cfg.visual.camera_mode, cfg.camera_cycle_requested) = (if cfg.in_dungeon && n == 1 { 2 } else { n }, true);
            }
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut cfg.roof_alpha_fade, "Fade Telhados");
            ui.checkbox(&mut cfg.weather_enabled, "Clima");
            let mut vfx = cfg.visual.show_effects && !cfg.visual.hide_effect;
            if ui.checkbox(&mut vfx, "VFX 3D").changed() { (cfg.visual.show_effects, cfg.visual.hide_effect) = (vfx, !vfx); }
            ui.checkbox(&mut cfg.visual.draw_fps, "FPS");
            ui.checkbox(&mut cfg.visual.suppress_exp_chat, "Sem Spam EXP");
            if ui.small_button("Fundo Chat").clicked() { let _ = cfg.visual.cycle_chat_backdrop(); }
        });
        ui.add(Slider::new(&mut cfg.roof_fade_opacity, 0.15..=1.0).text("Alpha Telhado"));
        ui.horizontal(|ui| {
            ui.checkbox(&mut cfg.sfx_muted, "Mutar SFX");
            ui.checkbox(&mut cfg.bgm_muted, "Mutar BGM");
        });
        ui.add(Slider::new(&mut cfg.sfx_volume, 0.0..=1.0).text("Volume SFX"));
        ui.add(Slider::new(&mut cfg.bgm_volume, 0.0..=1.0).text("Volume BGM"));
    }
}

#[rustfmt::skip]
fn toggle_u8(ui: &mut egui::Ui, labels: &[&str], mask: &mut u8) -> bool {
    let mut changed = false;
    for (bit, &lbl) in labels.iter().enumerate() {
        let mut keep = (*mask & (1_u8 << bit)) != 0;
        if ui.checkbox(&mut keep, lbl).changed() { *mask = (*mask & !(1_u8 << bit)) | (u8::from(keep) << bit); changed = true; }
    }
    changed
}

#[rustfmt::skip]
fn map_vk_to_egui_key(vk: u8) -> Option<Key> {
    match vk {
        0x08 => Some(Key::Backspace), 0x09 => Some(Key::Tab), 0x0D => Some(Key::Enter), 0x1B => Some(Key::Escape),
        0x20 => Some(Key::Space), 0x21 => Some(Key::PageUp), 0x22 => Some(Key::PageDown),
        0x23 => Some(Key::End), 0x24 => Some(Key::Home), 0x2E => Some(Key::Delete),
        0x25..=0x28 => Some([Key::ArrowLeft, Key::ArrowUp, Key::ArrowRight, Key::ArrowDown][(vk - 0x25) as usize]),
        b'0'..=b'9' | b'A'..=b'Z' => Key::from_name(core::str::from_utf8(&[vk]).ok()?),
        _ => None,
    }
}
