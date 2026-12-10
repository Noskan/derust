//! Top-level `FieldHudController` uniting `.rc.bin` bars & blinking affects (`bars_affects`),
//! multi-tab chat/slash/whisper & modals (`chat_modals`), and panels/commerce/`MixSession`
//! crafting (`panels_mix`), with inbound `S->C` packet routing, hotkeys, hit-testing, draw
//! primitive emission, and outbound wire packet queueing (**Wave 19 Part A**).

#![forbid(unsafe_code)]

use crate::vfx_render::decode_cnf_mob_kill_wire;
use tmclient_assets::tex_set_atlas::UiTextureAtlas;
use tmclient_common::types::Item;
use tmclient_net::header::PacketHeader;
use tmclient_scene::pkt_items::{GetItemOutcome, apply_cnf_get_item_backing};
use tmclient_ui::{
    chat_router::ChatOutcome,
    msgbox_dispatch::MsgBoxContext,
    panel_coordinator::*,
    text_format::cstr_slice,
    ui_types::AffectEntry,
    wire_packets::{encode_cnf_party2, encode_recall},
};

use super::bars_affects::{FieldBarsAndAffects, ID_CC_MAIN_BTN, ID_CC_SYSTEM_BTN, ID_CHAT_EDIT, NON_SELECTABLE_IDS};
use super::chat_modals::{ChatSubmitEnv, ChatTab, FieldChatAndModals, chat_layout_rects, msgbox_button_rects};
use super::panels_mix::{FieldPanelsAndMix, OPCODE_CLOSE_TRADE, build_mix_message_table};
use crate::scenes::{EnteredFieldState, decode_score_48};
use crate::widgets::{ScreenRect, TextAlign, UiDrawPrimitive, WidgetEvent};
use crate::{bootstrap::ClientBootstrapData, clock_input::UiInputSnapshot, vfs::AssetVfs};

/// Wire opcodes routed by [`FieldHudController::on_packet`].
pub const OPCODE_MSG_PANEL: u16 = 0x0101;
pub const OPCODE_SHOP_LIST: u16 = 0x017C;
pub const OPCODE_SET_HP_MP: u16 = 0x0181;
pub const OPCODE_CLOSE_SHOP: u16 = 0x0196;
pub const OPCODE_CHAT: u16 = 0x0333;
pub const OPCODE_WHISPER: u16 = 0x0334;
pub const OPCODE_UPDATE_SCORE: u16 = 0x0336;
pub const OPCODE_UPDATE_ETC: u16 = 0x0337;
pub const OPCODE_UPDATE_CARGO_COIN: u16 = 0x0339;
pub const OPCODE_TRADE: u16 = 0x0383;
pub const OPCODE_COMBINE_ITEM: u16 = 0x03A6;
pub const OPCODE_COMBINE_COMPLETE: u16 = 0x03A7;
pub const OPCODE_COMBINE_AILYN: u16 = 0x03B5;
pub const OPCODE_UPDATE_AFFECT: u16 = 0x03B9;
pub const OPCODE_CNF_GET_ITEM: u16 = 0x0171;
pub const OPCODE_UPDATE_CARRY: u16 = 0x0185;
pub const OPCODE_CNF_MOB_KILL: u16 = 0x0338;
pub const OPCODE_SET_SHORT_SKILL: u16 = 0x0378;
pub const OPCODE_ADD_PARTY: u16 = 0x037D;
pub const OPCODE_REMOVE_PARTY: u16 = 0x037E;
pub const OPCODE_REQ_PARTY: u16 = 0x037F;
/// Internal `MsgBox` code for accepting an inbound `0x037F` (`MSG_SendReqParty`) invitation.
pub const MSGBOX_CODE_PARTY_INVITE: u32 = 0x037F;

/// Top-level 2D Field HUD controller uniting bars/affects, multi-tab chat/modals, and panels/crafting.
#[derive(Clone, Debug)]
pub struct FieldHudController {
    pub bars: FieldBarsAndAffects,
    pub chat: FieldChatAndModals,
    pub panels: FieldPanelsAndMix,
    pub client_id: u16,
    pub guild: u16,
    pub guild_level: i16,
    pub party_count: i32,
    pub party_members: Vec<u16>,
    pub pending_party_leader_name: [u8; 16],
    pub dead_since_ms: Option<u32>,
    pub recall_at_ms: Option<u32>,
    pub last_pickup_sfx: Option<i32>,
    pub viewport_wh: [u32; 2],
    pub mix_msgs: Vec<[u8; 128]>,
    pub outbound_packets: Vec<Vec<u8>>,
}

impl FieldHudController {
    /// Boots the field HUD controller from `vfs` (`.rc.bin` or fallback) and `boot` static tables.
    #[must_use]
    #[rustfmt::skip]
    pub fn boot(vfs: &AssetVfs, boot: &ClientBootstrapData, ui_strings: Option<&[[u8; 64]]>) -> Self {
        Self {
            bars: FieldBarsAndAffects::from_vfs(vfs, ui_strings), chat: FieldChatAndModals::new(),
            panels: FieldPanelsAndMix::from_bootstrap(boot, 0), client_id: 0, guild: 0, guild_level: 0,
            party_count: 0, party_members: Vec::new(), pending_party_leader_name: [0; 16],
            dead_since_ms: None, recall_at_ms: None, last_pickup_sfx: None,
            viewport_wh: [800, 600], mix_msgs: build_mix_message_table(&boot.strdef), outbound_packets: Vec::new(),
        }
    }

    /// Synchronizes local character HUD bars, carry inventory, and cargo vault upon `MSG_CNFCharacterLogin`.
    pub fn enter_field(&mut self, entered: &EnteredFieldState, boot: &ClientBootstrapData) {
        (self.client_id, self.guild) = (entered.client_id, entered.guild);
        self.bars.sync_from_entered(entered, boot);
        self.panels
            .sync_carry_and_cargo(&entered.mob.carry, &entered.cargo, entered.client_id);
    }

    /// Returns `true` when keyboard input is currently captured by chat or numeric `InputCoin` editing.
    #[must_use]
    pub fn is_chat_typing(&self) -> bool {
        self.chat.typing_active || self.chat.input_coin.visible || self.bars.widgets.focused_id() == Some(ID_CHAT_EDIT)
    }

    /// Synchronizes `.rc.bin` panel layout and `visible` flags immediately so hit-testing and grids
    /// observe panel toggles on the exact same frame without 1-frame lag.
    pub fn sync_panel_widgets(&mut self) {
        self.bars.layout_for_viewport(self.viewport_wh);
        let mut scratch = Vec::new();
        self.panels.sync_and_emit(&mut self.bars.widgets, &mut scratch);
    }

    /// Returns `true` when `(x, y)` hits an active modal, minimap, chat overlay, or visible `.rc.bin` panel/widget.
    #[must_use]
    pub fn wants_mouse_at(&self, x: f32, y: f32) -> bool {
        // `TMFieldScene_Input.cpp:512-523`: modal dialogs capture the entire viewport.
        if self.chat.input_coin.visible || self.chat.msgbox.visible {
            return true;
        }
        let [px, py] = self.chat.player_menu.anchor_xy;
        if self.chat.player_menu.visible && ScreenRect::new(px, py, 112.0, 100.0).contains(x, y) {
            return true;
        }
        let vw = self.viewport_wh[0].max(320) as f32;
        if ScreenRect::new((vw - 140.0).max(8.0), 8.0, 132.0, 152.0).contains(x, y) {
            return true;
        }
        let lay = chat_layout_rects(self.viewport_wh, self.bars.loaded_rc_bin);
        if lay.tabs_bar.is_some_and(|r| r.contains(x, y))
            || (self.chat.typing_active && lay.edit_bar.contains(x, y))
            || ((self.chat.backdrop_color_argb & 0xFF00_0000) != 0 && lay.backdrop.contains(x, y))
        {
            return true;
        }
        self.bars.widgets.blocks_world_mouse(x, y, &NON_SELECTABLE_IDS)
    }

    /// Submits `line` through the multi-tab chat/slash/channel router and queues any outbound packets.
    #[rustfmt::skip]
    pub fn submit_chat_line(&mut self, line: &[u8], boot: &ClientBootstrapData, now_ms: u32) -> ChatOutcome {
        let my_name = self.bars.mob_state.mob_name;
        let env = ChatSubmitEnv {
            now_ms, char_id: self.client_id, mob_name: &my_name, nick_name: &my_name, party_count: self.party_count,
            autotrade_visible: self.panels.is_visible(PNL_AUTOTRADE), guild_level: self.guild_level, curse_rules: &[], strdef: &boot.strdef,
        };
        self.chat.submit_chat(line, &env, &mut self.outbound_packets)
    }

    /// Routes inbound `S->C` HUD, chat/whisper, score/etc, affect, party, skill-bar, gold, shop, trade, and combine packets.
    pub fn on_packet(&mut self, pkt: &[u8], boot: &ClientBootstrapData, now_ms: u32) -> bool {
        self.on_packet_with_sender(pkt, boot, None, now_ms)
    }

    /// Context-aware inbound HUD packet router accepting an optional resolved `0x0333` chat sender name.
    pub fn on_packet_with_sender(
        &mut self,
        pkt: &[u8],
        boot: &ClientBootstrapData,
        sender_name: Option<&[u8]>,
        now_ms: u32,
    ) -> bool {
        let Ok(hdr) = PacketHeader::decode(pkt) else {
            return false;
        };
        match hdr.msg_type {
            OPCODE_MSG_PANEL if pkt.len() >= 19 && &pkt[12..14] == b"!#" => {
                if let (Some(yr), Some(dy)) = (parse_ascii_i32(&pkt[14..16]), parse_ascii_i32(&pkt[16..19])) {
                    (self.bars.cur_year, self.bars.cur_days) = (yr, dy);
                    self.bars.affect_soa.evaluate_soa(yr, dy);
                }
                true
            }
            OPCODE_MSG_PANEL | OPCODE_CHAT | OPCODE_WHISPER => {
                let my_name = self.bars.mob_state.mob_name;
                self.chat
                    .on_inbound_chat_packet_with_sender(hdr.msg_type, pkt, &my_name, sender_name, now_ms)
            }
            OPCODE_UPDATE_SCORE if pkt.len() >= 148 && (hdr.id == 0 || hdr.id == self.client_id) => {
                let mut sc = decode_score_48(&pkt[12..60]);
                let (rhp, rmp) = (rd_i32(pkt, 136), rd_i32(pkt, 140));
                if rhp != 0 || sc.hp == 0 {
                    sc.hp = rhp;
                }
                if rmp != 0 || sc.mp == 0 {
                    sc.mp = rmp;
                }
                let us: [u16; 32] = core::array::from_fn(|i| u16::from_le_bytes([pkt[62 + i * 2], pkt[63 + i * 2]]));
                self.bars.mob_state.resist = core::array::from_fn(|i| i16::from(pkt[130 + i]));
                let magic = u16::from_le_bytes([pkt[144], pkt[145]]).min(255) as u8;
                let mob = &mut self.bars.mob_state.mob;
                (mob.current_score, mob.critical, mob.save_mana, mob.magic) = (sc, pkt[60], pkt[61], magic);
                (self.guild, self.guild_level) = (u16::from_le_bytes([pkt[126], pkt[127]]), rd_i16(pkt, 128));
                if sc.hp > 0 {
                    (self.dead_since_ms, self.recall_at_ms) = (None, None);
                }
                self.bars.apply_us_affects(&us);
                let _ = self.bars.refresh_score(boot);
                true
            }
            OPCODE_UPDATE_ETC if pkt.len() >= 44 && (hdr.id == 0 || hdr.id == self.client_id) => {
                self.bars.fake_exp = rd_i32(pkt, 12);
                let ms = &mut self.bars.mob_state;
                (ms.exp, ms.coin) = (rd_i64(pkt, 16), rd_i32(pkt, 40));
                ms.mob.learned_skill = [rd_i32(pkt, 24) as u32, rd_i32(pkt, 28) as u32];
                (ms.score_bonus, ms.special_bonus, ms.skill_bonus) =
                    (rd_i16(pkt, 32), rd_i16(pkt, 34), rd_i16(pkt, 36));
                ms.mob.magic = u16::from_le_bytes([pkt[38], pkt[39]]).min(255) as u8;
                let _ = self.bars.refresh_score(boot);
                true
            }
            OPCODE_UPDATE_CARRY if pkt.len() >= 528 && (hdr.id == 0 || hdr.id == self.client_id) => {
                self.bars.mob_state.coin = rd_i32(pkt, 524);
                let _ = self.bars.refresh_score(boot);
                true
            }
            OPCODE_CNF_GET_ITEM if pkt.len() >= 28 => {
                let dp = rd_i32(pkt, 16);
                let it = Item::from_le_bytes([pkt[20], pkt[21], pkt[22], pkt[23], pkt[24], pkt[25], pkt[26], pkt[27]]);
                let mut carry_copy = self.bars.mob_state.mob.carry;
                if let GetItemOutcome::GoldAdded(delta) =
                    apply_cnf_get_item_backing(&boot.items, dp, it, &mut self.bars.mob_state.coin, &mut carry_copy)
                {
                    self.last_pickup_sfx = Some(45);
                    if delta > 0 {
                        let msg = format!("+{delta} Gold");
                        self.chat.append_chat(ChatTab::All, msg.as_bytes(), 0xFFFF_DD44, now_ms);
                    }
                    let _ = self.bars.refresh_score(boot);
                } else {
                    self.last_pickup_sfx = Some(45);
                }
                true
            }
            OPCODE_CNF_MOB_KILL => {
                let Some(mk) = decode_cnf_mob_kill_wire(pkt) else {
                    return false;
                };
                if mk.killer == self.client_id {
                    self.bars.fake_exp = mk.fake_exp;
                    if mk.exp > 0 {
                        self.bars.mob_state.exp = mk.exp;
                    }
                    let _ = self.bars.refresh_score(boot);
                }
                if mk.killed_mob == self.client_id && self.client_id != 0 {
                    self.bars.mob_state.mob.current_score.hp = 0;
                    self.dead_since_ms = Some(now_ms);
                    let _ = self.bars.refresh_score(boot);
                }
                true
            }
            OPCODE_UPDATE_CARGO_COIN | 0x0387 | 0x0388 if pkt.len() >= 16 => {
                self.bars.cargo_coin = rd_i32(pkt, 12);
                let _ = self.bars.refresh_score(boot);
                true
            }
            // Split `0x0181` (HP+MP), `0x018A` (HP+Dam), and `0x0292` (HP+Mode) so `Mode`/`Dam` NEVER overwrite MP!
            OPCODE_SET_HP_MP if pkt.len() >= 20 && (hdr.id == 0 || hdr.id == self.client_id) => {
                let sc = &mut self.bars.mob_state.mob.current_score;
                (sc.hp, sc.mp) = (rd_i32(pkt, 12), rd_i32(pkt, 16));
                if sc.hp > 0 {
                    (self.dead_since_ms, self.recall_at_ms) = (None, None);
                }
                let _ = self.bars.refresh_score(boot);
                true
            }
            0x018A if pkt.len() >= 18 && (hdr.id == 0 || hdr.id == self.client_id) => {
                self.bars.mob_state.mob.current_score.hp = rd_i32(pkt, 12);
                let _ = self.bars.refresh_score(boot);
                true
            }
            0x0292 if pkt.len() >= 18 && (hdr.id == 0 || hdr.id == self.client_id) => {
                self.bars.mob_state.mob.current_score.hp = rd_i32(pkt, 12);
                let mode = rd_i16(pkt, 16);
                if mode == 22 {
                    self.bars.mob_state.mob.current_score.hp = 0;
                    self.dead_since_ms = Some(now_ms);
                } else if self.bars.mob_state.mob.current_score.hp > 0 {
                    (self.dead_since_ms, self.recall_at_ms) = (None, None);
                }
                let _ = self.bars.refresh_score(boot);
                true
            }
            OPCODE_UPDATE_AFFECT if pkt.len() >= 268 && (hdr.id == 0 || hdr.id == self.client_id) => {
                let (mut us, mut st) = ([0_u16; 32], [AffectEntry::default(); 32]);
                for ((dst_us, dst_st), rec) in us.iter_mut().zip(&mut st).zip(pkt[12..268].as_chunks::<8>().0) {
                    let val = u16::from_le_bytes([rec[2], rec[3]]);
                    let tm = u32::from_le_bytes([rec[4], rec[5], rec[6], rec[7]]);
                    *dst_st = AffectEntry {
                        affect_type: rec[0],
                        level: rec[1],
                        value: val,
                        time: tm,
                    };
                    *dst_us = (u16::from(rec[0]) << 8) | (tm.min(255) as u16);
                }
                let _ = self.bars.apply_affects(&us, &st, now_ms);
                true
            }
            OPCODE_SET_SHORT_SKILL if pkt.len() >= 32 => {
                for (i, &b) in pkt[12..32].iter().enumerate() {
                    self.bars.short_skills[i] = b as i8;
                }
                let sel = self.bars.select_short_skill;
                self.bars.skill_grids.update_belts(&self.bars.short_skills, sel);
                true
            }
            OPCODE_ADD_PARTY if pkt.len() >= 38 => {
                let pid = u16::from_le_bytes([pkt[20], pkt[21]]);
                if pid != 0 && !self.party_members.contains(&pid) {
                    self.party_members.push(pid);
                }
                self.party_count = self.party_members.len() as i32;
                true
            }
            OPCODE_REMOVE_PARTY if pkt.len() >= 16 => {
                let exit_id = rd_i32(pkt, 12);
                if exit_id <= 0 || exit_id == i32::from(self.client_id) {
                    self.party_members.clear();
                } else {
                    self.party_members.retain(|&m| i32::from(m) != exit_id);
                }
                self.party_count = self.party_members.len() as i32;
                true
            }
            OPCODE_REQ_PARTY if pkt.len() >= 44 => {
                let leader_id = u16::from_le_bytes([pkt[20], pkt[21]]);
                let mut lname = [0_u8; 16];
                lname.copy_from_slice(&pkt[22..38]);
                self.pending_party_leader_name = lname;
                let prompt = format!("Party invite from {}?", String::from_utf8_lossy(cstr_slice(&lname)));
                self.chat
                    .open_msgbox(MSGBOX_CODE_PARTY_INVITE, u32::from(leader_id), prompt.as_bytes(), None);
                true
            }
            OPCODE_SHOP_LIST => self.panels.on_packet_shop_list(pkt, hdr.id, &mut self.outbound_packets),
            OPCODE_CLOSE_SHOP => {
                let _ = self
                    .panels
                    .set_commerce_panel(PNL_SHOP, false, &mut self.outbound_packets);
                true
            }
            OPCODE_TRADE => self.panels.on_packet_trade(pkt, now_ms, &mut self.outbound_packets),
            OPCODE_CLOSE_TRADE => {
                self.panels.reset_trade();
                true
            }
            OPCODE_COMBINE_ITEM | OPCODE_COMBINE_COMPLETE | OPCODE_COMBINE_AILYN => {
                self.panels.on_combine_complete();
                true
            }
            _ => false,
        }
    }

    /// Processes a virtual-key press (`I`, `C`, `S`, `Enter`, `Esc`, `F1..F10` `0x70..=0x79`, `1..0`, `Z`).
    #[rustfmt::skip]
    pub fn handle_key_press(&mut self, vk: u8, boot: &ClientBootstrapData, now_ms: u32) -> bool {
        if self.chat.input_coin.visible {
            match vk {
                0x08 => _ = self.chat.input_coin.edit_cp1252.pop(),
                0x1B => self.chat.input_coin.visible = false,
                0x0D => {
                    let (my_name, coins) = (self.bars.mob_state.mob_name, (self.bars.mob_state.coin, self.bars.cargo_coin));
                    let _ = self.chat.confirm_input_coin(self.client_id, &my_name, coins, None, now_ms, &mut self.panels.trade, &mut self.panels.autotrade, &mut self.outbound_packets);
                }
                _ => return false,
            }
            return true;
        }
        if self.chat.typing_active {
            match vk {
                0x08 => _ = self.chat.edit_line.pop(), 0x09 => _ = self.chat.recall_whisper_target(),
                0x26 => _ = self.chat.recall_chat_history(true), 0x28 => _ = self.chat.recall_chat_history(false),
                0x1B => (self.chat.typing_active, self.chat.edit_line) = (false, Vec::new()),
                0x0D if self.chat.edit_line.is_empty() => self.chat.typing_active = false,
                0x0D => _ = self.submit_chat_line(&self.chat.edit_line.clone(), boot, now_ms),
                _ => return false,
            }
            return true;
        }
        if self.chat.msgbox.visible {
            match vk {
                0x1B => self.chat.msgbox.visible = false,
                0x0D => self.confirm_active_msgbox(boot, now_ms),
                _ => return false,
            }
            return true;
        }
        match vk {
            0x0D => self.chat.typing_active = true,
            0x1B if self.chat.player_menu.visible => self.chat.player_menu.visible = false,
            0x1B => _ = self.panels.handle_esc(&mut self.outbound_packets),
            b'I' => _ = self.panels.toggle_inventory(&mut self.outbound_packets),
            b'C' => _ = self.panels.toggle_panel_bit(PNL_CHAR), b'S' => _ = self.panels.toggle_panel_bit(PNL_SKILL),
            b'Z' => _ = self.bars.toggle_belt_page(), 0x70..=0x79 => _ = self.bars.select_belt_slot(vk - 0x70),
            b'1'..=b'9' => _ = self.bars.select_belt_slot(vk - b'1'), b'0' => _ = self.bars.select_belt_slot(9),
            _ => return false,
        }
        self.sync_panel_widgets();
        true
    }

    /// Confirms the active modal `MsgBox` via [`FieldChatAndModals::confirm_msgbox`] (or party invite `0x03AB`).
    pub fn confirm_active_msgbox(&mut self, boot: &ClientBootstrapData, now_ms: u32) {
        if !self.chat.msgbox.visible {
            return;
        }
        if self.chat.msgbox.message_code == MSGBOX_CODE_PARTY_INVITE {
            let leader_id = self.chat.msgbox.arg as u16;
            let pkt = encode_cnf_party2(self.client_id, leader_id, &self.pending_party_leader_name);
            self.outbound_packets.push(pkt.to_vec());
            self.chat.msgbox.visible = false;
            return;
        }
        let my_name = self.bars.mob_state.mob_name;
        let peer_name_buf = self.chat.player_menu.peer_name;
        let peer_name = self.chat.player_menu.peer.map(|_| cstr_slice(&peer_name_buf));
        let (code, arg, sell_item) = (
            self.chat.msgbox.message_code,
            self.chat.msgbox.arg,
            self.chat.msgbox.sell_item,
        );
        let ctx = MsgBoxContext {
            message_code: code,
            arg,
            event_server_time: now_ms,
            timer_server_time: now_ms,
            my_id: self.client_id,
            char_id: self.client_id,
            tid: 0,
            my_guild: self.guild,
            my_name: &my_name,
            peer_name,
            trade_panel_visible: self.panels.is_visible(PNL_TRADE),
            pos_x: self.bars.pos_xy[0],
            pos_y: self.bars.pos_xy[1],
            move_next_x: self.bars.pos_xy[0] as i16,
            move_next_y: self.bars.pos_xy[1] as i16,
            attr_map: &[],
            sell_item,
            has_inv_and_shop: self.panels.is_visible(PNL_INVEN) && self.panels.is_visible(PNL_SHOP),
            merchant_id: self.panels.merchant_id,
            dest_type: -1,
            dest_pos: -1,
            mob: &self.bars.mob_state.mob,
            spells: &boot.spells,
            find_hell_buy_slot: &|_, _, _| None,
        };
        let res = self
            .chat
            .confirm_msgbox(&ctx, &mut self.panels.trade, &mut self.outbound_packets);
        if let Some(t0) = res.set_town_timer {
            // `TMFieldScene_FrameMove.cpp:1771-1794`: emit `0x0289` (`MSG_Recall_Opcode`) 5 seconds after confirm.
            self.recall_at_ms = Some(t0.wrapping_add(5_000));
        }
        if let Some((idx, dur)) = res.panel_notice_idx {
            let t = boot.strdef.get_bytes(idx);
            if !t.is_empty() {
                self.chat.panel_notice = Some((t.to_vec(), now_ms.wrapping_add(dur)));
            }
        }
        if let Some(idx) = res.chat_notice_idx {
            let t = boot.strdef.get_bytes(idx);
            if !t.is_empty() {
                self.chat.append_chat(ChatTab::All, t, 0xFFFF_AA44, now_ms);
            }
        }
    }

    /// Advances blink timers, revive/auto-recall timers, text typing, hotkeys, and HUD widget/tab mouse clicks for one frame.
    pub fn step_frame(&mut self, snap: &UiInputSnapshot, boot: &ClientBootstrapData, now_ms: u32) {
        self.bars.step_affect_blinks(now_ms);
        if self.bars.mob_state.mob.current_score.hp <= 0 {
            let dead_t0 = *self.dead_since_ms.get_or_insert(now_ms);
            if let Some(due) = self.recall_at_ms
                && now_ms.wrapping_sub(due) < 0x8000_0000
            {
                self.recall_at_ms = None;
                self.outbound_packets.push(encode_recall(self.client_id).to_vec());
            } else if now_ms.wrapping_sub(dead_t0) >= 180_000 {
                // `TMFieldScene_FrameMove.cpp:128-136`: 180-second auto-recall to town.
                self.dead_since_ms = Some(now_ms);
                self.outbound_packets.push(encode_recall(self.client_id).to_vec());
            }
        } else {
            (self.dead_since_ms, self.recall_at_ms) = (None, None);
        }
        if self
            .chat
            .panel_notice
            .as_ref()
            .is_some_and(|(_, exp)| now_ms.wrapping_sub(*exp) < 0x8000_0000)
        {
            self.chat.panel_notice = None;
        }
        if self.chat.input_coin.visible {
            push_printable(&mut self.chat.input_coin.edit_cp1252, &snap.typed_cp1252, 16);
        } else if self.chat.typing_active {
            push_printable(&mut self.chat.edit_line, &snap.typed_cp1252, 120);
        }
        for &vk in &snap.keys_pressed {
            let _ = self.handle_key_press(vk, boot, now_ms);
        }
        let (mx, my) = (snap.cursor_x as f32, snap.cursor_y as f32);
        self.sync_panel_widgets();
        if self.chat.msgbox.visible {
            if snap.left_just_released {
                let (ok_r, cancel_r) = msgbox_button_rects(self.viewport_wh);
                if ok_r.contains(mx, my) {
                    self.confirm_active_msgbox(boot, now_ms);
                } else if cancel_r.contains(mx, my) {
                    self.chat.msgbox.visible = false;
                }
            }
            return;
        }
        self.bars.widgets.on_mouse_move(mx, my);
        if snap.left_just_pressed {
            let lay = chat_layout_rects(self.viewport_wh, self.bars.loaded_rc_bin);
            if lay.tabs_bar.is_some() {
                let tabs = [
                    ChatTab::All,
                    ChatTab::Party,
                    ChatTab::Guild,
                    ChatTab::Whisper,
                    ChatTab::Kingdom,
                ];
                for (idx, tab) in tabs.into_iter().enumerate() {
                    if ScreenRect::new(10.0 + (idx as f32) * 62.0, lay.base_y - 18.0, 60.0, 16.0).contains(mx, my) {
                        self.chat.active_tab = tab;
                    }
                }
            }
            let _ = self.bars.widgets.on_mouse_down(mx, my);
        }
        if snap.left_just_released
            && let Some(WidgetEvent::ButtonClicked(id)) = self.bars.widgets.on_mouse_up(mx, my)
        {
            let pos = (self.bars.pos_xy[0], self.bars.pos_xy[1]);
            match id {
                ID_CC_SYSTEM_BTN => _ = self.bars.cc_macro.toggle_panel(boot.strdef.get_bytes(476)),
                ID_CC_MAIN_BTN => _ = self.bars.cc_macro.cycle_game_auto(Some(pos), true),
                66_819 => _ = self.bars.cc_macro.cycle_potion_mode(),
                66_821 => _ = self.bars.cc_macro.cycle_position_mode(pos),
                65_562 => _ = self.panels.toggle_inventory(&mut self.outbound_packets),
                65_769 => _ = self.panels.toggle_panel_bit(PNL_CHAR),
                65_568 => _ = self.panels.toggle_panel_bit(PNL_SKILL),
                65_787 => {
                    let vis = !self.bars.widgets.get(65_788).is_some_and(|n| n.visible);
                    super::bars_affects::set_panel_visible(&mut self.bars.widgets, 65_788, vis);
                }
                67_076..=67_079 => {
                    let c = &self.bars.mob_state.mob.carry;
                    let _ =
                        self.panels
                            .select_inv_or_cargo_page(false, (id - 67_076) as usize, c[60].index, c[61].index);
                }
                _ => {}
            }
            self.sync_panel_widgets();
            let _ = self.bars.refresh_score(boot);
        }
    }

    /// Emits all visible HUD bars, affect icons, open panels, chat tabs/rows, and modal popups.
    pub fn emit_draw_primitives(&mut self, atlas: &UiTextureAtlas, vp_wh: [u32; 2], out: &mut Vec<UiDrawPrimitive>) {
        self.viewport_wh = vp_wh;
        self.bars.layout_for_viewport(vp_wh);
        let mut panel_prims = Vec::new();
        self.panels.sync_and_emit(&mut self.bars.widgets, &mut panel_prims);
        self.bars.emit_draw_primitives(atlas, vp_wh, out);
        out.extend(panel_prims);
        self.chat
            .emit_draw_primitives_with_rc(vp_wh, self.bars.loaded_rc_bin, out);
        if let Some((txt, _)) = &self.chat.panel_notice {
            push_notice(out, (vp_wh[0].max(320) as f32) * 0.5 - 160.0, txt.clone());
        }
    }

    /// Drains and returns all queued outbound `C->S` wire packets.
    pub fn take_outbound_packets(&mut self) -> Vec<Vec<u8>> {
        core::mem::take(&mut self.outbound_packets)
    }
}

fn push_printable(dst: &mut Vec<u8>, typed: &[u8], limit: usize) {
    for &b in typed.iter().filter(|&&c| c >= 0x20) {
        if dst.len() < limit {
            dst.push(b);
        }
    }
}
#[rustfmt::skip]
fn push_notice(out: &mut Vec<UiDrawPrimitive>, cx: f32, text_cp1252: Vec<u8>) {
    out.push(UiDrawPrimitive::TextLabel { dst_rect: ScreenRect::new(cx, 24.0, 320.0, 20.0), text_cp1252, color_argb: 0xFFFF_DD77, shadow: true, align: TextAlign::Center, check_zero: false });
}
fn rd_i16(b: &[u8], o: usize) -> i16 {
    i16::from_le_bytes([b[o], b[o + 1]])
}
fn rd_i32(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn rd_i64(b: &[u8], o: usize) -> i64 {
    b[o..o + 8].try_into().map_or(0, i64::from_le_bytes)
}
fn parse_ascii_i32(s: &[u8]) -> Option<i32> {
    core::str::from_utf8(s).ok()?.parse::<i32>().ok()
}
