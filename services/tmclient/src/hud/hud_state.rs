//! Top-level `FieldHudController` uniting `.rc.bin` bars & blinking affects (`bars_affects`),
//! multi-tab chat/slash/whisper & modals (`chat_modals`), and panels/commerce/`MixSession`
//! crafting (`panels_mix`), with inbound `S->C` packet routing, hotkeys, hit-testing, draw
//! primitive emission, and outbound wire packet queueing (**Wave 19 Part A**).

#![forbid(unsafe_code)]

use crate::vfx_render::decode_cnf_mob_kill_wire;
use tmclient_assets::rc_bin_parser::RcControlKind;
use tmclient_assets::tex_set_atlas::UiTextureAtlas;
use tmclient_common::types::Item;
use tmclient_net::header::PacketHeader;
use tmclient_scene::pkt_items::{GetItemOutcome, apply_cnf_get_item_backing};
use tmclient_ui::{
    cc_macro::CHAT_BACKDROP_COLORS,
    chat_router::ChatOutcome,
    controls_dispatch::{eval_guild_onoff, eval_sys_quit},
    field_input_router::{
        FieldHotkeyAction, FieldKeyDownAction, KEY_ACTION_COOLDOWN_MS, route_char_hotkey, route_keydown_hotkey,
    },
    msgbox_dispatch::MsgBoxContext,
    panel_coordinator::*,
    text_format::cstr_slice,
    ui_types::AffectEntry,
    wire_packets::{
        B_CHAT_SELECT_CITY, B_CHAT_SELECT_GUILD, B_CHAT_SELECT_GUILD2, B_CHAT_SELECT_KINGDOM, B_CHAT_SELECT_NOMAL,
        B_CHAT_SELECT_PARTY, B_CHAT_SELECT_SHOUT, B_CHAT_SELECT_WHISPER, MSG_SET_PK_MODE_OPCODE, encode_cnf_party2,
        encode_message_whisper, encode_recall, encode_std_parm,
    },
};

use super::bars_affects::{FieldBarsAndAffects, ID_CC_MAIN_BTN, ID_CC_SYSTEM_BTN, ID_CHAT_EDIT, NON_SELECTABLE_IDS};
use super::chat_modals::{
    ChatSubmitEnv, ChatTab, FieldChatAndModals, chat_layout_rects_sized, input_coin_button_rects, msgbox_button_rects,
};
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
    pub party_member_info: Vec<(u16, [u8; 16], i32, i32)>,
    pub pending_party_leader_name: [u8; 16],
    pub dead_since_ms: Option<u32>,
    pub recall_at_ms: Option<u32>,
    pub resurrect_at_ms: Option<u32>,
    pub relo_at_ms: Option<u32>,
    pub pending_summoner_name: [u8; 16],
    pub pending_extract_dest: (i16, i16),
    pub clear_combine_grids_requested: bool,
    pub clear_trade_grids_requested: bool,
    pub pending_autotrade_buy_slot: Option<u32>,
    pub last_pickup_sfx: Option<i32>,
    pub pk_enabled: bool,
    pub name_labels_visible: bool,
    pub minimap_visible: bool,
    pub minimap_zoom: f32,
    pub auto_target_enabled: bool,
    pub auto_skill_num: i8,
    pub run_mode: bool,
    pub auto_run_toggle_requested: bool,
    pub guild_on_off: i8,
    pub start_quit_time: u32,
    pub quit_requested: bool,
    pub last_key_action_ms: u32,
    pub pending_quickslot_use: Option<u8>,
    pub pending_feed_mount: bool,
    pub pending_f11_teleport: bool,
    pub pending_delete_short_skill: bool,
    pub pending_assign_skill_slot: Option<u8>,
    pub camera_cycle_requested: bool,
    pub pending_numpad_emote: Option<u32>,
    pub pending_use_item_cell: Option<(i32, i32)>,
    pub pending_trash_delete_slot: Option<usize>,
    pub pending_sort_cargo: bool,
    pub viewport_wh: [u32; 2],
    pub mix_msgs: Vec<[u8; 128]>,
    pub outbound_packets: Vec<Vec<u8>>,
}

impl FieldHudController {
    /// Boots the field HUD controller from `vfs` (`.rc.bin` or fallback) and `boot` static tables.
    #[must_use]
    #[rustfmt::skip]
    pub fn boot(vfs: &AssetVfs, boot: &ClientBootstrapData, ui_strings: Option<&[[u8; 64]]>) -> Self {
        let mut panels = FieldPanelsAndMix::from_bootstrap(boot, 0);
        panels.load_text_docs(vfs);
        Self {
            bars: FieldBarsAndAffects::from_vfs(vfs, ui_strings), chat: FieldChatAndModals::new(),
            panels, client_id: 0, guild: 0, guild_level: 0,
            party_count: 0, party_members: Vec::new(), party_member_info: Vec::new(), pending_party_leader_name: [0; 16],
            dead_since_ms: None, recall_at_ms: None, resurrect_at_ms: None, relo_at_ms: None,
            pending_summoner_name: [0; 16], pending_extract_dest: (-1, -1), clear_combine_grids_requested: false,
            clear_trade_grids_requested: false, pending_autotrade_buy_slot: None, last_pickup_sfx: None,
            pk_enabled: false, name_labels_visible: true, minimap_visible: true, minimap_zoom: 0.6, auto_target_enabled: false, auto_skill_num: 5, run_mode: true, auto_run_toggle_requested: false,
            guild_on_off: 1, start_quit_time: 0, quit_requested: false, last_key_action_ms: 0, pending_quickslot_use: None,
            pending_feed_mount: false, pending_f11_teleport: false, pending_delete_short_skill: false,
            pending_assign_skill_slot: None, camera_cycle_requested: false, pending_numpad_emote: None,
            pending_use_item_cell: None, pending_trash_delete_slot: None, pending_sort_cargo: false, viewport_wh: [800, 600],
            mix_msgs: build_mix_message_table(&boot.strdef), outbound_packets: Vec::new(),
        }
    }

    /// Synchronizes local character HUD bars, carry inventory, and cargo vault upon `MSG_CNFCharacterLogin`.
    pub fn enter_field(&mut self, entered: &EnteredFieldState, boot: &ClientBootstrapData) {
        (self.client_id, self.guild, self.guild_level) = (entered.client_id, entered.guild, entered.guild_level);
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
        // Mirror chat typing state onto `.rc.bin` chat edit panel (`65670`), channel selector (`90113`), and edit box (`65671`).
        super::bars_affects::set_panel_visible(&mut self.bars.widgets, 65_670, self.chat.typing_active);
        super::bars_affects::set_panel_visible(&mut self.bars.widgets, 90_113, self.chat.typing_active);
        if !self.chat.typing_active {
            super::bars_affects::set_panel_visible(&mut self.bars.widgets, 90_128, false);
        }
        super::bars_affects::set_all_visible(&mut self.bars.widgets, ID_CHAT_EDIT, self.chat.typing_active);
        self.bars.layout_for_viewport(self.viewport_wh);
    }

    /// Returns `true` when `(x, y)` hits an active modal, minimap, chat overlay, or visible `.rc.bin` panel/widget.
    #[must_use]
    pub fn wants_mouse_at(&self, x: f32, y: f32) -> bool {
        // `TMFieldScene_Input.cpp:512-523`: modal dialogs capture the entire viewport.
        if self.chat.input_coin.visible || self.chat.msgbox.visible || self.panels.active_quiz.is_some() {
            return true;
        }
        let [px, py] = self.chat.player_menu.anchor_xy;
        if self.chat.player_menu.visible && ScreenRect::new(px, py, 112.0, 120.0).contains(x, y) {
            return true;
        }
        let vw = self.viewport_wh[0].max(320) as f32;
        // `D3-14`: only block world clicks on top-right minimap when visible; only block chat
        // backdrop when chat input is actively focused (leaving idle bottom-left world clickable).
        if self.minimap_visible && ScreenRect::new((vw - 140.0).max(8.0), 8.0, 132.0, 152.0).contains(x, y) {
            return true;
        }
        let lay = chat_layout_rects_sized(self.viewport_wh, self.bars.loaded_rc_bin, self.chat.chat_size_step);
        if lay.tabs_bar.is_some_and(|r| r.contains(x, y))
            || (self.chat.typing_active && (lay.edit_bar.contains(x, y) || lay.backdrop.contains(x, y)))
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
                // `TMHuman_Packets.cpp:1076-1137`: keep real `STRUCT_SCORE.Hp/Mp` (`12..60`);
                // offsets `136`/`140` are potion-delay `ReqHp`/`ReqMp`, NOT current HP/MP!
                let sc = decode_score_48(&pkt[12..60]);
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
                // `D6-05`: completed trade sends `0x0185` (`MSG_UpdateCarry`); close `PNL_TRADE` & clear trade slots.
                if self.panels.is_visible(PNL_TRADE) {
                    self.panels.reset_trade();
                    self.clear_trade_grids_requested = true;
                }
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
                if mk.killer == self.client_id || self.party_members.contains(&mk.killer) {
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
            OPCODE_UPDATE_CARGO_COIN if pkt.len() >= 16 => {
                self.bars.cargo_coin = rd_i32(pkt, 12);
                let _ = self.bars.refresh_score(boot);
                true
            }
            // `0x0387` (`MSG_Withdraw`, 16B) & `0x0388` (`MSG_Deposit`, 16B): `Parm = delta`
            // (`TMFieldScene_PacketItems.cpp:733-751`; server does not send `0x0337` for carry coin).
            0x0387 if pkt.len() >= 16 => {
                let delta = rd_i32(pkt, 12);
                self.bars.cargo_coin = self.bars.cargo_coin.saturating_sub(delta);
                self.bars.mob_state.coin = self.bars.mob_state.coin.saturating_add(delta);
                let _ = self.bars.refresh_score(boot);
                true
            }
            0x0388 if pkt.len() >= 16 => {
                let delta = rd_i32(pkt, 12);
                self.bars.cargo_coin = self.bars.cargo_coin.saturating_add(delta);
                self.bars.mob_state.coin = self.bars.mob_state.coin.saturating_sub(delta);
                let _ = self.bars.refresh_score(boot);
                true
            }
            // `0x037A` (`MSG_Sell`, 20B): credit local resale gold before `grids_view` clears the sold item.
            0x037A if pkt.len() >= 18 => {
                let my_type = i32::from(i16::from_le_bytes([pkt[14], pkt[15]]));
                let my_pos = i32::from(i16::from_le_bytes([pkt[16], pkt[17]]));
                let sold_idx = match (my_type, my_pos) {
                    (0, p) if (1..16).contains(&p) => Some(self.bars.mob_state.mob.equip[p as usize].index),
                    (1, p) if (0..60).contains(&p) => Some(self.bars.mob_state.mob.carry[p as usize].index),
                    _ => None,
                };
                if let Some(idx) = sold_idx.filter(|&i| i > 0) {
                    let base_price = boot.items.get(idx as usize).map_or(0, |e| e.price);
                    let gained = tmclient_scene::pkt_items::compute_resale_price(base_price);
                    self.bars.mob_state.coin = self.bars.mob_state.coin.wrapping_add(gained);
                    let _ = self.bars.refresh_score(boot);
                }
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
                // `TMFieldScene_Packets.cpp:1562-1580`: expand class-local (`< 24`) and Sephira (`105..117`) skill IDs.
                let cls = self.bars.mob_state.mob.class;
                for (i, &b) in pkt[12..32].iter().enumerate() {
                    let dec = if b < 24 {
                        b.wrapping_add(24_u8.wrapping_mul(cls))
                    } else if (105..117).contains(&b) {
                        b.wrapping_add(12_u8.wrapping_mul(cls))
                    } else {
                        b
                    };
                    self.bars.short_skills[i] = dec as i8;
                }
                let sel = self.bars.select_short_skill;
                self.bars.skill_grids.update_belts(&self.bars.short_skills, sel);
                true
            }
            OPCODE_ADD_PARTY if pkt.len() >= 38 => {
                let max_hp = u16::from_le_bytes([pkt[14], pkt[15]]) as i32;
                let hp = u16::from_le_bytes([pkt[16], pkt[17]]) as i32;
                let pid = u16::from_le_bytes([pkt[20], pkt[21]]);
                let mut nick = [0_u8; 16];
                nick.copy_from_slice(&pkt[22..38]);
                if pid != 0 && !self.party_members.contains(&pid) {
                    self.party_members.push(pid);
                }
                if pid != 0 {
                    if let Some(slot) = self.party_member_info.iter_mut().find(|m| m.0 == pid) {
                        *slot = (pid, nick, hp, max_hp);
                    } else {
                        self.party_member_info.push((pid, nick, hp, max_hp));
                    }
                }
                self.party_count = self.party_members.len() as i32;
                true
            }
            OPCODE_REMOVE_PARTY if pkt.len() >= 16 => {
                let exit_id = rd_i32(pkt, 12);
                if exit_id <= 0 || exit_id == i32::from(self.client_id) {
                    self.party_members.clear();
                    self.party_member_info.clear();
                } else {
                    self.party_members.retain(|&m| i32::from(m) != exit_id);
                    self.party_member_info.retain(|m| i32::from(m.0) != exit_id);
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
            OPCODE_TRADE => {
                // `D6-05` (`TMHuman_Packets.cpp:1773-1840`): first inbound `0x0383` from a peer opens `MsgBox 601`.
                let op_id = if pkt.len() >= 156 {
                    u16::from_le_bytes([pkt[154], pkt[155]])
                } else {
                    0
                };
                if !self.panels.is_visible(PNL_TRADE)
                    && self.panels.trade.opponent_id == 0
                    && op_id != 0
                    && op_id != self.client_id
                {
                    let prompt = boot.strdef.get_bytes(17);
                    self.chat.open_msgbox(
                        601,
                        u32::from(op_id),
                        if prompt.is_empty() {
                            b"Accept Trade?".as_slice()
                        } else {
                            prompt
                        },
                        None,
                    );
                    true
                } else {
                    self.panels.on_packet_trade(pkt, now_ms, &mut self.outbound_packets)
                }
            }
            // `0x0386` (`MSG_CNFCheck`, `D6-05`): peer confirmed trade lock.
            0x0386 => {
                self.panels.on_packet_trade_check();
                true
            }
            OPCODE_CLOSE_TRADE => {
                self.panels.reset_trade();
                self.clear_trade_grids_requested = true;
                true
            }
            // `0x0397` (`MSG_AutoTrade`, `D6-06`): inbound storefront listing opens `PNL_AUTOTRADE` (buyer mode if other player).
            0x0397 if pkt.len() >= 192 => {
                let owner = if hdr.id != 0 { hdr.id } else { self.client_id };
                self.panels.on_packet_autotrade(pkt, owner)
            }
            // `0x039B` (`MSG_ItemSold`, `D6-06`): clears sold AutoTrade slot (`owner@12, pos@16`).
            0x039B if pkt.len() >= 20 => self.panels.on_packet_item_sold(pkt).is_some(),
            OPCODE_COMBINE_ITEM | OPCODE_COMBINE_COMPLETE | OPCODE_COMBINE_AILYN => {
                self.panels.on_combine_complete();
                self.clear_combine_grids_requested = true;
                true
            }
            // `0x03B2` (`MSG_ReqSummon`, `D4-07`): open `MsgBox 228` summon confirmation with summoner name.
            0x03B2 if pkt.len() >= 28 => {
                let mut sname = [0_u8; 16];
                sname.copy_from_slice(&pkt[12..28]);
                self.pending_summoner_name = sname;
                let who = String::from_utf8_lossy(cstr_slice(&sname));
                let prompt = format!("Accept summon from {who}?");
                self.chat.open_msgbox(228, 0, prompt.as_bytes(), None);
                true
            }
            // `0x03B3` (`MSG_CancelSummon`, `D4-07`): dismiss pending summon confirmation.
            0x03B3 => {
                if self.chat.msgbox.visible && self.chat.msgbox.message_code == 228 {
                    self.chat.msgbox.visible = false;
                }
                self.relo_at_ms = None;
                true
            }
            // `0x039F` (`MSG_ReqRanking`, `D4-12`): inbound Duel invitation opens `MsgBox 927`.
            0x039F if pkt.len() >= 20 => {
                let challenger_id = rd_i32(pkt, 12);
                let duel_mode = rd_i32(pkt, 16);
                let mode_str = match duel_mode {
                    1 => "5 : 5",
                    2 => "10 : 10",
                    3 => "All : All",
                    _ => "1 : 1",
                };
                let prompt = format!("Accept Duel ({mode_str})?");
                self.chat
                    .open_msgbox(927, challenger_id.max(0) as u32, prompt.as_bytes(), None);
                true
            }
            // `0x018D` (`MSG_Challenge`, `D4-12`): inbound Challenge prompt opens `MsgBox 60`.
            0x018D if pkt.len() >= 16 => {
                let tid = rd_i32(pkt, 12);
                self.panels.challenge_tid = if tid > 0 { tid as u32 } else { u32::from(hdr.id) };
                let p = boot.strdef.get_bytes(60);
                self.chat.open_msgbox(
                    60,
                    self.panels.challenge_tid,
                    if p.is_empty() {
                        b"Accept Challenge?".as_slice()
                    } else {
                        p
                    },
                    None,
                );
                true
            }
            // `0x03AF` (`MSG_Coin`, `D6-11`): direct wallet coin update (`Parm@12`).
            0x03AF if pkt.len() >= 16 => {
                self.bars.mob_state.coin = rd_i32(pkt, 12);
                let _ = self.bars.refresh_score(boot);
                true
            }
            // `0x01CF` (`MSG_UpdateRMB`, `D6-11`): direct Cash/RMB balance update (`Parm@12`).
            0x01CF if pkt.len() >= 16 => {
                self.panels.rmb_coin = rd_i32(pkt, 12);
                true
            }
            // `0x01D0` (RMB Shop list, `D6-11`): opens `PNL_SHOP` in RMB mode.
            0x01D0 => {
                self.panels.rmb_shop_open = true;
                self.panels.on_packet_shop_list(pkt, hdr.id, &mut self.outbound_packets)
            }
            // `0x03E8` (`MSG_RepurchaseItems`, `D6-11`): 10-slot buyback list.
            0x03E8 => self.panels.on_packet_repurchase_items(pkt, &mut self.outbound_packets),
            // `0x01C2` (`MSG_ItemPrice`, `D6-11`): dynamic Oriharukon (`412`) & Lactolerium (`413`) market prices.
            0x01C2 if pkt.len() >= 20 => {
                self.panels.item_price_overrides = [(412, rd_i32(pkt, 12)), (413, rd_i32(pkt, 16))];
                true
            }
            // `0x0D1D` (`MSG_MessageShout`, `D5-07`): global shout/horn notice into chat & top banner.
            0x0D1D if pkt.len() >= 16 => {
                let end = pkt.len().min(138);
                let txt = cstr_slice(&pkt[12..end]).to_vec();
                if !txt.is_empty() {
                    self.chat.append_chat(ChatTab::All, &txt, 0xFF00_CD00, now_ms);
                    self.chat.panel_notice = Some((txt, now_ms.wrapping_add(4_000)));
                }
                true
            }
            // `0x019C` (`ClearMenu`, `D5-07`): force-closes cargo/shop/trade/crafting menus.
            0x019C => {
                let _ = self
                    .panels
                    .set_commerce_panel(PNL_CARGO, false, &mut self.outbound_packets);
                let _ = self
                    .panels
                    .set_commerce_panel(PNL_SHOP, false, &mut self.outbound_packets);
                self.panels.reset_trade();
                self.panels.on_combine_complete();
                self.clear_trade_grids_requested = true;
                self.clear_combine_grids_requested = true;
                true
            }
            // `0x052A` (`MSG_DBCNFServerChange`, `D5-07`): server channel transfer ready.
            0x052A => {
                self.panels.server_change_pending = true;
                self.chat.panel_notice = Some((b"Changing server...".to_vec(), now_ms.wrapping_add(5_000)));
                true
            }
            // `0x03A1` (`MSG_StartTime`), `0x03B0` (`MSG_MobLeft`), `0x03BB` (`MSG_MobCount`),
            // `0x03CF`/`0x03D0` (`RunQuest12`), `0x01C6` (`RandomQuiz`), `0x07B1` (`LongMessagePanel`) (`D5-07`).
            0x03A1 if pkt.len() >= 16 => {
                self.panels.quest_start_time_secs = rd_i32(pkt, 12).max(0);
                self.panels.quest_start_ms = now_ms;
                true
            }
            0x03B0 if pkt.len() >= 16 => {
                let rem = rd_i32(pkt, 12);
                let msg = format!("Mobs Remaining: {rem}");
                self.panels.event_banner = Some((msg.into_bytes(), now_ms.wrapping_add(15_000)));
                true
            }
            0x03BB if pkt.len() >= 16 => {
                let parm = rd_i32(pkt, 12);
                let msg = format!("{} / {}", parm & 0xFF, (parm >> 16) & 0xFFFF);
                self.panels.event_banner = Some((msg.into_bytes(), now_ms.wrapping_add(15_000)));
                true
            }
            0x03CF if pkt.len() >= 16 => {
                let max_mobs = rd_i32(pkt, 12);
                self.panels.event_banner = if max_mobs > 0 {
                    Some((format!("0 / {max_mobs}").into_bytes(), now_ms.wrapping_add(120_000)))
                } else {
                    None
                };
                true
            }
            0x03D0 if pkt.len() >= 20 => {
                let cur = rd_i32(pkt, 12);
                let max_mobs = rd_i32(pkt, 16);
                self.panels.event_banner =
                    Some((format!("{cur} / {max_mobs}").into_bytes(), now_ms.wrapping_add(120_000)));
                true
            }
            0x01C6 => self.panels.on_packet_random_quiz(pkt),
            0x07B1 => {
                if self.panels.on_packet_long_message(pkt, now_ms)
                    && let Some((lines, _)) = &self.panels.long_msg_lines
                {
                    for ln in lines {
                        if !ln.is_empty() {
                            self.chat.append_chat(ChatTab::All, ln, 0xFFCC_AAFF, now_ms);
                        }
                    }
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    /// Processes a virtual-key press (`route_keydown_hotkey` + `route_char_hotkey` from `field_input_router.rs`,
    /// plus modal `InputCoin` / `MsgBox` / chat editing and `.` skill-belt removal).
    pub fn handle_key_press(&mut self, vk: u8, boot: &ClientBootstrapData, now_ms: u32) -> bool {
        if self.chat.input_coin.visible {
            match vk {
                0x08 => _ = self.chat.input_coin.edit_cp1252.pop(),
                0x1B => self.chat.input_coin.visible = false,
                0x0D => self.confirm_active_input_coin(now_ms),
                _ => return false,
            }
            return true;
        }
        if self.chat.typing_active {
            match vk {
                0x08 => {
                    let pos = self.chat.edit_cursor.min(self.chat.edit_line.len());
                    if pos > 0 {
                        self.chat.edit_line.remove(pos - 1);
                        self.chat.edit_cursor = pos - 1;
                    }
                }
                0x2E => {
                    let pos = self.chat.edit_cursor.min(self.chat.edit_line.len());
                    if pos < self.chat.edit_line.len() {
                        self.chat.edit_line.remove(pos);
                    }
                }
                0x23 => self.chat.edit_cursor = self.chat.edit_line.len(),
                0x24 => self.chat.edit_cursor = 0,
                0x25 => self.chat.edit_cursor = self.chat.edit_cursor.min(self.chat.edit_line.len()).saturating_sub(1),
                0x27 => self.chat.edit_cursor = (self.chat.edit_cursor + 1).min(self.chat.edit_line.len()),
                0x21 => self.chat.scroll_active_tab(-3),
                0x22 => self.chat.scroll_active_tab(3),
                0x09 => _ = self.chat.recall_whisper_target(),
                0x26 => _ = self.chat.recall_chat_history(true),
                0x28 => _ = self.chat.recall_chat_history(false),
                0x1B => (self.chat.typing_active, self.chat.edit_line, self.chat.edit_cursor) = (false, Vec::new(), 0),
                0x0D if self.chat.edit_line.is_empty() => self.chat.typing_active = false,
                0x0D => _ = self.submit_chat_line(&self.chat.edit_line.clone(), boot, now_ms),
                _ => return false,
            }
            self.sync_panel_widgets();
            return true;
        }
        if self.panels.active_quiz.is_some() {
            if (b'1'..=b'4').contains(&vk) {
                let _ = self
                    .panels
                    .answer_random_quiz(i32::from(vk - b'1'), &mut self.outbound_packets);
                return true;
            }
            return false;
        }
        if self.chat.msgbox.visible {
            match vk {
                0x1B => self.chat.msgbox.visible = false,
                0x0D => self.confirm_active_msgbox(boot, now_ms),
                _ => return false,
            }
            return true;
        }
        // `'.'` (`VK_OEM_PERIOD = 0xBE` or `b'.'`): remove highlighted skill from active SkillBelt.
        if vk == 0xBE || vk == b'.' {
            self.pending_delete_short_skill = true;
            return true;
        }
        // `F1..=F10` (`0x70..=0x79`): when inventory is open, `F1..=F4` switches inventory pages (`route_keydown_hotkey`),
        // otherwise `F1..=F10` selects skill belt slot `0..10` for backward compatibility with WYD quick-bar usage.
        match route_keydown_hotkey(u32::from(vk), self.chat.typing_active) {
            FieldKeyDownAction::SelectInventoryTab(tab) if self.panels.is_visible(PNL_INVEN) => {
                self.select_inv_page_and_sync_tex(usize::from(tab));
                self.sync_panel_widgets();
                return true;
            }
            FieldKeyDownAction::SendWhisperTime => {
                let pkt = encode_message_whisper(self.client_id, b"time", b"", 0);
                let mut v = pkt.to_vec();
                v[0..2].copy_from_slice(&160_u16.to_le_bytes());
                self.outbound_packets.push(v);
                return true;
            }
            FieldKeyDownAction::UseTeleportScrollF11 => {
                if now_ms.wrapping_sub(self.last_key_action_ms) >= KEY_ACTION_COOLDOWN_MS {
                    self.last_key_action_ms = now_ms;
                    self.pending_f11_teleport = true;
                }
                return true;
            }
            FieldKeyDownAction::NumpadEmote(evk) => {
                if now_ms.wrapping_sub(self.last_key_action_ms) >= KEY_ACTION_COOLDOWN_MS {
                    self.last_key_action_ms = now_ms;
                    self.pending_numpad_emote = Some(evk);
                }
                return true;
            }
            FieldKeyDownAction::ScrollChatUp => {
                self.chat.scroll_active_tab(-3);
                return true;
            }
            FieldKeyDownAction::ScrollChatDown => {
                self.chat.scroll_active_tab(3);
                return true;
            }
            FieldKeyDownAction::ToggleQolHub | FieldKeyDownAction::None | FieldKeyDownAction::SelectInventoryTab(_) => {
            }
        }
        if (0x70..=0x79).contains(&vk) {
            let _ = self.bars.select_belt_slot(vk - 0x70);
            self.sync_panel_widgets();
            return true;
        }
        if vk == 0x1B && self.chat.player_menu.visible {
            self.chat.player_menu.visible = false;
            return true;
        }
        let hp_alive = self.bars.mob_state.mob.current_score.hp > 0;
        let ch = match vk {
            0xBD => b'-',
            0xBB => b'=',
            0xDD => b']',
            0xDE => b'\'',
            other => other,
        };
        let act = route_char_hotkey(ch, 0, hp_alive, self.panels.is_visible(PNL_SKILL), false);
        if self.apply_hotkey_action(act, boot, now_ms) {
            self.sync_panel_widgets();
            return true;
        }
        false
    }

    /// Executes a [`FieldHotkeyAction`] produced by `route_char_hotkey` or `route_accel_command`.
    pub fn apply_hotkey_action(&mut self, act: FieldHotkeyAction, boot: &ClientBootstrapData, now_ms: u32) -> bool {
        match act {
            FieldHotkeyAction::None | FieldHotkeyAction::BlockedByModalEnter => return false,
            FieldHotkeyAction::TriggerEsc => {
                let _ = self.panels.handle_esc(&mut self.outbound_packets);
            }
            FieldHotkeyAction::ToggleCameraView => {
                self.camera_cycle_requested = true;
            }
            FieldHotkeyAction::QuickSlot(slot) => {
                self.pending_quickslot_use = Some(slot);
            }
            FieldHotkeyAction::AssignSkillShortcut(slot) => {
                self.pending_assign_skill_slot = Some(slot);
            }
            FieldHotkeyAction::SelectShortSkill(slot) => {
                let _ = self.bars.select_belt_slot(slot % 10);
            }
            FieldHotkeyAction::CycleAutoSkill => {
                // `D4-15` (`TMFieldScene_Input.cpp`): `-` cycles `AutoSkillNum` (`5..=9`, slots 5..9).
                self.auto_skill_num = if self.auto_skill_num >= 9 {
                    5
                } else {
                    self.auto_skill_num + 1
                };
            }
            FieldHotkeyAction::CycleChatSize => {
                self.cycle_chat_size();
            }
            FieldHotkeyAction::TogglePk => {
                self.toggle_pk_mode();
            }
            FieldHotkeyAction::ToggleNameLabel => {
                self.name_labels_visible = !self.name_labels_visible;
            }
            FieldHotkeyAction::ToggleAutoTarget => {
                self.auto_target_enabled = !self.auto_target_enabled;
            }
            FieldHotkeyAction::ToggleHelp => {
                let _ = self.panels.toggle_panel_bit(PNL_HELP);
            }
            FieldHotkeyAction::ToggleRunMode => {
                self.run_mode = !self.run_mode;
            }
            FieldHotkeyAction::ToggleAutoRun => {
                self.auto_run_toggle_requested = true;
            }
            FieldHotkeyAction::FeedMount => {
                self.pending_feed_mount = true;
            }
            FieldHotkeyAction::UseHPotion => self.pending_quickslot_use = Some(0),
            FieldHotkeyAction::UseMPotion => self.pending_quickslot_use = Some(1),
            FieldHotkeyAction::UsePPotion => self.pending_quickslot_use = Some(2),
            FieldHotkeyAction::ToggleSkillPage => {
                let _ = self.bars.toggle_belt_page();
            }
            FieldHotkeyAction::ToggleQuestLog => {
                let _ = self.panels.toggle_panel_bit(PNL_QUEST);
            }
            FieldHotkeyAction::ToggleGuildOnOff => {
                let mut pkt = eval_guild_onoff(self.client_id, None, &mut self.guild_on_off);
                pkt[0..2].copy_from_slice(&140_u16.to_le_bytes());
                self.outbound_packets.push(pkt.to_vec());
            }
            FieldHotkeyAction::ToggleSkillPanel => {
                let _ = self.panels.toggle_panel_bit(PNL_SKILL);
            }
            FieldHotkeyAction::ToggleInventory => {
                let _ = self.panels.toggle_inventory(&mut self.outbound_packets);
            }
            FieldHotkeyAction::ToggleCharInfo => {
                let _ = self.panels.toggle_panel_bit(PNL_CHAR);
            }
            FieldHotkeyAction::ToggleMiniMap => {
                // `D5-06` (`TMFieldScene_Panels.cpp:953`): `M` toggles minimap panel `289` (NOT mini-buttons `65788`!).
                self.minimap_visible = !self.minimap_visible;
                super::bars_affects::set_panel_visible(&mut self.bars.widgets, 289, self.minimap_visible);
            }
            FieldHotkeyAction::ToggleParty => {
                let _ = self.panels.toggle_panel_bit(PNL_PARTY);
            }
            FieldHotkeyAction::ToggleChatFocus => {
                self.chat.typing_active = true;
            }
            FieldHotkeyAction::NumpadEmote(vk) => {
                if now_ms.wrapping_sub(self.last_key_action_ms) >= KEY_ACTION_COOLDOWN_MS {
                    self.last_key_action_ms = now_ms;
                    self.pending_numpad_emote = Some(vk);
                }
            }
        }
        let _ = boot;
        true
    }

    /// Confirms the active `InputCoin` modal (`Enter` or OK button `65886`).
    pub fn confirm_active_input_coin(&mut self, now_ms: u32) {
        if !self.chat.input_coin.visible {
            return;
        }
        let (my_name, coins) = (
            self.bars.mob_state.mob_name,
            (self.bars.mob_state.coin, self.bars.cargo_coin),
        );
        // `D6-06`: for AutoTrade pricing (`coin_msg_type == 4`), pass the real `Cargo` item at `carry_pos[slot]`!
        let cargo_it = if self.chat.input_coin.coin_msg_type == 4 {
            let slot = self.chat.input_coin.last_autotrade_pos;
            if (0..12).contains(&slot) {
                let cpos = self.panels.autotrade.carry_pos[slot as usize];
                if cpos >= 0 {
                    self.panels.cargo_items.get(cpos as usize).copied()
                } else {
                    Some(self.panels.autotrade.items[slot as usize])
                }
            } else {
                None
            }
        } else {
            None
        };
        let prev_mode = self.chat.input_coin.coin_msg_type;
        let res = self.chat.confirm_input_coin(
            self.client_id,
            &my_name,
            coins,
            cargo_it,
            now_ms,
            &mut self.panels.trade,
            &mut self.panels.autotrade,
            &mut self.outbound_packets,
        );
        // `D6-06`: confirming AutoTrade title (mode `3`) opens `PNL_AUTOTRADE` + `PNL_CARGO` in seller mode!
        if prev_mode == 3 && res.close_dialog {
            self.panels.autotrade_is_buyer = false;
            self.panels.autotrade_owner_id = self.client_id;
            self.panels.visible_mask |= (PNL_AUTOTRADE | PNL_CARGO) & self.panels.present_mask;
        }
    }

    /// Toggles PK mode and transmits `0x0399` (`MSG_SetPKMode`, 16B) matching `TMFieldScene::SetPK`.
    pub fn toggle_pk_mode(&mut self) {
        self.pk_enabled = !self.pk_enabled;
        let mut pkt = encode_std_parm(MSG_SET_PK_MODE_OPCODE, self.client_id, i32::from(self.pk_enabled));
        pkt[0..2].copy_from_slice(&16_u16.to_le_bytes());
        self.outbound_packets.push(pkt.to_vec());
    }

    /// Cycles chat window visible line count & backdrop height (`7 -> 13 -> 19 -> 7`, `D5-05`).
    pub fn cycle_chat_size(&mut self) {
        self.chat.chat_size_step = (self.chat.chat_size_step + 1) % 3;
        let next = [7_i32, 13, 19][usize::from(self.chat.chat_size_step)];
        for lb in &mut self.chat.tabs {
            lb.visible_count = next;
            let max_start = (lb.items.len() as i32 - next).max(0);
            lb.start_item_index = lb.start_item_index.clamp(0, max_start);
        }
    }

    /// Cycles chat backdrop transparency across `CHAT_BACKDROP_COLORS`.
    pub fn cycle_chat_backdrop(&mut self) {
        let next_step = (self.chat.visual_opts.chat_backdrop_step % (CHAT_BACKDROP_COLORS.len() as u8)) + 1;
        self.chat.visual_opts.chat_backdrop_step = next_step;
        self.chat.backdrop_color_argb = CHAT_BACKDROP_COLORS[(next_step - 1) as usize];
    }

    fn select_inv_page_and_sync_tex(&mut self, page: usize) {
        let c = &self.bars.mob_state.mob.carry;
        let tex = self
            .panels
            .select_inv_or_cargo_page(false, page, c[60].index, c[61].index);
        for (i, &t) in tex.iter().enumerate() {
            if let Some(n) = self.bars.widgets.get_mut(67_076 + i as i32) {
                n.texture_set = t;
            }
        }
    }

    fn select_cargo_page_and_sync_tex(&mut self, page: usize) {
        let tex = self.panels.select_inv_or_cargo_page(true, page, 0, 0);
        for (i, &t) in tex.iter().take(3).enumerate() {
            if let Some(n) = self.bars.widgets.get_mut(67_332 + i as i32) {
                n.texture_set = t;
            }
        }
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
            tid: self.panels.challenge_tid,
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
            dest_type: self.pending_extract_dest.0,
            dest_pos: self.pending_extract_dest.1,
            mob: &self.bars.mob_state.mob,
            spells: &boot.spells,
            find_hell_buy_slot: &|_, _, _| None,
        };
        let res = self
            .chat
            .confirm_msgbox(&ctx, &mut self.panels.trade, &mut self.outbound_packets);
        if let Some((my_tag, peer_tag)) = res.open_trade_names {
            self.panels.trade_my_name = my_tag;
            self.panels.trade_peer_name = peer_tag;
            let _ = self
                .panels
                .set_commerce_panel(PNL_TRADE, true, &mut self.outbound_packets);
        } else if code == 601 && !self.panels.is_visible(PNL_TRADE) {
            let _ = self
                .panels
                .set_commerce_panel(PNL_TRADE, true, &mut self.outbound_packets);
        }
        if res.reset_dest_type_pos {
            self.pending_extract_dest = (-1, -1);
        }
        if let Some(t0) = res.set_town_timer {
            // `TMFieldScene_FrameMove.cpp:1771-1794`: emit `0x0289` (`MSG_Recall_Opcode`) 5 seconds after confirm.
            self.recall_at_ms = Some(t0.wrapping_add(5_000));
        }
        if let Some(t0) = res.set_resurrect_timer {
            // `TMFieldScene_FrameMove.cpp:1809-1840` (`D4-07`): emit Skill 99 Auto-Resurrect after 5 seconds.
            self.resurrect_at_ms = Some(t0.wrapping_add(5_000));
        }
        if let Some(t0) = res.set_relo_timer {
            // `TMFieldScene_FrameMove.cpp:1894-1907` (`D4-07`): emit `/relo <summoner>` after 5 seconds.
            self.relo_at_ms = Some(t0.wrapping_add(5_000));
        }
        if let Some(slot) = res.trigger_req_buy {
            self.pending_autotrade_buy_slot = Some(slot);
        }
        if res.trigger_combine || res.trigger_combine4 {
            match self.panels.execute_station_combine(&mut self.outbound_packets) {
                Ok(_) => {}
                Err(err_idx) => {
                    let t = boot.strdef.get_bytes(usize::from(err_idx));
                    let msg = if t.is_empty() { b"Combine failed".as_slice() } else { t };
                    self.chat.panel_notice = Some((msg.to_vec(), now_ms.wrapping_add(3_000)));
                }
            }
        }
        if res.trigger_item_mix {
            let coin = self.bars.mob_state.coin;
            if self
                .panels
                .execute_mix_combine(coin, boot, &self.mix_msgs, &mut self.outbound_packets)
                .is_none()
            {
                self.chat.panel_notice = Some((b"Mix requirements not met".to_vec(), now_ms.wrapping_add(3_000)));
            }
        }
        if res.trigger_mission_mix {
            // `D4-08` (`Mission.cpp` / `CMission 86019`): validate & emit 88-byte `MSG_Mission` packet.
            let req = tmclient_gameplay::mission_combine::MissionCombineRequest {
                char_id: self.client_id,
                opcode: 0x03B5,
                mission_no: self.panels.mission_no,
                is_2nd_class: true,
                require_2nd_class: false,
                player_level: i32::from(self.bars.mob_state.mob.current_score.level),
                min_level: 0,
                player_coin: self.bars.mob_state.coin,
                required_coin: 0,
                items: self.panels.mission_pkt.items,
                carry_pos: self.panels.mission_pkt.carry_pos,
                volumes: [tmclient_gameplay::mission_combine::MissionVolumeSlot::default(); 8],
            };
            if self
                .panels
                .execute_mission_combine(&req, &mut self.outbound_packets)
                .is_err()
            {
                self.chat.panel_notice = Some((b"Mission requirements not met".to_vec(), now_ms.wrapping_add(3_000)));
            }
        }
        if res.detach_and_free_sell_item
            && let Some(sell) = sell_item
        {
            let pos = if sell.check_pos >= 0 {
                i32::from(sell.check_pos)
            } else {
                let page = sell.grid_control_id.saturating_sub(67_072).min(3) as i32;
                page * 15 + sell.cell_x + 5 * sell.cell_y
            };
            if (0..60).contains(&pos) {
                self.pending_trash_delete_slot = Some(pos as usize);
            }
        }
        if let Some(xy) = res.trigger_use_item {
            self.pending_use_item_cell = Some(xy);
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
            if let Some(due) = self.resurrect_at_ms
                && now_ms.wrapping_sub(due) < 0x8000_0000
            {
                // `TMFieldScene_FrameMove.cpp:1809-1840` (`D4-07`): emit 72B `0x039D` Skill 99 Auto-Resurrect!
                self.resurrect_at_ms = None;
                let mut pkt = tmclient_ui::wire_packets::encode_attack_one(
                    self.client_id,
                    self.bars.pos_xy[0] as i16,
                    self.bars.pos_xy[1] as i16,
                    99,
                );
                pkt[0..2].copy_from_slice(&72_u16.to_le_bytes());
                pkt[64..66].copy_from_slice(&self.client_id.to_le_bytes()); // Dam[0].TargetID = my_id
                pkt[68..72].copy_from_slice(&(-1_i32).to_le_bytes()); // Dam[0].Damage = -1
                self.outbound_packets.push(pkt.to_vec());
            } else if let Some(due) = self.recall_at_ms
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
            (self.dead_since_ms, self.recall_at_ms, self.resurrect_at_ms) = (None, None, None);
        }
        // `TMFieldScene_FrameMove.cpp:1894-1907` (`D4-07`): 5-second delayed `0x03B2`/`MsgBox 228` summon acceptance.
        if let Some(due) = self.relo_at_ms
            && now_ms.wrapping_sub(due) < 0x8000_0000
        {
            self.relo_at_ms = None;
            let target = cstr_slice(&self.pending_summoner_name).to_vec();
            let mut pkt = encode_message_whisper(self.client_id, b"relo", &target, 0);
            pkt[0..2].copy_from_slice(&160_u16.to_le_bytes());
            self.outbound_packets.push(pkt.to_vec());
        }
        // `TMFieldScene_FrameMove.cpp`: 5-second delayed `/relo <player>` and `/king` dispatch timers.
        if self.chat.router.last_relo_state != 0 && now_ms.wrapping_sub(self.chat.router.last_relo_time) >= 5_000 {
            self.chat.router.last_relo_state = 0;
            let target = cstr_slice(&self.chat.router.summoner2).to_vec();
            let mut pkt = encode_message_whisper(self.client_id, b"relo", &target, 0);
            pkt[0..2].copy_from_slice(&160_u16.to_le_bytes());
            self.outbound_packets.push(pkt.to_vec());
        }
        if self.chat.router.last_whisper_state != 0 && now_ms.wrapping_sub(self.chat.router.last_whisper_time) >= 5_000
        {
            self.chat.router.last_whisper_state = 0;
            let mut pkt = self.chat.router.last_whisper_pkt;
            pkt[0..2].copy_from_slice(&160_u16.to_le_bytes());
            self.outbound_packets.push(pkt.to_vec());
        }
        if self
            .chat
            .panel_notice
            .as_ref()
            .is_some_and(|(_, exp)| now_ms.wrapping_sub(*exp) < 0x8000_0000)
        {
            self.chat.panel_notice = None;
        }
        self.chat.last_now_ms = now_ms;
        if self.chat.input_coin.visible {
            push_printable(&mut self.chat.input_coin.edit_cp1252, &snap.typed_cp1252, 16);
        } else if self.chat.typing_active {
            insert_printable_at(
                &mut self.chat.edit_line,
                &mut self.chat.edit_cursor,
                &snap.typed_cp1252,
                120,
            );
        } else if self.panels.is_visible(PNL_SKILL) {
            // `Shift + 1..0` while `PNL_SKILL` is visible assigns hovered skill to belt slot `0..10`.
            for &ch in &snap.typed_cp1252 {
                if let Some(slot) = tmclient_ui::field_input_router::shifted_digit_slot(ch, true) {
                    self.pending_assign_skill_slot = Some(slot);
                }
            }
        }
        for &vk in &snap.keys_pressed {
            if snap.ctrl && self.chat.typing_active && vk == b'C' {
                crate::write_clipboard_cp1252(&self.chat.edit_line);
                continue;
            }
            if snap.ctrl && self.chat.typing_active && vk == b'V' {
                let clip = crate::read_clipboard_cp1252();
                insert_printable_at(&mut self.chat.edit_line, &mut self.chat.edit_cursor, &clip, 120);
                continue;
            }
            if snap.ctrl && self.chat.input_coin.visible && vk == b'V' {
                let clip = crate::read_clipboard_cp1252();
                push_printable(&mut self.chat.input_coin.edit_cp1252, &clip, 16);
                continue;
            }
            let _ = self.handle_key_press(vk, boot, now_ms);
        }
        let (mx, my) = (snap.cursor_x as f32, snap.cursor_y as f32);
        self.sync_panel_widgets();
        if self.chat.input_coin.visible {
            if snap.left_just_released {
                let (ok_r, cancel_r) = input_coin_button_rects(self.viewport_wh);
                if ok_r.contains(mx, my) {
                    self.confirm_active_input_coin(now_ms);
                } else if cancel_r.contains(mx, my) {
                    self.chat.input_coin.visible = false;
                }
            }
            return;
        }
        if self.panels.active_quiz.is_some() {
            if snap.left_just_released {
                let vw = self.viewport_wh[0].max(320) as f32;
                let bx = (vw - 380.0) * 0.5;
                for i in 0..4 {
                    let rx = bx + 12.0 + ((i % 2) as f32) * 182.0;
                    let ry = 76.0 + 38.0 + ((i / 2) as f32) * 42.0;
                    if ScreenRect::new(rx, ry, 174.0, 32.0).contains(mx, my) {
                        let _ = self.panels.answer_random_quiz(i, &mut self.outbound_packets);
                        break;
                    }
                }
            }
            return;
        }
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
        let lay = chat_layout_rects_sized(self.viewport_wh, self.bars.loaded_rc_bin, self.chat.chat_size_step);
        if snap.wheel_delta != 0 && lay.backdrop.contains(mx, my) {
            let step = if snap.wheel_delta > 0 { -2 } else { 2 };
            self.chat.scroll_active_tab(step);
        }
        if snap.left_just_pressed {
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
            let _ = self
                .chat
                .try_click_chat_row(mx, my, self.viewport_wh, self.bars.loaded_rc_bin);
            let _ = self.bars.widgets.on_mouse_down(mx, my);
        }
        if snap.left_just_released
            && let Some(WidgetEvent::ButtonClicked(id)) = self.bars.widgets.on_mouse_up(mx, my)
        {
            let _ = self.handle_button_click(id, boot, now_ms);
        }
    }

    /// Dispatches all classic WYD 7662 HUD buttons (`TMFieldScene_UI.cpp` / `TMFieldScene_Controls.cpp`):
    /// `+STR/INT/DEX/CON` & masteries (`0x0277`), inv/cargo pages & textures, money/InputCoin,
    /// mini-bar & panel toggles, SkillBelt page toggle, PK (`0x0399`), C.C macro & mount threshold,
    /// Trade/AutoTrade/Combine/Mission, System menu, and Chat channel/size/light controls.
    pub fn handle_button_click(&mut self, id: i32, boot: &ClientBootstrapData, now_ms: u32) -> bool {
        let pos = (self.bars.pos_xy[0], self.bars.pos_xy[1]);
        let is_dead = self.bars.mob_state.mob.current_score.hp <= 0;
        let vis_triple = (
            self.panels.is_visible(PNL_CARGO),
            self.panels.is_visible(PNL_TRADE),
            self.panels.is_visible(PNL_AUTOTRADE),
        );
        match id {
            // 1. Stat bonus distribution (`+STR/+INT/+DEX/+CON` -> `0x0277` `MSG_ApplyBonus`).
            65_716 | 65_719 | 65_722 | 65_725 => {
                let slot = ((id - 65_716) / 3) as usize;
                let mob = self.bars.mob_state.mob;
                let bonus = self.bars.mob_state.score_bonus;
                let _ = self
                    .panels
                    .apply_bonus_point(false, slot, is_dead, &mob, bonus, &mut self.outbound_packets);
            }
            // 2. Mastery bonus distribution (`Special 1..4` -> `0x0277` `MSG_ApplyBonus`).
            65_754 | 65_757 | 65_760 | 65_763 => {
                let slot = ((id - 65_754) / 3) as usize;
                let mob = self.bars.mob_state.mob;
                let bonus = self.bars.mob_state.special_bonus;
                let res = self
                    .panels
                    .apply_bonus_point(true, slot, is_dead, &mob, bonus, &mut self.outbound_packets);
                if let Some((idx, dur)) = res.panel_notice_idx {
                    let t = boot.strdef.get_bytes(idx);
                    if !t.is_empty() {
                        self.chat.panel_notice = Some((t.to_vec(), now_ms.wrapping_add(dur)));
                    }
                }
            }
            // 3. C.C Macro panel & modes (`66570`, `65802..=65804`, `66818..=66821`, `D4-15`).
            ID_CC_SYSTEM_BTN => {
                if let Some(msg) = self.bars.cc_macro.toggle_panel(boot.strdef.get_bytes(476)) {
                    let s = cstr_slice(&msg);
                    if !s.is_empty() {
                        self.chat.append_chat(ChatTab::All, s, 0xFFFF_DD66, now_ms);
                    }
                }
            }
            ID_CC_MAIN_BTN | 65_802 => _ = self.bars.cc_macro.cycle_game_auto(Some(pos), true),
            65_803 => _ = self.bars.cc_macro.cycle_potion_mode(),
            66_819 => {
                let sync = self
                    .bars
                    .cc_macro
                    .cycle_hp_threshold(boot.strdef.get_bytes(479), boot.strdef.get_bytes(480));
                if let Some(msg) = sync.chat_notice {
                    let s = cstr_slice(&msg);
                    if !s.is_empty() {
                        self.chat.append_chat(ChatTab::All, s, 0xFFAA_EEFF, now_ms);
                    }
                }
            }
            66_820 => {
                let sync = self
                    .bars
                    .cc_macro
                    .cycle_mount_threshold(boot.strdef.get_bytes(477), boot.strdef.get_bytes(478));
                if let Some(msg) = sync.chat_notice {
                    let s = cstr_slice(&msg);
                    if !s.is_empty() {
                        self.chat.append_chat(ChatTab::All, s, 0xFFAA_EEFF, now_ms);
                    }
                }
            }
            66_821 | 65_804 => {
                let sync = self.bars.cc_macro.cycle_position_mode(pos);
                if let Some(msg) = sync.chat_notice {
                    let s = cstr_slice(&msg);
                    if !s.is_empty() {
                        self.chat.append_chat(ChatTab::All, s, 0xFFAA_EEFF, now_ms);
                    }
                }
            }
            // 4. Primary panel toggles & close buttons + Mini-bar (`65787..=65799`, `5742`, `73729`).
            65_562 | 65_791 => _ = self.panels.toggle_inventory(&mut self.outbound_packets),
            65_769 | 65_790 => _ = self.panels.toggle_panel_bit(PNL_CHAR),
            65_568 | 65_792 => _ = self.panels.toggle_panel_bit(PNL_SKILL),
            65_793 => _ = self.panels.toggle_panel_bit(PNL_QUEST),
            65_794 => {
                if self.panels.is_visible(PNL_AUTOTRADE) {
                    self.panels.close_autotrade(&mut self.outbound_packets);
                } else {
                    // `D6-06`: button `65794` opens AutoTrade storefront title prompt (`coin_msg_type == 3`, NOT `5`!).
                    self.chat.open_input_coin(3, boot.strdef.get_bytes(234), None);
                }
            }
            65_795 => _ = self.panels.toggle_panel_bit(PNL_HELP),
            65_796 => _ = self.panels.toggle_panel_bit(PNL_SYSTEM),
            65_799 | 5_742 => _ = self.panels.toggle_panel_bit(PNL_PARTY),
            65_787 => {
                let vis = !self
                    .bars
                    .widgets
                    .get_by_kind(65_788, RcControlKind::Panel)
                    .is_some_and(|n| n.visible);
                super::bars_affects::set_panel_visible(&mut self.bars.widgets, 65_788, vis);
            }
            73_729 => {
                self.chat.panel_notice = Some((b"Community".to_vec(), now_ms.wrapping_add(2_000)));
            }
            // 5. Skill belt page toggle (`65646`/`65647`) and PK toggle (`65785`/`65786`).
            65_646 | 65_647 => _ = self.bars.toggle_belt_page(),
            65_785 | 65_786 => self.toggle_pk_mode(),
            // 6. Inventory & Cargo pages (`67076..=67079`, `67332..=67334`, Sort Cargo `1838`, Quiz `897..=900`).
            67_076..=67_079 => self.select_inv_page_and_sync_tex((id - 67_076) as usize),
            67_332..=67_334 => self.select_cargo_page_and_sync_tex((id - 67_332) as usize),
            1_838 => self.pending_sort_cargo = true,
            897..=900 => {
                let _ = self.panels.answer_random_quiz(id - 897, &mut self.outbound_packets);
            }
            // 7. Gold / Cargo Gold buttons (`65563`, `65688`) and `InputCoin` OK/Cancel (`65886`, `65887`).
            65_563 => {
                let _ = self.chat.open_coin_from_button(
                    false,
                    is_dead,
                    vis_triple,
                    self.panels.trade.trade_money,
                    &boot.strdef,
                );
            }
            65_688 => {
                let _ = self.chat.open_coin_from_button(
                    true,
                    is_dead,
                    vis_triple,
                    self.panels.trade.trade_money,
                    &boot.strdef,
                );
            }
            65_886 => self.confirm_active_input_coin(now_ms),
            65_887 => self.chat.input_coin.visible = false,
            // 8. Trade / AutoTrade / Combine / Mission confirm (`617`, `667`, `668`, `65859`, `6434`, `81923`, `86019`).
            617 => {
                if let Err(idx) = self.panels.toggle_trade_lock(now_ms, &mut self.outbound_packets) {
                    let t = boot.strdef.get_bytes(idx);
                    if !t.is_empty() {
                        self.chat.panel_notice = Some((t.to_vec(), now_ms.wrapping_add(2_000)));
                    }
                }
            }
            667 => {
                if let Err(idx) = self.panels.start_autotrade(&mut self.outbound_packets) {
                    let t = boot.strdef.get_bytes(idx);
                    if !t.is_empty() {
                        self.chat.panel_notice = Some((t.to_vec(), now_ms.wrapping_add(2_000)));
                    }
                }
            }
            668 => self.panels.close_autotrade(&mut self.outbound_packets),
            65_859 | 6_434 | 81_923 | 86_019 => {
                let prompt = boot.strdef.get_bytes(319);
                self.chat.open_msgbox(
                    id as u32,
                    0,
                    if prompt.is_empty() {
                        b"Confirm combine?".as_slice()
                    } else {
                        prompt
                    },
                    None,
                );
            }
            // 9. System menu (`65880..=65883`).
            65_880 => {
                self.panels.visible_mask &= !PNL_SYSTEM;
                let mut pkt = encode_message_whisper(self.client_id, b"srv", b"", 0);
                pkt[0..2].copy_from_slice(&160_u16.to_le_bytes());
                self.outbound_packets.push(pkt.to_vec());
            }
            65_881 => {
                self.panels.visible_mask &= !PNL_SYSTEM;
                let mut pkt = [0_u8; 12];
                pkt[0..2].copy_from_slice(&12_u16.to_le_bytes());
                pkt[4..6].copy_from_slice(&0x0215_u16.to_le_bytes());
                pkt[6..8].copy_from_slice(&self.client_id.to_le_bytes());
                self.outbound_packets.push(pkt.to_vec());
            }
            65_882 => {
                self.panels.visible_mask &= !PNL_SYSTEM;
                if let Some(mut pkt) = eval_sys_quit(self.client_id, &mut self.start_quit_time, now_ms) {
                    pkt[0..2].copy_from_slice(&16_u16.to_le_bytes());
                    self.outbound_packets.push(pkt.to_vec());
                } else {
                    self.quit_requested = true;
                }
            }
            65_883 => self.panels.visible_mask &= !PNL_SYSTEM,
            // 10. Chat controls (`65686` Button sizeup, `65687` Button light, `90114`, `90129..=90136`, tabs).
            65_686 => self.cycle_chat_size(),
            65_687 => self.cycle_chat_backdrop(),
            90_114 => {
                // `TMFieldScene_Init.cpp:992`: chat channel dropdown panel is `90128` (`m_pChatListPanel`), NOT `90115`.
                let vis = !self
                    .bars
                    .widgets
                    .get_by_kind(90_128, RcControlKind::Panel)
                    .is_some_and(|n| n.visible);
                if vis {
                    self.chat.typing_active = true;
                }
                super::bars_affects::set_panel_visible(&mut self.bars.widgets, 90_128, vis);
            }
            90_129..=90_136 => {
                let label: &[u8] = match id as u32 {
                    B_CHAT_SELECT_NOMAL => b"Normal",
                    B_CHAT_SELECT_WHISPER => b"Whisper",
                    B_CHAT_SELECT_PARTY => b"Party",
                    B_CHAT_SELECT_GUILD => b"Guild",
                    B_CHAT_SELECT_GUILD2 => b"Alliance",
                    B_CHAT_SELECT_CITY => b"City",
                    B_CHAT_SELECT_KINGDOM => b"Kingdom",
                    B_CHAT_SELECT_SHOUT => b"Shout",
                    _ => b"",
                };
                self.chat.select_channel(id as u32, label, &boot.strdef);
                self.chat.typing_active = true;
                let _ = self.bars.widgets.set_text_bytes(90_114, label);
                super::bars_affects::set_panel_visible(&mut self.bars.widgets, 90_128, false);
            }
            65_677 => self.chat.active_tab = ChatTab::All,
            65_678 => self.chat.active_tab = ChatTab::Party,
            65_679 => self.chat.active_tab = ChatTab::Whisper,
            65_680 => self.chat.active_tab = ChatTab::Guild,
            131_074 => self.chat.active_tab = ChatTab::Kingdom,
            _ => return false,
        }
        self.sync_panel_widgets();
        let _ = self.bars.refresh_score(boot);
        true
    }

    /// Emits all visible HUD bars, affect icons, open panels, chat tabs/rows, and modal popups.
    pub fn emit_draw_primitives(&mut self, atlas: &UiTextureAtlas, vp_wh: [u32; 2], out: &mut Vec<UiDrawPrimitive>) {
        self.viewport_wh = vp_wh;
        self.bars.layout_for_viewport(vp_wh);
        let mut panel_prims = Vec::new();
        self.panels.sync_and_emit(&mut self.bars.widgets, &mut panel_prims);
        // `D6-13`: show/hide Bag 3/4 page tabs (`67078/67079`) and expiry text (`77834/77835`) when Bag 3/4 is active.
        let bag3 = self.bars.mob_state.mob.carry[60].index == 3467;
        let bag4 = self.bars.mob_state.mob.carry[61].index == 3467;
        for (cid, vis) in [(67_078, bag3), (67_079, bag4), (77_834, bag3), (77_835, bag4)] {
            if let Some(n) = self.bars.widgets.get_mut(cid) {
                n.visible = vis && self.panels.is_visible(PNL_INVEN);
            }
        }
        self.bars.emit_draw_primitives(atlas, vp_wh, out);
        out.extend(panel_prims);
        self.panels
            .emit_secondary_overlays(&self.party_member_info, vp_wh, self.chat.last_now_ms, out);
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
fn insert_printable_at(dst: &mut Vec<u8>, cursor: &mut usize, typed: &[u8], limit: usize) {
    let mut pos = (*cursor).min(dst.len());
    for &b in typed.iter().filter(|&&c| c >= 0x20) {
        if dst.len() < limit {
            dst.insert(pos, b);
            pos += 1;
        }
    }
    *cursor = pos;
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
