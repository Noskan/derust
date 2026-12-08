//! Interactive Server-Selection & Account-Login 2D scene (`TMSelectServerScene`).
//!
//! Combines [`tmclient_common::app_config`] (`sn.bin` server groups & `IsCastle` crown schedule)
//! and [`tmclient_scene::select_server_fsm`] (`serv00.htm` channel `"FULL"` formatting, login
//! cooldown guard, ID/password length checks, and `MSG_AccountLogin` / `MSG_CNFAccountLogin`).

#![forbid(unsafe_code)]

use tmclient_assets::rc_bin_parser::RcControlRecord;
use tmclient_assets::tex_set_atlas::UiTextureAtlas;
use tmclient_common::app_config::{
    GroupSchedule, MAX_ACTIVE_GROUPS, SN_GROUP_SLOTS, SnTable, compute_group_schedule, map_group_row_to_index,
};
use tmclient_net::header::{HEADER_SIZE, PacketHeader};
use tmclient_scene::select_server_fsm::{
    CHANNEL_FULL_CAP, ChannelEntryView, ChannelLoadBand, GroupChannelQuery, LoginAttemptOutcome,
    evaluate_login_attempt, parse_adapter_guid_words, parse_and_classify_group_channels, should_force_enable_login,
    validate_channel_selection,
};

use super::{
    AccountLoginPayload, MSG_LOGIN_FAIL_11C_OPCODE, MSG_LOGIN_FAIL_11D_OPCODE, MSG_MESSAGE_PANEL_OPCODE, ScenePhase,
    StrDefTable, decode_cnf_account_login, encode_account_login_pkt,
};
use crate::widgets::{ListRowItem, UiDrawPrimitive, WidgetArena, WidgetEvent, make_rc_record, trim_nul_bytes};

/// Control IDs and protocol constants for `SelServerScene2.bin` (`ResourceControl.h`).
pub const PANEL_SERVER_SELECT: i32 = 65537;
pub const BTN_SERVER_SEL_OK: i32 = 65538;
pub const BTN_SERVER_SEL_EXIT: i32 = 65539;
pub const LIST_SERVER_GROUPS: i32 = 65542;
pub const LIST_SERVER_CHANNELS: i32 = 65543;
pub const PANEL_LOGIN_BOX: i32 = 65870;
pub const EDIT_LOGIN_ID: i32 = 65871;
pub const EDIT_LOGIN_PW: i32 = 65872;
pub const BTN_LOGIN_OK: i32 = 65873;
pub const BTN_LOGIN_CANCEL: i32 = 65874;
pub const TEXT_STATUS_BANNER: i32 = 5638;
pub const CROWN_BADGE_TEX_SET: i32 = 151;
pub const MSG_ACCOUNT_LOGIN_WIRE_BYTES: usize = 120;
pub const DEFAULT_CLIENT_VERSION: i32 = 1758;

/// Builds a canonical `SelServerScene2.bin`-compatible control layout for [`SelectServerScene`].
#[must_use]
pub fn default_select_server_rc_records() -> Vec<RcControlRecord> {
    let specs: &[([i32; 4], [i32; 4])] = &[
        ([1, PANEL_SERVER_SELECT, 0, -467], [256, 170, 296, 260]),
        ([6, LIST_SERVER_GROUPS, PANEL_SERVER_SELECT, -1], [20, 36, 96, 160]),
        ([6, LIST_SERVER_CHANNELS, PANEL_SERVER_SELECT, -2], [130, 36, 150, 160]),
        ([2, BTN_SERVER_SEL_OK, PANEL_SERVER_SELECT, 37], [50, 215, 72, 24]),
        ([2, BTN_SERVER_SEL_EXIT, PANEL_SERVER_SELECT, 37], [180, 215, 72, 24]),
        ([1, PANEL_LOGIN_BOX, 0, -499], [272, 214, 256, 172]),
        ([13, EDIT_LOGIN_ID, PANEL_LOGIN_BOX, -2], [100, 48, 120, 18]),
        ([13, EDIT_LOGIN_PW, PANEL_LOGIN_BOX, -2], [100, 76, 120, 18]),
        ([2, BTN_LOGIN_OK, PANEL_LOGIN_BOX, 37], [48, 112, 72, 22]),
        ([2, BTN_LOGIN_CANCEL, PANEL_LOGIN_BOX, 37], [144, 112, 72, 22]),
        ([12, TEXT_STATUS_BANNER, 0, -2], [160, 80, 480, 24]),
    ];
    let mut out = Vec::with_capacity(specs.len());
    for &(meta, rect) in specs {
        let mut r = make_rc_record(meta, rect);
        match meta[0] {
            6 => (r.param_b, r.param_c, r.param_d) = (10, 10, 1),
            13 => {
                (r.param_a, r.param_b, r.param_d) = (1, 0xAA22_2222_u32 as i32, 1);
                let is_pw = meta[1] == EDIT_LOGIN_PW;
                (r.edit_max_len, r.edit_password) = (if is_pw { 15 } else { 12 }, i32::from(is_pw));
            }
            12 => (r.param_d, r.param_e) = (1, 1),
            _ => {}
        }
        out.push(r);
    }
    out
}

/// Interactive state machine for Server Group, Channel Selection, and Account Login.
#[derive(Debug, Clone)]
pub struct SelectServerScene {
    pub widgets: WidgetArena,
    pub sn_table: SnTable,
    pub group_schedule: GroupSchedule,
    pub channel_has_ip: [[bool; 10]; MAX_ACTIVE_GROUPS],
    pub sub_names: [[[u8; 9]; 10]; MAX_ACTIVE_GROUPS],
    pub active_channels: Vec<ChannelEntryView>,
    pub selected_group_idx: Option<usize>,
    pub confirmed_channel_1based: Option<i32>,
    pub scene_start_ms: u32,
    pub last_login_send_ms: u32,
    pub client_version: i32,
    pub mac_words: [u32; 4],
    pub status_message_cp1252: Vec<u8>,
    outbound_packets: Vec<Vec<u8>>,
    login_handoff: Option<AccountLoginPayload>,
}

impl SelectServerScene {
    /// Initializes [`SelectServerScene`], hiding the login box until a valid channel is confirmed.
    #[must_use]
    pub fn new(
        mut widgets: WidgetArena,
        sn_table: SnTable,
        channel_has_ip: [[bool; 10]; MAX_ACTIVE_GROUPS],
        day_of_month: u16,
    ) -> Self {
        let (mut group_has_url, mut sub_counts) = ([false; SN_GROUP_SLOTS], [0_u8; MAX_ACTIVE_GROUPS]);
        for (g, chs) in channel_has_ip.iter().enumerate() {
            let cnt = chs.iter().filter(|&&b| b).count() as u8;
            (sub_counts[g], group_has_url[g]) = (cnt, cnt > 0);
        }
        let group_schedule = compute_group_schedule(&sn_table.server_counts, &group_has_url, &sub_counts, day_of_month);
        let _ = widgets.set_visible(PANEL_SERVER_SELECT, true);
        let _ = widgets.set_visible(PANEL_LOGIN_BOX, false);
        let mut scene = Self {
            widgets,
            sn_table,
            group_schedule,
            channel_has_ip,
            sub_names: [[[0_u8; 9]; 10]; MAX_ACTIVE_GROUPS],
            active_channels: Vec::new(),
            selected_group_idx: None,
            confirmed_channel_1based: None,
            scene_start_ms: 0,
            last_login_send_ms: 0,
            client_version: DEFAULT_CLIENT_VERSION,
            mac_words: parse_adapter_guid_words(b"{DERUST00-0016-0002-0000-000000000001}"),
            status_message_cp1252: Vec::new(),
            outbound_packets: Vec::new(),
            login_handoff: None,
        };
        scene.refresh_group_rows();
        scene
    }

    /// Populates `LIST_SERVER_GROUPS` in reverse `sn.bin` order matching `map_group_row_to_index`.
    pub fn refresh_group_rows(&mut self) {
        let active = (self.group_schedule.active_groups.max(0) as usize).min(SN_GROUP_SLOTS);
        let mut rows = Vec::with_capacity(active);
        for row in 0..active {
            if let Some(gidx) = map_group_row_to_index(active as i32, row as i32, &self.sn_table.server_counts) {
                let name = trim_nul_bytes(&self.sn_table.group_names[gidx]);
                let fallback = format!("GROUP-{}", gidx + 1);
                let label = if name.is_empty() { fallback.as_bytes() } else { name };
                rows.push(ListRowItem::plain(label, 0xFFFF_FFFF));
            }
        }
        let _ = self.widgets.set_list_rows(LIST_SERVER_GROUPS, rows);
    }

    /// Classifies `serv00.htm` population counts for `group_idx` and populates `LIST_SERVER_CHANNELS`.
    pub fn apply_serv_htm(&mut self, group_idx: usize, serv_htm: &[u8], fallback_week: i32) {
        if group_idx >= MAX_ACTIVE_GROUPS {
            return;
        }
        self.selected_group_idx = Some(group_idx);
        let empty = ChannelEntryView {
            channel_num: 0,
            clamped_users: 0,
            connected: false,
            is_castle: false,
            texture_set: -1,
            server_age: 0,
            band: ChannelLoadBand::Offline,
            color_argb: 0,
            label: [0; 64],
            label_len: 0,
        };
        let mut entries = [empty; 10];
        let q = GroupChannelQuery {
            serv_htm,
            group_idx,
            admit_enabled: true,
            admit_group: self.group_schedule.admit_group,
            daily_channel: self.group_schedule.daily_channel[group_idx],
            fallback_week,
            group_name: &self.sn_table.group_names[group_idx],
            sub_names: &self.sub_names[group_idx],
            channel_has_ip: &self.channel_has_ip[group_idx],
        };
        let count = parse_and_classify_group_channels(&q, &mut entries);
        self.active_channels = entries[..count].to_vec();
        let rows = self
            .active_channels
            .iter()
            .map(|ch| {
                let fill = if ch.texture_set <= -2 { 0xFF00_FF99 } else { 0xFFFF_0000 };
                ListRowItem {
                    label_cp1252: ch.label[..ch.label_len].to_vec(),
                    color_argb: ch.color_argb,
                    badge_tex_set: ch.is_castle.then_some(CROWN_BADGE_TEX_SET),
                    busy_bar: Some((ch.clamped_users, CHANNEL_FULL_CAP, fill)),
                    connected: ch.connected,
                }
            })
            .collect();
        let _ = self.widgets.set_list_rows(LIST_SERVER_CHANNELS, rows);
    }

    fn set_status(&mut self, msg: &[u8]) {
        self.status_message_cp1252 = trim_nul_bytes(msg).to_vec();
        let _ = self
            .widgets
            .set_text_bytes(TEXT_STATUS_BANNER, &self.status_message_cp1252);
    }

    fn set_login_enabled(&mut self, enabled: bool) {
        let _ = self.widgets.set_enabled(BTN_LOGIN_OK, enabled);
        let _ = self.widgets.set_enabled(EDIT_LOGIN_PW, enabled);
    }

    /// Advances watchdog timers (`LOGIN_AUTO_ENABLE_MS` 6000 ms force-enable guard).
    pub fn tick(&mut self, now_ms: u32) {
        if should_force_enable_login(now_ms, self.scene_start_ms) {
            self.set_login_enabled(true);
        }
    }

    /// Routes a left-button press at `(x, y)` and processes any resulting widget event.
    pub fn on_mouse_down(&mut self, x: f32, y: f32, now_ms: u32, strdef: &StrDefTable) {
        if let Some(ev) = self.widgets.on_mouse_down(x, y) {
            self.handle_widget_event(ev, now_ms, strdef);
        }
    }

    /// Routes a left-button release at `(x, y)` and processes any resulting widget event.
    pub fn on_mouse_up(&mut self, x: f32, y: f32, now_ms: u32, strdef: &StrDefTable) {
        if let Some(ev) = self.widgets.on_mouse_up(x, y) {
            self.handle_widget_event(ev, now_ms, strdef);
        }
    }

    /// Convenience press-and-release left click at `(x, y)`.
    pub fn on_mouse_click(&mut self, x: f32, y: f32, now_ms: u32, strdef: &StrDefTable) {
        self.on_mouse_down(x, y, now_ms, strdef);
        self.on_mouse_up(x, y, now_ms, strdef);
    }

    /// Routes a CP1252 character / Tab / Backspace / Enter press into the widget arena.
    pub fn on_char_cp1252(&mut self, byte: u8, now_ms: u32, strdef: &StrDefTable) {
        if let Some(ev) = self.widgets.on_char_cp1252(byte) {
            self.handle_widget_event(ev, now_ms, strdef);
        }
    }

    /// Dispatches a semantic [`WidgetEvent`] through the server-select and login FSMs.
    pub fn handle_widget_event(&mut self, ev: WidgetEvent, now_ms: u32, strdef: &StrDefTable) {
        match ev {
            WidgetEvent::ListSelected {
                id: LIST_SERVER_GROUPS,
                row,
            } => {
                let active = self.group_schedule.active_groups;
                if let Some(gidx) = map_group_row_to_index(active, row as i32, &self.sn_table.server_counts) {
                    self.selected_group_idx = Some(gidx);
                }
            }
            WidgetEvent::ButtonClicked(BTN_SERVER_SEL_OK) => {
                let grp = self.selected_group_idx.map_or(-1, |g| g as i32);
                let sel_row = self.widgets.selected_list_row(LIST_SERVER_CHANNELS);
                let ch_opt = sel_row.and_then(|r| self.active_channels.get(r));
                let (present, ch_num, users) = ch_opt.map_or((false, 0, 0), |c| {
                    let full = c.band == ChannelLoadBand::Full;
                    (
                        c.connected,
                        c.channel_num,
                        if full { CHANNEL_FULL_CAP } else { c.clamped_users },
                    )
                });
                match validate_channel_selection(grp, ch_num, present, users) {
                    Ok(()) => {
                        self.confirmed_channel_1based = Some(ch_num);
                        self.set_status(b"");
                        let _ = self.widgets.set_visible(PANEL_SERVER_SELECT, false);
                        let _ = self.widgets.set_visible(PANEL_LOGIN_BOX, true);
                        let _ = self.widgets.set_focused_id(Some(EDIT_LOGIN_ID));
                    }
                    Err(msg_idx) => self.set_status(strdef.get_bytes(msg_idx)),
                }
            }
            WidgetEvent::ButtonClicked(BTN_LOGIN_CANCEL) => {
                let _ = self.widgets.set_visible(PANEL_LOGIN_BOX, false);
                let _ = self.widgets.set_visible(PANEL_SERVER_SELECT, true);
                let _ = self.widgets.set_focused_id(None);
            }
            WidgetEvent::ButtonClicked(BTN_LOGIN_OK) | WidgetEvent::TextSubmitted(EDIT_LOGIN_PW) => {
                self.try_submit_login(now_ms, strdef)
            }
            _ => {}
        }
    }

    fn try_submit_login(&mut self, now_ms: u32, strdef: &StrDefTable) {
        let id_b = self.widgets.text_bytes(EDIT_LOGIN_ID).unwrap_or(b"").to_vec();
        let pw_b = self.widgets.text_bytes(EDIT_LOGIN_PW).unwrap_or(b"").to_vec();
        match evaluate_login_attempt(now_ms, self.last_login_send_ms, &id_b, &pw_b) {
            LoginAttemptOutcome::CooldownActive => {}
            LoginAttemptOutcome::InvalidInput { msg_table_idx } => self.set_status(strdef.get_bytes(msg_table_idx)),
            LoginAttemptOutcome::ReadyToConnect => {
                let pkt = encode_account_login_pkt(&id_b, &pw_b, self.client_version, &self.mac_words, now_ms);
                self.last_login_send_ms = now_ms;
                self.set_login_enabled(false);
                self.set_status(strdef.get_bytes(7));
                self.outbound_packets.push(pkt);
            }
        }
    }

    /// Drains all outbound wire packets (`MSG_AccountLogin`) queued since the last drain.
    pub fn take_outbound_packets(&mut self) -> Vec<Vec<u8>> {
        core::mem::take(&mut self.outbound_packets)
    }

    /// Returns the decoded [`AccountLoginPayload`] once `MSG_CNFAccountLogin` has arrived.
    #[must_use]
    pub fn take_login_handoff(&mut self) -> Option<AccountLoginPayload> {
        self.login_handoff.take()
    }

    /// Processes an inbound server packet, returning `ScenePhase::SelectChar` on `MSG_CNFAccountLogin`.
    pub fn on_packet(&mut self, pkt: &[u8], strdef: &StrDefTable) -> ScenePhase {
        let Ok(hdr) = PacketHeader::decode(pkt) else {
            return ScenePhase::SelectServer;
        };
        if let Some(payload) = decode_cnf_account_login(pkt) {
            self.set_status(b"");
            self.login_handoff = Some(payload);
            return ScenePhase::SelectChar;
        }
        let err_msg = match hdr.msg_type {
            MSG_MESSAGE_PANEL_OPCODE if pkt.len() >= HEADER_SIZE + 128 => Some(&pkt[HEADER_SIZE..HEADER_SIZE + 128]),
            MSG_LOGIN_FAIL_11C_OPCODE | MSG_LOGIN_FAIL_11D_OPCODE => Some(strdef.get_bytes(12)),
            _ => None,
        };
        if let Some(msg) = err_msg {
            self.set_status(msg);
            let _ = self.widgets.set_visible(PANEL_LOGIN_BOX, true);
            self.set_login_enabled(true);
        }
        ScenePhase::SelectServer
    }

    /// Emits renderer-agnostic 2D draw primitives for the current scene state.
    pub fn emit_draw_primitives(&self, atlas: &UiTextureAtlas, out: &mut Vec<UiDrawPrimitive>) {
        self.widgets.emit_draw_primitives(atlas, out);
    }
}
