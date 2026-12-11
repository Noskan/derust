//! Layout helpers, real `UI/SelCharScene2.bin` viewport positioning, `UI/selchar.txt` 3D class
//! showcase loaders, and projected 2D nameplate overlays for [`super::select_char::SelectCharScene`].

#![forbid(unsafe_code)]

use tmclient_assets::rc_bin_parser::RcControlRecord;
use tmclient_common::types::{BonusEffect, Item, Score};
use tmclient_scene::select_char_fsm::{CREATE_CLASS_STATS, MAX_CHAR_SLOTS};

use super::select_char::*;
use super::{CharSlotPreview, StrDefTable};
use crate::entities_render::SlotPreview3DDescriptor;
use crate::vfs::AssetVfs;
use crate::widgets::{
    ListRowItem, ScreenRect, TextAlign, UiDrawPrimitive, WidgetArena, make_edit_record, make_rc_record, trim_nul_bytes,
};

/// Canonical `UI/selchar.txt` 4-class showcase equipment (`[face, helm, body, mantua, right, left, sanc]`).
pub const DEFAULT_SAMPLE_CLASS_GEAR: [[i16; 7]; MAX_CHAR_SLOTS] = [
    [6, 1417, 1230, 0, 0, 3605, 9],
    [16, 44, 1365, 0, 0, 3733, 9],
    [26, 44, 1515, 0, 0, 3785, 9],
    [36, 44, 1665, 0, 0, 3625, 9],
];

const CLASS_DESC_PATHS: [&str; MAX_CHAR_SLOTS] = [
    "UI/chardesctrans.txt",
    "UI/chardescfoema.txt",
    "UI/chardescbeast.txt",
    "UI/chardeschunter.txt",
];

const PASSIVE_BG_IDS: [i32; 7] = [1283, 1543, 1544, 631, 65_890, 66_133, 66_436];
const EXTRA_HIDDEN_DIALOG_IDS: [i32; 7] = [1568, 66_128, 1537, 1538, 1539, 1540, 1541];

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

pub(crate) fn sanitize_real_selchar_arena(widgets: &mut WidgetArena) -> Vec<u8> {
    for id in PASSIVE_BG_IDS {
        if let Some(n) = widgets.get_mut(id) {
            n.selectable = false;
        }
    }
    for m in [PANEL_NUMERIC_KEYPAD, PANEL_DELETE_PW] {
        if let Some(n) = widgets.get_mut(m) {
            n.always_on_top = true;
        }
    }
    for id in EXTRA_HIDDEN_DIALOG_IDS.into_iter().chain([
        PANEL_CHAR_INFO,
        PANEL_CREATE_CHAR,
        PANEL_DELETE_PW,
        BTN_OPEN_DELETE,
    ]) {
        let _ = widgets.set_visible(id, false);
    }
    // Match `TMSelectCharScene.cpp:168-170`: shift panel title headers down `+5px` into the top bar,
    // and keep left-column mastery/info captions cleanly inset from the inner frame border.
    if let Some(t) = widgets.get_mut(5656) {
        t.local_rect.y += 5.0;
    }
    for id in [5643_i32, 5653] {
        if let Some(t) = widgets.get_mut(id) {
            t.local_rect.x = t.local_rect.x.max(10.0);
        }
    }
    for id in 5648..=5651 {
        if let Some(t) = widgets.get_mut(id) {
            (t.local_rect.x, t.local_rect.width) = (18.0, 96.0);
        }
    }
    if let Some(lb) = widgets.get_mut(5671) {
        (lb.local_rect.x, lb.local_rect.width, lb.local_rect.height) = (12.0, 226.0, 160.0);
        if let crate::widgets::ControlPayload::ListBox(ref mut st) = lb.payload {
            st.max_count = st.max_count.max(12);
            st.visible_count = st.visible_count.max(12);
        }
    }
    for n in &mut widgets.nodes {
        if n.parent_id == PANEL_CREATE_CHAR
            && matches!(n.kind, tmclient_assets::rc_bin_parser::RcControlKind::Text)
            && n.local_rect.y < 10.0
        {
            if n.id == 5661 {
                (n.local_rect.x, n.local_rect.y, n.local_rect.width) = (0.0, n.local_rect.y + 2.0, 250.0);
                if let crate::widgets::ControlPayload::Text(ref mut tc) = n.payload {
                    tc.align = TextAlign::Center;
                }
            } else {
                n.local_rect.y += 5.0;
            }
        }
    }
    let _ = widgets.set_visible(PANEL_NUMERIC_KEYPAD, true);
    widgets
        .text_bytes(TEXT_KEYPAD_MASK)
        .filter(|b| !b.is_empty())
        .unwrap_or(b"Senha Numerica")
        .to_vec()
}

/// Positions real `SelCharScene2.bin` dialogs, bottom-left dock `1054274`, and `(514 * rw, 35 * rh)` cards.
pub(crate) fn layout_select_char_for_viewport(widgets: &mut WidgetArena, vp_wh: [u32; 2]) {
    if widgets.get(1_054_274).is_none() {
        return;
    }
    let (vw, vh) = (vp_wh[0].max(640) as f32, vp_wh[1].max(480) as f32);
    let (rw, rh) = (vw / 800.0, vh / 600.0);
    for (id, dx) in [(PANEL_NUMERIC_KEYPAD, 0.0_f32), (PANEL_DELETE_PW, -10.0), (66_128, 0.0)] {
        if let Some(p) = widgets.get_mut(id) {
            p.local_rect.x = (vw - p.local_rect.width) * 0.5 + dx;
            p.local_rect.y = (vh - p.local_rect.height) * 0.5;
        }
    }
    let mut dock_xy = [30.0 * rw, vh - 99.0 - 30.0 * rh];
    if let Some(bg) = widgets.get_mut(1_054_274) {
        dock_xy = [30.0 * rw, (vh - bg.local_rect.height - 30.0 * rh).max(240.0)];
        (bg.local_rect.x, bg.local_rect.y) = (dock_xy[0], dock_xy[1]);
    }
    for (id, dy) in [(5654, 13.0_f32), (5655, 39.0), (5672, 64.0)] {
        if let Some(p) = widgets.get_mut(id) {
            (p.local_rect.x, p.local_rect.y) = (dock_xy[0] + 27.0, dock_xy[1] + dy);
        }
    }
    for id in [PANEL_CHAR_INFO, PANEL_CREATE_CHAR] {
        if let Some(p) = widgets.get_mut(id) {
            p.local_rect.x = (514.0 * rw).min(vw - p.local_rect.width - 16.0).max(320.0);
            p.local_rect.y = 35.0 * rh;
        }
    }
}

/// Computes fallback 4-slot `Preview3D` sub-viewports when `Env/Character.trn` 3D stage is absent.
#[must_use]
pub fn compute_char_slot_viewports(vp_wh: [u32; 2], has_real_rc: bool) -> [ScreenRect; MAX_CHAR_SLOTS] {
    if !has_real_rc {
        return core::array::from_fn(|i| ScreenRect::new(40.0 + (i as f32) * 180.0, 110.0, 156.0, 300.0));
    }
    let (vw, vh) = (vp_wh[0].max(640) as f32, vp_wh[1].max(480) as f32);
    let step = ((vw - 304.0).max(460.0)) * 0.25;
    let (slot_w, slot_h) = ((step - 10.0).clamp(104.0, 168.0), (vh * 0.48).clamp(240.0, 360.0));
    let top_y = ((vh - slot_h) * 0.40).clamp(72.0, 190.0);
    core::array::from_fn(|i| ScreenRect::new(20.0 + (i as f32) * step, top_y, slot_w, slot_h))
}

/// Loads `UI/selchar.txt` showcase equipment & `UI/chardesc*.txt` lines for the 4 character classes.
#[must_use]
pub fn load_create_class_assets(vfs: &AssetVfs) -> ([CharSlotPreview; MAX_CHAR_SLOTS], [Vec<Vec<u8>>; MAX_CHAR_SLOTS]) {
    let mut gear = DEFAULT_SAMPLE_CLASS_GEAR;
    if let Ok(raw) = vfs.read("UI/selchar.txt") {
        let text = String::from_utf8_lossy(&raw);
        for (dst, line) in gear.iter_mut().zip(text.lines().filter(|l| !l.trim().is_empty())) {
            let nums: Vec<i16> = line
                .split([',', ' ', '\t'])
                .filter(|t| !t.is_empty())
                .filter_map(|t| t.parse::<i16>().ok())
                .collect();
            if nums.len() >= 7 {
                dst.copy_from_slice(&nums[..7]);
            }
        }
    }
    let samples = core::array::from_fn(|cls| build_sample_slot_preview(cls, gear[cls]));
    let descs = core::array::from_fn(|cls| {
        vfs.read(CLASS_DESC_PATHS[cls]).map_or_else(
            |_| Vec::new(),
            |b| {
                b.split(|&c| c == b'\n')
                    .map(|l| l.strip_suffix(b"\r").unwrap_or(l).to_vec())
                    .filter(|l| !l.is_empty())
                    .collect()
            },
        )
    });
    (samples, descs)
}

fn build_sample_slot_preview(
    class_idx: usize,
    [face, helm, body, mantua, right, left, sanc]: [i16; 7],
) -> CharSlotPreview {
    const CLASS_NAMES: [&[u8]; 4] = [b"TransKnight", b"Foema", b"BeastMaster", b"Huntress"];
    let mk_it = |idx: i16, eff_sanc: i16| {
        if idx <= 0 {
            return Item::empty();
        }
        let mut it = Item::empty();
        it.index = idx;
        if eff_sanc > 0 {
            it.effects[0] = BonusEffect {
                effect: 43,
                value: eff_sanc.clamp(0, 15) as u8,
            };
        }
        it
    };
    let mut p = CharSlotPreview {
        occupied: true,
        class_index: class_idx,
        score: Score {
            hp: 100,
            max_hp: 100,
            con_stat: i16::from(CREATE_CLASS_STATS[class_idx].0[3]),
            ..Score::default()
        },
        ..CharSlotPreview::default()
    };
    let nm = CLASS_NAMES[class_idx % 4];
    p.name[..nm.len()].copy_from_slice(nm);
    // Match `TMSelectCharScene.cpp:280, 314`: `Sanc0` (`Face`) is always `0`, and bare hair (`helm <= 49`) stays unrefined.
    let helm_sanc = if helm > 49 { sanc } else { 0 };
    (p.equip[0], p.equip[1], p.equip[6], p.equip[7], p.equip[15]) = (
        mk_it(face, 0),
        mk_it(helm, helm_sanc),
        mk_it(left, sanc),
        mk_it(right, sanc),
        mk_it(mantua, sanc),
    );
    for slot in &mut p.equip[2..6] {
        *slot = mk_it(body, sanc);
    }
    p
}

pub(crate) fn populate_selected_char_widgets(widgets: &mut WidgetArena, info: &CharSlotPreview, strdef: &StrDefTable) {
    let cls_msg = if info.is_celestial_or_above {
        294
    } else {
        121 + (info.class_index as u16)
    };
    let _ = widgets.set_text_bytes(TEXT_CHAR_NAME, info.name_bytes());
    let _ = widgets.set_text_bytes(TEXT_CHAR_CLASS, strdef.get_bytes(cls_msg));
    let sc = &info.score;
    let tier = if info.is_celestial_or_above { 3 } else { 1 };
    let next_exp =
        tmclient_ui::exp_tables::compute_exp_hud(i32::from(sc.level), tier, info.exp, 0, false).next_level_exp;
    for (id, v) in [
        (1289, i64::from(info.display_level())),
        (1316, i64::from(sc.str_stat)),
        (1317, i64::from(sc.int_stat)),
        (1318, i64::from(sc.dex_stat)),
        (1319, i64::from(sc.con_stat)),
        (1321, i64::from(sc.special[0])),
        (1322, i64::from(sc.special[1])),
        (1323, i64::from(sc.special[2])),
        (1324, i64::from(sc.special[3])),
    ] {
        let _ = widgets.set_text_bytes(id, v.to_string().as_bytes());
    }
    // `D1-18`: comma-formatted Coin (`1313`), Exp (`1314`), and NextExp (`1315`).
    for (id, v) in [(1313, i64::from(info.coin)), (1314, info.exp), (1315, next_exp)] {
        let _ = widgets.set_text_bytes(id, format_i64_commas(v).as_bytes());
    }
    // `TMSelectCharScene.cpp:190-196, 1073-1099`: update the 4 mastery lineage labels (`m_pSp1Caption..4`)
    // for the selected character's class (`TK: 242..245`, `FM: 246..249`, `BM: 250..253`, `HT: 254..257`).
    let sp_base = 242_u16 + 4 * (info.class_index.min(3) as u16);
    for (k, cid) in [5648_i32, 5649, 5650, 5651].into_iter().enumerate() {
        let lbl = strdef.get_bytes(sp_base + (k as u16));
        if !lbl.is_empty() {
            let _ = widgets.set_text_bytes(cid, lbl);
        }
    }
    // `D1-18` (`TMSelectCharScene.cpp:1029-1040`): Guild ID if present, else `Equip[0].ef[1]` citizenship (empty if 0).
    let g_val = info.guild & 0x7FFF;
    let citizen = info.equip[0].effects[1].value;
    let g_txt = if g_val > 0 {
        g_val.to_string()
    } else if citizen > 0 {
        citizen.to_string()
    } else {
        String::new()
    };
    let _ = widgets.set_text_bytes(1312, g_txt.as_bytes());
    let town_msg = match (info.home_town_x / 128, info.home_town_y / 128) {
        (19 | 20, 13) => 126_u16,
        (19, 15) => 173,
        (28, 24) => 321,
        (8, 13) => 127,
        _ => 125,
    };
    let town_bytes = strdef.get_bytes(town_msg);
    let town_name = if town_bytes.is_empty() {
        "Armia".to_string()
    } else {
        crate::bootstrap::cp1252_to_string(town_bytes)
    };
    let loc_txt = format!("{town_name} [{},{}]", info.home_town_x, info.home_town_y);
    let _ = widgets.set_text_bytes(1296, &crate::ui_render::utf8_to_cp1252(&loc_txt));
    let m = info.equip[15].index;
    let flag_tex =
        tmclient_scene::select_char_fsm::resolve_kingdom_flag_texture(m > 0, m.max(0) as u16, info.equip[1].index);
    let flag = flag_tex.is_some();
    if let Some(tid) = flag_tex
        && let Some(n) = widgets.get_mut(PANEL_KINGDOM_FLAG)
    {
        n.texture_set = i32::from(tid);
    }
    let _ = widgets.set_visible(PANEL_KINGDOM_FLAG, flag);
    let _ = widgets.set_visible(5684, !flag);
    let _ = widgets.set_visible(PANEL_CHAR_INFO, true);
    let _ = widgets.set_visible(BTN_OPEN_DELETE, true);
}

fn format_i64_commas(v: i64) -> String {
    let neg = v < 0;
    let digits = v.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + usize::from(neg));
    if neg {
        out.push('-');
    }
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn parse_chardesc_line(raw: &[u8]) -> (u32, &[u8]) {
    if raw.len() >= 7
        && raw[6] == b' '
        && let Ok(hex_str) = core::str::from_utf8(&raw[..6])
        && let Ok(rgb) = u32::from_str_radix(hex_str, 16)
    {
        return (0xFF00_0000 | rgb, &raw[7..]);
    }
    (0xFFE6_E6E6, raw)
}

fn reflow_chardesc_paragraphs(desc_lines: &[Vec<u8>], max_chars: usize) -> Vec<ListRowItem> {
    let mut groups: Vec<(u32, Vec<Vec<u8>>)> = Vec::new();
    for raw in desc_lines {
        let (col, txt) = parse_chardesc_line(raw);
        let words: Vec<Vec<u8>> = txt
            .split(|&b| b == b' ' || b == b'\t')
            .filter(|w| !w.is_empty())
            .map(<[u8]>::to_vec)
            .collect();
        if words.is_empty() {
            continue;
        }
        if let Some(last) = groups.last_mut()
            && last.0 == col
        {
            last.1.extend(words);
        } else {
            groups.push((col, words));
        }
    }
    let mut rows = Vec::with_capacity(12);
    for (col, words) in groups {
        let mut cur = Vec::with_capacity(max_chars);
        for w in words {
            let sep = usize::from(!cur.is_empty());
            if cur.len() + sep + w.len() > max_chars && !cur.is_empty() {
                rows.push(ListRowItem::plain(&cur, col));
                cur.clear();
            }
            if !cur.is_empty() {
                cur.push(b' ');
            }
            cur.extend_from_slice(&w);
        }
        if !cur.is_empty() {
            rows.push(ListRowItem::plain(&cur, col));
        }
    }
    rows
}

pub(crate) fn apply_class_stats_to_widgets(
    widgets: &mut WidgetArena,
    class_idx: usize,
    strdef: &StrDefTable,
    desc_lines: &[Vec<u8>],
) {
    let ([s, i, d, c], _) = CREATE_CLASS_STATS[class_idx];
    let lbl = strdef.get_bytes(121 + (class_idx as u16));
    let fb = format!("CLASS-{class_idx} {s}/{i}/{d}/{c}");
    let _ = widgets.set_text_bytes(5666, if lbl.is_empty() { fb.as_bytes() } else { lbl });
    for (tid, bar_id, val) in [(1562, 5667, s), (1563, 5668, i), (1564, 5669, d), (1565, 5670, c)] {
        let _ = widgets.set_text_bytes(tid, val.to_string().as_bytes());
        if let Some(bar) = widgets.get_mut(bar_id) {
            bar.local_rect.width = f32::from(val) * 10.0;
        }
    }
    if !desc_lines.is_empty() {
        // Reflow `UI/chardesc*.txt` into clean 34-char lines so all 4 class descriptions fit inside
        // listbox `5671` (`226x160`, 12 rows) with zero right-edge overflow, truncation, or orphan words.
        let rows = reflow_chardesc_paragraphs(desc_lines, 34);
        let _ = widgets.set_list_rows(5671, rows);
    }
}

/// Emits projected 2D character name & level plaques above each 3D pedestal (`TMHuman::LabelPosition`),
/// inserted *before* 2D UI panels so dialogs/modals always composite cleanly on top of plaques.
pub(crate) fn emit_projected_char_plaques(
    scene: &SelectCharScene,
    previews: &[SlotPreview3DDescriptor; MAX_CHAR_SLOTS],
    out: &mut Vec<UiDrawPrimitive>,
) {
    if scene.widgets.get(BTN_CHAR_SLOT_BASE).is_some() {
        return;
    }
    let (slots, solo_focus) = if scene.in_create_mode {
        let focus = scene
            .widgets
            .get(PANEL_CREATE_CHAR)
            .is_some_and(|n| n.visible)
            .then_some(scene.creation_class)
            .flatten();
        (&scene.sample_slots, focus)
    } else {
        let focus = scene
            .widgets
            .get(PANEL_CHAR_INFO)
            .is_some_and(|n| n.visible)
            .then_some(scene.selected_slot)
            .flatten();
        (&scene.account.slots, focus)
    };
    for (idx, (desc, slot)) in previews.iter().zip(slots.iter()).enumerate() {
        if !slot.occupied || desc.viewport.width <= 1.0 || solo_focus.is_some_and(|f| f != idx) {
            continue;
        }
        let sel = if scene.in_create_mode {
            scene.creation_class == Some(idx)
        } else {
            scene.selected_slot == Some(idx)
        };
        let text_cp1252 = if scene.in_create_mode {
            trim_nul_bytes(&slot.name).to_vec()
        } else {
            let mut s = trim_nul_bytes(&slot.name).to_vec();
            s.extend_from_slice(format!("  Lv.{}", slot.display_level()).as_bytes());
            s
        };
        let pw = ((text_cp1252.len() as f32) * 7.2 + 18.0).clamp(88.0, 156.0);
        let px = desc.viewport.x + (desc.viewport.width - pw) * 0.5;
        let py = (desc.viewport.y - 24.0).max(8.0);
        let plate = ScreenRect::new(px, py, pw, 20.0);
        let bg = if sel {
            0xCC24_426E
        } else if desc.hovered {
            0xBB1E_304C
        } else {
            0x990E_121A
        };
        out.push(UiDrawPrimitive::SolidRect {
            dst_rect: plate,
            color_argb: bg,
        });
        out.push(UiDrawPrimitive::TextLabel {
            dst_rect: ScreenRect::new(plate.x, plate.y + 3.0, plate.width, 15.0),
            text_cp1252,
            color_argb: if sel || desc.hovered { 0xFFFF_EE88 } else { 0xFFE8_EEF8 },
            shadow: true,
            align: TextAlign::Center,
            check_zero: false,
        });
    }
}

pub(crate) fn emit_selchar_overlays(scene: &SelectCharScene, vp_wh: [u32; 2], out: &mut Vec<UiDrawPrimitive>) {
    let vw = vp_wh[0].max(640) as f32;
    if !scene.status_message_cp1252.is_empty() && scene.widgets.get(5638).is_none() {
        let r = ScreenRect::new((vw - 440.0) * 0.5, 16.0, 440.0, 24.0);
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
}
