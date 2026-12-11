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

use tmclient_common::{
    effects::EF_VOLATILE,
    item_ability::get_item_ability,
    types::{Item, MAX_CARGO},
};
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
    OPEN_AUTO_TRADE, OPEN_BELT, OPEN_CARGO, OPEN_CARRY, OPEN_COMBINE, OPEN_COMBINE4, OPEN_EQUIP, OPEN_MISSION,
    OPEN_MRMIX, OPEN_SHOP, OPEN_SKILL, OPEN_SKILL_MASTER, OPEN_TRADE,
};

/// Maps [`panels_mix::FieldPanelsAndMix::visible_mask`] (`PNL_*`) onto [`FieldGridsManager::open_mask`] (`OPEN_*`).
#[must_use]
#[rustfmt::skip]
pub const fn panel_mask_to_grid_open(pm: u32) -> u16 {
    const CARRY_M: u32 = PNL_INVEN | PNL_SHOP | PNL_CARGO | PNL_TRADE | PNL_AUTOTRADE | PNL_ITEMMIX | PNL_ITEMMIX4 | PNL_MRMIX | PNL_MISSION;
    let mut m = OPEN_BELT;
    if (pm & CARRY_M) != 0 { m |= OPEN_CARRY; }
    if (pm & PNL_INVEN) != 0 { m |= OPEN_EQUIP; }
    if (pm & PNL_CARGO) != 0 { m |= OPEN_CARGO; }
    if (pm & PNL_SHOP) != 0 { m |= OPEN_SHOP; }
    if (pm & PNL_SKILLM) != 0 { m |= OPEN_SKILL_MASTER; }
    if (pm & PNL_SKILL) != 0 { m |= OPEN_SKILL; }
    if (pm & PNL_TRADE) != 0 { m |= OPEN_TRADE; }
    if (pm & PNL_AUTOTRADE) != 0 { m |= OPEN_AUTO_TRADE; }
    if (pm & PNL_ITEMMIX) != 0 { m |= OPEN_COMBINE; }
    if (pm & PNL_MRMIX) != 0 { m |= OPEN_MRMIX; }
    if (pm & PNL_MISSION) != 0 { m |= OPEN_MISSION; }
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
    /// Original character face index (`entered.mob.equip[0].index`, preserved during BM transform, `D6-12`).
    pub original_face: i32,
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
            original_face: 0, last_panel_mask: u32::MAX, qol_outbound: Vec::new(),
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
        self.original_face = i32::from(entered.mob.equip[0].index);
        self.cargo_items = entered.cargo.clone();
        if self.cargo_items.len() < MAX_CARGO {
            self.cargo_items.resize(MAX_CARGO, Item::empty());
        }
        self.hud.enter_field(entered, boot);
        self.grids
            .sync_from_entered_field(entered, &boot.items, self.tooltips.help.mix_help());
        self.grids.sync_quickslot_counts(&entered.mob.carry);
        self.grids
            .refresh_carry_equip_tint(&entered.mob, self.original_face, &boot.items);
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
            && (base..base + 5).any(|k| (self.hud.bars.short_skills[k as usize] as u8) < 248)
        {
            self.hud.bars.select_short_skill = base;
        }
        self.combat.scene.select_short_skill = self.hud.bars.select_short_skill;
        self.grids.selected_belt_slot = (0..20)
            .contains(&self.hud.bars.select_short_skill)
            .then_some((self.hud.bars.select_short_skill as usize) % 10);
        for (slot, &sk) in self.hud.bars.short_skills.iter().enumerate() {
            self.combat.set_belt_skill(slot, sk);
        }
        self.drag_trade.cancel_debuff = self.hud.bars.affect_flags.cancel != 0;
        // `D6-08`: propagate `panels.inv_grid_mode` into `grids.carry_pages` so Sell tooltips and Trade/Mix single-clicks work!
        let carry_kind = match self.hud.panels.inv_grid_mode {
            GRID_MODE_SELL => tmclient_inventory::grid_bits::GridKind::Sell,
            GRID_MODE_TRADEINV => tmclient_inventory::grid_bits::GridKind::TradeInv,
            GRID_MODE_TRADEINV2 => tmclient_inventory::grid_bits::GridKind::TradeInv2,
            GRID_MODE_TRADEINV3 => tmclient_inventory::grid_bits::GridKind::TradeInv3,
            GRID_MODE_TRADEINV6 => tmclient_inventory::grid_bits::GridKind::TradeInv6,
            GRID_MODE_TRADEINV8 => tmclient_inventory::grid_bits::GridKind::TradeInv8,
            _ => tmclient_inventory::grid_bits::GridKind::Default,
        };
        for g in &mut self.grids.carry_pages {
            g.grid_kind = carry_kind;
        }
        if core::mem::take(&mut self.hud.clear_combine_grids_requested) {
            for g in self
                .grids
                .combine_slots
                .iter_mut()
                .chain(&mut self.grids.combine4_slots)
                .chain(&mut self.grids.mrmix_needs)
                .chain(&mut self.grids.mission_slots)
            {
                g.empty();
            }
        }
        if core::mem::take(&mut self.hud.clear_trade_grids_requested) || !self.hud.panels.is_visible(PNL_TRADE) {
            for g in self.grids.trade_my.iter_mut().chain(&mut self.grids.trade_op) {
                g.empty();
            }
            for pg in &mut self.grids.carry_pages {
                for it in &mut pg.items {
                    if it.dw_color == 0xFFFF_0000 {
                        it.dw_color = 0xFFFF_FFFF;
                    }
                }
            }
        } else {
            let mh = self.tooltips.help.mix_help();
            for (slot, &it) in self.hud.panels.peer_trade_items.iter().enumerate() {
                self.grids.trade_op[slot].empty();
                if it.index > 0 {
                    let _ = self
                        .grids
                        .place_resolved_item(GridContainerId::TradeOp(slot), it, (0, 0), &boot.items, mh);
                }
            }
        }
        if !self.hud.panels.is_visible(PNL_AUTOTRADE) {
            for g in &mut self.grids.auto_trade {
                g.empty();
            }
        } else {
            let mh = self.tooltips.help.mix_help();
            for (slot, &it) in self.hud.panels.autotrade.items.iter().enumerate() {
                self.grids.auto_trade[slot].empty();
                if it.index > 0 {
                    let _ =
                        self.grids
                            .place_resolved_item(GridContainerId::AutoTrade(slot), it, (0, 0), &boot.items, mh);
                }
            }
        }
        if force_open_mask || self.hud.panels.visible_mask != self.last_panel_mask {
            self.last_panel_mask = self.hud.panels.visible_mask;
            self.grids.open_mask = panel_mask_to_grid_open(self.last_panel_mask);
            if (self.last_panel_mask & PNL_SKILL) != 0 {
                let mob = &self.hud.bars.mob_state.mob;
                let mh = self.tooltips.help.mix_help();
                self.grids
                    .sync_skill_panel_grids(mob.class, mob.learned_skill, &boot.items, mh);
            }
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
        let h_cap = pkt.len() >= 56 && u16::from_le_bytes([pkt[4], pkt[5]]) == 0x0DC3 && self.tooltips.on_capsule_info_packet(pkt);
        let mh = self.tooltips.help.mix_help();
        let h_grd = self.grids.on_inbound_packet(pkt, &mut self.hud.bars.mob_state.mob, &mut self.cargo_items, &boot.items, mh);
        if h_grd {
            self.hud.panels.sync_carry_and_cargo(&self.hud.bars.mob_state.mob.carry, &self.cargo_items, self.hud.client_id);
            self.grids.sync_quickslot_counts(&self.hud.bars.mob_state.mob.carry);
            self.grids.refresh_carry_equip_tint(&self.hud.bars.mob_state.mob, self.original_face, &boot.items);
            let _ = self.hud.bars.refresh_score(boot);
        }
        if h_hud {
            self.grids.cargo_coin = self.hud.bars.cargo_coin;
            self.combat.party_ids = self.hud.party_members.iter().map(|&id| u32::from(id)).collect();
            if pkt.len() >= 12 {
                let op = u16::from_le_bytes([pkt[4], pkt[5]]);
                if op == hud_state::OPCODE_SET_SHORT_SKILL {
                    self.drag_trade.short_skills = self.hud.bars.short_skills;
                    self.grids.sync_short_skills_bar(
                        &self.hud.bars.short_skills,
                        self.hud.bars.select_short_skill,
                        &boot.items,
                        mh,
                    );
                } else if op == hud_state::OPCODE_UPDATE_ETC {
                    let mob = &self.hud.bars.mob_state.mob;
                    self.grids
                        .sync_skill_panel_grids(mob.class, mob.learned_skill, &boot.items, mh);
                }
            }
            if self.hud.panels.is_visible(PNL_TRADE) {
                for (slot, &it) in self.hud.panels.peer_trade_items.iter().enumerate() {
                    if let Some(g) = self.grids.trade_op.get_mut(slot) { g.empty(); }
                    let _ = self.grids.place_resolved_item(GridContainerId::TradeOp(slot), it, (0, 0), &boot.items, mh);
                }
            }
        }
        if h_hud || h_grd { self.sync_panels_and_belt(boot, false); }
        h_qol || h_hud || h_grd || h_cap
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

    fn step_grids_and_tooltips(
        &mut self,
        s: &UiInputSnapshot,
        pos_xy: [i32; 2],
        boot: &ClientBootstrapData,
        now_ms: u32,
    ) -> bool {
        let ([mx, my], hit) = (
            self.last_cursor_xy,
            self.grids.hit_test_cell(self.last_cursor_xy[0], self.last_cursor_xy[1]),
        );
        let wxy = [pos_xy[0].max(0) as u16, pos_xy[1].max(0) as u16];
        // `D6-10`: dead player (`hp <= 0`) cannot drag, use, buy, sell, or trigger grid actions.
        if self.hud.bars.mob_state.mob.current_score.hp <= 0 {
            self.drag_trade.cancel_drag();
            return hit.is_some();
        }
        self.process_pending_hud_grid_actions(hit, wxy, boot, now_ms);
        if self.drag_trade.dragged.is_some() {
            let mob = &self.hud.bars.mob_state.mob;
            let orig_face = if self.original_face != 0 {
                self.original_face
            } else {
                i32::from(mob.equip[0].index)
            };
            let dt = DragTradeEnv {
                mob,
                original_face: orig_face,
                char_id: self.hud.client_id,
                my_human_id: self.hud.client_id,
                cargo_id: self.hud.panels.cargo_id,
                shop_target: self.hud.panels.merchant_id,
                is_undo_shoplist: self.hud.panels.is_undo_shoplist,
                world_xy: wxy,
                now_ms,
                items: &boot.items,
                mix_help: self.tooltips.help.mix_help(),
            };
            let _ = self
                .drag_trade
                .update_hover(&mut self.grids, hit.map(|(id, cx, cy, _)| (id, cx, cy)), &dt);
            self.tooltips.clear();
        } else {
            let mob = &self.hud.bars.mob_state.mob;
            let orig_face = if self.original_face != 0 {
                self.original_face
            } else {
                i32::from(mob.equip[0].index)
            };
            let mut tt = TooltipEvalEnv::for_boot(mob, boot, self.grids.shop_tax, now_ms);
            tt.original_face = orig_face;
            tt.is_undo_shoplist = self.hud.panels.is_undo_shoplist;
            tt.repurchase_indices = self.hud.panels.repurchase_indices;
            (tt.skill_bonus, tt.weather, tt.human_pos, tt.my_human_id, tt.char_id) = (
                self.hud.bars.mob_state.skill_bonus,
                self.hud.bars.weather,
                [pos_xy[0] as f32, pos_xy[1] as f32],
                self.hud.client_id,
                self.hud.client_id,
            );
            let shown =
                self.tooltips
                    .evaluate_cursor(&mut self.grids, [mx, my], false, &tt, &mut self.hud.outbound_packets);
            // `D5-08`/`D6-12`: if cursor hovers an active affect icon in the top-left buff strip, show its live tooltip!
            if !shown && let Some(slot) = self.hud.bars.affect_slot_at_cursor(self.hud.viewport_wh, mx, my) {
                let rec = self.hud.bars.st_affect[slot];
                let rem_secs = self.hud.bars.affect_remaining_secs(slot);
                self.tooltips
                    .show_affect_tooltip(rec.affect_type, rec.level, rec.value, rem_secs, [mx, my]);
            }
        }
        let Some((cid, cx, cy, _)) = hit else { return false };
        if s.left_just_pressed {
            let mut sync_belt = false;
            let mut split_open = None;
            let mut skill_master_pick: Option<Item> = None;
            let mut belt_click_col: Option<u8> = None;
            let mut mrmix_slot_pick: Option<usize> = None;
            let mut autotrade_buy_pick: Option<(usize, Item, i32)> = None;
            let mut ui_sfx: Option<i32> = None;
            {
                let mob = &self.hud.bars.mob_state.mob;
                let orig_face = if self.original_face != 0 {
                    self.original_face
                } else {
                    i32::from(mob.equip[0].index)
                };
                let dt = DragTradeEnv {
                    mob,
                    original_face: orig_face,
                    char_id: self.hud.client_id,
                    my_human_id: self.hud.client_id,
                    cargo_id: self.hud.panels.cargo_id,
                    shop_target: self.hud.panels.merchant_id,
                    is_undo_shoplist: self.hud.panels.is_undo_shoplist,
                    world_xy: wxy,
                    now_ms,
                    items: &boot.items,
                    mix_help: self.tooltips.help.mix_help(),
                };
                if self.drag_trade.dragged.is_some() {
                    let dropped = self
                        .drag_trade
                        .drop_on_grid(&mut self.grids, cid, (cx, cy), s.ctrl, &dt);
                    if dropped {
                        ui_sfx = Some(match cid {
                            GridContainerId::Shop | GridContainerId::TradeMy(_) | GridContainerId::AutoTrade(_) => 52,
                            _ => 33,
                        });
                    }
                    sync_belt = dropped && matches!(cid, GridContainerId::SkillBelt(_));
                } else if cid == GridContainerId::SkillMaster {
                    skill_master_pick = self.grids.skill_master_grid.get_item(cx, cy).map(|p| p.item);
                } else if matches!(cid, GridContainerId::SkillBelt(_)) && (0..10).contains(&cx) {
                    belt_click_col = Some(cx as u8);
                } else if let GridContainerId::MrMixResult(slot) = cid {
                    mrmix_slot_pick = Some(slot);
                } else if let GridContainerId::AutoTrade(slot) = cid
                    && self.hud.panels.autotrade_is_buyer
                    && slot < 12
                {
                    let it = self.hud.panels.autotrade.items[slot];
                    if it.index > 0 {
                        autotrade_buy_pick = Some((slot, it, self.hud.panels.autotrade.trade_money[slot]));
                        ui_sfx = Some(336);
                    }
                } else if cid == GridContainerId::Shop {
                    if self.hud.panels.is_undo_shoplist {
                        let slot = (cx + 5 * cy).max(0) as usize;
                        if let Some(pkt) = self.hud.panels.encode_repurchase_request(slot) {
                            self.hud.outbound_packets.push(pkt);
                            ui_sfx = Some(52);
                        }
                    } else if !matches!(
                        self.drag_trade.buy_from_shop(&self.grids, (cx, cy), &dt),
                        tmclient_inventory::trade_packets::BuyAction::NoOp
                    ) {
                        ui_sfx = Some(52);
                    }
                } else if s.ctrl {
                    if self
                        .drag_trade
                        .on_ctrl_left_click_automove(&self.grids, cid, (cx, cy), &dt)
                    {
                        ui_sfx = Some(33);
                    }
                } else if s.shift {
                    split_open = self
                        .drag_trade
                        .on_shift_left_click_split(&mut self.grids, cid, (cx, cy));
                } else if self.drag_trade.begin_drag(&self.grids, cid, (cx, cy)) {
                    ui_sfx = Some(31);
                }
            }
            if let Some(sfx) = ui_sfx {
                self.hud.last_pickup_sfx = Some(sfx);
            }
            if let Some(sk_it) = skill_master_pick
                && sk_it.index > 0
            {
                // `SGrid_Trade.cpp:142-153`: SkillMaster click opens `MsgBox 4` (`arg = merchant_id | (sIndex << 16)`).
                let npc = u32::from(if self.hud.panels.skill_master_id != 0 {
                    self.hud.panels.skill_master_id
                } else {
                    (self.grids.skill_master_grid.merchant_id & 0xFFFF) as u16
                });
                let arg = npc | ((sk_it.index as u32) << 16);
                let nm = boot
                    .items
                    .get(sk_it.index as usize)
                    .map_or(b"Skill".as_slice(), |e| crate::widgets::trim_nul_bytes(&e.name));
                let mut prompt = b"Learn ".to_vec();
                prompt.extend_from_slice(nm);
                prompt.push(b'?');
                self.hud.chat.open_msgbox(4, arg, &prompt, None);
            }
            if let Some(col) = belt_click_col {
                let _ = self.hud.bars.select_belt_slot(col);
                self.sync_panels_and_belt(boot, false);
            }
            if let Some(slot) = mrmix_slot_pick {
                let sk87 = (self.hud.bars.mob_state.mob.learned_skill[0] & (1_u32 << 15)) != 0;
                self.hud
                    .panels
                    .select_and_scan_mix_recipe(slot, sk87, boot, &self.hud.mix_msgs);
                // `D4-08`: populate `mrmix_needs` (`81981..81988`) with matched ingredients from `MixSession`.
                let mh = self.tooltips.help.mix_help();
                for i in 0..8 {
                    self.grids.mrmix_needs[i].empty();
                    let it = self.hud.panels.mix_session.combine_pkt.items[i];
                    if it.index > 0 {
                        let _ =
                            self.grids
                                .place_resolved_item(GridContainerId::MrMixNeed(i), it, (0, 0), &boot.items, mh);
                    }
                }
            }
            if let Some((slot, it, price)) = autotrade_buy_pick {
                // `D6-06`: clicking a player's AutoTrade slot opens `MsgBox 646` confirmation!
                let nm = boot
                    .items
                    .get(it.index.max(0) as usize)
                    .map_or("Item".to_string(), |e| {
                        String::from_utf8_lossy(crate::widgets::trim_nul_bytes(&e.name)).into_owned()
                    });
                let prompt = format!("Buy {nm} for {price} Gold?");
                self.hud.chat.open_msgbox(646, slot as u32, prompt.as_bytes(), None);
            }
            if let Some(sell) = self.drag_trade.pending_sell_msgbox.take() {
                let nm = boot
                    .items
                    .get(sell.item_s_index.max(0) as usize)
                    .map_or(b"Item".as_slice(), |e| crate::widgets::trim_nul_bytes(&e.name));
                let mut prompt = b"Sell ".to_vec();
                prompt.extend_from_slice(nm);
                prompt.push(b'?');
                self.hud.chat.open_msgbox(890, 0, &prompt, Some(sell));
            }
            if let Some(del) = self.drag_trade.pending_trash_msgbox.take() {
                let nm = boot
                    .items
                    .get(del.item_s_index.max(0) as usize)
                    .map_or(b"Item".as_slice(), |e| crate::widgets::trim_nul_bytes(&e.name));
                let mut prompt = b"Delete ".to_vec();
                prompt.extend_from_slice(nm);
                prompt.push(b'?');
                self.hud.chat.open_msgbox(740, 0, &prompt, Some(del));
            }
            if let Some((slot, it, sp)) = self.drag_trade.pending_trade_bind.take()
                && slot < 15
            {
                // `D6-05`: reject duplicate `carry_pos` (server aborts trade) and red-tint bound carry slot!
                let dup = self
                    .hud
                    .panels
                    .trade
                    .carry_pos
                    .iter()
                    .enumerate()
                    .any(|(i, &p)| i != slot && p == sp);
                if dup {
                    self.grids.trade_my[slot].empty();
                    self.hud.chat.panel_notice =
                        Some((b"Item already placed in trade".to_vec(), now_ms.wrapping_add(2_000)));
                } else {
                    self.hud.panels.trade.items[slot] = it;
                    self.hud.panels.trade.carry_pos[slot] = sp;
                    self.hud.panels.trade.header_id = self.hud.client_id;
                    let page = (sp as usize) / 15;
                    let rem = (sp as usize) % 15;
                    if let Some(pg) = self.grids.carry_pages.get_mut(page)
                        && let Some(p) = pg
                            .items
                            .iter_mut()
                            .find(|p| p.cell_x == (rem % 5) as i32 && p.cell_y == (rem / 5) as i32)
                    {
                        p.dw_color = 0xFFFF_0000;
                    }
                    let mut pkt = self.hud.panels.trade.to_bytes();
                    let plen = pkt.len() as u16;
                    pkt[0..2].copy_from_slice(&plen.to_le_bytes());
                    self.hud.outbound_packets.push(pkt.to_vec());
                }
            }
            if let Some((slot, it, sp)) = self.drag_trade.pending_autotrade_bind.take()
                && slot < 12
            {
                let dup = self
                    .hud
                    .panels
                    .autotrade
                    .carry_pos
                    .iter()
                    .enumerate()
                    .any(|(i, &p)| i != slot && p == sp);
                if dup {
                    self.grids.auto_trade[slot].empty();
                    self.hud.chat.panel_notice =
                        Some((b"Item already placed in AutoTrade".to_vec(), now_ms.wrapping_add(2_000)));
                } else {
                    self.hud.panels.autotrade.items[slot] = it;
                    self.hud.panels.autotrade.carry_pos[slot] = sp;
                    self.hud.chat.input_coin.last_autotrade_pos = slot as i32;
                    let prompt = boot.strdef.get_bytes(136);
                    self.hud.chat.open_input_coin(
                        4,
                        if prompt.is_empty() {
                            b"Price:".as_slice()
                        } else {
                            prompt
                        },
                        None,
                    );
                }
            }
            if let Some((_, slot, it, sp)) = self.drag_trade.pending_combine_bind.take()
                && !self.hud.panels.bind_station_slot(slot, it, sp)
            {
                if let Some(g) = self.grids.combine_slots.get_mut(slot) {
                    g.empty();
                }
                if let Some(g) = self.grids.combine4_slots.get_mut(slot) {
                    g.empty();
                }
            }
            if let Some((is_mission, slot, it, sp)) = self.drag_trade.pending_mix_or_mission_bind.take() {
                if is_mission {
                    if !self.hud.panels.bind_mission_slot(slot, it, sp)
                        && let Some(g) = self.grids.mission_slots.get_mut(slot)
                    {
                        g.empty();
                    }
                } else if slot < 8
                    && !self
                        .hud
                        .panels
                        .mix_session
                        .combine_pkt
                        .carry_pos
                        .iter()
                        .enumerate()
                        .any(|(i, &p)| i != slot && p == sp)
                {
                    self.hud.panels.mix_session.combine_pkt.items[slot] = it;
                    self.hud.panels.mix_session.combine_pkt.carry_pos[slot] = sp;
                }
            }
            if sync_belt {
                self.hud.bars.short_skills = self.drag_trade.short_skills;
                self.sync_panels_and_belt(boot, false);
            }
            if let Some(req) = split_open {
                let (it, gcid) = self.grids.grid(cid).map_or((Item::empty(), 67_072), |g| {
                    (g.get_item(cx, cy).map_or_else(Item::empty, |p| p.item), g.control_id)
                });
                let sp = SplitItemContext {
                    item: it,
                    cell_x: req.cell_xy[0],
                    cell_y: req.cell_xy[1],
                    grid_control_id: gcid,
                    check_type_result: 1,
                };
                let prompt = boot.strdef.get_bytes(408);
                self.hud.chat.open_input_coin(
                    12,
                    if prompt.is_empty() {
                        b"Split amount:".as_slice()
                    } else {
                        prompt
                    },
                    Some(sp),
                );
            }
        }
        if s.right_just_pressed {
            if self.drag_trade.dragged.is_some() {
                self.drag_trade.cancel_drag();
            } else {
                // `D4-13` / `D6-10`: check Huntress Skill 83 Extraction, Portable Cargo `3207`, and `Shift+RMB` merchant pet.
                let active_belt_sk = self
                    .hud
                    .bars
                    .short_skills
                    .get(self.hud.bars.select_short_skill.clamp(0, 19) as usize)
                    .copied()
                    .unwrap_or(-1) as u8;
                let clicked_carry = match cid {
                    GridContainerId::CarryPage(p) if self.grids.is_carry_page_unlocked(p) => self
                        .grids
                        .carry_pages
                        .get(p)
                        .and_then(|g| g.get_item(cx, cy))
                        .map(|pl| (p * 15 + (pl.cell_x + 5 * pl.cell_y).max(0) as usize, pl.item)),
                    _ => None,
                };
                if let Some((pos, item)) = clicked_carry
                    && active_belt_sk == 83
                    && item.index > 0
                {
                    self.hud.pending_extract_dest = (1, pos as i16);
                    self.hud.chat.open_msgbox(84, pos as u32, b"Extract item?", None);
                } else if let Some((pos, item)) = clicked_carry
                    && item.index == 3207
                {
                    let _ = self
                        .hud
                        .panels
                        .set_commerce_panel(PNL_CARGO, true, &mut self.hud.outbound_packets);
                    let mob = self.hud.bars.mob_state.mob;
                    let dt = DragTradeEnv {
                        mob: &mob,
                        original_face: i32::from(mob.equip[0].index),
                        char_id: self.hud.client_id,
                        my_human_id: self.hud.client_id,
                        cargo_id: self.hud.panels.cargo_id,
                        shop_target: self.hud.panels.merchant_id,
                        is_undo_shoplist: false,
                        world_xy: wxy,
                        now_ms,
                        items: &boot.items,
                        mix_help: self.tooltips.help.mix_help(),
                    };
                    let _ = self.drag_trade.use_carry_item_at(pos as i32, &item, &dt);
                } else {
                    let mob = &self.hud.bars.mob_state.mob;
                    let dt = DragTradeEnv {
                        mob,
                        original_face: i32::from(mob.equip[0].index),
                        char_id: self.hud.client_id,
                        my_human_id: self.hud.client_id,
                        cargo_id: self.hud.panels.cargo_id,
                        shop_target: self.hud.panels.merchant_id,
                        is_undo_shoplist: false,
                        world_xy: wxy,
                        now_ms,
                        items: &boot.items,
                        mix_help: self.tooltips.help.mix_help(),
                    };
                    let _ = self.drag_trade.on_right_click(&self.grids, cid, (cx, cy), s.ctrl, &dt);
                }
            }
        }
        self.flush_pending_carry_mutations(boot);
        true
    }

    fn process_pending_hud_grid_actions(
        &mut self,
        hit: Option<(GridContainerId, i32, i32, crate::widgets::ScreenRect)>,
        wxy: [u16; 2],
        boot: &ClientBootstrapData,
        now_ms: u32,
    ) {
        if self.hud.pending_delete_short_skill {
            self.hud.pending_delete_short_skill = false;
            let mob = self.hud.bars.mob_state.mob;
            {
                let mh = self.tooltips.help.mix_help();
                let dt = DragTradeEnv {
                    mob: &mob,
                    original_face: i32::from(mob.equip[0].index),
                    char_id: self.hud.client_id,
                    my_human_id: self.hud.client_id,
                    cargo_id: self.hud.panels.cargo_id,
                    shop_target: self.hud.panels.merchant_id,
                    is_undo_shoplist: false,
                    world_xy: wxy,
                    now_ms,
                    items: &boot.items,
                    mix_help: mh,
                };
                self.drag_trade.short_skills = self.hud.bars.short_skills;
                if let Some(col) = self.grids.selected_belt_slot {
                    let page = self.grids.active_belt_page.min(1);
                    for it in &mut self.grids.skill_belts[page].items {
                        it.visual.texture_set_index = if it.cell_x == col as i32 { 200 } else { 526 };
                    }
                }
                self.drag_trade.delete_highlighted_short_skill(&mut self.grids, &dt);
                self.hud.bars.short_skills = self.drag_trade.short_skills;
                self.grids.sync_short_skills_bar(
                    &self.hud.bars.short_skills,
                    self.hud.bars.select_short_skill,
                    &boot.items,
                    mh,
                );
            }
            self.sync_panels_and_belt(boot, false);
        }
        if let Some(slot) = self.hud.pending_assign_skill_slot.take()
            && let Some((cid, cx, cy, _)) = hit
            && matches!(
                cid,
                GridContainerId::SkillMortal(_) | GridContainerId::SkillSephira(_) | GridContainerId::SkillPanelBelt
            )
            && let Some(sk_it) = self.grids.grid(cid).and_then(|g| g.get_item(cx, cy)).map(|p| p.item)
        {
            let mob = self.hud.bars.mob_state.mob;
            let assigned = {
                let mh = self.tooltips.help.mix_help();
                let dt = DragTradeEnv {
                    mob: &mob,
                    original_face: i32::from(mob.equip[0].index),
                    char_id: self.hud.client_id,
                    my_human_id: self.hud.client_id,
                    cargo_id: self.hud.panels.cargo_id,
                    shop_target: self.hud.panels.merchant_id,
                    is_undo_shoplist: false,
                    world_xy: wxy,
                    now_ms,
                    items: &boot.items,
                    mix_help: mh,
                };
                self.drag_trade.short_skills = self.hud.bars.short_skills;
                self.drag_trade
                    .assign_skill_to_belt_slot(&mut self.grids, usize::from(slot), sk_it, &dt)
            };
            if assigned {
                self.hud.bars.short_skills = self.drag_trade.short_skills;
                self.sync_panels_and_belt(boot, false);
            }
        }
        if let Some(slot_u32) = self.hud.pending_autotrade_buy_slot.take() {
            // `D6-06`: emit 36-byte `0x0398` (`MSG_ReqBuy`) upon `MsgBox 646` confirmation!
            let slot = slot_u32 as usize;
            if slot < 12 {
                let it = self.hud.panels.autotrade.items[slot];
                let price = self.hud.panels.autotrade.trade_money[slot];
                let owner = self.hud.panels.autotrade_owner_id;
                if it.index > 0 && owner != 0 {
                    let pkt =
                        drag_trade::encode_msg_req_buy(self.hud.client_id, slot as i32, owner, price, 0, &it, now_ms);
                    self.hud.outbound_packets.push(pkt.to_vec());
                }
            }
        }
        if let Some(qslot) = self.hud.pending_quickslot_use.take() {
            let mob = self.hud.bars.mob_state.mob;
            let unlocked =
                30 + usize::from(mob.carry[60].index == 3467) * 15 + usize::from(mob.carry[61].index == 3467) * 15;
            let bound = self
                .grids
                .quick_slots
                .get(usize::from(qslot))
                .and_then(|g| g.get_item(0, 0))
                .map(|p| p.item.index);
            let found = if let Some(want_idx) = bound {
                mob.carry[..unlocked]
                    .iter()
                    .enumerate()
                    .find(|(_, c)| c.index == want_idx)
                    .map(|(p, &it)| (p, it))
            } else {
                // `D6-10`: fallback across all 5 quickslots or matching potion class when quickslot `0..2` is empty.
                self.grids
                    .quick_slots
                    .iter()
                    .filter_map(|g| g.get_item(0, 0).map(|p| p.item.index))
                    .find_map(|idx| {
                        mob.carry[..unlocked]
                            .iter()
                            .enumerate()
                            .find(|(_, c)| c.index == idx)
                            .map(|(p, &it)| (p, it))
                    })
                    .or_else(|| {
                        mob.carry[..unlocked]
                            .iter()
                            .enumerate()
                            .find(|(_, c)| match qslot {
                                0 => matches!(c.index, 400..=404 | 428..=431 | 680..=685),
                                1 => matches!(c.index, 405..=409 | 432..=435 | 686..=691),
                                _ => false,
                            })
                            .map(|(p, &it)| (p, it))
                    })
            };
            if let Some((pos, it)) = found {
                let mh = self.tooltips.help.mix_help();
                let dt = DragTradeEnv {
                    mob: &mob,
                    original_face: i32::from(mob.equip[0].index),
                    char_id: self.hud.client_id,
                    my_human_id: self.hud.client_id,
                    cargo_id: self.hud.panels.cargo_id,
                    shop_target: self.hud.panels.merchant_id,
                    is_undo_shoplist: false,
                    world_xy: wxy,
                    now_ms,
                    items: &boot.items,
                    mix_help: mh,
                };
                let _ = self.drag_trade.use_carry_item_at(pos as i32, &it, &dt);
            }
        }
        if self.hud.pending_feed_mount {
            self.hud.pending_feed_mount = false;
            let mob = self.hud.bars.mob_state.mob;
            let unlocked =
                30 + usize::from(mob.carry[60].index == 3467) * 15 + usize::from(mob.carry[61].index == 3467) * 15;
            let m_id = mob.equip[14].index;
            // `D6-10`: match exact equipped mount feed item first, then fallback to generic `EF_VOLATILE == 15`.
            let found = mob.carry[..unlocked]
                .iter()
                .enumerate()
                .find(|(_, c)| c.index > 0 && combat_cc::is_mount_feed_item_pub(m_id, c.index))
                .or_else(|| {
                    mob.carry[..unlocked]
                        .iter()
                        .enumerate()
                        .find(|(_, c)| c.index > 0 && get_item_ability(&boot.items, c, EF_VOLATILE) == 15)
                });
            if let Some((pos, &it)) = found {
                let mh = self.tooltips.help.mix_help();
                let dt = DragTradeEnv {
                    mob: &mob,
                    original_face: i32::from(mob.equip[0].index),
                    char_id: self.hud.client_id,
                    my_human_id: self.hud.client_id,
                    cargo_id: self.hud.panels.cargo_id,
                    shop_target: self.hud.panels.merchant_id,
                    is_undo_shoplist: false,
                    world_xy: wxy,
                    now_ms,
                    items: &boot.items,
                    mix_help: mh,
                };
                let _ = self.drag_trade.use_carry_item_at(pos as i32, &it, &dt);
            }
        }
        if self.hud.pending_f11_teleport {
            self.hud.pending_f11_teleport = false;
            let mob = self.hud.bars.mob_state.mob;
            if let Some((pos, &it)) = mob
                .carry
                .iter()
                .take(60)
                .enumerate()
                .find(|(_, c)| c.index == 699 || get_item_ability(&boot.items, c, EF_VOLATILE) == 14)
            {
                let mh = self.tooltips.help.mix_help();
                let dt = DragTradeEnv {
                    mob: &mob,
                    original_face: i32::from(mob.equip[0].index),
                    char_id: self.hud.client_id,
                    my_human_id: self.hud.client_id,
                    cargo_id: self.hud.panels.cargo_id,
                    shop_target: self.hud.panels.merchant_id,
                    is_undo_shoplist: false,
                    world_xy: wxy,
                    now_ms,
                    items: &boot.items,
                    mix_help: mh,
                };
                let _ = self.drag_trade.use_carry_item_at(pos as i32, &it, &dt);
            }
        }
        if let Some((cx, cy)) = self.hud.pending_use_item_cell.take() {
            let page = self.grids.active_carry_page.min(3);
            let pos = (page as i32) * 15 + cx + 5 * cy;
            let mob = self.hud.bars.mob_state.mob;
            if let Some(&it) = mob.carry.get(pos.max(0) as usize).filter(|c| c.index > 0) {
                let mh = self.tooltips.help.mix_help();
                let dt = DragTradeEnv {
                    mob: &mob,
                    original_face: i32::from(mob.equip[0].index),
                    char_id: self.hud.client_id,
                    my_human_id: self.hud.client_id,
                    cargo_id: self.hud.panels.cargo_id,
                    shop_target: self.hud.panels.merchant_id,
                    is_undo_shoplist: false,
                    world_xy: wxy,
                    now_ms,
                    items: &boot.items,
                    mix_help: mh,
                };
                let _ = self.drag_trade.use_carry_item_at(pos, &it, &dt);
            }
        }
        if self.hud.pending_sort_cargo {
            // `D6-13`: Sort Cargo button (`1838` `TMB_CARGO_SORT`) compacts gaps on the active Cargo page via `0x0376`.
            self.hud.pending_sort_cargo = false;
            let page = self.grids.active_cargo_page.min(2);
            let base = page * 40;
            let mut next_free = base;
            for src in base..(base + 40).min(self.cargo_items.len()) {
                if self.cargo_items[src].index <= 0 {
                    continue;
                }
                while next_free < src && self.cargo_items[next_free].index > 0 {
                    next_free += 1;
                }
                if next_free < src {
                    let pkt = drag_trade::encode_msg_swap_item(
                        self.hud.client_id,
                        2,
                        src as i8,
                        2,
                        next_free as i8,
                        self.hud.panels.cargo_id,
                    );
                    self.hud.outbound_packets.push(pkt.to_vec());
                    self.cargo_items.swap(src, next_free);
                    next_free += 1;
                }
            }
            let mh = self.tooltips.help.mix_help();
            self.grids
                .sync_cargo_slice(&self.cargo_items, self.hud.bars.cargo_coin, &boot.items, mh);
        }
        if let Some(evk) = self.hud.pending_numpad_emote.take() {
            // `TMFieldScene_Input.cpp`: Numpad 0..9 emits `20B` `MSG_Motion` (`0x036A`).
            let motion = (20 + (evk.saturating_sub(0x60))) as i16;
            let mut pkt = [0_u8; 20];
            pkt[0..2].copy_from_slice(&20_u16.to_le_bytes());
            pkt[4..6].copy_from_slice(&0x036A_u16.to_le_bytes());
            pkt[6..8].copy_from_slice(&self.hud.client_id.to_le_bytes());
            pkt[12..14].copy_from_slice(&motion.to_le_bytes());
            self.hud.outbound_packets.push(pkt.to_vec());
        }
        self.flush_pending_carry_mutations(boot);
    }

    fn flush_pending_carry_mutations(&mut self, boot: &ClientBootstrapData) {
        let mut carry_changed = false;
        let mh = self.tooltips.help.mix_help();
        for pos in core::mem::take(&mut self.drag_trade.consumed_carry_slots) {
            carry_changed |=
                self.grids
                    .consume_carry_slot(pos, false, &mut self.hud.bars.mob_state.mob.carry, &boot.items, mh);
        }
        if let Some(pos) = self.hud.pending_trash_delete_slot.take() {
            carry_changed |=
                self.grids
                    .consume_carry_slot(pos, true, &mut self.hud.bars.mob_state.mob.carry, &boot.items, mh);
        }
        if carry_changed {
            self.hud.panels.sync_carry_and_cargo(
                &self.hud.bars.mob_state.mob.carry,
                &self.cargo_items,
                self.hud.client_id,
            );
            self.grids.sync_quickslot_counts(&self.hud.bars.mob_state.mob.carry);
            self.grids
                .refresh_carry_equip_tint(&self.hud.bars.mob_state.mob, self.original_face, &boot.items);
            let _ = self.hud.bars.refresh_score(boot);
        }
    }

    /// Drops any cursor-held item onto 3D ground tile `grid_xy` (`0x0272` `MSG_DropItem`).
    #[rustfmt::skip]
    pub fn try_drop_dragged_to_ground(&mut self, grid_xy: [u16; 2], boot: &ClientBootstrapData, now_ms: u32) -> bool {
        let mob = &self.hud.bars.mob_state.mob;
        let dt = DragTradeEnv { mob, original_face: i32::from(mob.equip[0].index), char_id: self.hud.client_id, my_human_id: self.hud.client_id, cargo_id: self.hud.panels.cargo_id, shop_target: self.hud.panels.merchant_id, is_undo_shoplist: false, world_xy: grid_xy, now_ms, items: &boot.items, mix_help: self.tooltips.help.mix_help() };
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
