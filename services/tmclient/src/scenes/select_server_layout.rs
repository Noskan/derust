//! Layout helpers, fallback `.rc.bin` records, status banner overlay, and automatic non-blocking
//! TCP connect/reconnect pump for [`super::select_server::SelectServerScene`].

#![forbid(unsafe_code)]

use tmclient_assets::rc_bin_parser::RcControlRecord;
use tmclient_scene::select_server_fsm::{
    CHANNEL_FULL_CAP, ChannelEntryView, ChannelLoadBand, GroupChannelQuery, parse_and_classify_group_channels,
};

use super::StrDefTable;
use super::select_server::*;
use crate::bootstrap::ClientBootstrapData;
use crate::net_pump::NetPump;
use crate::widgets::{
    ControlPayload, ListRowItem, ScreenRect, TextAlign, UiDrawPrimitive, WidgetArena, make_edit_record, make_rc_record,
};

const SYNTHETIC_ONLINE_HTM: &[u8] = b"0 0 0 0 0 0 0 0 0 0\n";

/// Builds a canonical `SelServerScene2.bin`-compatible control layout for [`SelectServerScene`].
#[must_use]
pub fn default_select_server_rc_records() -> Vec<RcControlRecord> {
    let lb = |id, tex, x, y, w, h| {
        let mut r = make_rc_record([6, id, PANEL_SERVER_SELECT, tex], [x, y, w, h]);
        (r.param_b, r.param_c, r.param_d) = (10, 10, 1);
        r
    };
    let mut banner = make_rc_record([12, TEXT_STATUS_BANNER, 0, -2], [160, 80, 480, 24]);
    (banner.param_d, banner.param_e) = (1, 1);
    vec![
        make_rc_record([1, PANEL_SERVER_SELECT, 0, -467], [256, 170, 296, 260]),
        lb(LIST_SERVER_GROUPS, -1, 20, 36, 96, 160),
        lb(LIST_SERVER_CHANNELS, -2, 130, 36, 150, 160),
        make_rc_record([2, BTN_SERVER_SEL_OK, PANEL_SERVER_SELECT, 37], [50, 215, 72, 24]),
        make_rc_record([2, BTN_SERVER_SEL_EXIT, PANEL_SERVER_SELECT, 37], [180, 215, 72, 24]),
        make_rc_record([1, PANEL_LOGIN_BOX, 0, -499], [272, 214, 256, 172]),
        make_edit_record([EDIT_LOGIN_ID, PANEL_LOGIN_BOX, 12, 0], [100, 48, 120, 18]),
        make_edit_record([EDIT_LOGIN_PW, PANEL_LOGIN_BOX, 15, 1], [100, 76, 120, 18]),
        make_rc_record([2, BTN_LOGIN_OK, PANEL_LOGIN_BOX, 37], [48, 112, 72, 22]),
        make_rc_record([2, BTN_LOGIN_CANCEL, PANEL_LOGIN_BOX, 37], [144, 112, 72, 22]),
        banner,
    ]
}

pub(crate) fn layout_select_server_widgets(widgets: &mut WidgetArena, vp_wh: [u32; 2], has_real_origin_panels: bool) {
    if !has_real_origin_panels {
        for id in [PANEL_SERVER_SELECT, PANEL_LOGIN_BOX] {
            if let Some(p) = widgets.get_mut(id) {
                p.color_argb |= (0xFF_u32 * u32::from((p.color_argb >> 24) == 0)) << 24;
            }
        }
        return;
    }
    let (vw, vh) = (vp_wh[0].max(640) as f32, vp_wh[1].max(480) as f32);
    let mut panel_w = 287.0_f32;
    for (id, dy) in [(PANEL_SERVER_SELECT, 75.0_f32), (PANEL_LOGIN_BOX, 0.0_f32)] {
        if let Some(p) = widgets.get_mut(id) {
            if id == PANEL_SERVER_SELECT {
                panel_w = p.local_rect.width.max(240.0);
            }
            p.local_rect.x = (vw - p.local_rect.width) * 0.5;
            p.local_rect.y = (vh - p.local_rect.height) * 0.5 + dy;
            p.color_argb |= (0xFF_u32 * u32::from((p.color_argb >> 24) == 0)) << 24;
        }
    }
    if let Some(lg) = widgets.get_mut(LIST_SERVER_GROUPS) {
        let max_g = (134.0 - lg.local_rect.x).max(88.0);
        lg.local_rect.width = lg.local_rect.width.max(max_g);
    }
    if let Some(lc) = widgets.get_mut(LIST_SERVER_CHANNELS) {
        let max_c = (panel_w - 16.0 - lc.local_rect.x).max(96.0);
        lc.local_rect.width = lc.local_rect.width.min(max_c);
    }
    if let Some(l1) = widgets.get_mut(311) {
        (l1.local_rect.x, l1.local_rect.y) = (vw * 0.5 - l1.local_rect.width, 16.0);
    }
    if let Some(l2) = widgets.get_mut(312) {
        (l2.local_rect.x, l2.local_rect.y) = (vw * 0.5, 16.0);
    }
    if let Some(ft) = widgets.get_mut(769) {
        (ft.local_rect.x, ft.local_rect.y) = ((vw - ft.local_rect.width) * 0.5, vh - 22.0);
    }
}

pub(crate) fn emit_server_status_overlay(scene: &SelectServerScene, vw_px: u32, out: &mut Vec<UiDrawPrimitive>) {
    if scene.status_message_cp1252.is_empty() || scene.widgets.get(TEXT_STATUS_BANNER).is_some() {
        return;
    }
    let vw = vw_px.max(800) as f32;
    let r = ScreenRect::new((vw - 440.0) * 0.5, 280.0, 440.0, 24.0);
    out.push(UiDrawPrimitive::SolidRect {
        dst_rect: r,
        color_argb: 0xCC12_1824,
    });
    out.push(UiDrawPrimitive::TextLabel {
        dst_rect: ScreenRect::new(r.x, r.y + 4.0, r.width, 16.0),
        text_cp1252: scene.status_message_cp1252.clone(),
        color_argb: 0xFFFF_DD77,
        shadow: true,
        align: TextAlign::Center,
        check_zero: false,
    });
}

/// Result of one non-blocking network pump cycle.
pub(crate) struct NetworkPumpOutcome {
    pub inbound: Vec<Vec<u8>>,
    pub disconnected: bool,
}

/// Ensures `net` has an active TCP connection to `connect_override` or the selected channel IP.
pub(crate) fn ensure_server_tcp(
    srv: &mut SelectServerScene,
    boot: &ClientBootstrapData,
    connect_override: Option<&str>,
    net: &mut Option<NetPump>,
    strdef: &StrDefTable,
) {
    if net.as_ref().is_some_and(|p| !p.is_peer_closed()) {
        return;
    }
    let ch_addr = srv
        .selected_group_idx
        .zip(srv.confirmed_channel_1based.and_then(|c| usize::try_from(c).ok()))
        .and_then(|(g, ch)| {
            boot.server_list.channel_ip(g, ch).or_else(|| {
                (0..10).find_map(|rg| {
                    boot.server_list
                        .channel_ip(rg, ch)
                        .or_else(|| boot.server_list.channel_ip(rg, 1))
                })
            })
        })
        .map(|ip| {
            if ip.contains(':') {
                ip.to_owned()
            } else {
                format!("{ip}:8281")
            }
        });
    let Some(target) = connect_override.map(str::to_owned).or(ch_addr) else {
        return;
    };
    match NetPump::connect(&target) {
        Ok(pump) => *net = Some(pump),
        Err(_) => {
            *net = None;
            srv.set_login_enabled(true);
            let msg = strdef.get_bytes(8);
            srv.set_status(if msg.is_empty() {
                b"Falha ao conectar ao servidor."
            } else {
                msg
            });
        }
    }
}

/// Flushes `unsent` packets and drains inbound frames, auto-reconnecting dead sockets during `SelectServer`
/// and reporting clean disconnects in `SelectChar`/`EnterField` instead of aborting the UI loop.
pub(crate) fn pump_scene_network(
    srv_opt: Option<&mut SelectServerScene>,
    boot: &ClientBootstrapData,
    connect_override: Option<&str>,
    net: &mut Option<NetPump>,
    unsent: &mut Vec<Vec<u8>>,
    now_ms: u32,
    strdef: &StrDefTable,
) -> NetworkPumpOutcome {
    let mut inbound = Vec::new();
    let mut retry_login_sock = false;
    let mut disconnected = false;
    if let Some(pump) = net.as_mut() {
        let mut pending = core::mem::take(unsent);
        let mut failed_idx = None;
        for (idx, pkt) in pending.iter_mut().enumerate() {
            if pump.queue_packet(pkt, now_ms).is_err() {
                failed_idx = Some(idx);
                break;
            }
        }
        if let Some(idx) = failed_idx {
            unsent.extend(pending.drain(idx..));
            if srv_opt.is_some() {
                retry_login_sock = true;
            } else {
                disconnected = true;
            }
        }
        if !retry_login_sock && !disconnected {
            let poll_err = pump.poll().is_err();
            while let Some((_op, _cid, pkt)) = pump.read_next_packet() {
                inbound.push(pkt);
            }
            if poll_err || pump.is_peer_closed() {
                if srv_opt.is_some() {
                    retry_login_sock = true;
                } else {
                    disconnected = true;
                }
            }
        }
    }
    if disconnected {
        *net = None;
        return NetworkPumpOutcome {
            inbound,
            disconnected: true,
        };
    }
    if retry_login_sock && let Some(srv) = srv_opt {
        *net = None;
        ensure_server_tcp(srv, boot, connect_override, net, strdef);
        if let Some(pump) = net.as_mut() {
            let mut pending = core::mem::take(unsent);
            let mut retry_failed = None;
            for (idx, pkt) in pending.iter_mut().enumerate() {
                if pump.queue_packet(pkt, now_ms).is_err() {
                    retry_failed = Some(idx);
                    break;
                }
            }
            if let Some(idx) = retry_failed {
                unsent.extend(pending.drain(idx..));
                *net = None;
                srv.set_login_enabled(true);
            } else {
                let _ = pump.poll();
                while let Some((_op, _cid, pkt)) = pump.read_next_packet() {
                    inbound.push(pkt);
                }
            }
        } else {
            srv.set_login_enabled(true);
        }
    }
    NetworkPumpOutcome {
        inbound,
        disconnected: false,
    }
}

pub(crate) fn populate_group_channel_rows(
    scene: &mut SelectServerScene,
    group_idx: usize,
    serv_htm: &[u8],
    fallback_week: i32,
) {
    let blank = ChannelEntryView {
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
    let mut entries = [blank; 10];
    let run_query = |htm: &[u8], dst: &mut [ChannelEntryView; 10]| {
        parse_and_classify_group_channels(
            &GroupChannelQuery {
                serv_htm: htm,
                group_idx,
                admit_enabled: true,
                admit_group: scene.group_schedule.admit_group,
                daily_channel: scene.group_schedule.daily_channel[group_idx],
                fallback_week,
                group_name: &scene.sn_table.group_names[group_idx],
                sub_names: &scene.sub_names[group_idx],
                channel_has_ip: &scene.channel_has_ip[group_idx],
            },
            dst,
        )
    };
    let raw_htm = if serv_htm.is_empty() {
        SYNTHETIC_ONLINE_HTM
    } else {
        serv_htm
    };
    let mut count = run_query(raw_htm, &mut entries);
    if count > 0 && !entries[..count].iter().any(|c| c.connected) {
        count = run_query(SYNTHETIC_ONLINE_HTM, &mut entries);
    }
    scene.active_channels = entries[..count].to_vec();
    let best_row = scene
        .active_channels
        .iter()
        .position(|c| c.connected && c.band != ChannelLoadBand::Full)
        .or_else(|| (!scene.active_channels.is_empty()).then_some(0));
    let rows = scene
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
    let _ = scene.widgets.set_list_rows(LIST_SERVER_CHANNELS, rows);
    if let Some(ControlPayload::ListBox(lb)) = scene.widgets.get_mut(LIST_SERVER_CHANNELS).map(|n| &mut n.payload) {
        lb.selected_row = best_row;
    }
}

pub(crate) fn append_char_preview_primitives(
    chr: &super::select_char::SelectCharScene,
    vp_wh: [u32; 2],
    prims: &mut Vec<UiDrawPrimitive>,
) {
    let vps = super::select_char::compute_char_slot_viewports(vp_wh, chr.widgets.get(1_054_274).is_some());
    let slots = if chr.in_create_mode {
        &chr.sample_slots
    } else {
        &chr.account.slots
    };
    for (idx, (_, vp)) in slots
        .iter()
        .zip(vps.iter())
        .enumerate()
        .filter(|(_, (s, _))| s.occupied)
    {
        let has = prims
            .iter()
            .any(|p| matches!(p, UiDrawPrimitive::Preview3D { obj_index, .. } if *obj_index == idx as i32));
        if !has {
            prims.push(UiDrawPrimitive::Preview3D {
                dst_rect: *vp,
                obj_index: idx as i32,
            });
        }
    }
}
