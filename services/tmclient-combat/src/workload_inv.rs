//! Wave 4 Front 1 (`tmclient-inventory`) deterministic workload driver (`bench_parity_legacy.cpp:455-696`).

use tmclient_common::basedef_help::{RawItemHelpView, RawMixHelpView};
use tmclient_common::effects::{EF_SANC, EF_VOLATILE};
use tmclient_common::item_ability::get_item_ability;
use tmclient_common::types::{BonusEffect, Item, Mob};
use tmclient_inventory::cp1252_fmt::MessageTableView;
use tmclient_inventory::grid_bits::{GridItemType, GridKind, check_pos, check_type};
use tmclient_inventory::item_visual::resolve_grid_item_visual;
use tmclient_inventory::tooltip::{TooltipContext, evaluate_tooltip_hover};
use tmclient_inventory::tooltip_special::{CapsuleInfo, format_auto_sell_price};
use tmclient_inventory::trade_packets::{BuyAction, plan_automove, plan_buy_item};
use tmclient_inventory::volatile_rules::{check_item_right_click, evaluate_pickup_hover};

use crate::rules::compute_weapon_damage;
use crate::workload::{FnvHash, Lcg, Wave4Assets, Wave4Rig};

const EF_DATE_U8: u8 = 106;
const EF_YEAR_U8: u8 = 109;
const EF_MONTH_U8: u8 = 110;

#[derive(Clone, Copy)]
enum TargetGridRef {
    Inv(usize),
    Cargo(usize),
    Shop,
    Sell,
    AutoSell,
}

/// Runs Front 1 (`SGrid`, `TooltipPanel`, drag-over highlights, `BuyItem`, and `automove`) for `seed`.
pub(crate) fn run_front1_inventory(
    seed: u32,
    rng: &mut Lcg,
    rig: &mut Wave4Rig,
    assets: &Wave4Assets,
    scalar_mode: bool,
    h: &mut FnvHash,
) {
    for g in &mut rig.inv_grids {
        g.empty();
    }
    for g in &mut rig.cargo_grids {
        g.empty();
    }
    rig.shop_grid.empty();
    rig.sell_grid.empty();
    rig.auto_sell_grid.empty();
    rig.skill_belt2.empty();
    rig.equip_coat_grid.empty();

    let mut mob = Mob {
        class: rng.range(0, 3) as u8,
        ..Mob::default()
    };
    mob.current_score.level = rng.range(50, 399) as i16;
    mob.current_score.str_stat = rng.range(50, 500) as i16;
    mob.current_score.int_stat = rng.range(50, 500) as i16;
    mob.current_score.dex_stat = rng.range(50, 500) as i16;
    mob.current_score.con_stat = rng.range(50, 500) as i16;
    mob.current_score.ac = 300;
    mob.current_score.damage = 250;
    mob.current_score.hp = 2500;
    mob.current_score.max_hp = 3000;
    mob.current_score.mp = 2500;
    mob.current_score.max_mp = 3000;
    for sp in 0..4 {
        mob.current_score.special[sp] = rng.range(40, 255) as i16;
    }
    let coin = rng.range(100_000, 50_000_000);
    let skill_bonus = rng.range(0, 50) as i16;
    mob.save_mana = rng.range(0, 30) as u8;
    mob.learned_skill = [0xFFFF_FFFF, 0xFFFF_FFFF];
    mob.equip[0].index = 1 + i16::from(mob.class) * 10;
    mob.carry[60].index = 3467;
    mob.carry[61].index = 3467;
    let original_face = i32::from(mob.equip[0].index);
    let tax = rng.range(0, 15);
    let weather = rng.range(0, 2);
    let is_mp = rng.range(0, 2);
    let event_coupon_open = rng.range(0, 1) != 0;
    rig.scene.coin = coin;
    rig.mob = mob;

    rig.tooltip_panel.last_nightmare_time = 50_000;
    rig.tooltip_panel.nightmare_hms = [0, 5, 30];
    let server_time = 80_000u32;

    let mut cap = CapsuleInfo {
        c_index: 0x0102,
        class: i16::from(mob.class) * 10 + 7,
        level: 199,
        s_str: 200,
        s_int: 150,
        s_dex: 180,
        s_con: 220,
        skill: [0; 9],
        quest: 0x111,
    };
    cap.skill[0] = 5;
    cap.skill[1] = 12;
    cap.skill[3] = 27;
    rig.capsules[0] = cap;

    const TYPES: [GridItemType; 6] = [
        GridItemType::None,
        GridItemType::Helm,
        GridItemType::Coat,
        GridItemType::Left,
        GridItemType::Right,
        GridItemType::Mount,
    ];
    const GRIDS: [GridKind; 5] = [
        GridKind::Default,
        GridKind::Cargo,
        GridKind::Shop,
        GridKind::Sell,
        GridKind::TradeMy2,
    ];
    for it in TYPES {
        h.i16(check_pos(it));
        for gt in GRIDS {
            h.i16(check_type(it, gt));
        }
    }

    const SAFE_EFFS: [u8; 8] = [2, 3, 4, 5, 26, 42, 60, 71];
    let mix_view = RawMixHelpView::new(&assets.raw_mix_help);
    let ih_view = RawItemHelpView::new(&assets.raw_item_help);
    let msgs = MessageTableView::new(&assets.raw_messages);

    let mut placed: Vec<(TargetGridRef, i32, i32)> = Vec::with_capacity(20);
    for k in 0..20usize {
        let mut it = Item::empty();
        if k == 0 {
            it.index = (5000 + i32::from(mob.class) * 24 + rng.range(0, 23)) as i16;
        } else if k == 1 {
            it.index = (2330 + rng.range(0, 5)) as i16;
            it.effects[0] = BonusEffect { effect: 80, value: 50 };
            it.effects[1] = BonusEffect { effect: 81, value: 20 };
            it.effects[2] = BonusEffect { effect: 83, value: 15 };
        } else if k == 2 {
            it.index = (3324 + (seed % 3)) as i16;
        } else if k == 3 {
            it.index = 3985;
            it.effects[0] = BonusEffect {
                effect: EF_DATE_U8,
                value: 15,
            };
            it.effects[1] = BonusEffect {
                effect: EF_MONTH_U8,
                value: 12,
            };
            it.effects[2] = BonusEffect {
                effect: EF_YEAR_U8,
                value: 26,
            };
        } else if k == 4 {
            it.index = 3443;
            it.effects[0] = BonusEffect { effect: 59, value: 1 };
            it.effects[1] = BonusEffect { effect: 0, value: 2 };
        } else if k == 5 {
            it.index = 3444;
            it.effects[0] = BonusEffect { effect: 0, value: 1 };
            it.effects[1] = BonusEffect { effect: 0, value: 156 };
        } else if k == 6 {
            it.index = 10005;
        } else if k < 13 && !assets.weapon_items.is_empty() {
            let pick = rng.range(0, assets.weapon_items.len() as i32 - 1) as usize;
            it.index = assets.weapon_items[pick];
            it.effects[0] = BonusEffect {
                effect: EF_SANC as u8,
                value: rng.range(0, 8) as u8,
            };
            it.effects[1] = BonusEffect {
                effect: SAFE_EFFS[rng.range(0, 7) as usize],
                value: rng.range(5, 45) as u8,
            };
        } else if !assets.armor_items.is_empty() {
            let pick = rng.range(0, assets.armor_items.len() as i32 - 1) as usize;
            it.index = assets.armor_items[pick];
            it.effects[0] = BonusEffect {
                effect: EF_SANC as u8,
                value: rng.range(0, 8) as u8,
            };
            it.effects[1] = BonusEffect {
                effect: SAFE_EFFS[rng.range(0, 7) as usize],
                value: rng.range(5, 40) as u8,
            };
        } else {
            it.index = 412;
        }

        let gref = if k < 10 {
            TargetGridRef::Inv(k & 3)
        } else if k < 15 {
            TargetGridRef::Cargo(k % 3)
        } else if k < 18 {
            TargetGridRef::Shop
        } else if k == 18 {
            TargetGridRef::Sell
        } else {
            TargetGridRef::AutoSell
        };

        let vis = resolve_grid_item_visual(&it, &assets.items, &assets.item_icons, mix_view);
        h.i32(vis.cell_w);
        h.i32(vis.cell_h);
        h.i32(vis.texture_set_index);
        h.i32(vis.texture_index);
        h.i16(vis.legend);
        h.i16(vis.sanc);
        h.cstr(vis.label_slice());

        let grid = match gref {
            TargetGridRef::Inv(i) => &mut rig.inv_grids[i],
            TargetGridRef::Cargo(i) => &mut rig.cargo_grids[i],
            TargetGridRef::Shop => &mut rig.shop_grid,
            TargetGridRef::Sell => &mut rig.sell_grid,
            TargetGridRef::AutoSell => &mut rig.auto_sell_grid,
        };
        let slot = grid.can_add_item_in_empty(vis.cell_w, vis.cell_h, scalar_mode);
        h.i32(slot.0);
        h.i32(slot.1);
        if slot.0 >= 0 && slot.1 >= 0 {
            grid.add_item(it, vis, slot.0, slot.1);
            placed.push((gref, slot.0, slot.1));
        }
    }

    rig.auto_sell_grid.trade_money = rng.range(0, 250_000_000);
    if let Some(price_txt) = format_auto_sell_price(rig.auto_sell_grid.grid_kind, rig.auto_sell_grid.trade_money, &msgs)
    {
        h.u8(1);
        h.cstr(price_txt.as_bytes());
    } else {
        h.u8(0);
        h.cstr(b"");
    }

    let soa_opt = if scalar_mode { None } else { Some(&assets.item_soa) };
    let weapon_dmg = compute_weapon_damage(&rig.mob, &assets.items, soa_opt);
    let ctx = TooltipContext {
        mob: &rig.mob,
        original_face,
        skill_bonus,
        tax,
        is_mp,
        is_undo_shoplist: false,
        event_coupon_open,
        repurchase_indices: [0; 10],
        server_time,
        weather,
        human_pos: rig.caster.pos,
        my_human_id: rig.caster.id as u16,
        char_id: 100,
        weapon_damage: weapon_dmg,
        need_update: true,
        items: &assets.items,
        item_soa: soa_opt,
        spells: &assets.spells,
        item_help: ih_view,
        mix_help: mix_view,
        capsules: &rig.capsules,
        msgs,
    };

    for &(gref, cx, cy) in &placed {
        let grid = match gref {
            TargetGridRef::Inv(i) => &mut rig.inv_grids[i],
            TargetGridRef::Cargo(i) => &mut rig.cargo_grids[i],
            TargetGridRef::Shop => &mut rig.shop_grid,
            TargetGridRef::Sell => &mut rig.sell_grid,
            TargetGridRef::AutoSell => &mut rig.auto_sell_grid,
        };
        let mret = evaluate_tooltip_hover(
            &mut rig.tooltip_panel,
            grid,
            cx,
            cy,
            true,
            &ctx,
            &mut rig.scene.sent_packets,
        );
        h.i32(mret);
        h.str_bytes(rig.tooltip_panel.name.text.as_bytes());
        h.u32(rig.tooltip_panel.name.color);
        for l in 0..14 {
            h.str_bytes(rig.tooltip_panel.params[l].text.as_bytes());
            h.u32(rig.tooltip_panel.params[l].color);
        }
    }

    let mut coat = Item::empty();
    coat.index = if assets.armor_items.is_empty() {
        1100
    } else {
        assets.armor_items[(seed as usize) % assets.armor_items.len()]
    };
    coat.effects[0] = BonusEffect {
        effect: EF_SANC as u8,
        value: if seed.is_multiple_of(3) { 11 } else { 6 },
    };
    let coat_vis = resolve_grid_item_visual(&coat, &assets.items, &assets.item_icons, mix_view);
    rig.equip_coat_grid.add_item(coat, coat_vis, 0, 0);

    const DUSTS: [i16; 6] = [412, 413, 419, 420, 4016, 3314];
    for dust_idx in DUSTS {
        let mut dust = Item::empty();
        dust.index = dust_idx;
        let dvis = resolve_grid_item_visual(&dust, &assets.items, &assets.item_icons, mix_view);
        let pret = evaluate_pickup_hover(
            &mut rig.equip_coat_grid,
            0,
            0,
            &dust,
            dvis.cell_w,
            dvis.cell_h,
            1,
            0,
            &rig.mob,
            original_face,
            &assets.items,
        );
        h.i32(pret);
        h.u32(rig.equip_coat_grid.enable_color);
        let pret2 = evaluate_pickup_hover(
            &mut rig.shop_grid,
            0,
            0,
            &dust,
            dvis.cell_w,
            dvis.cell_h,
            1,
            0,
            &rig.mob,
            original_face,
            &assets.items,
        );
        h.i32(pret2);
        h.u32(rig.shop_grid.enable_color);

        let vtype = get_item_ability(&assets.items, &dust, EF_VOLATILE);
        h.i32(check_item_right_click(vtype, dust.index));
    }

    if rig.shop_grid.get_item(0, 0).is_some()
        && let BuyAction::SendPacket(pkt) = plan_buy_item(
            &rig.shop_grid,
            0,
            0,
            0,
            &rig.inv_grids,
            rig.caster.id as u16,
            false,
            0,
            &assets.items,
            scalar_mode,
        )
    {
        rig.scene.sent_packets.push(pkt);
    }
    if rig.inv_grids[0].get_item(0, 0).is_some() {
        let (am1, pkt) = plan_automove(
            &rig.inv_grids[0],
            0,
            0,
            0,
            &rig.inv_grids,
            0,
            &rig.cargo_grids,
            100,
            0,
            &assets.items,
            scalar_mode,
        );
        if let Some(p) = pkt {
            rig.scene.sent_packets.push(p.to_vec());
        }
        h.u8(am1);
    }
    if rig.cargo_grids[0].get_item(0, 0).is_some() {
        let (am2, pkt) = plan_automove(
            &rig.cargo_grids[0],
            0,
            0,
            0,
            &rig.inv_grids,
            0,
            &rig.cargo_grids,
            100,
            0,
            &assets.items,
            scalar_mode,
        );
        if let Some(p) = pkt {
            rig.scene.sent_packets.push(p.to_vec());
        }
        h.u8(am2);
    }
    h.hash_packets(&mut rig.scene.sent_packets);
}
