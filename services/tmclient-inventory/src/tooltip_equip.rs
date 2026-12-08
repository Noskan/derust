//! Equipment, mount, date-item, and static/dynamic `dwEFParam[49]` tooltip body evaluator.

use tmclient_common::effects::{EF_POS, EF_TRANS};
use tmclient_common::item_ability::{
    get_bonus_item_ability, get_bonus_item_ability_nosanc, get_item_ability, get_item_ability_nosanc,
    get_static_item_ability,
};
use tmclient_common::item_color::get_option_color;
use tmclient_common::item_equip::{can_equip_recv_res, can_equip_recv_res_soa};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::tables::EF_PARAM_ORDER;
use tmclient_common::types::{EquipReq, Item, ItemListEntry, Mob};

use crate::cp1252_fmt::{FmtArg, InlineText, MessageTableView, c_snprintf};
use crate::tooltip_special::TooltipPanel;
use crate::tooltip_tail::render_ymd_line;

const fn mount_growth_cap(idx: i16) -> i32 {
    match idx {
        2330 => 25,
        2331 => 35,
        2332 => 45,
        2333 => 55,
        2334 => 65,
        2335 => 75,
        _ => 100,
    }
}

fn format_two_handed_req(
    out: &mut InlineText,
    label: &[u8],
    add: i32,
    item_pos: i32,
    slot_l: usize,
    weapon_type: i32,
    msgs: &MessageTableView<'_>,
) {
    if item_pos != 192 || !(1..=5).contains(&slot_l) || weapon_type % 10 <= 1 {
        c_snprintf(out, b"%s : %d", &[FmtArg::Bytes(label), FmtArg::Int(add + 1)]);
    } else {
        let mult = if weapon_type / 10 == 0 {
            130
        } else if weapon_type / 10 == 6 {
            150
        } else {
            100
        };
        let mut suffix = InlineText::new();
        c_snprintf(&mut suffix, msgs.get(56), &[FmtArg::Int(mult * add / 100 + 1)]);
        c_snprintf(
            out,
            b"%s : %d %s",
            &[
                FmtArg::Bytes(label),
                FmtArg::Int(add + 1),
                FmtArg::Bytes(suffix.as_bytes()),
            ],
        );
    }
}

/// Evaluates static & dynamic `dwEFParam[49]` stats (`SGrid_Tooltip.cpp:965-1370`).
#[allow(clippy::too_many_arguments)]
pub fn render_equipment_body(
    panel: &mut TooltipPanel,
    line_id: &mut usize,
    item: &Item,
    item_pos: i32,
    weapon_type: i32,
    can_equip_color: u32,
    server_time: u32,
    mob: &Mob,
    original_face: i32,
    items: &[ItemListEntry],
    soa: Option<&ItemTableSoA>,
    msgs: &MessageTableView<'_>,
) {
    let idx = item.index;
    if ((3980..=3999).contains(&idx) && idx != 3993 && idx != 3994)
        || (4150..=4189).contains(&idx)
        || (6301..=6400).contains(&idx)
    {
        render_ymd_line(panel, line_id, item, server_time, msgs);
    }

    let mut req = EquipReq::default();
    if let Some(s) = soa {
        let _ = can_equip_recv_res_soa(
            s,
            &mut req,
            item,
            &mob.current_score,
            -1,
            i32::from(mob.equip[0].index),
            &mob.equip,
            original_face,
        );
    } else {
        let _ = can_equip_recv_res(
            items,
            &mut req,
            item,
            &mob.current_score,
            -1,
            i32::from(mob.equip[0].index),
            &mob.equip,
            original_face,
        );
    }

    let get_static = |ty: i8| -> i32 {
        soa.map_or_else(
            || get_static_item_ability(items, item, ty),
            |s| s.get_static_item_ability(item, ty),
        )
    };
    let get_full =
        |ty: i8| -> i32 { soa.map_or_else(|| get_item_ability(items, item, ty), |s| s.get_item_ability(item, ty)) };
    let get_nosanc = |ty: i8| -> i32 {
        soa.map_or_else(
            || get_item_ability_nosanc(items, item, ty),
            |s| s.get_item_ability_nosanc(item, ty),
        )
    };
    let get_bonus = |ty: i8| -> i32 {
        soa.map_or_else(
            || get_bonus_item_ability(items, item, ty),
            |s| s.get_bonus_item_ability(item, ty),
        )
    };

    let n_unique = items.get(idx.max(0) as usize).map_or(0, |e| i32::from(e.unique));

    for (l, &ef_u32) in EF_PARAM_ORDER.iter().enumerate() {
        let add = get_static(ef_u32 as i8);
        let label = msgs.get(panel.param_msg_indices[l]);
        if ef_u32 == 80 && add <= 0 && (2330..=2389).contains(&idx) && *line_id < 14 {
            panel.params[*line_id].text.set_bytes(msgs.get(168));
            panel.params[*line_id].color = 0xFFFF_FFFF;
            *line_id += 1;
        } else if add != 0 && *line_id < 13 {
            if l == 0 {
                let cktrans = get_full(EF_TRANS) == 1 && n_unique > 40;
                if add != 255 && !cktrans && !(4190..=4200).contains(&idx) {
                    c_snprintf(&mut panel.params[*line_id].text, b"%s : ", &[FmtArg::Bytes(label)]);
                    for (mm, &cmsg) in [121usize, 122, 123, 124].iter().enumerate() {
                        if (add & (1 << mm)) == (1 << mm) {
                            panel.params[*line_id].text.push_bytes(msgs.get(cmsg));
                        }
                    }
                    panel.params[*line_id].color = if req.class_ok { 0xFFFF_FFFF } else { 0xFFFF_0000 };
                    *line_id += 1;
                }
            } else if l == 1 {
                format_two_handed_req(
                    &mut panel.params[*line_id].text,
                    label,
                    add,
                    item_pos,
                    l,
                    weapon_type,
                    msgs,
                );
                panel.params[*line_id].color = if req.class_ok { 0xFFFF_FFFF } else { 0xFFFF_0000 };
                *line_id += 1;
            } else if (ef_u32 == 2 && item_pos != 32) || ef_u32 == 3 {
                c_snprintf(
                    &mut panel.params[*line_id].text,
                    b"%s : %d",
                    &[FmtArg::Bytes(label), FmtArg::Int(add)],
                );
                panel.params[*line_id].color = 0xFFFF_FFFF;
                *line_id += 1;
            } else if ef_u32 == 60 {
                c_snprintf(
                    &mut panel.params[*line_id].text,
                    b"%s : %d%%",
                    &[FmtArg::Bytes(label), FmtArg::Int(add)],
                );
                panel.params[*line_id].color = 0xFFFF_FFFF;
                *line_id += 1;
            } else if (ef_u32 != 2 || item_pos != 32) && !matches!(ef_u32, 42 | 53 | 67 | 68) {
                if matches!(ef_u32, 26 | 45 | 46) {
                    c_snprintf(
                        &mut panel.params[*line_id].text,
                        b"%s : %d%%",
                        &[FmtArg::Bytes(label), FmtArg::Int(add)],
                    );
                    panel.params[*line_id].color = 0xFFFF_FFFF;
                    *line_id += 1;
                } else if (64..=66).contains(&ef_u32) {
                    panel.params[*line_id].text.set_bytes(label);
                    panel.params[*line_id].color = 0xFFFF_FF00;
                    *line_id += 1;
                } else if ef_u32 == 81 {
                    if (2360..2390).contains(&idx) || (2960..3000).contains(&idx) {
                        c_snprintf(
                            &mut panel.params[*line_id].text,
                            b"%s : %u",
                            &[FmtArg::Bytes(msgs.get(167)), FmtArg::Uint(add as u32)],
                        );
                    } else {
                        c_snprintf(
                            &mut panel.params[*line_id].text,
                            b"%s : %u/%d",
                            &[
                                FmtArg::Bytes(label),
                                FmtArg::Uint(add as u32),
                                FmtArg::Int(mount_growth_cap(idx)),
                            ],
                        );
                    }
                    panel.params[*line_id].color = 0xFFFF_FFFF;
                    *line_id += 1;
                } else if ef_u32 == 83 {
                    let msanc = get_full(81);
                    c_snprintf(
                        &mut panel.params[*line_id].text,
                        b"%s : %d/%d",
                        &[
                            FmtArg::Bytes(label),
                            FmtArg::Int(add),
                            FmtArg::Int(msanc + mount_growth_cap(idx)),
                        ],
                    );
                    panel.params[*line_id].color = 0xFFFF_FFFF;
                    *line_id += 1;
                } else if ef_u32 == 80 {
                    if add >= 0 {
                        c_snprintf(
                            &mut panel.params[*line_id].text,
                            b"%s : %d",
                            &[FmtArg::Bytes(label), FmtArg::Int(add)],
                        );
                    } else {
                        panel.params[*line_id].text.set_bytes(msgs.get(168));
                    }
                    panel.params[*line_id].color = 0xFFFF_FFFF;
                    *line_id += 1;
                } else if ef_u32 == 40 {
                    c_snprintf(
                        &mut panel.params[*line_id].text,
                        b"%s : %d.%d%%",
                        &[FmtArg::Bytes(label), FmtArg::Int(add / 10), FmtArg::Int(add % 10)],
                    );
                    panel.params[*line_id].color = can_equip_color;
                    *line_id += 1;
                } else if ef_u32 == 84 && (2300..2330).contains(&idx) && add <= 0 {
                    panel.params[*line_id].text.set_bytes(msgs.get(170));
                    panel.params[*line_id].color = 0xFFFF_FFFF;
                    *line_id += 1;
                } else {
                    format_two_handed_req(
                        &mut panel.params[*line_id].text,
                        label,
                        add,
                        item_pos,
                        l,
                        weapon_type,
                        msgs,
                    );
                    panel.params[*line_id].color = match l {
                        2 => {
                            if req.str_ok {
                                0xFFFF_FFFF
                            } else {
                                0xFFFF_0000
                            }
                        }
                        3 => {
                            if req.int_ok {
                                0xFFFF_FFFF
                            } else {
                                0xFFFF_0000
                            }
                        }
                        4 => {
                            if req.dex_ok {
                                0xFFFF_FFFF
                            } else {
                                0xFFFF_0000
                            }
                        }
                        5 => {
                            if req.con_ok {
                                0xFFFF_FFFF
                            } else {
                                0xFFFF_0000
                            }
                        }
                        _ => 0xFFFF_FFFF,
                    };
                    *line_id += 1;
                }
            }
        }
    }

    let n_pos = get_full(EF_POS);
    for (l, &raw_ef) in EF_PARAM_ORDER.iter().enumerate() {
        let ef = match raw_ef {
            45 => 69,
            46 => 70,
            x => x,
        };
        let (val_ab, val_ns) = if ef == 42 || ef == 53 || (n_pos == 32 && ef == 2) {
            (get_full(ef as i8), get_nosanc(ef as i8))
        } else {
            (get_bonus(ef as i8), get_bonus_item_ability_nosanc(item, ef as i8))
        };
        if *line_id < 13 && val_ab != 0 {
            let label = msgs.get(panel.param_msg_indices[l]);
            if raw_ef == 42 {
                if val_ns == val_ab {
                    c_snprintf(
                        &mut panel.params[*line_id].text,
                        b"%s : %d.%d%%",
                        &[FmtArg::Bytes(label), FmtArg::Int(val_ab / 10), FmtArg::Int(val_ab % 10)],
                    );
                } else {
                    c_snprintf(
                        &mut panel.params[*line_id].text,
                        b"%s : %d.%d%% (%d.%d%%)",
                        &[
                            FmtArg::Bytes(label),
                            FmtArg::Int(val_ns / 10),
                            FmtArg::Int(val_ns % 10),
                            FmtArg::Int(val_ab / 10),
                            FmtArg::Int(val_ab % 10),
                        ],
                    );
                }
            } else if matches!(raw_ef, 26 | 60 | 45 | 46 | 68) {
                if val_ns == val_ab {
                    c_snprintf(
                        &mut panel.params[*line_id].text,
                        b"%s : %d%%",
                        &[FmtArg::Bytes(label), FmtArg::Int(val_ab)],
                    );
                } else {
                    c_snprintf(
                        &mut panel.params[*line_id].text,
                        b"%s : %d%% (%d%%)",
                        &[FmtArg::Bytes(label), FmtArg::Int(val_ns), FmtArg::Int(val_ab)],
                    );
                }
            } else if (raw_ef != 73 || n_pos != 32) && (raw_ef != 67 || n_pos == 64 || n_pos == 192) && raw_ef != 63 {
                if val_ns == val_ab {
                    c_snprintf(
                        &mut panel.params[*line_id].text,
                        b"%s : %d",
                        &[FmtArg::Bytes(label), FmtArg::Int(val_ab)],
                    );
                } else {
                    c_snprintf(
                        &mut panel.params[*line_id].text,
                        b"%s : %d (%d)",
                        &[FmtArg::Bytes(label), FmtArg::Int(val_ns), FmtArg::Int(val_ab)],
                    );
                }
            } else {
                continue;
            }
            panel.params[*line_id].color = get_option_color(n_pos, raw_ef, val_ns);
            *line_id += 1;
        }
    }
}
