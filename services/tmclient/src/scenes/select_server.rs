//! Interactive Server-Selection & Account-Login 2D scene (`TMSelectServerScene`).
//!
//! Combines [`tmclient_common::app_config`] (`sn.bin` server groups & `IsCastle` crown schedule)
//! and [`tmclient_scene::select_server_fsm`] (`serv00.htm` channel `"FULL"` formatting, login
//! cooldown guard, ID/password length checks, and `MSG_AccountLogin` / `MSG_CNFAccountLogin`).

#![forbid(unsafe_code)]

use tmclient_assets::tex_set_atlas::UiTextureAtlas;
use tmclient_common::app_config::*;
use tmclient_net::header::{HEADER_SIZE, PacketHeader};
use tmclient_scene::select_server_fsm::*;

pub use super::select_server_layout::default_select_server_rc_records;
use super::select_server_layout::{
    emit_server_status_overlay, layout_select_server_widgets, populate_group_channel_rows,
};
use super::*;
use crate::widgets::*;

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

const SYNTHETIC_ONLINE_HTM: &[u8] = b"0 0 0 0 0 0 0 0 0 0\n";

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
    cached_serv_htm: Vec<u8>,
    last_layout_vp: [u32; 2],
    has_real_origin_panels: bool,
    outbound_packets: Vec<Vec<u8>>,
    login_handoff: Option<AccountLoginPayload>,
}

impl SelectServerScene {
    /// Initializes [`SelectServerScene`], pre-selecting the first active server group & channel.
    #[must_use]
    pub fn new(
        mut widgets: WidgetArena,
        sn_table: SnTable,
        mut channel_has_ip: [[bool; 10]; MAX_ACTIVE_GROUPS],
        day_of_month: u16,
    ) -> Self {
        let (mut group_has_url, mut sub_counts) = ([false; SN_GROUP_SLOTS], [0_u8; MAX_ACTIVE_GROUPS]);
        for (g, chs) in channel_has_ip.iter().enumerate() {
            let cnt = chs.iter().filter(|&&b| b).count() as u8;
            (sub_counts[g], group_has_url[g]) = (cnt, cnt > 0);
        }
        let group_schedule = compute_group_schedule(&sn_table.server_counts, &group_has_url, &sub_counts, day_of_month);
        let mut sub_names = [[[0_u8; 9]; 10]; MAX_ACTIVE_GROUPS];
        if let Ok(adm) = usize::try_from(group_schedule.admit_group)
            && adm > 0
            && adm < MAX_ACTIVE_GROUPS
            && !channel_has_ip[adm].iter().any(|&b| b)
        {
            for (slot_i, src_g) in (0..adm).rev().take(10).enumerate() {
                if channel_has_ip[src_g].iter().any(|&b| b) {
                    channel_has_ip[adm][slot_i] = true;
                    if sn_table.group_names[src_g] != sn_table.group_names[adm] {
                        sub_names[adm][slot_i] = sn_table.group_names[src_g];
                    }
                }
            }
        }
        let has_real_origin_panels = widgets
            .get(PANEL_SERVER_SELECT)
            .is_some_and(|p| (p.local_rect.x, p.local_rect.y) == (0.0, 0.0));
        if has_real_origin_panels {
            // Match `TMSelectServerScene.cpp:109-125`: shift header labels (`Servidor`, `Canal`, `Login`)
            // down `+5px` into their ornamented top bars (`65540`/`65541` in `SelServerScene2.bin`).
            for id in [5635_i32, 5636, 65_540, 65_541, 65_876] {
                if let Some(t) = widgets.get_mut(id) {
                    t.local_rect.y += 5.0;
                    if id == 5636 {
                        t.local_rect.x += 13.0;
                    }
                }
            }
        }
        let _ = widgets.set_visible(PANEL_SERVER_SELECT, true);
        let _ = widgets.set_visible(PANEL_LOGIN_BOX, false);
        let mut scene = Self {
            widgets,
            sn_table,
            group_schedule,
            channel_has_ip,
            sub_names,
            active_channels: Vec::new(),
            selected_group_idx: None,
            confirmed_channel_1based: None,
            scene_start_ms: 0,
            last_login_send_ms: 0,
            client_version: DEFAULT_CLIENT_VERSION,
            mac_words: parse_adapter_guid_words(b"{DERUST00-0016-0002-0000-000000000001}"),
            status_message_cp1252: Vec::new(),
            cached_serv_htm: SYNTHETIC_ONLINE_HTM.to_vec(),
            last_layout_vp: [0, 0],
            has_real_origin_panels,
            outbound_packets: Vec::new(),
            login_handoff: None,
        };
        scene.layout_for_viewport([800, 600]);
        scene.refresh_group_rows();
        scene
    }

    /// Centers `SelServerScene2.bin` panels, WYD logo quads (`311`/`312`), and footer (`769`) for `vp_wh`.
    pub fn layout_for_viewport(&mut self, vp_wh: [u32; 2]) {
        if vp_wh != self.last_layout_vp {
            self.last_layout_vp = vp_wh;
            layout_select_server_widgets(&mut self.widgets, vp_wh, self.has_real_origin_panels);
        }
    }

    /// Populates `LIST_SERVER_GROUPS` and pre-selects the first active group & channel.
    pub fn refresh_group_rows(&mut self) {
        let active = (self.group_schedule.active_groups.max(0) as usize).min(SN_GROUP_SLOTS);
        let (mut rows, mut first_gidx) = (Vec::with_capacity(active), None);
        let global_sn = self.sn_table.group_names[0] == self.sn_table.group_names[1]
            && !trim_nul_bytes(&self.sn_table.group_names[0]).is_empty();
        for row in 0..active {
            if let Some(gidx) = map_group_row_to_index(active as i32, row as i32, &self.sn_table.server_counts) {
                first_gidx.get_or_insert(gidx);
                let shifted = global_sn
                    .then(|| self.sn_table.group_names.get(gidx + 1).map(|n| trim_nul_bytes(n)))
                    .flatten()
                    .filter(|s| !s.is_empty());
                let name = shifted.unwrap_or_else(|| trim_nul_bytes(&self.sn_table.group_names[gidx]));
                let fallback = format!("GROUP-{}", gidx + 1);
                rows.push(ListRowItem::plain(
                    if name.is_empty() { fallback.as_bytes() } else { name },
                    0xFFFF_FFFF,
                ));
            }
        }
        let has_rows = !rows.is_empty();
        let _ = self.widgets.set_list_rows(LIST_SERVER_GROUPS, rows);
        if has_rows
            && let Some(ControlPayload::ListBox(lb)) = self.widgets.get_mut(LIST_SERVER_GROUPS).map(|n| &mut n.payload)
        {
            lb.selected_row = Some(0);
        }
        let target_g = first_gidx
            .or_else(|| self.channel_has_ip.iter().position(|r| r.iter().any(|&b| b)))
            .unwrap_or(0);
        let htm = self.cached_serv_htm.clone();
        self.apply_serv_htm(target_g, &htm, 1);
    }

    /// Classifies `serv00.htm` population counts for `group_idx`, falling back to online `"0"` counts if blank.
    pub fn apply_serv_htm(&mut self, group_idx: usize, serv_htm: &[u8], fallback_week: i32) {
        if group_idx >= MAX_ACTIVE_GROUPS {
            return;
        }
        if !serv_htm.is_empty() {
            self.cached_serv_htm = serv_htm.to_vec();
        }
        self.selected_group_idx = Some(group_idx);
        populate_group_channel_rows(self, group_idx, serv_htm, fallback_week);
    }

    pub(crate) fn set_status(&mut self, msg: &[u8]) {
        self.status_message_cp1252 = trim_nul_bytes(msg).to_vec();
        let _ = self
            .widgets
            .set_text_bytes(TEXT_STATUS_BANNER, &self.status_message_cp1252);
    }

    pub(crate) fn set_login_enabled(&mut self, enabled: bool) {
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
                    let htm = self.cached_serv_htm.clone();
                    self.apply_serv_htm(gidx, &htm, 1);
                }
            }
            WidgetEvent::ButtonClicked(BTN_SERVER_SEL_OK) => {
                let grp = self.selected_group_idx.map_or(-1, |g| g as i32);
                let sel_row = self.widgets.selected_list_row(LIST_SERVER_CHANNELS).or(Some(0));
                let (present, ch_num, users) =
                    sel_row
                        .and_then(|r| self.active_channels.get(r))
                        .map_or((false, 0, 0), |c| {
                            let u = if c.band == ChannelLoadBand::Full {
                                CHANNEL_FULL_CAP
                            } else {
                                c.clamped_users
                            };
                            (c.connected, c.channel_num, u)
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
                self.confirmed_channel_1based = None;
                let _ = self.widgets.set_visible(PANEL_LOGIN_BOX, false);
                let _ = self.widgets.set_visible(PANEL_SERVER_SELECT, true);
                let _ = self.widgets.set_focused_id(None);
            }
            WidgetEvent::TextSubmitted(EDIT_LOGIN_ID) => _ = self.widgets.set_focused_id(Some(EDIT_LOGIN_PW)),
            WidgetEvent::ButtonClicked(BTN_LOGIN_OK) | WidgetEvent::TextSubmitted(EDIT_LOGIN_PW) => {
                self.try_submit_login(now_ms, strdef);
            }
            _ => {}
        }
    }

    fn try_submit_login(&mut self, now_ms: u32, strdef: &StrDefTable) {
        let id_b = self.widgets.text_bytes(EDIT_LOGIN_ID).unwrap_or(b"").to_vec();
        let pw_b = self.widgets.text_bytes(EDIT_LOGIN_PW).unwrap_or(b"").to_vec();
        let eff_last = if self.last_login_send_ms == 0 {
            now_ms.wrapping_sub(LOGIN_COOLDOWN_MS + 1)
        } else {
            self.last_login_send_ms
        };
        match evaluate_login_attempt(now_ms, eff_last, &id_b, &pw_b) {
            LoginAttemptOutcome::CooldownActive => {}
            LoginAttemptOutcome::InvalidInput { msg_table_idx } => self.set_status(strdef.get_bytes(msg_table_idx)),
            LoginAttemptOutcome::ReadyToConnect => {
                let pkt = encode_account_login_pkt(&id_b, &pw_b, self.client_version, &self.mac_words, now_ms);
                self.last_login_send_ms = now_ms.max(1);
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
        emit_server_status_overlay(self, self.last_layout_vp[0], out);
    }
}
