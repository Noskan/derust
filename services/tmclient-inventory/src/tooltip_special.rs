//! Special tooltip renderers (`TooltipPanel`, `AutoSellShowPrice`, `MixHelp`, `Capsule 3443`, `Sealed 3444`).

use tmclient_common::basedef_help::{HELP_LINES_PER_BLOCK, RawMixHelpView};
use tmclient_common::types::{Item, ItemListEntry, MAX_ITEMLIST};

use crate::cp1252_fmt::{DEFAULT_PARAM_MSG_INDICES, FmtArg, InlineText, MessageTableView, c_snprintf};
use crate::grid_bits::GridKind;
use crate::wire_packets::{OPCODE_REQ_CAPSULE_INFO, encode_msg_standard_parm};

/// Single CP1252 text + `0xAARRGGBB` color line on the 14-line tooltip panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooltipLine {
    /// Raw CP1252 text bytes.
    pub text: InlineText,
    /// `0xAARRGGBB` vertex font color.
    pub color: u32,
}

impl Default for TooltipLine {
    fn default() -> Self {
        Self {
            text: InlineText::new(),
            color: 0xFFFF_FFFF,
        }
    }
}

/// Persistent 14-line tooltip panel state (`m_pDescNameText`, `m_pParamText[14]`, `m_szParamString[49]`).
#[derive(Clone, Debug)]
pub struct TooltipPanel {
    /// Header item name line (`m_pDescNameText`).
    pub name: TooltipLine,
    /// Parameter lines `0..14` (`m_pParamText[14]`).
    pub params: [TooltipLine; 14],
    /// Stateful `m_szParamString[49]` message indices (`23..=26` vary by last `nClassType`).
    pub param_msg_indices: [usize; 49],
    /// Last Nightmare timer refresh tick (`m_dwNightmareTime`).
    pub nightmare_time: u32,
    /// Last `"nig"` whisper query tick (`m_dwLastNightmareTime`).
    pub last_nightmare_time: u32,
    /// Cached Nightmare clock `[wHour, wMonth, wSecond]`.
    pub nightmare_hms: [u16; 3],
}

impl Default for TooltipPanel {
    fn default() -> Self {
        Self {
            name: TooltipLine::default(),
            params: [TooltipLine::default(); 14],
            param_msg_indices: DEFAULT_PARAM_MSG_INDICES,
            nightmare_time: 0,
            last_nightmare_time: 0,
            nightmare_hms: [0; 3],
        }
    }
}

impl TooltipPanel {
    /// Updates `param_msg_indices[23..=26]` according to `EF_CLASS` bitmask (`SGrid_Tooltip.cpp:521-555`).
    pub fn update_class_param_labels(&mut self, class_type: i32) {
        if (class_type & 1) != 0 {
            self.param_msg_indices[23..=26].copy_from_slice(&[106, 107, 108, 109]);
        } else if (class_type & 2) != 0 {
            self.param_msg_indices[23..=26].copy_from_slice(&[106, 110, 111, 112]);
        } else if (class_type & 4) != 0 {
            self.param_msg_indices[23..=26].copy_from_slice(&[106, 113, 114, 115]);
        } else if (class_type & 8) != 0 {
            self.param_msg_indices[23..=26].copy_from_slice(&[106, 133, 134, 135]);
        }
        if class_type == 255 {
            self.param_msg_indices[23..=26].copy_from_slice(&[95, 96, 97, 98]);
        }
    }
}

/// Decoded capsule character record (`MSG_CAPSULEINFO`, `g_pObjectManager->m_stCapsuleInfo[12]`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CapsuleInfo {
    pub c_index: u32,
    pub class: i16,
    pub level: i16,
    pub s_str: i16,
    pub s_int: i16,
    pub s_dex: i16,
    pub s_con: i16,
    pub skill: [i16; 9],
    pub quest: i16,
}

/// Formats auto-trade gold strings (`SGridControl::AutoSellShowPrice`, `SGrid_Trade.cpp:1268-1319`).
///
/// # Examples
/// ```
/// use tmclient_inventory::cp1252_fmt::MessageTableView;
/// use tmclient_inventory::grid_bits::GridKind;
/// use tmclient_inventory::tooltip_special::format_auto_sell_price;
///
/// let mut raw = vec![0u8; 2000 * 128];
/// raw[282 * 128..282 * 128 + 5].copy_from_slice(b"%dBi\0");
/// raw[283 * 128..283 * 128 + 7].copy_from_slice(b"%d0000\0");
/// raw[284 * 128..284 * 128 + 5].copy_from_slice(b"Gold\0");
/// let msgs = MessageTableView::new(&raw);
/// let s = format_auto_sell_price(GridKind::TradeMy2, 50_000, &msgs).unwrap();
/// assert_eq!(s.as_bytes(), b"50000 Gold");
/// ```
#[must_use]
pub fn format_auto_sell_price(
    grid_kind: GridKind,
    trade_money: i32,
    msgs: &MessageTableView<'_>,
) -> Option<InlineText> {
    if !matches!(grid_kind, GridKind::TradeMy2 | GridKind::TradeOp) {
        return None;
    }
    let rem = trade_money % 10_000;
    let mid = (trade_money / 10_000) % 10_000;
    let top = trade_money / 100_000_000;

    let mut p2 = InlineText::new();
    c_snprintf(&mut p2, b"%d", &[FmtArg::Int(rem)]);
    let mut p3 = InlineText::new();
    c_snprintf(&mut p3, msgs.get(283), &[FmtArg::Int(mid)]);
    let mut p4 = InlineText::new();
    c_snprintf(&mut p4, msgs.get(282), &[FmtArg::Int(top)]);
    let gold = msgs.get(284);

    let mut out = InlineText::new();
    if rem <= 0 {
        if mid <= 0 {
            if top > 0 {
                c_snprintf(&mut out, b"%s %s", &[FmtArg::Bytes(p4.as_bytes()), FmtArg::Bytes(gold)]);
            }
        } else if top <= 0 {
            c_snprintf(&mut out, b"%s %s", &[FmtArg::Bytes(p3.as_bytes()), FmtArg::Bytes(gold)]);
        } else {
            c_snprintf(
                &mut out,
                b"%s %s %s",
                &[
                    FmtArg::Bytes(p4.as_bytes()),
                    FmtArg::Bytes(p3.as_bytes()),
                    FmtArg::Bytes(gold),
                ],
            );
        }
    } else if mid <= 0 {
        if top <= 0 {
            c_snprintf(&mut out, b"%s %s", &[FmtArg::Bytes(p2.as_bytes()), FmtArg::Bytes(gold)]);
        } else {
            c_snprintf(
                &mut out,
                b"%s %s %s ",
                &[
                    FmtArg::Bytes(p4.as_bytes()),
                    FmtArg::Bytes(p2.as_bytes()),
                    FmtArg::Bytes(gold),
                ],
            );
        }
    } else if top <= 0 {
        c_snprintf(
            &mut out,
            b"%s %s%s",
            &[
                FmtArg::Bytes(p3.as_bytes()),
                FmtArg::Bytes(p2.as_bytes()),
                FmtArg::Bytes(gold),
            ],
        );
    } else {
        c_snprintf(
            &mut out,
            b"%s %s %s %s",
            &[
                FmtArg::Bytes(p4.as_bytes()),
                FmtArg::Bytes(p3.as_bytes()),
                FmtArg::Bytes(p2.as_bytes()),
                FmtArg::Bytes(gold),
            ],
        );
    }
    Some(out)
}

/// Renders virtual `MixHelp` items (`10000..11500`, `SGrid_Tooltip.cpp:223-249`).
pub fn render_mix_help_tooltip(panel: &mut TooltipPanel, idx: usize, mix_help: RawMixHelpView<'_>) {
    const BLANK33: &[u8] = b"                                 ";
    panel.name.text.set_bytes(mix_help.name_slice(idx));
    panel.name.color = 0xFFAA_AAFF;
    panel.params[0].text.set_bytes(BLANK33);
    panel.params[1].text.set_bytes(BLANK33);
    if mix_help.color_at(idx, 0) != 0 {
        for (i, param) in panel.params.iter_mut().enumerate().take(HELP_LINES_PER_BLOCK) {
            let line = mix_help.help_slice(idx, i);
            if !line.is_empty() {
                param.color = mix_help.color_at(idx, i);
                param.text.set_bytes(line);
            } else {
                param.text.set_bytes(BLANK33);
            }
        }
    }
}

/// Renders character capsule (`3443` with `stEffect[0].cEffect == 59`).
#[allow(clippy::too_many_arguments)]
pub fn render_capsule_tooltip(
    panel: &mut TooltipPanel,
    item: &Item,
    need_update: bool,
    capsules: &[CapsuleInfo],
    grid_kind: GridKind,
    trade_money: i32,
    my_human_id: u16,
    items: &[ItemListEntry],
    msgs: &MessageTableView<'_>,
    out_packets: &mut Vec<Vec<u8>>,
) {
    let cap_idx = i32::from(item.effects[1].value) + (i32::from(item.effects[0].value) << 8);
    let found = capsules.iter().take(12).position(|c| c.c_index == cap_idx as u32);
    if let Some(slot) = found {
        if need_update {
            let cap = &capsules[slot];
            let raw_cls = i32::from(cap.class);
            let (cls, vis_cls) = if raw_cls % 10 > 5 {
                (raw_cls % 10 - 6, raw_cls / 10)
            } else {
                (raw_cls / 10, -1)
            };
            panel.name.text.set_bytes(items.get(3443).map_or(b"", |e| &e.name));
            panel.name.color = 0xFFFF_FFAA;

            let cls_msg = msgs.get((cls + 121).max(0) as usize);
            if vis_cls >= 0 {
                let vis_msg = msgs.get((vis_cls + 121).max(0) as usize);
                c_snprintf(
                    &mut panel.params[0].text,
                    b"%s : %s[%s]",
                    &[
                        FmtArg::Bytes(msgs.get(73)),
                        FmtArg::Bytes(cls_msg),
                        FmtArg::Bytes(vis_msg),
                    ],
                );
            } else {
                c_snprintf(
                    &mut panel.params[0].text,
                    b"%s : %s",
                    &[FmtArg::Bytes(msgs.get(73)), FmtArg::Bytes(cls_msg)],
                );
            }
            panel.params[0].color = 0xFFAA_FFFF;

            let stats = [
                (167usize, i32::from(cap.level) + 1),
                (100, i32::from(cap.s_str)),
                (101, i32::from(cap.s_int)),
                (102, i32::from(cap.s_dex)),
                (103, i32::from(cap.s_con)),
            ];
            for (offset, (m_idx, val)) in stats.into_iter().enumerate() {
                c_snprintf(
                    &mut panel.params[1 + offset].text,
                    b"%s : %d",
                    &[FmtArg::Bytes(msgs.get(m_idx)), FmtArg::Int(val)],
                );
                panel.params[1 + offset].color = 0xFFFF_FFFF;
            }

            for g in 0..3 {
                let line = &mut panel.params[6 + g];
                line.text.clear();
                for k in 0..3 {
                    if k > 0 {
                        line.text.push_byte(b' ');
                    }
                    let sk = i32::from(cap.skill[g * 3 + k]);
                    if sk > 0
                        && sk < 110
                        && let Some(ent) = items.get((sk + 5000) as usize)
                    {
                        line.text.push_bytes(&ent.name);
                    }
                }
                line.color = 0xFFFF_BBFF;
            }

            let q = i32::from(cap.quest);
            let mut nq = 0;
            if (q & 1) != 0 {
                nq = 1;
            }
            if (q & 0x11) != 0 {
                nq = 2;
            }
            if (q & 0x111) != 0 {
                nq = 3;
            }
            if (q & 0x1111) != 0 {
                nq = 4;
            }
            c_snprintf(
                &mut panel.params[9].text,
                b"%s : %d",
                &[FmtArg::Bytes(msgs.get(358)), FmtArg::Int(nq)],
            );
            panel.params[9].color = 0xFFFF_FFFF;
        }
    } else if need_update {
        out_packets.push(encode_msg_standard_parm(0, OPCODE_REQ_CAPSULE_INFO, my_human_id, cap_idx).to_vec());
    }

    if let Some(price) = format_auto_sell_price(grid_kind, trade_money, msgs) {
        panel.params[13].text = price;
    }
}

/// Renders sealed item `3444` (`SGrid_Tooltip.cpp:324-397`), returning `true` when `nItemId != 0`.
#[allow(clippy::too_many_arguments)]
pub fn render_sealed_3444_tooltip(
    panel: &mut TooltipPanel,
    item: &Item,
    is_mp: i32,
    tax: i32,
    grid_kind: GridKind,
    trade_money: i32,
    items: &[ItemListEntry],
    msgs: &MessageTableView<'_>,
) -> bool {
    let item_id = usize::from(item.effects[1].value) + (usize::from(item.effects[0].value) << 8);
    if item_id == 0 {
        return false;
    }
    panel.name.text.set_bytes(items.get(3444).map_or(b"", |e| &e.name));
    panel.name.color = 0xFFFF_FFAA;

    panel.params[0]
        .text
        .set_bytes(items.get(item_id).map_or(b"", |e| &e.name));
    panel.params[0].color = 0xFFFF_BBFF;
    for param in &mut panel.params[1..14] {
        param.text.clear();
        param.color = 0xFFFF_BBFF;
    }

    let n_price = if item_id < MAX_ITEMLIST && item_id < items.len() {
        items[item_id].price
    } else {
        0
    };
    let mut base = InlineText::new();
    let mut full = InlineText::new();
    if matches!(item_id, 4010 | 4011 | 4026..=4029) {
        c_snprintf(&mut base, msgs.get(57), &[FmtArg::Int(n_price + n_price / 100)]);
        c_snprintf(
            &mut full,
            b"%s (%s:%d%%)",
            &[
                FmtArg::Bytes(base.as_bytes()),
                FmtArg::Bytes(msgs.get(146)),
                FmtArg::Int(1),
            ],
        );
    } else {
        let final_tax = (n_price as f32) * ((tax as f32) / 100.0);
        if is_mp == 2 {
            c_snprintf(&mut full, msgs.get(487), &[FmtArg::Int(n_price)]);
        } else if is_mp == 1 {
            c_snprintf(&mut full, msgs.get(385), &[FmtArg::Int(n_price)]);
        } else {
            c_snprintf(&mut base, msgs.get(57), &[FmtArg::Int(n_price + (final_tax as i32))]);
            c_snprintf(
                &mut full,
                b"%s (%s:%d%%)",
                &[
                    FmtArg::Bytes(base.as_bytes()),
                    FmtArg::Bytes(msgs.get(146)),
                    FmtArg::Int(tax),
                ],
            );
        }
    }
    panel.params[13].text = full;
    panel.params[13].color = 0xFFFF_FFFF;
    if let Some(price) = format_auto_sell_price(grid_kind, trade_money, msgs) {
        panel.params[13].text = price;
    }
    true
}
