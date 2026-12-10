//! Unified Field HUD, `GridBitboard64` inventory/shop/trade/mix grids, 14-line colored
//! `TooltipPanel`, native `egui` `[F5]` `QolEguiHub` + `EguiWgpuPass`, and `FieldCombatController`
//! coordinator (`FieldGameplayUi`) sharing a single authoritative `CcMacroState` (`C.C`) **1:1**
//! (**Phase 3 — Wave 19 Integration**).

#![forbid(unsafe_code)]

pub mod bars_affects;
pub mod chat_modals;
pub mod combat_cc;
pub mod drag_trade;
pub mod egui_gpu;
pub mod grids_view;
pub mod hud_state;
pub mod panels_mix;
pub mod qol_egui;
pub mod tooltips_view;

use tmclient_common::types::{Item, MAX_CARGO};
use tmclient_gameplay::qol_engine::PlayerSnapshot;
use tmclient_ui::{cc_macro::CcMacroState, input_coin::SplitItemContext, panel_coordinator::*};

pub use combat_cc::{CombatStepEnv, CombatVfxEvent, FieldCombatController};
pub use drag_trade::{DragTradeController, DragTradeEnv, HoverHighlight};
pub use egui_gpu::EguiWgpuPass;
pub use grids_view::{DraggedCursorOverlay, FieldGridsManager, GridContainerId};
pub use hud_state::FieldHudController;
pub use qol_egui::{QolEguiHub, QolFrameOutput, QolTab, QolVisualAudioSettings, VK_F5};
pub use tooltips_view::{FieldTooltipRenderer, HelpTablesData, TooltipEvalEnv};

#[rustfmt::skip]
use crate::{
    audio::AudioEngine, bootstrap::ClientBootstrapData,
    bridge_2d::{BatchRenderCtx, translate_primitives_to_batcher}, clock_input::UiInputSnapshot,
    gpu::BlendMode2D, load_ui_strings, scenes::EnteredFieldState,
    ui_render::{DrawBatcher2D, TexturedQuad2D}, vfs::AssetVfs, widgets::UiDrawPrimitive,
};
use grids_view::{
    OPEN_AUTO_TRADE, OPEN_BELT, OPEN_CARGO, OPEN_CARRY, OPEN_COMBINE, OPEN_COMBINE4, OPEN_EQUIP, OPEN_SHOP,
    OPEN_SKILL_MASTER, OPEN_TRADE,
};

/// Maps [`panels_mix::FieldPanelsAndMix::visible_mask`] (`PNL_*`) onto [`FieldGridsManager::open_mask`] (`OPEN_*`).
#[must_use]
#[rustfmt::skip]
pub const fn panel_mask_to_grid_open(pm: u32) -> u16 {
    const CARRY_M: u32 = PNL_INVEN | PNL_SHOP | PNL_CARGO | PNL_TRADE | PNL_AUTOTRADE | PNL_ITEMMIX | PNL_ITEMMIX4 | PNL_MRMIX;
    let mut m = OPEN_BELT;
    if (pm & CARRY_M) != 0 { m |= OPEN_CARRY; }
    if (pm & PNL_INVEN) != 0 { m |= OPEN_EQUIP; }
    if (pm & PNL_CARGO) != 0 { m |= OPEN_CARGO; }
    if (pm & PNL_SHOP) != 0 { m |= OPEN_SHOP; }
    if (pm & PNL_SKILLM) != 0 { m |= OPEN_SKILL_MASTER; }
    if (pm & PNL_TRADE) != 0 { m |= OPEN_TRADE; }
    if (pm & PNL_AUTOTRADE) != 0 { m |= OPEN_AUTO_TRADE; }
    if (pm & (PNL_ITEMMIX | PNL_MRMIX)) != 0 { m |= OPEN_COMBINE; }
    if (pm & PNL_ITEMMIX4) != 0 { m |= OPEN_COMBINE4; }
    m
}

/// Per-frame input capture summary returned by [`FieldGameplayUi::step_qol_and_hud`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GameplayUiCapture {
    /// True when `QolEguiHub` (`[F5]`) consumed pointer input this frame.
    pub qol_pointer: bool,
    /// True when `QolEguiHub` (`[F5]`) consumed keyboard focus this frame.
    pub qol_keyboard: bool,
    /// True when classic HUD / open panels / modals / visible grids own the cursor position.
    pub hud_or_grid_mouse: bool,
    /// True when classic chat or `InputCoin` modal owns keyboard typing.
    pub hud_keyboard: bool,
}

/// Top-level field gameplay UI coordinator uniting classic HUD, grids, drag-trade, tooltips,
/// `[F5]` `egui` QoL Hub, and `FieldCombatController` over a single authoritative [`CcMacroState`].
pub struct FieldGameplayUi {
    /// Classic `.rc.bin` bars, blinking affects, multi-tab chat, modals, and panels/mix (`hud.bars.cc_macro` is authoritative).
    pub hud: FieldHudController,
    /// Live `GridBitboard64` carry, equip, cargo, shop, trade, mix, and belt grids.
    pub grids: FieldGridsManager,
    /// Cursor item drag-and-drop, volatile upgrade highlight, and trade/split controller.
    pub drag_trade: DragTradeController,
    /// 14-line viewport-clamped colored `TooltipPanel` evaluator and renderer.
    pub tooltips: FieldTooltipRenderer,
    /// Native `egui 0.36.2` `[F5]` Quality-of-Life Hub.
    pub qol: QolEguiHub,
    /// Tactical `CombatArenaSoA` manual combat & automated `C.C` (`AutoSkill` / `GameAuto`) controller.
    pub combat: FieldCombatController,
    /// Tab 4 visual, camera, roof-fade, weather, and audio settings.
    pub visual_audio: QolVisualAudioSettings,
    /// Backing `120`-slot cargo vault item slice synchronized across HUD and grids.
    pub cargo_items: Vec<Item>,
    /// Latest logical cursor coordinates `[x, y]`.
    pub last_cursor_xy: [f32; 2],
    /// Latest tessellated `egui` primitives ready for [`EguiWgpuPass`].
    pub last_egui_primitives: Vec<egui::ClippedPrimitive>,
    /// Effective `egui` DPI scale (`pixels_per_point`) from the latest frame.
    pub last_egui_ppp: f32,
    /// Accumulated `egui` font/UI texture deltas awaiting GPU upload in [`EguiWgpuPass`].
    pub pending_egui_textures: egui::TexturesDelta,
    /// Latest serialized `QolLootFilter.cfg` snapshot emitted by Tab 2.
    pub last_saved_loot_cfg: Option<String>,
    last_panel_mask: u32,
    qol_outbound: Vec<Vec<u8>>,
}

impl Drop for FieldGameplayUi {
    fn drop(&mut self) {
        self.pending_egui_textures.clear();
    }
}

impl FieldGameplayUi {
    /// Boots all field HUD, grid, tooltip, QoL `egui`, and combat subsystems from `vfs` and `boot`.
    #[must_use]
    #[rustfmt::skip]
    pub fn boot(vfs: &AssetVfs, boot: &ClientBootstrapData, audio: &AudioEngine) -> Self {
        let (ui_strings, ac) = (load_ui_strings(vfs), audio.config());
        let loot_cfg = vfs.read("QolLootFilter.cfg").ok().and_then(|b| String::from_utf8(b).ok());
        let visual_audio = QolVisualAudioSettings {
            sfx_muted: !ac.sfx_enabled, sfx_volume: ac.sfx_gain, bgm_muted: !ac.bgm_enabled, bgm_volume: ac.bgm_gain,
            ..QolVisualAudioSettings::default()
        };
        Self {
            hud: FieldHudController::boot(vfs, boot, ui_strings.as_deref()), grids: FieldGridsManager::new(Some(vfs)),
            drag_trade: DragTradeController::new(), tooltips: FieldTooltipRenderer::new(vfs),
            qol: QolEguiHub::with_loot_config(loot_cfg.as_deref()), combat: FieldCombatController::new(), visual_audio,
            cargo_items: vec![Item::empty(); MAX_CARGO], last_cursor_xy: [0.0; 2], last_egui_primitives: Vec::new(),
            last_egui_ppp: 1.0, pending_egui_textures: egui::TexturesDelta::default(), last_saved_loot_cfg: None,
            last_panel_mask: u32::MAX, qol_outbound: Vec::new(),
        }
    }

    /// Borrows the single authoritative [`CcMacroState`] (`C.C`) shared 1:1 across HUD, QoL Tab 3, and Combat.
    #[must_use]
    pub const fn cc_macro(&self) -> &CcMacroState {
        &self.hud.bars.cc_macro
    }

    /// Mutably borrows the single authoritative [`CcMacroState`] (`C.C`) shared 1:1 across HUD, QoL Tab 3, and Combat.
    pub fn cc_macro_mut(&mut self) -> &mut CcMacroState {
        &mut self.hud.bars.cc_macro
    }

    /// Seeds all HUD, grid, skill-belt, and `AttributeMap` combat state on `MSG_CNFCharacterLogin`.
    pub fn enter_field(&mut self, entered: &EnteredFieldState, boot: &ClientBootstrapData, attr_map: &[u8]) {
        self.cargo_items = entered.cargo.clone();
        if self.cargo_items.len() < MAX_CARGO {
            self.cargo_items.resize(MAX_CARGO, Item::empty());
        }
        self.hud.enter_field(entered, boot);
        self.grids
            .sync_from_entered_field(entered, &boot.items, self.tooltips.help.mix_help());
        self.drag_trade.sync_short_skills(&entered.short_skill);
        self.combat.set_attr_map_bytes(attr_map);
        self.sync_panels_and_belt(boot, true);
        self.hud.bars.layout_for_viewport(self.hud.viewport_wh);
        self.grids
            .sync_rc_rects_from_arena(&self.hud.bars.widgets, self.hud.bars.loaded_rc_bin);
    }

    /// Synchronizes `CcMacroState` belt page, skill belt slots, active bag/cargo pages, and `open_mask`.
    pub fn sync_panels_and_belt(&mut self, boot: &ClientBootstrapData, force_open_mask: bool) {
        (self.grids.active_carry_page, self.grids.active_cargo_page) =
            (self.hud.panels.inv_page.min(3), self.hud.panels.cargo_page.min(2));
        let bp = usize::from(self.hud.bars.cc_macro.skill_belt_page != 0);
        (self.grids.active_belt_page, self.combat.scene.belt3_visible) = (bp, bp != 0);
        let base = if bp == 0 { 5_i8 } else { 15_i8 };
        if self.hud.bars.cc_macro.game_auto == 2
            && !(base..base + 5).contains(&self.hud.bars.select_short_skill)
            && (base..base + 5).any(|k| self.hud.bars.short_skills[k as usize] >= 0)
        {
            self.hud.bars.select_short_skill = base;
        }
        self.combat.scene.select_short_skill = self.hud.bars.select_short_skill;
        for (slot, &sk) in self.hud.bars.short_skills.iter().enumerate() {
            self.combat.set_belt_skill(slot, sk);
        }
        if force_open_mask || self.hud.panels.visible_mask != self.last_panel_mask {
            self.last_panel_mask = self.hud.panels.visible_mask;
            self.grids.open_mask = panel_mask_to_grid_open(self.last_panel_mask);
        }
        let _ = self.hud.bars.refresh_score(boot);
    }

    /// Routes inbound `S->C` packets across `QolEguiHub` (`0x03F1`), `FieldHudController`, and `FieldGridsManager`.
    pub fn on_packet(&mut self, pkt: &[u8], boot: &ClientBootstrapData, now_ms: u32) -> bool {
        self.on_packet_with_sender(pkt, boot, None, now_ms)
    }

    /// Context-aware inbound packet router passing optional `0x0333` chat sender name and syncing party IDs.
    #[rustfmt::skip]
    pub fn on_packet_with_sender(&mut self, pkt: &[u8], boot: &ClientBootstrapData, sender_name: Option<&[u8]>, now_ms: u32) -> bool {
        let (h_qol, h_hud) = (self.qol.on_packet(pkt), self.hud.on_packet_with_sender(pkt, boot, sender_name, now_ms));
        let mh = self.tooltips.help.mix_help();
        let h_grd = self.grids.on_inbound_packet(pkt, &mut self.hud.bars.mob_state.mob, &mut self.cargo_items, &boot.items, mh);
        if h_grd { self.hud.panels.sync_carry_and_cargo(&self.hud.bars.mob_state.mob.carry, &self.cargo_items, self.hud.client_id); }
        if h_hud {
            self.combat.party_ids = self.hud.party_members.iter().map(|&id| u32::from(id)).collect();
            if self.hud.panels.is_visible(PNL_TRADE) {
                for (slot, &it) in self.hud.panels.peer_trade_items.iter().enumerate() {
                    if let Some(g) = self.grids.trade_op.get_mut(slot) { g.empty(); }
                    let _ = self.grids.place_resolved_item(GridContainerId::TradeOp(slot), it, (0, 0), &boot.items, mh);
                }
            }
        }
        if h_hud || h_grd { self.sync_panels_and_belt(boot, false); }
        h_qol || h_hud || h_grd
    }

    /// Steps Stage 1 (`QolEguiHub`) and Stage 2 (`FieldHudController` + `FieldGridsManager`/`DragTradeController`).
    pub fn step_qol_and_hud(
        &mut self,
        snap: &UiInputSnapshot,
        vp_wh: [u32; 2],
        pos_xy: [i32; 2],
        in_dungeon: bool,
        boot: &ClientBootstrapData,
        now_ms: u32,
    ) -> (GameplayUiCapture, UiInputSnapshot) {
        self.last_cursor_xy = [snap.cursor_x as f32, snap.cursor_y as f32];
        (self.hud.viewport_wh, self.hud.bars.pos_xy, self.visual_audio.in_dungeon) = (vp_wh, pos_xy, in_dungeon);
        let was_typing = self.hud.is_chat_typing();
        let was_qol_vis = self.qol.is_visible();
        let mob = &self.hud.bars.mob_state.mob;
        let player = PlayerSnapshot {
            char_id: u32::from(self.hud.client_id),
            hp: mob.current_score.hp,
            raw_level: i32::from(mob.current_score.level),
            equip0_index: mob.equip[0].index,
        };
        // `TMFieldScene_Input.cpp:337-344`: suppress `[F5]` QoL Hub toggle while chat/InputCoin typing is active.
        let mut qol_snap;
        let qol_in = if was_typing {
            qol_snap = snap.clone();
            qol_snap.keys_pressed.retain(|&k| k != VK_F5);
            &qol_snap
        } else {
            snap
        };
        let mut qol_out = self.qol.step_frame(
            qol_in,
            vp_wh,
            now_ms,
            &player,
            (pos_xy[0], pos_xy[1]),
            &mut self.hud.bars.cc_macro,
            &mut self.visual_audio,
        );
        self.qol_outbound.append(&mut qol_out.outbound_packets);
        if let Some(cfg) = qol_out.saved_loot_cfg.take() {
            self.last_saved_loot_cfg = Some(cfg);
        }
        self.pending_egui_textures
            .append(core::mem::take(&mut qol_out.textures_delta));
        (self.last_egui_primitives, self.last_egui_ppp) =
            (core::mem::take(&mut qol_out.primitives), qol_out.pixels_per_point);

        let qol_pointer = self.qol.wants_pointer_input() || (was_qol_vis && self.qol.ctx.egui_wants_pointer_input());
        let (qol_keyboard, qol_ate_esc) = (
            self.qol.wants_keyboard_input(),
            was_qol_vis && !self.qol.is_visible() && snap.keys_pressed.contains(&0x1B),
        );
        let mut s2 = snap.clone();
        s2.keys_pressed
            .retain(|&k| (was_typing || k != VK_F5) && !(qol_ate_esc && k == 0x1B));
        if qol_keyboard {
            s2.keys_pressed.clear();
            s2.keys_released.clear();
            s2.typed_cp1252.clear();
            s2.ctrl_accel_cmds.clear();
        }
        if qol_pointer {
            s2.left_down = false;
            s2.left_just_pressed = false;
            s2.left_just_released = false;
            s2.right_down = false;
            s2.right_just_pressed = false;
            s2.right_just_released = false;
            s2.middle_down = false;
            s2.wheel_delta = 0;
        }

        self.hud.step_frame(&s2, boot, now_ms);
        if !self.hud.chat.input_coin.visible
            && let Some(req) = self.drag_trade.pending_split.take()
            && let Some(p) = self
                .grids
                .grid_mut(req.container)
                .and_then(|g| g.items.iter_mut().find(|p| [p.cell_x, p.cell_y] == req.cell_xy))
        {
            p.dw_color = 0xFFFF_FFFF;
        }
        self.sync_panels_and_belt(boot, false);
        self.hud.sync_panel_widgets();
        self.grids
            .sync_rc_rects_from_arena(&self.hud.bars.widgets, self.hud.bars.loaded_rc_bin);
        let hud_keyboard = was_typing || self.hud.is_chat_typing();
        let grid_ate = !qol_pointer && self.step_grids_and_tooltips(&s2, pos_xy, boot, now_ms);
        let hud_or_grid_mouse = grid_ate || self.hud_blocks_world_mouse(self.last_cursor_xy[0], self.last_cursor_xy[1]);

        let mut s3 = s2;
        if hud_keyboard {
            s3.keys_pressed.clear();
            s3.keys_released.clear();
            s3.typed_cp1252.clear();
            s3.ctrl_accel_cmds.clear();
        }
        if hud_or_grid_mouse {
            s3.left_down = false;
            s3.left_just_pressed = false;
            s3.left_just_released = false;
            s3.right_down = false;
            s3.right_just_pressed = false;
            s3.right_just_released = false;
            s3.middle_down = false;
            s3.wheel_delta = 0;
        }
        (
            GameplayUiCapture {
                qol_pointer,
                qol_keyboard,
                hud_or_grid_mouse,
                hud_keyboard,
            },
            s3,
        )
    }

    fn hud_blocks_world_mouse(&self, x: f32, y: f32) -> bool {
        self.hud.wants_mouse_at(x, y)
    }

    #[rustfmt::skip]
    fn step_grids_and_tooltips(&mut self, s: &UiInputSnapshot, pos_xy: [i32; 2], boot: &ClientBootstrapData, now_ms: u32) -> bool {
        let ([mx, my], hit) = (self.last_cursor_xy, self.grids.hit_test_cell(self.last_cursor_xy[0], self.last_cursor_xy[1]));
        let wxy = [pos_xy[0].max(0) as u16, pos_xy[1].max(0) as u16];
        if self.drag_trade.dragged.is_some() {
            let mob = &self.hud.bars.mob_state.mob;
            let dt = DragTradeEnv { mob, original_face: i32::from(mob.equip[0].index), char_id: self.hud.client_id, my_human_id: self.hud.client_id, cargo_id: self.hud.panels.merchant_id, shop_target: self.hud.panels.merchant_id, is_undo_shoplist: false, world_xy: wxy, now_ms, items: &boot.items, mix_help: self.tooltips.help.mix_help() };
            let _ = self.drag_trade.update_hover(&mut self.grids, hit.map(|(id, cx, cy, _)| (id, cx, cy)), &dt);
            self.tooltips.clear();
        } else {
            let mob = &self.hud.bars.mob_state.mob;
            let mut tt = TooltipEvalEnv::for_boot(mob, boot, self.grids.shop_tax, now_ms);
            (tt.skill_bonus, tt.weather, tt.human_pos, tt.my_human_id, tt.char_id) = (self.hud.bars.mob_state.skill_bonus, self.hud.bars.weather, [pos_xy[0] as f32, pos_xy[1] as f32], self.hud.client_id, self.hud.client_id);
            let _ = self.tooltips.evaluate_cursor(&mut self.grids, [mx, my], false, &tt, &mut self.hud.outbound_packets);
        }
        let Some((cid, cx, cy, _)) = hit else { return false };
        if s.left_just_pressed {
            let mut sync_belt = false;
            let mut split_open = None;
            {
                let mob = &self.hud.bars.mob_state.mob;
                let dt = DragTradeEnv { mob, original_face: i32::from(mob.equip[0].index), char_id: self.hud.client_id, my_human_id: self.hud.client_id, cargo_id: self.hud.panels.merchant_id, shop_target: self.hud.panels.merchant_id, is_undo_shoplist: false, world_xy: wxy, now_ms, items: &boot.items, mix_help: self.tooltips.help.mix_help() };
                if self.drag_trade.dragged.is_some() {
                    sync_belt = self.drag_trade.drop_on_grid(&mut self.grids, cid, (cx, cy), s.ctrl, &dt) && matches!(cid, GridContainerId::SkillBelt(_));
                } else if cid == GridContainerId::Shop { let _ = self.drag_trade.buy_from_shop(&self.grids, (cx, cy), &dt); }
                else if s.ctrl { let _ = self.drag_trade.on_ctrl_left_click_automove(&self.grids, cid, (cx, cy), &dt); }
                else if s.shift { split_open = self.drag_trade.on_shift_left_click_split(&mut self.grids, cid, (cx, cy)); }
                else { let _ = self.drag_trade.begin_drag(&self.grids, cid, (cx, cy)); }
            }
            if sync_belt { self.hud.bars.short_skills = self.drag_trade.short_skills; self.sync_panels_and_belt(boot, false); }
            if let Some(req) = split_open {
                let (it, gcid) = self.grids.grid(cid).map_or((Item::empty(), 67_072), |g| (g.get_item(cx, cy).map_or_else(Item::empty, |p| p.item), g.control_id));
                let sp = SplitItemContext { item: it, cell_x: req.cell_xy[0], cell_y: req.cell_xy[1], grid_control_id: gcid, check_type_result: 1 };
                self.hud.chat.open_input_coin(12, boot.strdef.get_bytes(235), Some(sp));
            }
        }
        if s.right_just_pressed {
            if self.drag_trade.dragged.is_some() { self.drag_trade.cancel_drag(); }
            else {
                let mob = &self.hud.bars.mob_state.mob;
                let dt = DragTradeEnv { mob, original_face: i32::from(mob.equip[0].index), char_id: self.hud.client_id, my_human_id: self.hud.client_id, cargo_id: self.hud.panels.merchant_id, shop_target: self.hud.panels.merchant_id, is_undo_shoplist: false, world_xy: wxy, now_ms, items: &boot.items, mix_help: self.tooltips.help.mix_help() };
                let _ = self.drag_trade.on_right_click(&self.grids, cid, (cx, cy), s.ctrl, &dt);
            }
        }
        true
    }

    /// Drops any cursor-held item onto 3D ground tile `grid_xy` (`0x0272` `MSG_DropItem`).
    #[rustfmt::skip]
    pub fn try_drop_dragged_to_ground(&mut self, grid_xy: [u16; 2], boot: &ClientBootstrapData, now_ms: u32) -> bool {
        let mob = &self.hud.bars.mob_state.mob;
        let dt = DragTradeEnv { mob, original_face: i32::from(mob.equip[0].index), char_id: self.hud.client_id, my_human_id: self.hud.client_id, cargo_id: self.hud.panels.merchant_id, shop_target: self.hud.panels.merchant_id, is_undo_shoplist: false, world_xy: grid_xy, now_ms, items: &boot.items, mix_help: self.tooltips.help.mix_help() };
        self.drag_trade.drop_to_ground(&self.grids, grid_xy, 0, &dt)
    }

    /// Emits all visible grids (`ItemIcon01..99.wyt`), cursor drag overlay, and 14-line `TooltipPanel` into `batcher`.
    #[rustfmt::skip]
    pub fn emit_grids_and_tooltips_to_batcher(&mut self, vp_wh: [u32; 2], batcher: &mut DrawBatcher2D, rc: &mut BatchRenderCtx<'_>, out_prims: &mut Vec<UiDrawPrimitive>) {
        self.hud.bars.layout_for_viewport(vp_wh);
        self.grids.sync_rc_rects_from_arena(&self.hud.bars.widgets, self.hud.bars.loaded_rc_bin);
        let (mut g_prims, mut icons, ov) = (Vec::new(), Vec::new(), self.drag_trade.cursor_overlay(self.last_cursor_xy));
        self.grids.emit_frame(rc.cache, rc.vfs, rc.gpu, ov, &mut g_prims, &mut icons);
        let bg_end = g_prims.iter().take_while(|p| matches!(p, UiDrawPrimitive::SolidRect { color_argb: 0x8818_1C26, .. })).count();
        batcher.set_layer(1); translate_primitives_to_batcher(&g_prims[..bg_end], batcher, rc);
        for iq in &icons {
            batcher.set_layer(if iq.on_cursor { 4 } else { 2 });
            batcher.push_textured_quad(&TexturedQuad2D { texture: iq.handle, dst_rect: [iq.dst_rect.x, iq.dst_rect.y, iq.dst_rect.width, iq.dst_rect.height], uv_rect: iq.uv_rect, argb_color: iq.color_argb, rotation_rad: 0.0, blend_mode: BlendMode2D::Alpha });
        }
        batcher.set_layer(3); translate_primitives_to_batcher(&g_prims[bg_end..], batcher, rc);
        out_prims.extend(g_prims);
        let mut tt_prims = Vec::new();
        let _ = self.tooltips.emit_draw_primitives([vp_wh[0].max(1) as f32, vp_wh[1].max(1) as f32], Some(rc.font), &mut tt_prims);
        batcher.set_layer(5); translate_primitives_to_batcher(&tt_prims, batcher, rc);
        batcher.set_layer(0);
        out_prims.extend(tt_prims);
    }

    /// Drains all outbound packets queued across QoL (`0x02F0`/`0x03F1`), HUD, DragTrade, and Combat.
    pub fn take_outbound_packets(&mut self) -> Vec<Vec<u8>> {
        let mut out = core::mem::take(&mut self.qol_outbound);
        out.extend(self.hud.take_outbound_packets());
        out.extend(self.drag_trade.take_outbound_packets());
        out.extend(self.combat.drain_outbound_packets());
        for pkt in &mut out {
            let sz = (pkt.len() as u16).to_le_bytes();
            if pkt.len() >= 12 && pkt[0..2] == [0, 0] {
                pkt[0..2].copy_from_slice(&sz);
            }
        }
        out
    }
}
