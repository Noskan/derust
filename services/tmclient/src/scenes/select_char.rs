//! Interactive 4-Slot Character-Selection, Virtual Numeric Keypad (`keypass`), Creation,
//! Deletion, and World-Entry 2D scene (`TMSelectCharScene`).

#![forbid(unsafe_code)]

use tmclient_assets::rc_bin_parser::RcControlRecord;
use tmclient_assets::tex_set_atlas::UiTextureAtlas;
use tmclient_net::header::{HEADER_SIZE, PacketHeader};
use tmclient_scene::select_char_fsm::{
    CHAR_CREATE_REENABLE_MS, CHAR_LOGIN_REENABLE_MS, CREATE_CLASS_STATS, KeypadSubmitOutcome, MAX_CHAR_SLOTS,
    VIRTUAL_KEY_COUNT, VirtualKeypadState, resolve_char_creation_slot, resolve_kingdom_flag_texture,
    validate_char_login, validate_char_slot_index, validate_character_name,
};

use super::{
    AccountLoginPayload, CNF_SELCHAR_UPDATE_WIRE_BYTES, MSG_CHAR_LOGIN_FAIL_OPCODE, MSG_CNF_DELETE_CHARACTER_OPCODE,
    MSG_CNF_NEW_CHARACTER_OPCODE, MSG_DEL_CHAR_FAIL_OPCODE, MSG_MESSAGE_PANEL_OPCODE, ScenePhase, StrDefTable,
    apply_numeric_token_reply, decode_cnf_character_login, decode_sel_char_840, encode_char_login_pkt,
    encode_create_char_pkt, encode_delete_char_pkt, encode_numeric_token_pkt,
};
use crate::widgets::{UiDrawPrimitive, WidgetArena, WidgetEvent, make_edit_record, make_rc_record, trim_nul_bytes};

/// Control IDs for `SelCharScene2.bin` (`ResourceControl.h` & `TMSelectCharScene.cpp`).
pub const PANEL_CHAR_INFO: i32 = 1282;
pub const TEXT_CHAR_NAME: i32 = 1286;
pub const TEXT_CHAR_CLASS: i32 = 1288;
pub const TEXT_CHAR_LEVEL: i32 = 1289;
pub const TEXT_CHAR_COIN: i32 = 1313;
pub const PANEL_KINGDOM_FLAG: i32 = 1377;
pub const BTN_ENTER_WORLD: i32 = 4612;
pub const BTN_OPEN_CREATE: i32 = 4613;
pub const BTN_OPEN_DELETE: i32 = 4615;
pub const PANEL_CREATE_CHAR: i32 = 1542;
pub const EDIT_CREATE_NAME: i32 = 4626;
pub const BTN_CONFIRM_CREATE: i32 = 1545;
pub const PANEL_DELETE_PW: i32 = 65885;
pub const BTN_CONFIRM_DELETE: i32 = 65886;
pub const EDIT_DELETE_PW: i32 = 65889;
pub const PANEL_NUMERIC_KEYPAD: i32 = 66432;
pub const BTN_KEYPAD_CONFIRM: i32 = 66433;
pub const BTN_KEYPAD_CHANGE: i32 = 66435;
pub const BTN_KEYPAD_DIGIT_BASE: i32 = 66437;
pub const TEXT_KEYPAD_MASK: i32 = 66447;
pub const BTN_CREATE_CLASS_BASE: i32 = 67000;
pub const BTN_CHAR_SLOT_BASE: i32 = 67010;

/// Builds a canonical `SelCharScene2.bin`-compatible control layout for [`SelectCharScene`].
#[must_use]
pub fn default_select_char_rc_records() -> Vec<RcControlRecord> {
    let ci = PANEL_CHAR_INFO;
    let (cc, dp, kp) = (PANEL_CREATE_CHAR, PANEL_DELETE_PW, PANEL_NUMERIC_KEYPAD);
    let rec = |ct, id, p, t, x, y, w, h| make_rc_record([ct, id, p, t], [x, y, w, h]);
    let mut recs = vec![
        rec(2, BTN_OPEN_CREATE, 0, 37, 24, 520, 88, 26),
        rec(2, BTN_OPEN_DELETE, 0, 37, 124, 520, 88, 26),
        rec(1, ci, 0, -2, 540, 300, 236, 250),
        rec(1, PANEL_KINGDOM_FLAG, ci, 65, 180, 16, 40, 64),
        rec(2, BTN_ENTER_WORLD, ci, 37, 20, 206, 88, 26),
        rec(2, 4616, ci, 37, 128, 206, 88, 26),
        rec(1, cc, 0, -2, 220, 140, 360, 260),
        rec(12, 5666, cc, -1, 20, 16, 200, 18),
        make_edit_record([EDIT_CREATE_NAME, cc, 12, 0], [80, 140, 200, 20]),
        rec(2, BTN_CONFIRM_CREATE, cc, 37, 70, 200, 96, 26),
        rec(2, 1552, cc, 37, 194, 200, 96, 26),
        rec(1, dp, 0, -2, 280, 210, 240, 140),
        make_edit_record([EDIT_DELETE_PW, dp, 15, 1], [40, 52, 160, 20]),
        rec(2, BTN_CONFIRM_DELETE, dp, 37, 30, 96, 80, 24),
        rec(2, 65887, dp, 37, 130, 96, 80, 24),
        rec(1, kp, 0, -2, 260, 160, 280, 240),
        rec(12, TEXT_KEYPAD_MASK, kp, -1, 40, 18, 200, 20),
        rec(12, 5638, 0, -2, 160, 80, 480, 24),
    ];
    for (i, id) in [1286, 1288, 1289, 1313, 1314, 1312].into_iter().enumerate() {
        recs.push(rec(12, id, ci, -1, 12, 16 + (i as i32) * 24, 200, 18));
    }
    for (i, id) in [66433, 66435, 66434].into_iter().enumerate() {
        recs.push(rec(2, id, kp, 37, 20 + (i as i32) * 82, 196, 76, 26));
    }
    for c in 0..4_i32 {
        recs.push(rec(2, BTN_CREATE_CLASS_BASE + c, cc, 37, 20 + c * 82, 48, 76, 24));
        recs.push(rec(2, BTN_CHAR_SLOT_BASE + c, 0, 37, 40 + c * 120, 420, 108, 40));
    }
    for d in 0..10_i32 {
        let (x, y) = (20 + (d % 5) * 48, 60 + (d / 5) * 48);
        recs.push(rec(2, BTN_KEYPAD_DIGIT_BASE + d, kp, 37, x, y, 42, 36));
    }
    recs
}

/// Interactive state machine for 4-slot character management, numeric token keypad, and world entry.
#[derive(Debug, Clone, Default)]
pub struct SelectCharScene {
    pub widgets: WidgetArena,
    pub account: AccountLoginPayload,
    pub keypad: VirtualKeypadState,
    pub selected_slot: Option<usize>,
    pub creation_class: Option<usize>,
    pub last_login_click_ms: u32,
    pub last_create_click_ms: u32,
    pub status_message_cp1252: Vec<u8>,
    out_pkts: Vec<Vec<u8>>,
}

impl SelectCharScene {
    /// Initializes [`SelectCharScene`] from a confirmed [`AccountLoginPayload`], presenting the numeric keypad.
    #[must_use]
    pub fn new(mut widgets: WidgetArena, account: AccountLoginPayload) -> Self {
        for m in [PANEL_NUMERIC_KEYPAD, PANEL_DELETE_PW] {
            if let Some(n) = widgets.get_mut(m) {
                n.always_on_top = true;
            }
        }
        for id in [PANEL_CHAR_INFO, PANEL_CREATE_CHAR, PANEL_DELETE_PW, BTN_OPEN_DELETE] {
            let _ = widgets.set_visible(id, false);
        }
        let _ = widgets.set_visible(PANEL_NUMERIC_KEYPAD, true);
        let mut s = Self::default();
        (s.widgets, s.account) = (widgets, account);
        s.sync_ui();
        s
    }

    /// Returns `true` once the secondary numeric token has been verified (`account_lock == 1`).
    #[must_use]
    pub const fn is_unlocked(&self) -> bool {
        self.keypad.account_lock == 1
    }

    fn sync_ui(&mut self) {
        for (i, &d) in self.keypad.keybuf.iter().enumerate() {
            let id = BTN_KEYPAD_DIGIT_BASE + (i as i32);
            let _ = self.widgets.set_text_bytes(id, &[b'0' + (d % 10)]);
        }
        let m = vec![b'*'; self.keypad.keypass_len];
        let _ = self.widgets.set_text_bytes(TEXT_KEYPAD_MASK, &m);
        for (i, s) in self.account.slots.iter().enumerate() {
            let lbl = if s.occupied { s.name_bytes() } else { b"EMPTY" };
            let _ = self.widgets.set_text_bytes(BTN_CHAR_SLOT_BASE + (i as i32), lbl);
        }
    }

    fn set_status(&mut self, msg: &[u8]) {
        self.status_message_cp1252 = trim_nul_bytes(msg).to_vec();
        let _ = self.widgets.set_text_bytes(5638, trim_nul_bytes(msg));
    }

    fn show_modal(&mut self, panel: i32, visible: bool, focus: Option<i32>) {
        let _ = self.widgets.set_visible(panel, visible);
        let _ = self.widgets.set_focused_id(focus);
    }

    fn clear_selection(&mut self) {
        self.selected_slot = None;
        let _ = self.widgets.set_visible(PANEL_CHAR_INFO, false);
        let _ = self.widgets.set_visible(BTN_OPEN_DELETE, false);
    }

    /// Re-enables character login and creation buttons after their respective watchdog intervals.
    pub fn tick(&mut self, now_ms: u32) {
        if self.last_login_click_ms != 0 && now_ms.wrapping_sub(self.last_login_click_ms) > CHAR_LOGIN_REENABLE_MS {
            let _ = self.widgets.set_enabled(BTN_ENTER_WORLD, true);
        }
        if self.last_create_click_ms != 0 && now_ms.wrapping_sub(self.last_create_click_ms) > CHAR_CREATE_REENABLE_MS {
            let _ = self.widgets.set_enabled(BTN_CONFIRM_CREATE, true);
        }
    }

    /// Selects character slot `slot` (`0..4`) and populates its preview metadata panel.
    pub fn select_slot(&mut self, slot: usize, strdef: &StrDefTable) -> bool {
        let unlocked = self.is_unlocked();
        let Some(info) = self.account.slots.get(slot).copied().filter(|s| unlocked && s.occupied) else {
            return false;
        };
        self.selected_slot = Some(slot);
        let cls = 121 + (info.class_index as u16);
        let cls_msg = if info.is_celestial_or_above { 294 } else { cls };
        let _ = self.widgets.set_text_bytes(TEXT_CHAR_NAME, info.name_bytes());
        let _ = self.widgets.set_text_bytes(TEXT_CHAR_CLASS, strdef.get_bytes(cls_msg));
        let lvl = i64::from(info.display_level());
        let (coin, g) = (i64::from(info.coin), i64::from(info.guild));
        for (id, v) in [(1289, lvl), (1313, coin), (1314, info.exp), (1312, g)] {
            let _ = self.widgets.set_text_bytes(id, v.to_string().as_bytes());
        }
        let m = info.equip[15].index;
        let flag = resolve_kingdom_flag_texture(m > 0, m.max(0) as u16, info.equip[1].index).is_some();
        let _ = self.widgets.set_visible(PANEL_KINGDOM_FLAG, flag);
        let _ = self.widgets.set_visible(PANEL_CHAR_INFO, true);
        let _ = self.widgets.set_visible(BTN_OPEN_DELETE, true);
        true
    }

    /// Selects character class `class_idx` (`0 = TK`, `1 = FM`, `2 = BM`, `3 = HT`) in the creation modal.
    pub fn select_creation_class(&mut self, class_idx: usize, strdef: &StrDefTable) -> bool {
        if class_idx >= MAX_CHAR_SLOTS {
            return false;
        }
        self.creation_class = Some(class_idx);
        let ([s, i, d, c], _) = CREATE_CLASS_STATS[class_idx];
        let lbl = strdef.get_bytes(121 + (class_idx as u16));
        let fb = format!("CLASS-{class_idx} {s}/{i}/{d}/{c}");
        let _ = self
            .widgets
            .set_text_bytes(5666, if lbl.is_empty() { fb.as_bytes() } else { lbl });
        true
    }

    /// Performs a left-button press and release at `(x, y)`, dispatching any resulting widget events.
    pub fn on_mouse_click(&mut self, x: f32, y: f32, now_ms: u32, strdef: &StrDefTable) {
        let down = self.widgets.on_mouse_down(x, y);
        let up = self.widgets.on_mouse_up(x, y);
        for ev in down.into_iter().chain(up) {
            self.handle_widget_event(ev, now_ms, strdef);
        }
    }

    /// Routes a CP1252 character / Tab / Backspace / Enter press into the widget arena.
    pub fn on_char_cp1252(&mut self, byte: u8, now_ms: u32, strdef: &StrDefTable) {
        if let Some(ev) = self.widgets.on_char_cp1252(byte) {
            self.handle_widget_event(ev, now_ms, strdef);
        }
    }

    /// Dispatches a semantic [`WidgetEvent`] across the keypad, creation, deletion, and login FSMs.
    pub fn handle_widget_event(&mut self, ev: WidgetEvent, now_ms: u32, strdef: &StrDefTable) {
        use KeypadSubmitOutcome as Out;
        use WidgetEvent::{ButtonClicked as Btn, TextSubmitted as Sub};
        match ev {
            Btn(id) if (BTN_KEYPAD_DIGIT_BASE..BTN_KEYPAD_DIGIT_BASE + 10).contains(&id) => {
                let mut mask = [0_u8; VIRTUAL_KEY_COUNT];
                if let Some(n) = self.keypad.push_button(id - BTN_KEYPAD_DIGIT_BASE, &mut mask) {
                    let _ = self.widgets.set_text_bytes(TEXT_KEYPAD_MASK, &mask[..n]);
                }
            }
            Btn(id @ (BTN_KEYPAD_CONFIRM | BTN_KEYPAD_CHANGE)) => match self.keypad.submit(id == BTN_KEYPAD_CHANGE) {
                Out::SendPasswordPacket { password, state } => {
                    let _ = self.widgets.set_visible(PANEL_NUMERIC_KEYPAD, false);
                    self.out_pkts.push(encode_numeric_token_pkt(&password, state, now_ms));
                }
                Out::PromptConfirmNewPin | Out::ConfirmMismatchCleared => self.sync_ui(),
                Out::Ignored => {}
            },
            Btn(66434) => _ = self.widgets.set_visible(PANEL_NUMERIC_KEYPAD, false),
            _ if !self.is_unlocked() => _ = self.widgets.set_visible(PANEL_NUMERIC_KEYPAD, true),
            Btn(id) if (67010..67014).contains(&id) => _ = self.select_slot((id - 67010) as usize, strdef),
            Btn(4616) => self.clear_selection(),
            Btn(BTN_OPEN_CREATE) => {
                let _ = self.widgets.set_visible(PANEL_CHAR_INFO, false);
                self.show_modal(PANEL_CREATE_CHAR, true, Some(EDIT_CREATE_NAME));
            }
            Btn(1552) => self.show_modal(PANEL_CREATE_CHAR, false, None),
            Btn(id) if (67000..67004).contains(&id) => _ = self.select_creation_class((id - 67000) as usize, strdef),
            Btn(BTN_CONFIRM_CREATE) | Sub(EDIT_CREATE_NAME) => {
                let name = self.widgets.text_bytes(EDIT_CREATE_NAME).unwrap_or(b"").to_vec();
                let (occ, cls_i) = (
                    self.account.slots.map(|s| s.occupied),
                    self.creation_class.map_or(-1, |c| c as i32),
                );
                let check = validate_character_name(&name, &name).map_err(Some);
                match check.and_then(|()| resolve_char_creation_slot(&occ, cls_i)) {
                    Ok((slot, cls)) => {
                        self.last_create_click_ms = now_ms;
                        let _ = self.widgets.set_enabled(BTN_CONFIRM_CREATE, false);
                        self.out_pkts.push(encode_create_char_pkt(slot, &name, cls, now_ms));
                    }
                    Err(Some(idx)) => self.set_status(strdef.get_bytes(idx)),
                    Err(None) => {}
                }
            }
            Btn(BTN_OPEN_DELETE) if self.selected_slot.is_some() => self.show_modal(65885, true, Some(EDIT_DELETE_PW)),
            Btn(65887) => self.show_modal(PANEL_DELETE_PW, false, None),
            Btn(BTN_CONFIRM_DELETE) | Sub(EDIT_DELETE_PW) => {
                let raw_slot = self.selected_slot.map_or(-1, |s| s as i32);
                if let Some(slot) = validate_char_slot_index(raw_slot).filter(|&s| self.account.slots[s].occupied) {
                    let pw = self.widgets.text_bytes(EDIT_DELETE_PW).unwrap_or(b"").to_vec();
                    let pkt = encode_delete_char_pkt(slot, &self.account.slots[slot].name, &pw, now_ms);
                    let _ = self.widgets.set_text_bytes(EDIT_DELETE_PW, b"");
                    self.show_modal(PANEL_DELETE_PW, false, None);
                    self.out_pkts.push(pkt);
                }
            }
            Btn(BTN_ENTER_WORLD) => {
                let occ = self.account.slots.map(|s| s.occupied);
                let raw = self.selected_slot.map_or(-1, |s| s as i32);
                match validate_char_login(raw, now_ms, self.last_login_click_ms, &occ) {
                    Ok(slot) => {
                        self.last_login_click_ms = now_ms;
                        let _ = self.widgets.set_enabled(BTN_ENTER_WORLD, false);
                        self.out_pkts
                            .push(encode_char_login_pkt(slot, &self.account.secret_code, now_ms));
                    }
                    Err(Some(idx)) => self.set_status(strdef.get_bytes(idx)),
                    Err(None) => {}
                }
            }
            _ => {}
        }
    }

    /// Drains all outbound packets (`MSG_NumericToken`, `MSG_CreateCharacter`, `MSG_DeleteCharacter`, `MSG_CharacterLogin`).
    pub fn take_outbound_packets(&mut self) -> Vec<Vec<u8>> {
        core::mem::take(&mut self.out_pkts)
    }

    /// Processes an inbound server packet, transitioning to `ScenePhase::EnterField` upon `MSG_CNFCharacterLogin`.
    pub fn on_packet(&mut self, pkt: &[u8], strdef: &StrDefTable) -> ScenePhase {
        let Ok(hdr) = PacketHeader::decode(pkt) else {
            return ScenePhase::SelectChar;
        };
        if let Some(entered) = decode_cnf_character_login(pkt, &self.account) {
            return ScenePhase::EnterField(Box::new(entered));
        }
        if let Some(keep_open) = apply_numeric_token_reply(&mut self.keypad, hdr.msg_type) {
            self.sync_ui();
            let _ = self.widgets.set_visible(PANEL_NUMERIC_KEYPAD, keep_open);
            return ScenePhase::SelectChar;
        }
        match hdr.msg_type {
            MSG_CNF_NEW_CHARACTER_OPCODE | MSG_CNF_DELETE_CHARACTER_OPCODE
                if pkt.len() >= CNF_SELCHAR_UPDATE_WIRE_BYTES =>
            {
                if let Some(slots) = decode_sel_char_840(&pkt[16..856]) {
                    self.account.slots = slots;
                    self.sync_ui();
                    self.set_status(b"");
                    self.show_modal(PANEL_CREATE_CHAR, false, None);
                    let _ = self.widgets.set_enabled(BTN_CONFIRM_CREATE, true);
                    if hdr.msg_type == MSG_CNF_DELETE_CHARACTER_OPCODE {
                        self.clear_selection();
                    }
                }
            }
            MSG_CHAR_LOGIN_FAIL_OPCODE..=MSG_DEL_CHAR_FAIL_OPCODE => {
                let idx = [21, 19, 20][usize::from(hdr.msg_type - MSG_CHAR_LOGIN_FAIL_OPCODE)];
                self.set_status(strdef.get_bytes(idx));
                let _ = self.widgets.set_enabled(BTN_CONFIRM_CREATE, true);
                let _ = self.widgets.set_enabled(BTN_ENTER_WORLD, true);
            }
            MSG_MESSAGE_PANEL_OPCODE if pkt.len() >= HEADER_SIZE + 128 => {
                self.set_status(&pkt[HEADER_SIZE..HEADER_SIZE + 128])
            }
            _ => {}
        }
        ScenePhase::SelectChar
    }

    /// Emits renderer-agnostic 2D draw primitives for the current scene state.
    pub fn emit_draw_primitives(&self, atlas: &UiTextureAtlas, out: &mut Vec<UiDrawPrimitive>) {
        self.widgets.emit_draw_primitives(atlas, out);
    }
}
