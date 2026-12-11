//! Multi-tab chat log (`ListBoxModel`), `CHAT_BACKDROP_COLORS` cycling, 4-slot flood guard,
//! 5-entry history/whisper rings, `/` slash & `@`/`--`/`=` channel command router, `InputCoin`
//! modal (`0..=i32::MAX`), `PlayerMenu` popup, and `MsgBox` reducer (**Wave 19 Part A**).

#![forbid(unsafe_code)]

use tmclient_common::types::{CurseRule, Item};
use tmclient_ui::cc_macro::{CHAT_BACKDROP_COLORS, VisualOptionsState};
use tmclient_ui::chat_router::{ChatInputContext, ChatOutcome, ChatRouterState};
pub use tmclient_ui::chat_slash::route_slash_command;
use tmclient_ui::input_coin::*;
use tmclient_ui::listbox_model::ListBoxModel;
use tmclient_ui::msgbox_dispatch::{MsgBoxContext, MsgBoxOutcome, SellItemSlot, dispatch_msgbox_event};
use tmclient_ui::player_menu::{PeerSnapshot, PlayerMenuContext, PlayerMenuOutcome, eval_player_menu};
use tmclient_ui::text_format::{copy_cstr, cstr_slice};
use tmclient_ui::wire_packets::{AutoTradePacketState, B_CHAT_SELECT_WHISPER, TradePacketState};

use crate::bootstrap::StrDefTable;
use crate::widgets::{ScreenRect, TextAlign, UiDrawPrimitive};

/// Logical chat filter tabs backed by independent bounded [`ListBoxModel`] ring buffers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(usize)]
#[rustfmt::skip]
pub enum ChatTab { #[default] All = 0, Party = 1, Guild = 2, Whisper = 3, Kingdom = 4 }

/// Player-context-menu whisper action (`644`) and extended `InputCoin` ground gold-drop constants.
pub const MENU_CODE_WHISPER: u32 = 644;
pub const COIN_MODE_GOLD_DROP: i32 = 13;
pub const OPCODE_DROP_GOLD_PARM: u16 = 0x0272;

/// Environment passed when submitting a chat/slash/channel input line.
pub struct ChatSubmitEnv<'a> {
    pub now_ms: u32,
    pub char_id: u16,
    pub mob_name: &'a [u8],
    pub nick_name: &'a [u8],
    pub party_count: i32,
    pub autotrade_visible: bool,
    pub guild_level: i16,
    pub curse_rules: &'a [CurseRule],
    pub strdef: &'a StrDefTable,
}

/// State of the numeric/text `InputCoin` modal (`0..=i32::MAX`).
#[derive(Clone, Debug, Default)]
pub struct InputCoinModal {
    pub visible: bool,
    pub coin_msg_type: i32,
    pub prompt_cp1252: Vec<u8>,
    pub edit_cp1252: Vec<u8>,
    pub split_ctx: Option<SplitItemContext>,
    pub last_autotrade_pos: i32,
}

/// State of the right-click `PlayerMenu` context popup (`party`/`trade`/`whisper`/`duel`/`guild`).
#[derive(Clone, Debug, Default)]
pub struct PlayerMenuPopup {
    pub visible: bool,
    pub anchor_xy: [f32; 2],
    pub peer: Option<PeerSnapshot>,
    pub peer_name: [u8; 16],
    pub guild_submenu: bool,
    pub duel_submenu: bool,
}

/// State of the modal confirmation `MsgBox` dialog (`OnMsgBoxEvent`).
#[derive(Clone, Debug, Default)]
pub struct MsgBoxModal {
    pub visible: bool,
    pub message_code: u32,
    pub arg: u32,
    pub prompt_cp1252: Vec<u8>,
    pub sell_item: Option<SellItemSlot>,
    pub old_attack_time: u32,
}

/// Unified multi-tab chat, command router, and modal popup controller.
#[derive(Clone, Debug, Default)]
pub struct FieldChatAndModals {
    pub tabs: [ListBoxModel; 5],
    pub active_tab: ChatTab,
    pub router: ChatRouterState,
    pub visual_opts: VisualOptionsState,
    pub backdrop_color_argb: u32,
    pub typing_active: bool,
    pub edit_line: Vec<u8>,
    pub edit_cursor: usize,
    pub chat_size_step: u8,
    pub last_now_ms: u32,
    pub last_local_bubble: Option<(Vec<u8>, u32)>,
    pub history_cursor: usize,
    pub whisper_cursor: usize,
    pub panel_notice: Option<(Vec<u8>, u32)>,
    pub input_coin: InputCoinModal,
    pub player_menu: PlayerMenuPopup,
    pub msgbox: MsgBoxModal,
}

/// Unified screen rectangles for the chat backdrop, fallback tab bar, and edit line so rendering,
/// tab clicks, and mouse blocking never disagree on `Y` offsets.
#[derive(Clone, Copy, Debug)]
pub struct ChatLayoutRects {
    pub base_y: f32,
    pub tabs_bar: Option<ScreenRect>,
    pub backdrop: ScreenRect,
    pub edit_bar: ScreenRect,
}

/// Computes the single authoritative chat layout rectangles for `vp_wh`, `loaded_rc_bin`, and `size_step` (`0..=2`).
#[must_use]
pub fn chat_layout_rects_sized(vp_wh: [u32; 2], loaded_rc_bin: bool, size_step: u8) -> ChatLayoutRects {
    let vh = vp_wh[1].max(300) as f32;
    let rh = (vh / 600.0).max(0.8);
    let backdrop_h = match size_step {
        1 => 198.0 * rh.min(1.5),
        2 => 282.0 * rh.min(1.5),
        _ => 118.0,
    };
    let edit_h = 22.0;
    let bottom_anchor = if loaded_rc_bin { 134.0 * rh } else { 90.0 };
    let edit_y = (vh - bottom_anchor + 20.0).clamp(60.0, vh - edit_h - 4.0);
    let base_y = (edit_y - backdrop_h - 2.0).max(24.0);
    ChatLayoutRects {
        base_y,
        tabs_bar: (!loaded_rc_bin).then(|| ScreenRect::new(10.0, base_y - 18.0, 310.0, 18.0)),
        backdrop: ScreenRect::new(10.0, base_y, 320.0, backdrop_h),
        edit_bar: ScreenRect::new(10.0, edit_y, 320.0, edit_h),
    }
}

/// Computes the single authoritative chat layout rectangles for `vp_wh` and `loaded_rc_bin`.
#[must_use]
pub fn chat_layout_rects(vp_wh: [u32; 2], loaded_rc_bin: bool) -> ChatLayoutRects {
    chat_layout_rects_sized(vp_wh, loaded_rc_bin, 0)
}

/// Computes the `(ok_rect, cancel_rect)` clickable button bounds inside the centered `MsgBox` / `InputCoin` modal.
#[must_use]
pub fn msgbox_button_rects(vp_wh: [u32; 2]) -> (ScreenRect, ScreenRect) {
    let cx = (vp_wh[0].max(320) as f32) * 0.5 - 120.0;
    let cy = (vp_wh[1].max(240) as f32) * 0.5 - 50.0;
    (
        ScreenRect::new(cx + 26.0, cy + 58.0, 84.0, 24.0),
        ScreenRect::new(cx + 130.0, cy + 58.0, 84.0, 24.0),
    )
}

/// Computes the `(ok_rect, cancel_rect)` clickable button bounds inside the centered `InputCoin` modal.
#[must_use]
pub fn input_coin_button_rects(vp_wh: [u32; 2]) -> (ScreenRect, ScreenRect) {
    let cx = (vp_wh[0].max(320) as f32) * 0.5 - 120.0;
    let cy = (vp_wh[1].max(240) as f32) * 0.5 - 50.0;
    (
        ScreenRect::new(cx + 26.0, cy + 66.0, 84.0, 24.0),
        ScreenRect::new(cx + 130.0, cy + 66.0, 84.0, 24.0),
    )
}

impl FieldChatAndModals {
    /// Creates a fresh 5-tab chat log (`All`, `Party`, `Guild`, `Whisper`, `Kingdom`) and closed modals.
    #[must_use]
    pub fn new() -> Self {
        let mut s = Self::default();
        (s.backdrop_color_argb, s.visual_opts.chat_backdrop_step) = (CHAT_BACKDROP_COLORS[0], 1);
        s.input_coin.last_autotrade_pos = -1;
        s
    }

    /// Cycles the chat backdrop tint through [`CHAT_BACKDROP_COLORS`] (`OnControl_ChatListLight`).
    pub fn cycle_backdrop_light(&mut self) -> u32 {
        self.backdrop_color_argb = self.visual_opts.cycle_chat_backdrop();
        self.backdrop_color_argb
    }

    /// Appends wrapped CP1252 text (`max_line_len = 46`) to `ChatTab::All` and `tab`,
    /// auto-scrolling to bottom when the reader was already pinned to the newest line (`D5-05`).
    pub fn append_chat(&mut self, tab: ChatTab, text: &[u8], color_argb: u32, now_ms: u32) {
        let mut push_tab = |slot: usize| {
            let lb = &mut self.tabs[slot];
            let vis = lb.visible_count.max(1);
            let old_max = (lb.items.len() as i32 - vis).max(0);
            let at_bottom = lb.start_item_index >= old_max;
            let _ = lb.add_wrapped_text(text, color_argb, 46, now_ms);
            if at_bottom {
                lb.start_item_index = (lb.items.len() as i32 - vis).max(0);
            }
        };
        push_tab(ChatTab::All as usize);
        if tab != ChatTab::All {
            push_tab(tab as usize);
        }
    }

    /// Scrolls the active chat tab by `delta_lines` (negative = older / scroll up, positive = newer / down).
    pub fn scroll_active_tab(&mut self, delta_lines: i32) {
        let lb = &mut self.tabs[self.active_tab as usize];
        let max_start = (lb.items.len() as i32 - lb.visible_count.max(1)).max(0);
        lb.start_item_index = (lb.start_item_index + delta_lines).clamp(0, max_start);
    }

    /// Handles left-click inside the chat log to extract `[PlayerName]` and open a whisper reply (`D5-05`).
    pub fn try_click_chat_row(&mut self, x: f32, y: f32, vp_wh: [u32; 2], loaded_rc_bin: bool) -> bool {
        let lay = chat_layout_rects_sized(vp_wh, loaded_rc_bin, self.chat_size_step);
        if !lay.backdrop.contains(x, y) {
            return false;
        }
        let row = ((y - (lay.base_y + 4.0)) / 14.0).floor() as i32;
        if row < 0 {
            return false;
        }
        let lb = &self.tabs[self.active_tab as usize];
        let idx = (lb.start_item_index.max(0) + row) as usize;
        let Some(item) = lb.items.get(idx) else {
            return false;
        };
        let bytes = item.text_bytes();
        if bytes.first() == Some(&b'[')
            && let Some(end) = bytes[1..].iter().position(|&b| b == b']')
        {
            let name = &bytes[1..1 + end];
            if !name.is_empty() && name.len() <= 16 && !name.contains(&b' ') {
                self.edit_line = [b"/".as_slice(), name, b" "].concat();
                self.edit_cursor = self.edit_line.len();
                self.typing_active = true;
                return true;
            }
        }
        false
    }

    /// Recalls an entry from the 5-slot sent-chat history ring into `edit_line`.
    #[rustfmt::skip]
    pub fn recall_chat_history(&mut self, older: bool) -> &[u8] {
        let step = if older { 1 } else { 4 };
        for _ in 0..5 {
            let e = cstr_slice(&self.router.last_chat_list[self.history_cursor % 5]);
            self.history_cursor = (self.history_cursor + step) % 5;
            if !e.is_empty() { self.edit_line = e.to_vec(); self.edit_cursor = self.edit_line.len(); break; }
        }
        &self.edit_line
    }

    /// Recalls the next target from the 5-slot whisper ring as `"/<Target> "` into `edit_line`.
    #[rustfmt::skip]
    pub fn recall_whisper_target(&mut self) -> &[u8] {
        for _ in 0..5 {
            let w = cstr_slice(&self.router.whisper_list[self.whisper_cursor % 5]);
            self.whisper_cursor = (self.whisper_cursor + 1) % 5;
            if !w.is_empty() { self.edit_line = [b"/".as_slice(), w, b" "].concat(); self.edit_cursor = self.edit_line.len(); break; }
        }
        &self.edit_line
    }

    /// Updates channel prefix (`B_CHAT_SELECT_NOMAL..=B_CHAT_SELECT_SHOUT`) and pre-fills `edit_line`.
    #[rustfmt::skip]
    pub fn select_channel(&mut self, control_id: u32, btn_label: &[u8], strdef: &StrDefTable) {
        self.router.select_channel(control_id, btn_label, strdef.get_bytes(389));
        self.edit_line = cstr_slice(&self.router.chat_type).to_vec();
        self.edit_cursor = self.edit_line.len();
    }

    /// Evaluates chat/slash/channel submission with 4-slot flood guard and queues outbound wire packets.
    #[rustfmt::skip]
    pub fn submit_chat(&mut self, raw: &[u8], env: &ChatSubmitEnv<'_>, out: &mut Vec<Vec<u8>>) -> ChatOutcome {
        let lead = cstr_slice(raw).first().copied().unwrap_or(0);
        let msg_fn = |idx: usize| -> &[u8] { env.strdef.get_bytes(idx) };
        let res = self.router.process_chat_input(raw, &mut self.visual_opts, &mk_chat_ctx(env, &msg_fn));
        push_arr_pkt(out, res.packet_140);
        push_arr_pkt(out, res.packet_160);
        if let Some((bub, dur)) = res.overhead_bubble {
            let txt = cstr_slice(&bub);
            if !txt.is_empty() {
                self.last_local_bubble = Some((txt.to_vec(), env.now_ms.wrapping_add(dur.max(4_000))));
            }
        }
        if let Some((line, col)) = res.wrapped_line { self.append_chat(lead_tab(lead), cstr_slice(&line), col, env.now_ms); }
        if let Some((sys, col)) = res.sys_line { self.append_chat(ChatTab::All, cstr_slice(&sys), col, env.now_ms); }
        if let Some((idx, dur)) = res.panel_notice_idx {
            let t = env.strdef.get_bytes(idx);
            self.panel_notice = Some(((if t.is_empty() { b"Notice".as_slice() } else { t }).to_vec(), env.now_ms.wrapping_add(dur)));
        }
        if res.clear_edit_chat { self.edit_line = cstr_slice(&self.router.chat_type).to_vec(); self.edit_cursor = self.edit_line.len(); }
        (self.typing_active, self.history_cursor) = (self.typing_active && !res.close_edit_panel && !res.clear_edit_chat, 0);
        res
    }

    /// Decodes inbound `0x0333` (`MSG_MessageChat`), `0x0334` (`MSG_MessageWhisper`), or `0x0101` (`MSG_MessagePanel`).
    pub fn on_inbound_chat_packet(&mut self, opcode: u16, pkt: &[u8], my_name: &[u8], now_ms: u32) -> bool {
        self.on_inbound_chat_packet_with_sender(opcode, pkt, my_name, None, now_ms)
    }

    /// Context-aware chat packet decoder prepending `[Sender]> ` on `0x0333` and pushing incoming
    /// whisper senders onto `router.whisper_list` for `Tab` reply.
    pub fn on_inbound_chat_packet_with_sender(
        &mut self,
        opcode: u16,
        pkt: &[u8],
        my_name: &[u8],
        sender_name: Option<&[u8]>,
        now_ms: u32,
    ) -> bool {
        if matches!(opcode, 0x0101 | 0x0333) && pkt.len() >= 140 {
            let txt = cstr_slice(&pkt[12..140]);
            if !txt.is_empty() {
                if opcode == 0x0101 {
                    self.panel_notice = Some((txt.to_vec(), now_ms.wrapping_add(4_000)));
                    self.append_chat(ChatTab::All, txt, 0xFFCC_AAFF, now_ms);
                } else {
                    let formatted = match sender_name.map(cstr_slice).filter(|s| !s.is_empty()) {
                        Some(sn) => [b"[".as_slice(), sn, b"]> ", txt].concat(),
                        None => txt.to_vec(),
                    };
                    self.append_chat(ChatTab::All, &formatted, 0xFFAA_FFAA, now_ms);
                }
            }
            return true;
        }
        if opcode != 0x0334 || pkt.len() < 158 {
            return false;
        }
        let sender_raw = cstr_slice(&pkt[12..28]);
        let body_raw = cstr_slice(&pkt[28..156]);
        let (tab, col, skip) = classify_whisper(body_raw, i16::from_le_bytes([pkt[156], pkt[157]]));
        if tab == ChatTab::Whisper && !sender_raw.is_empty() && sender_raw != cstr_slice(my_name) {
            self.router.push_whisper_history(sender_raw);
        }
        let (s, b) = (
            String::from_utf8_lossy(sender_raw),
            String::from_utf8_lossy(body_raw.get(skip..).unwrap_or(b"")),
        );
        let me = String::from_utf8_lossy(cstr_slice(my_name));
        let line = if tab == ChatTab::Whisper {
            format!("[{s}] : {me}> {b}")
        } else {
            format!("[{s}]> {b}")
        };
        self.append_chat(tab, line.as_bytes(), col, now_ms);
        true
    }

    /// Opens `InputCoin` via `B_MONEY` (`cargo` deposit / `trade` gold) or `B_CARGO_MONEY` (`cargo` withdraw).
    #[rustfmt::skip]
    pub fn open_coin_from_button(&mut self, cargo_btn: bool, dead: bool, vis: (bool, bool, bool), gold: i32, strdef: &StrDefTable) -> OpenCoinPrompt {
        let p = if cargo_btn { eval_cargo_money_button(dead, vis.2, vis.0) } else { eval_money_button(dead, vis.0, false, vis.1, gold) };
        if p.opened { self.open_input_coin(p.coin_msg_type, strdef.get_bytes(p.prompt_msg_idx), None); }
        p
    }

    /// Opens `InputCoin` directly for `mode` (`0..=12` or [`COIN_MODE_GOLD_DROP`]).
    #[rustfmt::skip]
    pub fn open_input_coin(&mut self, mode: i32, prompt: &[u8], split_ctx: Option<SplitItemContext>) {
        (self.input_coin.visible, self.input_coin.coin_msg_type, self.input_coin.split_ctx) = (true, mode, split_ctx);
        (self.input_coin.prompt_cp1252, self.input_coin.edit_cp1252) = (prompt.to_vec(), Vec::new());
    }

    /// Confirms `InputCoin` (`0..=i32::MAX` + `"all"` shortcut), emitting deposit/withdraw/trade/AutoTrade/split/drop packets.
    #[rustfmt::skip]
    #[allow(clippy::too_many_arguments)]
    pub fn confirm_input_coin(&mut self, my_id: u16, my_name: &[u8], coins: (i32, i32), cargo_it: Option<Item>, now_ms: u32, tr: &mut TradePacketState, at: &mut AutoTradePacketState, out: &mut Vec<Vec<u8>>) -> InputOkOutcome {
        let raw = self.input_coin.edit_cp1252.clone();
        if self.input_coin.coin_msg_type == COIN_MODE_GOLD_DROP {
            // `D6-10`: `TMSrv` rejects `0x0272` with `sour_type = 0` (gold drop is unsupported on 7662/W2PP).
            let _ = parse_drop_gold(&raw, coins.0);
            self.input_coin.visible = false;
            return mk_coin_outcome(true, Some((34, 1_500)));
        }
        let occ = core::array::from_fn(|i| at.items[i].index > 0);
        let peer_opt = self.player_menu.peer.map(|_| cstr_slice(&self.player_menu.peer_name));
        let res = eval_input_ok(&raw, tr, at, &mut self.router, &mk_input_ok_ctx(&self.input_coin, my_id, my_name, peer_opt, coins, occ, cargo_it, now_ms));
        if let Some(rep) = res.replace_edit_text { self.input_coin.edit_cp1252 = cstr_slice(&rep).to_vec(); }
        push_arr_pkt(out, res.packet_16); push_arr_pkt(out, res.packet_24); push_arr_pkt(out, res.packet_156); push_arr_pkt(out, res.packet_160);
        if res.clear_last_autotrade_pos { self.input_coin.last_autotrade_pos = -1; }
        self.input_coin.visible &= !res.close_dialog;
        res
    }

    /// Opens the `PlayerMenu` context popup anchored at `(x, y)` for `peer`.
    #[rustfmt::skip]
    pub fn open_player_menu(&mut self, peer: PeerSnapshot, name: &[u8], x: f32, y: f32) {
        (self.player_menu.visible, self.player_menu.anchor_xy, self.player_menu.peer, self.player_menu.peer_name) = (true, [x, y], Some(peer), [0; 16]);
        let _ = copy_cstr(&mut self.player_menu.peer_name, name);
        (self.player_menu.guild_submenu, self.player_menu.duel_submenu) = (false, false);
    }

    /// Dispatches a `PlayerMenu` action (`641` party, `643` trade, `644` whisper, `639`/`620` duel, `642`/`912`/`913` guild).
    #[rustfmt::skip]
    pub fn dispatch_player_menu(&mut self, (code, ctrl): (u32, u32), tr: &mut TradePacketState, ctx: &PlayerMenuContext<'_>, strdef: &StrDefTable, out: &mut Vec<Vec<u8>>) -> PlayerMenuOutcome {
        if code == MENU_CODE_WHISPER {
            let _ = copy_cstr(&mut self.router.whisper_name, &self.player_menu.peer_name);
            self.router.push_whisper_history(cstr_slice(&self.player_menu.peer_name));
            self.select_channel(B_CHAT_SELECT_WHISPER, b"Whisper", strdef);
            (self.typing_active, self.player_menu.visible) = (true, false);
            return mk_whisper_pm_outcome();
        }
        let res = eval_player_menu(code, ctrl, tr, ctx);
        push_arr_pkt(out, res.packet_20); push_arr_pkt(out, res.packet_44); push_arr_pkt(out, res.packet_156);
        if let Some(can) = res.show_guild_submenu_642 { self.player_menu.guild_submenu = can; }
        self.player_menu.duel_submenu |= res.show_duel_submenu_620;
        if res.open_subguild_input { self.open_input_coin(8, strdef.get_bytes(387), None); }
        if let Some((idx, mc, arg)) = res.open_modal { self.open_msgbox(mc, arg, strdef.get_bytes(idx), None); }
        self.player_menu.visible &= !res.hide_pgt_panel;
        res
    }

    /// Opens the modal confirmation `MsgBox` dialog.
    #[rustfmt::skip]
    pub fn open_msgbox(&mut self, code: u32, arg: u32, prompt: &[u8], sell_item: Option<SellItemSlot>) {
        (self.msgbox.visible, self.msgbox.message_code, self.msgbox.arg, self.msgbox.prompt_cp1252, self.msgbox.sell_item) = (true, code, arg, prompt.to_vec(), sell_item);
    }

    /// Confirms the active `MsgBox` via [`dispatch_msgbox_event`] and queues any emitted packets.
    #[rustfmt::skip]
    pub fn confirm_msgbox(&mut self, ctx: &MsgBoxContext<'_>, tr: &mut TradePacketState, out: &mut Vec<Vec<u8>>) -> MsgBoxOutcome {
        let mut old_atk = self.msgbox.old_attack_time;
        let res = dispatch_msgbox_event(tr, &mut old_atk, ctx);
        (self.msgbox.old_attack_time, self.msgbox.visible) = (old_atk, false);
        push_arr_pkt(out, res.packet_16); push_arr_pkt(out, res.packet_20); push_arr_pkt(out, res.packet_20_second);
        push_arr_pkt(out, res.packet_24); push_arr_pkt(out, res.packet_72); push_arr_pkt(out, res.packet_156);
        res
    }

    /// Emits chat backdrop, 5-tab header bar, visible chat rows, and active modal popups into `out`.
    #[rustfmt::skip]
    pub fn emit_draw_primitives(&self, vp_wh: [u32; 2], out: &mut Vec<UiDrawPrimitive>) {
        self.emit_draw_primitives_with_rc(vp_wh, false, out);
    }

    /// Emits chat rows/tabs, vertical scrollbar thumb, blinking edit caret, and active modals,
    /// integrating cleanly into `FieldScene2.bin` when `loaded_rc_bin` is active.
    #[rustfmt::skip]
    pub fn emit_draw_primitives_with_rc(&self, vp_wh: [u32; 2], loaded_rc_bin: bool, out: &mut Vec<UiDrawPrimitive>) {
        let lay = chat_layout_rects_sized(vp_wh, loaded_rc_bin, self.chat_size_step);
        let base_y = lay.base_y;
        let lb = &self.tabs[self.active_tab as usize];
        let max_fit = (((lay.backdrop.height - 8.0) / 14.0).floor() as usize).max(1);
        let vis_rows = (lb.visible_count.max(1) as usize).min(max_fit);
        if (self.backdrop_color_argb & 0xFF00_0000) != 0 {
            out.push(UiDrawPrimitive::SolidRect { dst_rect: lay.backdrop, color_argb: self.backdrop_color_argb });
        }
        if lay.tabs_bar.is_some() {
            for (idx, lbl) in [b"All".as_slice(), b"Party", b"Guild", b"Whisper", b"Kingdom"].into_iter().enumerate() {
                let col = if self.active_tab as usize == idx { 0xCC3A_6EA5 } else { 0x881A_1E24 };
                push_box_lbl(out, ScreenRect::new(10.0 + (idx as f32) * 62.0, base_y - 18.0, 60.0, 16.0), col, lbl.to_vec(), 0xFFFF_FFFF, TextAlign::Center);
            }
        }
        for (row, it) in lb.items.iter().skip(lb.start_item_index.max(0) as usize).take(vis_rows).enumerate() {
            push_lbl(out, ScreenRect::new(14.0, base_y + 4.0 + (row as f32) * 14.0, lay.backdrop.width - 18.0, 14.0), it.text_bytes().to_vec(), it.color, TextAlign::Left);
        }
        // Vertical scrollbar track + thumb when history exceeds visible rows (`D5-05`).
        if lb.items.len() > vis_rows {
            let track = ScreenRect::new(lay.backdrop.x + lay.backdrop.width - 7.0, lay.backdrop.y + 3.0, 5.0, (lay.backdrop.height - 6.0).max(8.0));
            out.push(UiDrawPrimitive::SolidRect { dst_rect: track, color_argb: 0x6610_141C });
            let max_start = (lb.items.len() - vis_rows).max(1) as f32;
            let frac = (lb.start_item_index.max(0) as f32 / max_start).clamp(0.0, 1.0);
            let thumb_h = ((vis_rows as f32 / lb.items.len() as f32) * track.height).clamp(12.0, track.height);
            let thumb_y = track.y + frac * (track.height - thumb_h);
            out.push(UiDrawPrimitive::SolidRect { dst_rect: ScreenRect::new(track.x, thumb_y, track.width, thumb_h), color_argb: 0xCCAA_C4E8 });
        }
        if self.typing_active {
            push_box_lbl(out, lay.edit_bar, 0xCC10_141C, self.edit_line.clone(), 0xFFFF_EEAA, TextAlign::Left);
            if (self.last_now_ms / 500).is_multiple_of(2) {
                let cpos = self.edit_cursor.min(self.edit_line.len());
                let cx = (lay.edit_bar.x + 3.0 + (cpos as f32) * 6.5).min(lay.edit_bar.x + lay.edit_bar.width - 4.0);
                out.push(UiDrawPrimitive::SolidRect { dst_rect: ScreenRect::new(cx, lay.edit_bar.y + 4.0, 1.5, 14.0), color_argb: 0xFFFF_EEAA });
            }
        }
        let [cx, cy] = [(vp_wh[0].max(320) as f32) * 0.5 - 120.0, (vp_wh[1].max(240) as f32) * 0.5 - 50.0];
        if self.input_coin.visible {
            push_box_lbl(out, ScreenRect::new(cx, cy, 240.0, 96.0), 0xEE18_1C28, self.input_coin.prompt_cp1252.clone(), 0xFFFF_FFFF, TextAlign::Center);
            push_lbl(out, ScreenRect::new(cx + 16.0, cy + 36.0, 208.0, 20.0), self.input_coin.edit_cp1252.clone(), 0xFFFF_DD66, TextAlign::Right);
            let (ok_r, cancel_r) = input_coin_button_rects(vp_wh);
            push_box_lbl(out, ok_r, 0xEE2B_5A8E, b"OK".to_vec(), 0xFFFF_FFFF, TextAlign::Center);
            push_box_lbl(out, cancel_r, 0xEE5A_2B2B, b"Cancel".to_vec(), 0xFFFF_FFFF, TextAlign::Center);
        }
        if self.player_menu.visible {
            let [px, py] = self.player_menu.anchor_xy;
            push_box_lbl(out, ScreenRect::new(px, py, 112.0, 20.0), 0xEE14_1A24, cstr_slice(&self.player_menu.peer_name).to_vec(), 0xFF88_DDFF, TextAlign::Center);
            for (idx, lbl) in [b"Party".as_slice(), b"Trade", b"Whisper", b"Duel", b"Guild"].into_iter().enumerate() {
                push_box_lbl(out, ScreenRect::new(px, py + 20.0 + (idx as f32) * 20.0, 112.0, 19.0), 0xEE1E_2634, lbl.to_vec(), 0xFFFF_FFFF, TextAlign::Center);
            }
            if self.player_menu.duel_submenu {
                let sx = px + 114.0;
                for (idx, lbl) in [b"1 : 1".as_slice(), b"5 : 5", b"10 : 10", b"All : All"].into_iter().enumerate() {
                    push_box_lbl(out, ScreenRect::new(sx, py + 80.0 + (idx as f32) * 20.0, 92.0, 19.0), 0xEE26_2036, lbl.to_vec(), 0xFFFF_DD88, TextAlign::Center);
                }
            }
            if self.player_menu.guild_submenu {
                let sx = px + 114.0;
                for (idx, lbl) in [b"Recruit".as_slice(), b"Sub-Leader", b"War", b"Ally", b"Kick"].into_iter().enumerate() {
                    push_box_lbl(out, ScreenRect::new(sx, py + 100.0 + (idx as f32) * 20.0, 96.0, 19.0), 0xEE1D_2B2A, lbl.to_vec(), 0xFFAA_FFCC, TextAlign::Center);
                }
            }
        }
        if self.msgbox.visible {
            push_box_lbl(out, ScreenRect::new(cx, cy, 240.0, 92.0), 0xEE20_1824, self.msgbox.prompt_cp1252.clone(), 0xFFFF_FFFF, TextAlign::Center);
            let (ok_r, cancel_r) = msgbox_button_rects(vp_wh);
            push_box_lbl(out, ok_r, 0xEE2B_5A8E, b"OK".to_vec(), 0xFFFF_FFFF, TextAlign::Center);
            push_box_lbl(out, cancel_r, 0xEE5A_2B2B, b"Cancel".to_vec(), 0xFFFF_FFFF, TextAlign::Center);
        }
    }
}

#[rustfmt::skip]
pub(crate) fn push_arr_pkt<const N: usize>(out: &mut Vec<Vec<u8>>, opt: Option<[u8; N]>) {
    if let Some(mut arr) = opt {
        if N >= 12 { arr[0..2].copy_from_slice(&(N as u16).to_le_bytes()); }
        out.push(arr.to_vec());
    }
}
#[rustfmt::skip]
fn lead_tab(lead: u8) -> ChatTab {
    match lead { b'-' => ChatTab::Guild, b'=' => ChatTab::Party, b'@' => ChatTab::Kingdom, b'/' => ChatTab::Whisper, _ => ChatTab::All }
}
#[rustfmt::skip]
fn classify_whisper(raw: &[u8], cc: i16) -> (ChatTab, u32, usize) {
    match (raw.first().copied().unwrap_or(0), cc) {
        (b'-', 3) if raw.get(1) == Some(&b'-') => (ChatTab::Guild, 0xFF00_FFFF, 2), (b'-', 3) => (ChatTab::Guild, 0xFFAA_FFFF, 1),
        (b'=', _) => (ChatTab::Party, 0xFFFF_99FF, 1), (b'@', _) if raw.get(1) == Some(&b'@') => (ChatTab::Kingdom, 0xF0F6_0AFF, 2),
        (b'@', _) => (ChatTab::Kingdom, 0xFF00_AAFF, 1), (_, 7) => (ChatTab::All, 0xFFBB_BBBB, 0), _ => (ChatTab::Whisper, 0xFFFF_FF00, 0),
    }
}
#[rustfmt::skip]
fn parse_drop_gold(raw: &[u8], inv_coin: i32) -> Option<i32> {
    if raw == b"all" { return (inv_coin > 0).then_some(inv_coin); }
    let v = core::str::from_utf8(raw).ok()?.parse::<i64>().ok()?;
    (1..=i64::from(inv_coin.clamp(0, i32::MAX))).contains(&v).then_some(v as i32)
}
#[rustfmt::skip]
fn mk_coin_outcome(close_dialog: bool, panel_notice_idx: Option<(usize, u32)>) -> InputOkOutcome {
    InputOkOutcome { return_code: 1, close_dialog, panel_notice_idx, ..InputOkOutcome::default() }
}
#[rustfmt::skip]
fn mk_whisper_pm_outcome() -> PlayerMenuOutcome { PlayerMenuOutcome { hide_pgt_panel: true, ..PlayerMenuOutcome::default() } }
#[rustfmt::skip]
fn mk_chat_ctx<'a>(e: &'a ChatSubmitEnv<'a>, msg_table: &'a dyn Fn(usize) -> &'a [u8]) -> ChatInputContext<'a> {
    ChatInputContext { server_time: e.now_ms, char_id: e.char_id, mob_name: e.mob_name, nick_name: e.nick_name, key_type: 0, party_count: e.party_count, autotrade_visible: e.autotrade_visible, guild_level: e.guild_level, progress_rate: 0.0, curse_rules: e.curse_rules, msg_table, legacy_compat: false }
}
#[rustfmt::skip]
#[allow(clippy::too_many_arguments)]
fn mk_input_ok_ctx<'a>(ic: &InputCoinModal, my_id: u16, my_name: &'a [u8], peer_name: Option<&'a [u8]>, coins: (i32, i32), occ: [bool; 10], cargo_item: Option<Item>, now_ms: u32) -> InputOkContext<'a> {
    InputOkContext { coin_msg_type: ic.coin_msg_type, my_id, char_id: my_id, my_name, peer_name, server_time: now_ms, inv_coin: coins.0, cargo_coin: coins.1, last_autotrade_pos: ic.last_autotrade_pos, autotrade_slot_occupied: occ, cargo_item_at_pos: cargo_item, split_ctx: ic.split_ctx, curse_rules: &[], legacy_compat: false }
}
#[rustfmt::skip]
fn push_box_lbl(out: &mut Vec<UiDrawPrimitive>, dst_rect: ScreenRect, bg: u32, txt: Vec<u8>, col: u32, align: TextAlign) {
    out.push(UiDrawPrimitive::SolidRect { dst_rect, color_argb: bg });
    out.push(UiDrawPrimitive::TextLabel { dst_rect, text_cp1252: txt, color_argb: col, shadow: true, align, check_zero: false });
}
#[rustfmt::skip]
fn push_lbl(out: &mut Vec<UiDrawPrimitive>, dst_rect: ScreenRect, text_cp1252: Vec<u8>, color_argb: u32, align: TextAlign) {
    out.push(UiDrawPrimitive::TextLabel { dst_rect, text_cp1252, color_argb, shadow: true, align, check_zero: false });
}
