//! Date-expiration lines, `+9` / `+10+` / grade bonuses, `ItemHelp`, and line-13 price footers.

use tmclient_common::basedef_help::{HELP_LINES_PER_BLOCK, RawItemHelpView};
use tmclient_common::effects::EF_POS;
use tmclient_common::item_ability::get_item_ability;
use tmclient_common::item_sanc::{get_item_sanc, get_sanc_eff_value};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{Item, ItemListEntry, MAX_ITEMLIST, SpellEntry};

use crate::cp1252_fmt::{FmtArg, InlineText, MessageTableView, c_snprintf};
use crate::grid_bits::{GridKind, InventoryGrid};
use crate::tooltip_special::{TooltipPanel, format_auto_sell_price};

const EF_DATE_CODE: u8 = 106;
const EF_HOUR_CODE: u8 = 107;
const EF_MIN_CODE: u8 = 108;
const EF_YEAR_CODE: u8 = 109;
const EF_MONTH_CODE: u8 = 110;

/// Formats expiration `EF_YEAR/EF_MONTH/EF_DATE` line (`SGrid_Tooltip.cpp:870-894, 990-1014`).
pub fn render_ymd_line(
    panel: &mut TooltipPanel,
    line_id: &mut usize,
    item: &Item,
    server_time: u32,
    msgs: &MessageTableView<'_>,
) {
    let mut date = 0u8;
    let mut year = 0u8;
    let mut month = 0u8;
    for eff in &item.effects {
        match eff.effect {
            EF_DATE_CODE => date = eff.value,
            EF_YEAR_CODE => year = eff.value,
            EF_MONTH_CODE => month = eff.value,
            _ => {}
        }
    }
    let mut fd = InlineText::new();
    let mut fy = InlineText::new();
    let mut fm = InlineText::new();
    if date != 0 {
        c_snprintf(&mut fd, msgs.get(291), &[FmtArg::Int(i32::from(date))]);
    }
    if year != 0 {
        c_snprintf(&mut fy, msgs.get(297), &[FmtArg::Int(i32::from(year) + 2000)]);
    }
    if month != 0 {
        c_snprintf(&mut fm, msgs.get(296), &[FmtArg::Int(i32::from(month))]);
    }
    let mut tt = InlineText::new();
    c_snprintf(&mut tt, msgs.get(298), &[FmtArg::Int(0)]);
    c_snprintf(
        &mut panel.params[*line_id].text,
        b"%s %s %s %s 0%s",
        &[
            FmtArg::Bytes(msgs.get(299)),
            FmtArg::Bytes(fy.as_bytes()),
            FmtArg::Bytes(fm.as_bytes()),
            FmtArg::Bytes(fd.as_bytes()),
            FmtArg::Bytes(tt.as_bytes()),
        ],
    );
    panel.nightmare_time = server_time;
    panel.params[*line_id].color = 0xFFFF_FFAA;
    *line_id += 1;
}

/// Formats `EF_DATE/EF_HOUR/EF_MIN` fairy/costume line (`3900..3980`, `SGrid_Tooltip.cpp:908-954`).
pub fn render_dhm_line(panel: &mut TooltipPanel, line_id: &mut usize, item: &Item, msgs: &MessageTableView<'_>) {
    let mut date = 0u8;
    let mut hour = 0u8;
    let mut min = 0u8;
    for eff in &item.effects {
        match eff.effect {
            EF_DATE_CODE => date = eff.value,
            EF_HOUR_CODE => hour = eff.value,
            EF_MIN_CODE => min = eff.value,
            _ => {}
        }
    }
    let mut fd = InlineText::new();
    let mut fh = InlineText::new();
    let mut fm = InlineText::new();
    if date != 0 {
        c_snprintf(&mut fd, msgs.get(291), &[FmtArg::Int(i32::from(date))]);
    }
    if hour != 0 {
        c_snprintf(&mut fh, msgs.get(292), &[FmtArg::Int(i32::from(hour))]);
    }
    if min != 0 {
        c_snprintf(&mut fm, msgs.get(293), &[FmtArg::Int(i32::from(min))]);
    }
    c_snprintf(
        &mut panel.params[*line_id].text,
        b"%s %s %s",
        &[
            FmtArg::Bytes(fd.as_bytes()),
            FmtArg::Bytes(fh.as_bytes()),
            FmtArg::Bytes(fm.as_bytes()),
        ],
    );
    panel.params[*line_id].color = 0xFFFF_FFAA;
    *line_id += 1;
}

/// Appends `+9` bonus, PvP (`56/57`), grade/`+10+` lines, and `ItemHelp` (`SGrid_Tooltip.cpp:1371-1538`).
#[allow(clippy::too_many_arguments)]
pub fn render_sanc9_pvp_grade_and_help(
    panel: &mut TooltipPanel,
    line_id: &mut usize,
    is_default_equip_branch: bool,
    item: &Item,
    n_sanc: i32,
    items: &[ItemListEntry],
    soa: Option<&ItemTableSoA>,
    item_help: RawItemHelpView<'_>,
    msgs: &MessageTableView<'_>,
) {
    let get_ab =
        |ty: i8| -> i32 { soa.map_or_else(|| get_item_ability(items, item, ty), |s| s.get_item_ability(item, ty)) };
    let idx = item.index.max(0) as usize;
    let in_items = item.index >= 0 && idx < MAX_ITEMLIST && idx < items.len();

    if is_default_equip_branch && *line_id < 13 && get_item_sanc(item) >= 9 {
        let n_pos = get_ab(EF_POS);
        let n_unique = if in_items { i32::from(items[idx].unique) } else { 0 };
        if matches!(n_pos, 4 | 8 | 128) {
            c_snprintf(
                &mut panel.params[*line_id].text,
                b"%s : 25",
                &[FmtArg::Bytes(msgs.get(80))],
            );
            panel.params[*line_id].color = 0xFF88_AAFF;
            *line_id += 1;
        } else if n_pos == 16 {
            c_snprintf(
                &mut panel.params[*line_id].text,
                b"%s : 1",
                &[FmtArg::Bytes(msgs.get(151))],
            );
            panel.params[*line_id].color = 0xFF88_AAFF;
            *line_id += 1;
        } else if n_pos == 64 || n_pos == 192 {
            if n_unique == 47 || n_unique == 44 {
                c_snprintf(
                    &mut panel.params[*line_id].text,
                    b"%s : 8%%",
                    &[FmtArg::Bytes(msgs.get(104))],
                );
            } else {
                c_snprintf(
                    &mut panel.params[*line_id].text,
                    b"%s : 40",
                    &[FmtArg::Bytes(msgs.get(79))],
                );
            }
            panel.params[*line_id].color = 0xFF88_AAFF;
            *line_id += 1;
        }
    }

    let h56 = get_ab(56);
    if h56 > 0 && *line_id < 14 {
        c_snprintf(
            &mut panel.params[*line_id].text,
            msgs.get(439),
            &[FmtArg::Int(h56 / 10), FmtArg::Int(h56 % 10)],
        );
        panel.params[*line_id].color = 0x0FFF_FF00;
        *line_id += 1;
    }
    let h57 = get_ab(57);
    if h57 > 0 && *line_id < 14 {
        c_snprintf(
            &mut panel.params[*line_id].text,
            msgs.get(440),
            &[FmtArg::Int(h57 / 10), FmtArg::Int(h57 % 10)],
        );
        panel.params[*line_id].color = 0x0FFF_FF00;
        *line_id += 1;
    }

    let n_grade = if in_items { i32::from(items[idx].grade) } else { 0 };
    if ((5..=10).contains(&n_grade) || (20..=22).contains(&n_grade) || (24..=26).contains(&n_grade) || n_sanc >= 10)
        && *line_id < 14
    {
        let mut desc = InlineText::new();
        if n_sanc >= 10 {
            let sanc_calc = (get_sanc_eff_value(item) - 230) % 4;
            let mult = if (5..=8).contains(&n_grade) { 2 } else { 1 };
            let sanc = (n_sanc - 9).max(0);
            match sanc_calc {
                0 => c_snprintf(&mut desc, msgs.get(195), &[FmtArg::Int(8 * mult)]),
                1 => c_snprintf(
                    &mut desc,
                    b"%s : %d",
                    &[FmtArg::Bytes(msgs.get(196)), FmtArg::Int(mult * 40 * sanc)],
                ),
                2 => c_snprintf(&mut desc, msgs.get(197), &[FmtArg::Int(2 * mult)]),
                3 => c_snprintf(
                    &mut desc,
                    b"%s : %d",
                    &[FmtArg::Bytes(msgs.get(198)), FmtArg::Int(mult * 40 * sanc)],
                ),
                _ => {}
            }
        } else {
            match n_grade {
                5 => c_snprintf(&mut desc, msgs.get(195), &[FmtArg::Int(8)]),
                6 => c_snprintf(&mut desc, b"%s : %d", &[FmtArg::Bytes(msgs.get(196)), FmtArg::Int(40)]),
                7 => c_snprintf(&mut desc, msgs.get(197), &[FmtArg::Int(2)]),
                8 => c_snprintf(&mut desc, b"%s : %d", &[FmtArg::Bytes(msgs.get(198)), FmtArg::Int(40)]),
                _ => {}
            }
        }
        let sc = if n_grade >= 26 {
            40
        } else if n_grade >= 23 {
            30
        } else if n_grade >= 20 {
            15
        } else {
            10
        };
        let other = if n_sanc >= 9 { sc } else { n_sanc * sc / 10 };
        let tot = other + sc;
        match n_grade {
            9 | 20 | 24 => {
                c_snprintf(&mut desc, b"%s : %d", &[FmtArg::Bytes(msgs.get(196)), FmtArg::Int(tot)]);
            }
            10 | 21 => {
                c_snprintf(&mut desc, b"%s : %d", &[FmtArg::Bytes(msgs.get(198)), FmtArg::Int(tot)]);
            }
            22 | 25 | 26 => {
                c_snprintf(
                    &mut panel.params[*line_id].text,
                    b"%s : %d",
                    &[FmtArg::Bytes(msgs.get(196)), FmtArg::Int(tot)],
                );
                panel.params[*line_id].color = 0xFF88_AAFF;
                *line_id += 1;
                c_snprintf(&mut desc, b"%s : %d", &[FmtArg::Bytes(msgs.get(198)), FmtArg::Int(tot)]);
            }
            _ => {}
        }
        if *line_id < 14 {
            panel.params[*line_id].text = desc;
            panel.params[*line_id].color = 0xFF88_AAFF;
            *line_id += 1;
        }
    }

    if in_items && item_help.color_at(idx, 0) != 0 {
        let mut help_line = (*line_id).max(2);
        for h_idx in 0..HELP_LINES_PER_BLOCK {
            if help_line >= 13 {
                break;
            }
            let h_str = item_help.help_slice(idx, h_idx);
            if !h_str.is_empty() {
                panel.params[help_line].color = item_help.color_at(idx, h_idx);
                panel.params[help_line].text.set_bytes(h_str);
                help_line += 1;
            } else if *line_id <= 2 {
                help_line += 1;
            }
        }
    }
}

/// Renders line-13 shop/sell/skillpoint/autosell/coupon price footer (`SGrid_Tooltip.cpp:1543-1671`).
#[allow(clippy::too_many_arguments)]
pub fn render_price_footer(
    panel: &mut TooltipPanel,
    grid: &InventoryGrid,
    item: &Item,
    skill_bonus: i16,
    tax: i32,
    is_mp: i32,
    is_undo_shoplist: bool,
    event_coupon_open: bool,
    repurchase_indices: &[i16; 10],
    items: &[ItemListEntry],
    spells: &[SpellEntry],
    msgs: &MessageTableView<'_>,
) {
    let idx = item.index;
    let uidx = idx.max(0) as usize;
    let in_items = idx > 0 && uidx < MAX_ITEMLIST && uidx < items.len();

    if grid.grid_kind != GridKind::Shop {
        match grid.grid_kind {
            GridKind::Sell => {
                let raw_price = if in_items { items[uidx].price } else { 0 };
                let mut p = raw_price;
                if idx != 412 {
                    if idx == 413 {
                        p >>= 3;
                    } else {
                        p = ((p as f32) * 0.25) as i32;
                        if (5001..=10000).contains(&p) {
                            p = 2 * p / 3;
                        } else if p > 10000 {
                            p /= 2;
                        }
                    }
                }
                c_snprintf(&mut panel.params[13].text, msgs.get(58), &[FmtArg::Int(p)]);
                if (idx == 412 || idx == 413) && raw_price == 0 {
                    panel.params[13].text.set_bytes(msgs.get(340));
                }
            }
            GridKind::SkillMaster => {
                let sp_idx = if in_items {
                    items[uidx].index_texture.max(0) as usize
                } else {
                    0
                };
                let sp = spells.get(sp_idx).map_or(0, |s| s.skill_point);
                if sp > i32::from(skill_bonus) {
                    panel.params[13].color = 0xFFFF_0000;
                }
                c_snprintf(&mut panel.params[13].text, msgs.get(59), &[FmtArg::Int(sp)]);
            }
            GridKind::TradeMy2 | GridKind::TradeOp => {
                if let Some(s) = format_auto_sell_price(grid.grid_kind, grid.trade_money, msgs) {
                    panel.params[13].text = s;
                }
            }
            _ => {
                if (666..672).contains(&idx) {
                    let sp = spells.get((idx - 570) as usize).map_or(0, |s| s.skill_point);
                    c_snprintf(&mut panel.params[13].text, msgs.get(59), &[FmtArg::Int(sp)]);
                } else {
                    panel.params[13].text.clear();
                }
            }
        }
        return;
    }

    let item_price = if in_items { items[uidx].price } else { 0 };
    let tax_price = (item_price as f32) * ((tax as f32) / 100.0);
    let mut out = InlineText::new();
    if is_mp == 2 {
        c_snprintf(&mut out, msgs.get(487), &[FmtArg::Int(item_price)]);
    } else if is_mp == 1 {
        c_snprintf(&mut out, msgs.get(385), &[FmtArg::Int(item_price)]);
    } else {
        if is_undo_shoplist {
            for &rep_idx in repurchase_indices {
                if idx == rep_idx {
                    c_snprintf(&mut out, msgs.get(486), &[FmtArg::Int(item_price)]);
                }
            }
        } else if event_coupon_open {
            let coupons = match idx {
                3477 => 10,
                3431 => 5,
                2397 => 1,
                4028 => 100,
                4127 => 50,
                _ => 0,
            };
            let cname = items.get(4906).map_or(b"" as &[u8], |e| &e.name);
            c_snprintf(&mut out, b"%s: %d", &[FmtArg::Bytes(cname), FmtArg::Int(coupons)]);
        } else {
            let mut base = InlineText::new();
            c_snprintf(&mut base, msgs.get(57), &[FmtArg::Int(item_price + (tax_price as i32))]);
            c_snprintf(
                &mut out,
                b"%s (%s:%d%%)",
                &[
                    FmtArg::Bytes(base.as_bytes()),
                    FmtArg::Bytes(msgs.get(146)),
                    FmtArg::Int(tax),
                ],
            );
        }
        if idx == 4998 || idx == 4999 {
            out.clear();
        }
    }
    panel.params[13].text = out;
}
