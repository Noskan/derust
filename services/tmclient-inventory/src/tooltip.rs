//! Top-level 14-line `TooltipPanel` evaluator (`SGridControl::MouseOver`, `SGrid_Tooltip.cpp`).

use tmclient_common::basedef_help::{RawItemHelpView, RawMixHelpView};
use tmclient_common::combat::is_skill;
use tmclient_common::effects::{EF_CLASS, EF_POS, EF_REFLEVEL, EF_WTYPE};
use tmclient_common::item_ability::{get_item_ability, get_static_item_ability};
use tmclient_common::item_color::{get_item_color, get_item_color_soa};
use tmclient_common::item_equip::{can_equip, can_equip_soa};
use tmclient_common::item_sanc::{can_refine, get_item_sanc, get_item_sanc_success};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::tables::EF_PARAM_ORDER;
use tmclient_common::types::{Item, ItemListEntry, Mob, SpellEntry};

use crate::cp1252_fmt::{FmtArg, InlineText, MessageTableView, c_snprintf};
use crate::grid_bits::{GridItemType, GridKind, InventoryGrid};
use crate::tooltip_equip::render_equipment_body;
use crate::tooltip_skill::{render_nightmare_tooltip, render_skill_tooltip};
use crate::tooltip_special::{
    CapsuleInfo, TooltipPanel, render_capsule_tooltip, render_mix_help_tooltip, render_sealed_3444_tooltip,
};
use crate::tooltip_tail::{render_dhm_line, render_price_footer, render_sanc9_pvp_grade_and_help, render_ymd_line};

/// Refinement failure bonus multiplier table (`g_pSuccessRate[10]`), safely clamped in Rust.
pub const SUCCESS_RATE: [i32; 10] = [5, 5, 5, 5, 4, 4, 3, 3, 2, 1];

/// Immutable scene & asset context passed into [`evaluate_tooltip_hover`].
pub struct TooltipContext<'a> {
    pub mob: &'a Mob,
    pub original_face: i32,
    pub skill_bonus: i16,
    pub tax: i32,
    pub is_mp: i32,
    pub is_undo_shoplist: bool,
    pub event_coupon_open: bool,
    pub repurchase_indices: [i16; 10],
    pub server_time: u32,
    pub weather: i32,
    pub human_pos: [f32; 2],
    pub my_human_id: u16,
    pub char_id: u16,
    pub weapon_damage: i32,
    pub need_update: bool,
    pub items: &'a [ItemListEntry],
    pub item_soa: Option<&'a ItemTableSoA>,
    pub spells: &'a [SpellEntry],
    pub item_help: RawItemHelpView<'a>,
    pub mix_help: RawMixHelpView<'a>,
    pub capsules: &'a [CapsuleInfo],
    pub msgs: MessageTableView<'a>,
}

fn format_item_header_name(panel: &mut TooltipPanel, item: &Item, n_sanc: i32, ctx: &TooltipContext<'_>) {
    let idx = item.index;
    let uidx = idx.max(0) as usize;
    let item_name: &[u8] = ctx.items.get(uidx).map_or(b"", |e| &e.name);
    let get_ab = |ty: i8| -> i32 {
        ctx.item_soa.map_or_else(
            || get_item_ability(ctx.items, item, ty),
            |s| s.get_item_ability(item, ty),
        )
    };
    let item_color = || -> u32 {
        ctx.item_soa.map_or_else(
            || get_item_color(ctx.items, Some(item)),
            |s| get_item_color_soa(s, Some(item)),
        )
    };

    let n_guild_id = get_ab(57) | (get_ab(56) << 8);
    let n_item_pos = get_ab(EF_POS);
    if n_guild_id != 0 {
        panel.name.text.set_bytes(item_name);
        if n_sanc > 0 && n_item_pos > 0 {
            let mut s = InlineText::new();
            c_snprintf(&mut s, b" +%d", &[FmtArg::Int(n_sanc)]);
            panel.name.text.push_bytes(s.as_bytes());
        }
        panel.name.color = item_color();
        return;
    }

    if matches!(idx, 411 | 400..=409 | 428..=435 | 680..=691) {
        panel.name.text.set_bytes(item_name);
        panel.name.color = 0xFFAA_AAFF;
    } else if matches!(idx, 412 | 413 | 419 | 420 | 4141) || (n_sanc > 0 && n_item_pos == 0) {
        panel.name.text.set_bytes(item_name);
        panel.name.color = 0xFFFF_FFAA;
    } else if !can_refine(item) && n_item_pos != 0 && n_item_pos != (GridItemType::Mount as i32) {
        let mut base = InlineText::new();
        c_snprintf(&mut base, ctx.msgs.get(48), &[FmtArg::Bytes(item_name)]);
        let ref_lvl = get_ab(EF_REFLEVEL) + 64;
        if ref_lvl >= 65 {
            c_snprintf(
                &mut panel.name.text,
                b"%s [%c]",
                &[FmtArg::Bytes(base.as_bytes()), FmtArg::Int(ref_lvl)],
            );
        } else {
            panel.name.text = base;
        }
        panel.name.color = item_color();
    } else if n_sanc > 0 && n_item_pos > 0 {
        let rate = SUCCESS_RATE.get((n_sanc + 1).max(0) as usize).copied().unwrap_or(0);
        let sanc_succ = get_item_sanc_success(item) * rate;
        let ref_lvl = get_ab(EF_REFLEVEL) + 64;
        if (2390..=2419).contains(&idx) {
            c_snprintf(
                &mut panel.name.text,
                b"%s +%d (%d)",
                &[
                    FmtArg::Bytes(item_name),
                    FmtArg::Int(n_sanc),
                    FmtArg::Int(i32::from(item.effects[1].value as i8)),
                ],
            );
        } else if ref_lvl >= 65 {
            if sanc_succ <= 0 {
                c_snprintf(
                    &mut panel.name.text,
                    b"%s +%d [%c]",
                    &[FmtArg::Bytes(item_name), FmtArg::Int(n_sanc), FmtArg::Int(ref_lvl)],
                );
            } else {
                c_snprintf(
                    &mut panel.name.text,
                    b"%s + %d (+%d%%) [%c]",
                    &[
                        FmtArg::Bytes(item_name),
                        FmtArg::Int(n_sanc),
                        FmtArg::Int(sanc_succ),
                        FmtArg::Int(ref_lvl),
                    ],
                );
            }
        } else if sanc_succ <= 0 {
            c_snprintf(
                &mut panel.name.text,
                b"%s +%d",
                &[FmtArg::Bytes(item_name), FmtArg::Int(n_sanc)],
            );
        } else {
            c_snprintf(
                &mut panel.name.text,
                b"%s +%d (+%d%%)",
                &[FmtArg::Bytes(item_name), FmtArg::Int(n_sanc), FmtArg::Int(sanc_succ)],
            );
        }
        panel.name.color = item_color();
    } else if item.effects.iter().all(|e| e.effect == 0 || e.effect == 59) {
        let ref_lvl = get_ab(EF_REFLEVEL) + 64;
        if ref_lvl >= 65 {
            c_snprintf(
                &mut panel.name.text,
                b"%s [%c]",
                &[FmtArg::Bytes(item_name), FmtArg::Int(ref_lvl)],
            );
        } else {
            panel.name.text.set_bytes(item_name);
        }
        panel.name.color = if matches!(idx, 753 | 769 | 1726) {
            0xFFFF_FFAA
        } else {
            item_color()
        };
    } else {
        let ref_lvl = get_ab(EF_REFLEVEL) + 64;
        let e2v = i32::from(item.effects[2].value as i8);
        if ref_lvl >= 65 {
            c_snprintf(
                &mut panel.name.text,
                b"%s [%c]",
                &[FmtArg::Bytes(item_name), FmtArg::Int(ref_lvl)],
            );
        } else if (2360..=2389).contains(&idx) && e2v >= 10 {
            let costume = ctx
                .items
                .get((e2v + 4179).max(0) as usize)
                .map_or(b"" as &[u8], |e| &e.name);
            c_snprintf(
                &mut panel.name.text,
                ctx.msgs.get(483),
                &[FmtArg::Bytes(item_name), FmtArg::Bytes(costume)],
            );
        } else {
            panel.name.text.set_bytes(item_name);
        }
        panel.name.color = item_color();
    }
}

/// Evaluates `SGridControl::MouseOver` in hand-cursor tooltip mode (`SGrid_Tooltip.cpp:167-1672`).
pub fn evaluate_tooltip_hover(
    panel: &mut TooltipPanel,
    grid: &mut InventoryGrid,
    cell_x: i32,
    cell_y: i32,
    pt_in_rect: bool,
    ctx: &TooltipContext<'_>,
    out_packets: &mut Vec<Vec<u8>>,
) -> i32 {
    grid.enable_color = 0;
    if !pt_in_rect {
        return 0;
    }
    let placed = grid.get_item(cell_x, cell_y).copied();
    panel.params[13].color = 0xFFFF_FFFF;
    let Some(placed) = placed else {
        return 2;
    };
    let item = &placed.item;
    let idx = item.index;
    if idx == 4998 || idx == 4999 {
        return 1;
    }

    if (10000..11500).contains(&idx) {
        render_mix_help_tooltip(panel, idx as usize, ctx.mix_help);
        return 1;
    }
    if idx == 3443 && item.effects[0].effect == 59 {
        render_capsule_tooltip(
            panel,
            item,
            ctx.need_update,
            ctx.capsules,
            grid.grid_kind,
            grid.trade_money,
            ctx.my_human_id,
            ctx.items,
            &ctx.msgs,
            out_packets,
        );
        return 1;
    }
    if idx == 3444
        && render_sealed_3444_tooltip(
            panel,
            item,
            ctx.is_mp,
            ctx.tax,
            grid.grid_kind,
            grid.trade_money,
            ctx.items,
            &ctx.msgs,
        )
    {
        return 1;
    }

    let n_sanc = get_item_sanc(item);
    format_item_header_name(panel, item, n_sanc, ctx);

    let get_ab = |ty: i8| -> i32 {
        ctx.item_soa.map_or_else(
            || get_item_ability(ctx.items, item, ty),
            |s| s.get_item_ability(item, ty),
        )
    };
    let item_pos = get_ab(EF_POS);
    let weapon_type = get_ab(EF_WTYPE);
    panel.update_class_param_labels(get_ab(EF_CLASS));

    let has_soul = (ctx.mob.learned_skill[0] & 0x4000_0000) != 0;
    let sc = &ctx.mob.current_score;
    let face0 = i32::from(ctx.mob.equip[0].index);
    let eq_ok = ctx.item_soa.map_or_else(
        || {
            can_equip(
                ctx.items,
                item,
                sc,
                -1,
                face0,
                &ctx.mob.equip,
                ctx.original_face,
                has_soul,
            )
        },
        |s| can_equip_soa(s, item, sc, -1, face0, &ctx.mob.equip, ctx.original_face, has_soul),
    );
    let can_equip_color = if eq_ok != 0 { 0xFFFF_FFFF } else { 0xFFFF_0000 };

    for param in &mut panel.params[..14] {
        param.text.clear();
    }
    if idx >= 10000 {
        return 0;
    }

    let mut line_id = 0usize;
    let mut is_default_equip_branch = false;
    if is_skill(i32::from(idx)) == 1 {
        line_id = render_skill_tooltip(
            panel,
            item,
            grid.grid_kind,
            ctx.mob,
            ctx.original_face,
            ctx.weapon_damage,
            ctx.weather,
            ctx.human_pos,
            ctx.items,
            ctx.spells,
            &ctx.msgs,
        );
    } else if matches!(idx, 3324..=3326 | 3328..=3329 | 3390..=3392) {
        line_id = render_nightmare_tooltip(panel, idx, ctx.server_time, ctx.char_id, &ctx.msgs, out_packets);
    } else if (3000..=3015).contains(&idx) || (3050..=3099).contains(&idx) {
        render_ymd_line(panel, &mut line_id, item, ctx.server_time, &ctx.msgs);
        for (i, &ef_param) in EF_PARAM_ORDER.iter().enumerate().skip(1) {
            let add = get_static_item_ability(ctx.items, item, ef_param as i8);
            if ef_param == 2 && item_pos != 32 && line_id < 14 {
                c_snprintf(
                    &mut panel.params[line_id].text,
                    b"%s : %d",
                    &[
                        FmtArg::Bytes(ctx.msgs.get(panel.param_msg_indices[i])),
                        FmtArg::Int(add),
                    ],
                );
                panel.params[line_id].color = 0xFFFF_FFFF;
                line_id += 1;
            }
        }
    } else if (3900..3980).contains(&idx) && idx != 3909 && idx != 3910 {
        render_dhm_line(panel, &mut line_id, item, &ctx.msgs);
    } else if (4106..4110).contains(&idx) {
        // Intentional empty body matching SGrid_Tooltip.cpp:955-958
    } else if idx == 4147 && grid.grid_kind == GridKind::Shop {
        return 0;
    } else {
        is_default_equip_branch = true;
        render_equipment_body(
            panel,
            &mut line_id,
            item,
            item_pos,
            weapon_type,
            can_equip_color,
            ctx.server_time,
            ctx.mob,
            ctx.original_face,
            ctx.items,
            ctx.item_soa,
            &ctx.msgs,
        );
    }

    render_sanc9_pvp_grade_and_help(
        panel,
        &mut line_id,
        is_default_equip_branch,
        item,
        n_sanc,
        ctx.items,
        ctx.item_soa,
        ctx.item_help,
        &ctx.msgs,
    );

    render_price_footer(
        panel,
        grid,
        item,
        ctx.skill_bonus,
        ctx.tax,
        ctx.is_mp,
        ctx.is_undo_shoplist,
        ctx.event_coupon_open,
        &ctx.repurchase_indices,
        ctx.items,
        ctx.spells,
        &ctx.msgs,
    );
    1
}
