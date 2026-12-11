//! Interactive 4-Slot Character-Selection, Virtual Numeric Keypad (`keypass`), Creation,
//! Deletion, and World-Entry 2D scene (`TMSelectCharScene`).

#![forbid(unsafe_code)]

use tmclient_assets::tex_set_atlas::UiTextureAtlas;
use tmclient_net::header::PacketHeader;
use tmclient_scene::select_char_fsm::{
    CHAR_CREATE_REENABLE_MS, CHAR_LOGIN_REENABLE_MS, KeypadSubmitOutcome, MAX_CHAR_SLOTS, VIRTUAL_KEY_COUNT,
    VirtualKeypadState, resolve_char_creation_slot, validate_char_login, validate_char_slot_index,
    validate_character_name,
};

pub use super::select_char_layout::{
    DEFAULT_SAMPLE_CLASS_GEAR, compute_char_slot_viewports, default_select_char_rc_records, load_create_class_assets,
};
use super::select_char_layout::{
    apply_class_stats_to_widgets, emit_selchar_overlays, layout_select_char_for_viewport,
    populate_selected_char_widgets, sanitize_real_selchar_arena,
};
use super::{
    AccountLoginPayload, CNF_SELCHAR_UPDATE_WIRE_BYTES, CharSlotPreview, MSG_CHAR_LOGIN_FAIL_OPCODE,
    MSG_CNF_DELETE_CHARACTER_OPCODE, MSG_CNF_NEW_CHARACTER_OPCODE, MSG_DEL_CHAR_FAIL_OPCODE, ScenePhase, StrDefTable,
    apply_numeric_token_reply, decode_cnf_character_login, decode_sel_char_840, encode_char_login_pkt,
    encode_create_char_pkt, encode_delete_char_pkt, encode_numeric_token_pkt,
};
use crate::vfs::AssetVfs;
use crate::widgets::{UiDrawPrimitive, WidgetArena, WidgetEvent, trim_nul_bytes};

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

/// Interactive state machine for 4-slot character management, numeric token keypad, and world entry.
#[derive(Debug, Clone, Default)]
#[rustfmt::skip]
pub struct SelectCharScene {
    pub widgets: WidgetArena, pub account: AccountLoginPayload, pub keypad: VirtualKeypadState,
    pub selected_slot: Option<usize>, pub creation_class: Option<usize>, pub in_create_mode: bool,
    pub sample_slots: [CharSlotPreview; MAX_CHAR_SLOTS], pub class_descs: [Vec<Vec<u8>>; MAX_CHAR_SLOTS],
    pub last_login_click_ms: u32, pub last_create_click_ms: u32, pub status_message_cp1252: Vec<u8>,
    pub return_to_server_select: bool, pub pending_back_confirm: bool, initial_keypad_title: Vec<u8>, last_layout_vp: [u32; 2], out_pkts: Vec<Vec<u8>>,
}

impl SelectCharScene {
    /// Initializes [`SelectCharScene`] from a confirmed [`AccountLoginPayload`], presenting the numeric keypad.
    #[must_use]
    pub fn new(mut widgets: WidgetArena, account: AccountLoginPayload) -> Self {
        let initial_keypad_title = sanitize_real_selchar_arena(&mut widgets);
        let mut keypad = VirtualKeypadState::default();
        // `D1-11`: shuffle virtual keypad digits with real system wall-clock entropy (`reset_with_entropy`).
        keypad.reset_with_entropy(&crate::bootstrap::system_entropy_words_10(0x5E1C_4A20));
        let mut s = Self {
            widgets,
            account,
            keypad,
            initial_keypad_title,
            ..Self::default()
        };
        s.layout_for_viewport([800, 600]);
        s.sync_ui();
        s
    }

    /// Loads `UI/selchar.txt` 3D class models and `UI/chardesc*.txt` texts from `vfs`.
    pub fn attach_vfs_class_assets(&mut self, vfs: &AssetVfs) {
        (self.sample_slots, self.class_descs) = load_create_class_assets(vfs);
    }

    /// Repositions real `SelCharScene2.bin` controls for `vp_wh`.
    pub fn layout_for_viewport(&mut self, vp_wh: [u32; 2]) {
        if vp_wh != self.last_layout_vp {
            self.last_layout_vp = vp_wh;
            layout_select_char_for_viewport(&mut self.widgets, vp_wh);
        }
    }

    /// Returns `true` once the secondary numeric token has been verified (`account_lock == 1`).
    #[must_use]
    pub const fn is_unlocked(&self) -> bool {
        self.keypad.account_lock == 1
    }

    fn sync_ui(&mut self) {
        for (i, &d) in self.keypad.keybuf.iter().enumerate() {
            let _ = self
                .widgets
                .set_text_bytes(BTN_KEYPAD_DIGIT_BASE + (i as i32), &[b'0' + (d % 10)]);
        }
        let mask_buf = vec![b'*'; self.keypad.keypass_len];
        let hdr: &[u8] = if !mask_buf.is_empty() {
            mask_buf.as_slice()
        } else if self.keypad.account_lock == 4 {
            b"Nova Senha"
        } else if self.keypad.account_lock == 5 {
            b"Confirme Nova Senha"
        } else {
            self.initial_keypad_title.as_slice()
        };
        let _ = self.widgets.set_text_bytes(TEXT_KEYPAD_MASK, hdr);
        for (i, s) in self.account.slots.iter().enumerate() {
            let _ = self.widgets.set_text_bytes(
                BTN_CHAR_SLOT_BASE + (i as i32),
                if s.occupied { s.name_bytes() } else { b"EMPTY" },
            );
        }
    }

    fn set_status(&mut self, msg: &[u8]) {
        self.status_message_cp1252 = trim_nul_bytes(msg).to_vec();
        let _ = self.widgets.set_text_bytes(5638, &self.status_message_cp1252);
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

    fn exit_create_mode(&mut self) {
        self.in_create_mode = false;
        self.creation_class = None;
        self.show_modal(PANEL_CREATE_CHAR, false, None);
        let _ = self.widgets.set_visible(5654, true);
        let _ = self.widgets.set_visible(5655, true);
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
        let unlocked = self.is_unlocked() && !self.in_create_mode;
        let Some(info) = self.account.slots.get(slot).copied().filter(|s| unlocked && s.occupied) else {
            return false;
        };
        self.selected_slot = Some(slot);
        populate_selected_char_widgets(&mut self.widgets, &info, strdef);
        true
    }

    /// Selects character class `class_idx` (`0 = TK`, `1 = FM`, `2 = BM`, `3 = HT`) in the creation modal.
    pub fn select_creation_class(&mut self, class_idx: usize, strdef: &StrDefTable) -> bool {
        if class_idx >= MAX_CHAR_SLOTS {
            return false;
        }
        self.creation_class = Some(class_idx);
        apply_class_stats_to_widgets(&mut self.widgets, class_idx, strdef, &self.class_descs[class_idx]);
        self.show_modal(PANEL_CREATE_CHAR, true, Some(EDIT_CREATE_NAME));
        true
    }

    /// Performs a left-button press and release at `(x, y)`, dispatching any resulting widget events.
    pub fn on_mouse_click(&mut self, x: f32, y: f32, now_ms: u32, strdef: &StrDefTable) {
        for ev in self
            .widgets
            .on_mouse_down(x, y)
            .into_iter()
            .chain(self.widgets.on_mouse_up(x, y))
        {
            self.handle_widget_event(ev, now_ms, strdef);
        }
    }

    /// Routes a CP1252 character / Tab / Backspace / Enter press into keypad or focused edit control.
    #[rustfmt::skip]
    pub fn on_char_cp1252(&mut self, byte: u8, now_ms: u32, strdef: &StrDefTable) {
        if !self.is_unlocked() && self.widgets.get(PANEL_NUMERIC_KEYPAD).is_some_and(|n| n.visible) {
            match byte {
                b'0'..=b'9' => {
                    if let Some(p) = self.keypad.keybuf.iter().position(|&d| (d % 10) == byte - b'0') {
                        self.handle_widget_event(WidgetEvent::ButtonClicked(BTN_KEYPAD_DIGIT_BASE + p as i32), now_ms, strdef);
                    }
                    return;
                }
                8 => return (self.keypad.clear_keypass(), self.sync_ui()).1,
                b'\r' | b'\n' => {
                    // `D1-11`: during Change-PIN (`account_lock` 4 or 5), `Enter` routes to `BTN_KEYPAD_CHANGE` (`66435`).
                    let btn = if matches!(self.keypad.account_lock, 4 | 5) {
                        BTN_KEYPAD_CHANGE
                    } else {
                        BTN_KEYPAD_CONFIRM
                    };
                    return self.handle_widget_event(WidgetEvent::ButtonClicked(btn), now_ms, strdef);
                }
                _ => {}
            }
        }
        if let Some(ev) = self.widgets.on_char_cp1252(byte) { self.handle_widget_event(ev, now_ms, strdef); }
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
            Btn(66434) => {
                // `D1-11`: Cancel closes keypad AND resets widget focus so subsequent clicks are never swallowed.
                let _ = self.widgets.set_visible(PANEL_NUMERIC_KEYPAD, false);
                let _ = self.widgets.set_focused_id(None);
            }
            _ if !self.is_unlocked() => _ = self.widgets.set_visible(PANEL_NUMERIC_KEYPAD, true),
            Btn(id) if (67010..67014).contains(&id) => {
                self.pending_back_confirm = false;
                let _ = self.select_slot((id - 67010) as usize, strdef);
            }
            Btn(4616) => {
                self.pending_back_confirm = false;
                self.clear_selection();
            }
            Btn(BTN_OPEN_CREATE) => {
                self.pending_back_confirm = false;
                if self.account.slots.iter().all(|s| s.occupied) {
                    return self.set_status(strdef.get_bytes(15));
                }
                self.clear_selection();
                self.in_create_mode = true;
                let real_rc = self.widgets.get(1_054_274).is_some();
                if real_rc {
                    self.creation_class = None;
                    let _ = (
                        self.widgets.set_visible(5654, false),
                        self.widgets.set_visible(5655, false),
                    );
                }
                self.show_modal(PANEL_CREATE_CHAR, !real_rc, (!real_rc).then_some(EDIT_CREATE_NAME));
            }
            Btn(1552) => {
                self.pending_back_confirm = false;
                self.exit_create_mode();
            }
            Btn(5673) => {
                if self.in_create_mode {
                    self.pending_back_confirm = false;
                    self.exit_create_mode();
                } else if self.pending_back_confirm {
                    // `D1-12`: 2nd click confirms returning to Server Select.
                    self.pending_back_confirm = false;
                    self.return_to_server_select = true;
                } else {
                    self.pending_back_confirm = true;
                    let prompt = strdef.get_bytes(18);
                    self.set_status(if prompt.is_empty() {
                        b"Click Back again to return to Server Select"
                    } else {
                        prompt
                    });
                }
            }
            Btn(id) if (67000..67004).contains(&id) => _ = self.select_creation_class((id - 67000) as usize, strdef),
            Btn(BTN_CONFIRM_CREATE) | Sub(EDIT_CREATE_NAME) => {
                let name = self.widgets.text_bytes(EDIT_CREATE_NAME).unwrap_or(b"").to_vec();
                let filtered = super::filter_curse_bytes(&name);
                let occ = self.account.slots.map(|s| s.occupied);
                let res = validate_character_name(&name, &filtered)
                    .map_err(Some)
                    .and_then(|()| resolve_char_creation_slot(&occ, self.creation_class.map_or(-1, |c| c as i32)));
                match res {
                    Ok((slot, cls)) => {
                        (self.last_create_click_ms, _) = (now_ms, self.widgets.set_enabled(BTN_CONFIRM_CREATE, false));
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
                let (occ, raw) = (
                    self.account.slots.map(|s| s.occupied),
                    self.selected_slot.map_or(-1, |s| s as i32),
                );
                match validate_char_login(raw, now_ms, self.last_login_click_ms, &occ) {
                    Ok(slot) => {
                        (self.last_login_click_ms, _) = (now_ms, self.widgets.set_enabled(BTN_ENTER_WORLD, false));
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
    #[rustfmt::skip]
    pub fn on_packet(&mut self, pkt: &[u8], strdef: &StrDefTable) -> ScenePhase {
        let Ok(hdr) = PacketHeader::decode(pkt) else { return ScenePhase::SelectChar };
        if let Some(entered) = decode_cnf_character_login(pkt, &self.account) { return ScenePhase::EnterField(Box::new(entered)); }
        if let Some(keep_open) = apply_numeric_token_reply(&mut self.keypad, hdr.msg_type) {
            self.sync_ui();
            let _ = self.widgets.set_visible(PANEL_NUMERIC_KEYPAD, keep_open);
            if !keep_open && self.selected_slot.is_none() && let Some(i) = self.account.slots.iter().position(|s| s.occupied) {
                let _ = self.select_slot(i, strdef);
            }
            return ScenePhase::SelectChar;
        }
        match hdr.msg_type {
            MSG_CNF_NEW_CHARACTER_OPCODE | MSG_CNF_DELETE_CHARACTER_OPCODE if pkt.len() >= CNF_SELCHAR_UPDATE_WIRE_BYTES => {
                if let Some(slots) = decode_sel_char_840(&pkt[16..856]) {
                    let prev_occ = self.account.slots.map(|s| s.occupied);
                    self.account.slots = slots;
                    self.sync_ui();
                    self.set_status(b"");
                    self.exit_create_mode();
                    let _ = self.widgets.set_text_bytes(EDIT_CREATE_NAME, b"");
                    let _ = self.widgets.set_enabled(BTN_CONFIRM_CREATE, true);
                    if hdr.msg_type == MSG_CNF_DELETE_CHARACTER_OPCODE { self.clear_selection(); }
                    else if let Some((ns, _)) = slots.iter().enumerate().find(|(i, s)| !prev_occ[*i] && s.occupied) { let _ = self.select_slot(ns, strdef); }
                }
            }
            MSG_CHAR_LOGIN_FAIL_OPCODE..=MSG_DEL_CHAR_FAIL_OPCODE => {
                self.set_status(strdef.get_bytes([21, 19, 20][usize::from(hdr.msg_type - MSG_CHAR_LOGIN_FAIL_OPCODE)]));
                let _ = self.widgets.set_enabled(BTN_CONFIRM_CREATE, true);
                let _ = self.widgets.set_enabled(BTN_ENTER_WORLD, true);
            }
            _ => {
                if let Some(alert) = super::decode_pregame_alert_message(&hdr, pkt, strdef) {
                    self.set_status(&alert);
                }
            }
        }
        ScenePhase::SelectChar
    }

    /// Emits renderer-agnostic 2D draw primitives for the current scene state.
    pub fn emit_draw_primitives(&self, atlas: &UiTextureAtlas, out: &mut Vec<UiDrawPrimitive>) {
        self.widgets.emit_draw_primitives(atlas, out);
        emit_selchar_overlays(self, self.last_layout_vp, out);
    }
}
