//! Wave 4 Front 1 (`grid_bits`, `item_visual`, `wire_packets`, `trade_packets`, `volatile_rules`) test suite.

#![forbid(unsafe_code)]

use proptest::prelude::*;
use tmclient_common::basedef_help::{MIXHELP_ENTRY_BYTES, RawMixHelpView};
use tmclient_common::effects::{EF_CLASS, EF_GRID, EF_POS, EF_REFLEVEL, EF_SANC, EF_TRANS, EF_VOLATILE};
use tmclient_common::types::{BonusEffect, Item, ItemListEntry, MAX_ITEMLIST, Mob, StaticEffect};
use tmclient_inventory::grid_bits::{
    GridItemType, GridKind, InventoryGrid, check_pos, check_type, item_grid_dimensions,
};
use tmclient_inventory::item_visual::{GridItemVisual, resolve_grid_item_visual};
use tmclient_inventory::trade_packets::{
    BuyAction, delete_selected_short_skill, plan_automove, plan_buy_item, plan_ctrl_right_click_equip,
};
use tmclient_inventory::volatile_rules::{
    ENABLE_COLOR_BLUE, ENABLE_COLOR_GREEN, ENABLE_COLOR_RED, check_item_right_click, evaluate_pickup_hover,
    is_quickslot_eligible, is_shift_splittable, validate_combine_item4_slot,
};
use tmclient_inventory::wire_packets::{
    encode_msg_buy, encode_msg_sell, encode_msg_set_short_skill, encode_msg_standard_parm, encode_msg_swap_item,
    encode_msg_use_item, encode_msg_whisper_nig,
};

fn build_test_items() -> Vec<ItemListEntry> {
    let mut items = vec![ItemListEntry::default(); MAX_ITEMLIST];
    // Coat armor at 1100 (1x2 grid = index 1)
    items[1100].pos = 4;
    items[1100].grade = 2;
    items[1100].effects[0] = StaticEffect {
        effect: i16::from(EF_POS),
        value: 4,
    };
    items[1100].effects[1] = StaticEffect {
        effect: i16::from(EF_GRID),
        value: 1,
    };
    items[1100].effects[2] = StaticEffect {
        effect: i16::from(EF_CLASS),
        value: 15,
    };
    items[1100].effects[3] = StaticEffect {
        effect: i16::from(EF_REFLEVEL),
        value: 1,
    };
    // Sword at 1200 (1-handed = 64)
    items[1200].pos = 64;
    items[1200].unique = 45;
    items[1200].grade = 6;
    items[1200].effects[0] = StaticEffect {
        effect: i16::from(EF_POS),
        value: 64,
    };
    items[1200].effects[1] = StaticEffect {
        effect: i16::from(EF_CLASS),
        value: 15,
    };
    items[1200].effects[2] = StaticEffect {
        effect: i16::from(EF_TRANS),
        value: 1,
    };
    items[1200].effects[3] = StaticEffect {
        effect: i16::from(EF_REFLEVEL),
        value: 6,
    };
    // Shield at 1300 (pos = 128, unique = 51)
    items[1300].pos = 128;
    items[1300].unique = 51;
    items[1300].grade = 6;
    items[1300].effects[0] = StaticEffect {
        effect: i16::from(EF_POS),
        value: 128,
    };
    items[1300].effects[1] = StaticEffect {
        effect: i16::from(EF_CLASS),
        value: 15,
    };
    // Dusts & volatile gems
    items[412].effects[0] = StaticEffect {
        effect: i16::from(EF_VOLATILE),
        value: 4,
    };
    items[4016].effects[0] = StaticEffect {
        effect: i16::from(EF_VOLATILE),
        value: 190,
    };
    items[3314].effects[0] = StaticEffect {
        effect: i16::from(EF_VOLATILE),
        value: 180,
    };
    items[3315].effects[0] = StaticEffect {
        effect: i16::from(EF_VOLATILE),
        value: 186,
    };
    items[3316].effects[0] = StaticEffect {
        effect: i16::from(EF_VOLATILE),
        value: 235,
    };
    items[3317].effects[0] = StaticEffect {
        effect: i16::from(EF_VOLATILE),
        value: 239,
    };
    items[3318].effects[0] = StaticEffect {
        effect: i16::from(EF_VOLATILE),
        value: 241,
    };
    items[5001].index_texture = 17;
    items
}

#[test]
fn grid_types_occupancy_and_bug_fixes() {
    // Bug #10: OOB grid indices clamp to (1, 1)
    assert_eq!(item_grid_dimensions(-3), (1, 1));
    assert_eq!(item_grid_dimensions(99), (1, 1));
    assert_eq!(item_grid_dimensions(7), (2, 4));

    let all_types = [
        (GridItemType::None, -1i16),
        (GridItemType::Helm, 1),
        (GridItemType::Coat, 2),
        (GridItemType::Pants, 3),
        (GridItemType::Gloves, 4),
        (GridItemType::Boots, 5),
        (GridItemType::Left, 6),
        (GridItemType::Right, 7),
        (GridItemType::Ring, 8),
        (GridItemType::Necklace, 9),
        (GridItemType::Orb, 10),
        (GridItemType::Cabuncle, 11),
        (GridItemType::Guild, 12),
        (GridItemType::Event, 13),
        (GridItemType::Mount, 14),
        (GridItemType::Mantua, 15),
    ];
    for (t, expected) in all_types {
        assert_eq!(check_pos(t), expected);
    }
    assert_eq!(check_type(GridItemType::Helm, GridKind::Default), 0);
    assert_eq!(check_type(GridItemType::None, GridKind::Default), 1);
    assert_eq!(check_type(GridItemType::None, GridKind::Cargo), 2);
    assert_eq!(check_type(GridItemType::None, GridKind::Shop), 1);

    // Bug #9: add_item_in_empty respects occupied cells and pickup_item frees them
    let mut g = InventoryGrid::new(67072, 3, 5, GridItemType::None, GridKind::Default);
    let vis2x2 = GridItemVisual {
        cell_w: 2,
        cell_h: 2,
        ..GridItemVisual::default()
    };
    let mut it1 = Item::empty();
    it1.index = 1100;
    assert_eq!(g.add_item_in_empty(it1, vis2x2, false), (0, 0));
    assert_eq!(g.add_item_in_empty(it1, vis2x2, true), (2, 0));
    assert!(g.get_item(1, 1).is_some());
    assert!(g.pickup_item(0, 0).is_some());
    assert_eq!(g.can_add_item_in_empty(2, 2, false), (0, 0));
}

#[test]
fn item_visual_virtual_oob_fix_and_badges() {
    let items = build_test_items();
    let mut icons = vec![10i32; MAX_ITEMLIST];
    icons[1100] = 55;
    let mut mix_raw = vec![0u8; 11500 * MIXHELP_ENTRY_BYTES];
    mix_raw[9000 * MIXHELP_ENTRY_BYTES + 36..9000 * MIXHELP_ENTRY_BYTES + 40].copy_from_slice(&33i32.to_le_bytes());
    let mix_view = RawMixHelpView::new(&mix_raw);

    // Negative / >11600 safely default
    let mut bad = Item::empty();
    bad.index = -5;
    assert_eq!(resolve_grid_item_visual(&bad, &items, &icons, mix_view).cell_w, 0);

    // Skill item
    let mut sk = Item::empty();
    sk.index = 5001;
    let v_sk = resolve_grid_item_visual(&sk, &items, &icons, mix_view);
    assert_eq!((v_sk.texture_set_index, v_sk.texture_index), (199, 17));

    // Bug #8: MixHelp (9000) & Mission (11510, 11560) virtual items never read items[>=6500]
    let mut mh = Item::empty();
    mh.index = 9000;
    assert_eq!(
        resolve_grid_item_visual(&mh, &items, &icons, mix_view).texture_index,
        32
    );
    let mut ms1 = Item::empty();
    ms1.index = 11510;
    assert_eq!(
        resolve_grid_item_visual(&ms1, &items, &icons, mix_view).texture_index,
        910
    );
    ms1.index = 11560;
    assert_eq!(
        resolve_grid_item_visual(&ms1, &items, &icons, mix_view).texture_index,
        13
    );

    // +11 armor badge & dye color (EF_SANC=43 with value=120)
    let mut coat = Item::empty();
    coat.index = 1100;
    coat.effects[0] = BonusEffect {
        effect: EF_SANC as u8,
        value: 234,
    }; // +11
    coat.effects[1] = BonusEffect {
        effect: EF_SANC as u8,
        value: 120,
    };
    let vc = resolve_grid_item_visual(&coat, &items, &icons, mix_view);
    assert_eq!(vc.label_slice(), b"+11");
    assert_eq!(vc.label_color, 0xFFFF_FF55);
    let mut dyed = Item::empty();
    dyed.index = 1100;
    dyed.effects[0] = BonusEffect { effect: 120, value: 1 };
    assert_eq!(resolve_grid_item_visual(&dyed, &items, &icons, mix_view).legend, 120);
}

#[test]
fn wire_packets_trade_planners_and_page3_unequip_fix() {
    assert_eq!(encode_msg_buy(100, 1050, 2, 15, 0).len(), 24);
    assert_eq!(encode_msg_sell(100, 1050, 1, 3).len(), 20);
    assert_eq!(encode_msg_swap_item(100, 1, 5, 2, 0, 0).len(), 20);
    assert_eq!(encode_msg_use_item(100, 1, 0, 0, 2, 0, 2100, 2100).len(), 36);
    assert_eq!(encode_msg_standard_parm(0, 0x3CE, 100, 7).len(), 16);
    assert_eq!(encode_msg_whisper_nig(100).len(), 160);
    let mut shorts = [24i8; 20];
    shorts[1] = 117;
    let spkt = encode_msg_set_short_skill(100, 1, &shorts);
    assert_eq!((spkt[12] as i8, spkt[13] as i8), (0, 105));

    let items = build_test_items();
    let vis1 = GridItemVisual {
        cell_w: 1,
        cell_h: 1,
        ..GridItemVisual::default()
    };
    let vis1x2 = GridItemVisual {
        cell_w: 1,
        cell_h: 2,
        ..GridItemVisual::default()
    };
    let mut invs = [
        InventoryGrid::new(67072, 2, 1, GridItemType::None, GridKind::Default),
        InventoryGrid::new(67073, 2, 1, GridItemType::None, GridKind::Default),
        InventoryGrid::new(67074, 2, 1, GridItemType::None, GridKind::Default),
        InventoryGrid::new(67075, 2, 1, GridItemType::None, GridKind::Default),
    ];
    let cargos = [
        InventoryGrid::new(67328, 2, 2, GridItemType::None, GridKind::Cargo),
        InventoryGrid::new(67329, 2, 2, GridItemType::None, GridKind::Cargo),
        InventoryGrid::new(67330, 2, 2, GridItemType::None, GridKind::Cargo),
    ];
    let mut shop = InventoryGrid::new(0, 8, 5, GridItemType::None, GridKind::Shop);
    shop.merchant_id = 1050;
    let mut s_it = Item::empty();
    s_it.index = 412;
    shop.add_item(s_it, vis1, 0, 0);
    s_it.index = 4147;
    shop.add_item(s_it, vis1, 1, 0);
    s_it.index = 4998;
    shop.add_item(s_it, vis1, 4, 7);

    assert!(matches!(
        plan_buy_item(&shop, 0, 0, 0, &invs, 100, false, 0, &items, false),
        BuyAction::SendPacket(_)
    ));
    assert!(matches!(
        plan_buy_item(&shop, 1, 0, 0, &invs, 100, false, 0, &items, false),
        BuyAction::OpenTotoPanel(_)
    ));
    assert!(
        matches!(plan_buy_item(&shop, 4, 7, 0, &invs, 100, false, 9, &items, false), BuyAction::SendPacket(p) if p.len() == 176)
    );

    // Fill pages 0..=2 completely (2x1); leave ONLY page 3 open -> verifies Bug #12!
    for g in invs.iter_mut().take(3) {
        g.add_item(s_it, vis1x2, 0, 0);
    }
    let mut mob = Mob::default();
    mob.carry[60].index = 3467;
    mob.carry[61].index = 3467;
    mob.learned_skill[0] = 0xFFFF_FFFF;

    let mut eq_coat = InventoryGrid::new(0, 1, 1, GridItemType::Coat, GridKind::Default);
    let mut coat_it = Item::empty();
    coat_it.index = 1100;
    eq_coat.add_item(coat_it, vis1, 0, 0);
    let unequip_pkt = plan_ctrl_right_click_equip(&eq_coat, 0, 0, 0, &invs, &mob, 1, 0, 0, 100, 0, &items, false)
        .expect("Page 3 unequip must succeed when second bag 3467 is active");
    assert_eq!(unequip_pkt[13] as i8, 45); // page 3 slot 0!

    // Automove inv[0] -> cargo[0]
    let (am_flag, am_pkt) = plan_automove(&invs[0], 0, 0, 0, &invs, 0, &cargos, 100, 0, &items, false);
    assert_eq!(am_flag, 1);
    assert!(am_pkt.is_some());

    // Bug #13: delete_selected_short_skill removes highlighted slot on belt3 (index + 10)
    let mut belt3 = InventoryGrid::new(65645, 1, 10, GridItemType::None, GridKind::SkillBelt);
    let mut vis_hi = vis1;
    vis_hi.texture_set_index = 200;
    belt3.add_item(s_it, vis_hi, 2, 0);
    let mut s_arr = [5i8; 20];
    let _ = delete_selected_short_skill(&mut belt3, true, &mut s_arr, 100, 0);
    assert_eq!(s_arr[12], -1);
}

#[test]
fn volatile_highlights_and_combine_item4_validation() {
    let items = build_test_items();
    let mob = Mob::default();
    let mut coat_grid = InventoryGrid::new(0, 1, 1, GridItemType::Coat, GridKind::Default);
    let mut coat = Item::empty();
    coat.index = 1100;
    coat.effects[0] = BonusEffect {
        effect: EF_SANC as u8,
        value: 234,
    }; // +11
    coat_grid.add_item(
        coat,
        GridItemVisual {
            cell_w: 1,
            cell_h: 1,
            ..GridItemVisual::default()
        },
        0,
        0,
    );

    for (idx, expected) in [
        (412i16, ENABLE_COLOR_GREEN),
        (3314, ENABLE_COLOR_GREEN),
        (3315, ENABLE_COLOR_GREEN),
        (3316, ENABLE_COLOR_GREEN),
        (3317, ENABLE_COLOR_GREEN),
        (3318, ENABLE_COLOR_RED),
    ] {
        let mut d = Item::empty();
        d.index = idx;
        assert_eq!(
            evaluate_pickup_hover(&mut coat_grid, 0, 0, &d, 1, 1, 1, 0, &mob, 1, &items),
            2
        );
        assert_eq!(coat_grid.enable_color, expected);
    }

    // 4016 ref-level dust on default inventory grid with coat (+6 < +10, ref_level == 1)
    let mut inv = InventoryGrid::new(67072, 3, 5, GridItemType::None, GridKind::Default);
    coat.effects[0].value = 6;
    inv.add_item(
        coat,
        GridItemVisual {
            cell_w: 1,
            cell_h: 2,
            ..GridItemVisual::default()
        },
        0,
        0,
    );
    let mut d4016 = Item::empty();
    d4016.index = 4016;
    evaluate_pickup_hover(&mut inv, 0, 0, &d4016, 1, 1, 1, 0, &mob, 1, &items);
    assert_eq!(inv.enable_color, ENABLE_COLOR_BLUE);

    assert_eq!(check_item_right_click(1, 400), 1);
    assert!(is_quickslot_eligible(400, 0));
    assert!(!is_quickslot_eligible(3207, 0));
    let mut stack = Item::empty();
    stack.index = 412;
    stack.effects[0] = BonusEffect { effect: 61, value: 5 };
    assert!(is_shift_splittable(&stack));

    // CombineItem4 3-slot validator
    let mut sword = Item::empty();
    sword.index = 1200;
    sword.effects[0] = BonusEffect {
        effect: EF_SANC as u8,
        value: 9,
    };
    assert_eq!(validate_combine_item4_slot(0, &sword, None, &items), Ok(()));
    assert_eq!(validate_combine_item4_slot(1, &sword, Some(&sword), &items), Ok(()));
    assert_eq!(validate_combine_item4_slot(2, &sword, Some(&sword), &items), Ok(()));
    assert_eq!(validate_combine_item4_slot(0, &coat, None, &items), Err(273));
}

proptest! {
    #[test]
    fn bitboard_matches_scalar_occupancy(
        ops in proptest::collection::vec((1i32..=2, 1i32..=3), 1..12)
    ) {
        let mut g_bb = InventoryGrid::new(67072, 5, 8, GridItemType::None, GridKind::Cargo);
        let mut g_sc = InventoryGrid::new(67072, 5, 8, GridItemType::None, GridKind::Cargo);
        for (w, h) in ops {
            let vis = GridItemVisual { cell_w: w, cell_h: h, ..GridItemVisual::default() };
            let it = Item::empty();
            let s1 = g_bb.add_item_in_empty(it, vis, false);
            let s2 = g_sc.add_item_in_empty(it, vis, true);
            prop_assert_eq!(s1, s2);
        }
    }
}
