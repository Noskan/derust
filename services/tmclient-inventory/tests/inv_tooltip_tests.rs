//! Wave 4 Front 1 (`cp1252_fmt` & 14-line `TooltipPanel` modules) coverage suite.

#![forbid(unsafe_code)]

use tmclient_common::basedef_help::{ITEMHELP_ENTRY_BYTES, MIXHELP_ENTRY_BYTES, RawItemHelpView, RawMixHelpView};
use tmclient_common::effects::{
    EF_CLASS, EF_DAMAGE, EF_HWORDGUILD, EF_LWORDGUILD, EF_MAGIC, EF_POS, EF_REFLEVEL, EF_SANC, EF_WTYPE,
};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{
    BonusEffect, Item, ItemListEntry, MAX_ITEMLIST, MAX_SPELL_LIST, Mob, SpellEntry, StaticEffect,
};
use tmclient_inventory::cp1252_fmt::{FmtArg, InlineText, MessageTableView, c_snprintf};
use tmclient_inventory::grid_bits::{GridItemType, GridKind, InventoryGrid};
use tmclient_inventory::item_visual::GridItemVisual;
use tmclient_inventory::tooltip::{TooltipContext, evaluate_tooltip_hover};
use tmclient_inventory::tooltip_special::{CapsuleInfo, TooltipPanel, format_auto_sell_price};
use tmclient_inventory::volatile_rules::{
    ENABLE_COLOR_BLUE, ENABLE_COLOR_GREEN, ENABLE_COLOR_RED, check_item_right_click, evaluate_pickup_hover,
};

fn make_messages() -> Vec<u8> {
    let mut raw = vec![0u8; 2000 * 128];
    let mut put = |idx: usize, s: &[u8]| {
        raw[idx * 128..idx * 128 + s.len()].copy_from_slice(s);
    };
    put(27, b"Pre\xe7o : %d");
    put(48, b"%s (Irrefinavel)");
    put(73, b"N\xedvel");
    put(74, b"Defesa");
    put(75, b"Ataque");
    put(79, b"For\xe7a");
    put(91, b"(2M:%d)");
    put(92, b"(1M:%d)");
    put(100, b"Magia");
    put(117, b"%d/%d/%d");
    put(138, b"Venda : %d");
    put(182, b"PvP +%d%%");
    put(183, b"PvP -%d%%");
    put(184, b"[Ancestral]");
    put(198, b"Linhagem %s");
    put(202, b"Mana : %d");
    put(203, b"Dano : %d");
    put(282, b"%dBi");
    put(283, b"%d0000");
    put(284, b"Gold");
    put(285, b"Loja : %s");
    put(363, b"%dD %dH %dM");
    put(411, b"Pesadelo %02d:%02d");
    put(519, b"Expirado");
    put(580, b"%02d/%02d/%02d %02d:%02d");
    put(589, b"Recompra : %d");
    put(601, b"Cupom : %d");
    raw
}

#[test]
fn cp1252_formatter_and_auto_sell_price_branches() {
    let mut out = InlineText::new();
    c_snprintf(
        &mut out,
        b"[%04d|%5d|%c|%%|%s]",
        &[
            FmtArg::Int(-7),
            FmtArg::Int(42),
            FmtArg::Int(i32::from(b'Z')),
            FmtArg::Bytes(b"Pre\xe7o"),
        ],
    );
    assert_eq!(out.as_bytes(), b"[-007|   42|Z|%|Pre\xe7o]");
    assert_eq!(out.as_c_buf()[out.as_bytes().len()], 0);
    assert!(format!("{out:?}").contains("-007"));
    assert!(InlineText::default().as_bytes().is_empty());

    let mut dummy_items = vec![ItemListEntry::default(); MAX_ITEMLIST];
    dummy_items[100].pos = 64;
    dummy_items[100].grade = 1;
    let dummy_icons = vec![5i32; MAX_ITEMLIST];
    let dummy_mh = vec![0u8; 10 * MIXHELP_ENTRY_BYTES];
    let _ = tmclient_inventory::item_visual::resolve_grid_item_visual(
        &Item {
            index: -1,
            effects: [BonusEffect::default(); 3],
        },
        &dummy_items,
        &dummy_icons,
        RawMixHelpView::new(&dummy_mh),
    );
    let vis_mission = tmclient_inventory::item_visual::resolve_grid_item_visual(
        &Item {
            index: 11505,
            effects: [BonusEffect::default(); 3],
        },
        &dummy_items,
        &dummy_icons,
        RawMixHelpView::new(&dummy_mh),
    );
    assert_eq!(vis_mission.mesh_index, 0);
    for it in [
        Item {
            index: 11560,
            effects: [BonusEffect::default(); 3],
        },
        Item {
            index: 5005,
            effects: [BonusEffect::default(); 3],
        },
        Item {
            index: 412,
            effects: [
                BonusEffect { effect: 61, value: 5 },
                BonusEffect::default(),
                BonusEffect::default(),
            ],
        },
        Item {
            index: 100,
            effects: [
                BonusEffect {
                    effect: EF_SANC as u8,
                    value: 242,
                },
                BonusEffect::default(),
                BonusEffect::default(),
            ],
        },
        Item {
            index: 100,
            effects: [
                BonusEffect { effect: 120, value: 1 },
                BonusEffect::default(),
                BonusEffect::default(),
            ],
        },
        Item {
            index: 2365,
            effects: [
                BonusEffect { effect: 61, value: 5 },
                BonusEffect::default(),
                BonusEffect::default(),
            ],
        },
    ] {
        let v = tmclient_inventory::item_visual::resolve_grid_item_visual(
            &it,
            &dummy_items,
            &dummy_icons,
            RawMixHelpView::new(&dummy_mh),
        );
        let _ = v.label_slice();
    }

    let msg_raw = make_messages();
    let msgs = MessageTableView::new(&msg_raw);
    assert!(format_auto_sell_price(GridKind::Default, 100, &msgs).is_none());
    for money in [
        0,
        500,
        50_000,
        50_500,
        200_000_000,
        200_000_500,
        200_050_000,
        200_050_500,
    ] {
        let _ = format_auto_sell_price(GridKind::TradeMy2, money, &msgs).unwrap();
    }
}

#[test]
fn full_14_line_tooltip_branches_and_sanc11_oob_fix() {
    let mut items = vec![ItemListEntry::default(); MAX_ITEMLIST];
    items[412].name[..6].copy_from_slice(b"Poeira");
    items[412].price = 4_000_000;

    // +11 Two-handed weapon with PvP bonus, magic, grade 5, and ItemHelp entry!
    items[1500].name[..7].copy_from_slice(b"Lamina\0");
    items[1500].pos = 64;
    items[1500].grade = 5;
    items[1500].price = 100_000;
    items[1500].req_lvl = 100;
    items[1500].req_str = 120;
    items[1500].effects[0] = StaticEffect {
        effect: i16::from(EF_POS),
        value: 64,
    };
    items[1500].effects[1] = StaticEffect {
        effect: i16::from(EF_WTYPE),
        value: 1,
    };
    items[1500].effects[2] = StaticEffect {
        effect: i16::from(EF_DAMAGE),
        value: 250,
    };
    items[1500].effects[3] = StaticEffect {
        effect: i16::from(EF_MAGIC),
        value: 20,
    };
    items[1500].effects[4] = StaticEffect {
        effect: i16::from(EF_CLASS),
        value: 1,
    };
    items[1500].effects[5] = StaticEffect {
        effect: i16::from(EF_REFLEVEL),
        value: 2,
    };

    // Mount 2365
    items[2365].name[..6].copy_from_slice(b"Fenrir");
    items[2365].pos = 4096;
    items[2365].effects[0] = StaticEffect {
        effect: i16::from(EF_POS),
        value: 4096,
    };

    // YMD costume 3005, DHM 3905, Fairy 3985, Skill 5005
    items[3005].name[..5].copy_from_slice(b"Traje");
    items[3005].effects[0] = StaticEffect {
        effect: i16::from(EF_DAMAGE),
        value: 50,
    };
    items[3905].name[..4].copy_from_slice(b"Buff");
    items[3985].name[..4].copy_from_slice(b"Fada");
    items[5005].name[..5].copy_from_slice(b"Skill");
    items[413].name[..4].copy_from_slice(b"Lakt");
    items[668].name[..5].copy_from_slice(b"Livro");
    items[1600].name[..4].copy_from_slice(b"Cota");
    items[1600].pos = 4;
    items[1600].grade = 6;
    items[1600].effects[0] = StaticEffect {
        effect: i16::from(EF_REFLEVEL),
        value: 1,
    };
    items[4016].effects[0] = StaticEffect { effect: 38, value: 190 };
    items[4200].effects[0] = StaticEffect { effect: 38, value: 180 };
    items[4201].effects[0] = StaticEffect { effect: 38, value: 235 };
    items[4202].effects[0] = StaticEffect { effect: 38, value: 241 };
    items[4203].effects[0] = StaticEffect { effect: 38, value: 16 };

    let item_soa = ItemTableSoA::from_aos(&items);
    let mut spells = vec![SpellEntry::default(); MAX_SPELL_LIST];
    spells[5].mana_spent = 35;
    spells[5].instance_type = 1;
    spells[5].instance_value = 80;

    let mut ih_raw = vec![0u8; MAX_ITEMLIST * ITEMHELP_ENTRY_BYTES];
    let ih1500 = 1500 * ITEMHELP_ENTRY_BYTES;
    ih_raw[ih1500..ih1500 + 4].copy_from_slice(&0xFF00_FF00u32.to_le_bytes());
    ih_raw[ih1500 + 36..ih1500 + 47].copy_from_slice(b"Ajuda_Extra");

    let mut mh_raw = vec![0u8; 11500 * MIXHELP_ENTRY_BYTES];
    let mh10002 = 10002 * MIXHELP_ENTRY_BYTES;
    mh_raw[mh10002..mh10002 + 4].copy_from_slice(&0xFFFF_AA00u32.to_le_bytes());
    mh_raw[mh10002 + 40..mh10002 + 47].copy_from_slice(b"Passo_1");
    mh_raw[mh10002 + 40 + 9 * 128..mh10002 + 40 + 9 * 128 + 7].copy_from_slice(b"Receita");

    let msg_raw = make_messages();
    let mut mob = Mob::default();
    mob.current_score.level = 200;
    mob.current_score.str_stat = 300;
    mob.current_score.special = [100, 120, 140, 160];
    mob.learned_skill = [0xFFFF_FFFF, 0xFFFF_FFFF];

    let capsules = [CapsuleInfo {
        c_index: 0x0102,
        class: 7,
        level: 200,
        s_str: 100,
        s_int: 100,
        s_dex: 100,
        s_con: 100,
        skill: [1, 2, 0, 4, 0, 0, 0, 0, 0],
        quest: 3,
    }];

    let ctx = TooltipContext {
        mob: &mob,
        original_face: 1,
        skill_bonus: 10,
        tax: 5,
        is_mp: 0,
        is_undo_shoplist: false,
        event_coupon_open: false,
        repurchase_indices: [1500, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        server_time: 120_000,
        weather: 1,
        human_pos: [2100.0, 2100.0],
        my_human_id: 100,
        char_id: 100,
        weapon_damage: 300,
        need_update: true,
        items: &items,
        item_soa: Some(&item_soa),
        spells: &spells,
        item_help: RawItemHelpView::new(&ih_raw),
        mix_help: RawMixHelpView::new(&mh_raw),
        capsules: &capsules,
        msgs: MessageTableView::new(&msg_raw),
    };

    let mut panel = TooltipPanel::default();
    let mut pkts = Vec::new();
    let vis = GridItemVisual {
        cell_w: 1,
        cell_h: 1,
        ..GridItemVisual::default()
    };

    // 1) +11 weapon on shop grid (verifies g_pSuccessRate[12] OOB fix + shop price footer)
    let mut shop = InventoryGrid::new(0, 8, 5, GridItemType::None, GridKind::Shop);
    let mut blade = Item::empty();
    blade.index = 1500;
    blade.effects[0] = BonusEffect {
        effect: EF_SANC as u8,
        value: 234,
    }; // +11!
    blade.effects[1] = BonusEffect {
        effect: EF_HWORDGUILD as u8,
        value: 1,
    };
    blade.effects[2] = BonusEffect {
        effect: EF_LWORDGUILD as u8,
        value: 15,
    };
    shop.add_item(blade, vis, 0, 0);
    assert_eq!(
        evaluate_tooltip_hover(&mut panel, &mut shop, 0, 0, false, &ctx, &mut pkts),
        0
    );
    assert_eq!(
        evaluate_tooltip_hover(&mut panel, &mut shop, 4, 4, true, &ctx, &mut pkts),
        2
    );
    assert_eq!(
        evaluate_tooltip_hover(&mut panel, &mut shop, 0, 0, true, &ctx, &mut pkts),
        1
    );
    assert!(!panel.name.text.as_bytes().is_empty());

    // 2) MixHelp (10002), Capsule hit (0x0102) & Capsule miss (0x0304 -> emits 0x3CE packet!), Sealed 3444
    let mut inv = InventoryGrid::new(67072, 3, 5, GridItemType::None, GridKind::Default);
    for (x, it) in [
        Item {
            index: 10002,
            effects: [BonusEffect::default(); 3],
        },
        Item {
            index: 3443,
            effects: [
                BonusEffect { effect: 59, value: 1 },
                BonusEffect { effect: 0, value: 2 },
                BonusEffect::default(),
            ],
        },
        Item {
            index: 3443,
            effects: [
                BonusEffect { effect: 59, value: 3 },
                BonusEffect { effect: 0, value: 4 },
                BonusEffect::default(),
            ],
        },
        Item {
            index: 3444,
            effects: [
                BonusEffect { effect: 0, value: 1 },
                BonusEffect { effect: 0, value: 156 },
                BonusEffect::default(),
            ],
        },
        Item {
            index: 3324,
            effects: [BonusEffect::default(); 3],
        },
    ]
    .into_iter()
    .enumerate()
    {
        inv.add_item(it, vis, x as i32, 0);
        assert_eq!(
            evaluate_tooltip_hover(&mut panel, &mut inv, x as i32, 0, true, &ctx, &mut pkts),
            1
        );
    }
    assert!(pkts.len() >= 2); // Capsule request 0x3CE + Nightmare "nig" whisper 0x334!

    // 3) Mount, YMD, DHM, Fairy, Skill on SkillBelt
    let mut belt = InventoryGrid::new(65644, 1, 10, GridItemType::None, GridKind::SkillBelt);
    for (x, it) in [
        Item {
            index: 2365,
            effects: [
                BonusEffect::from_svalue(1200),
                BonusEffect { effect: 50, value: 80 },
                BonusEffect::default(),
            ],
        },
        Item {
            index: 3005,
            effects: [
                BonusEffect { effect: 106, value: 10 },
                BonusEffect { effect: 109, value: 6 },
                BonusEffect { effect: 110, value: 27 },
            ],
        },
        Item {
            index: 3905,
            effects: [
                BonusEffect { effect: 106, value: 2 },
                BonusEffect { effect: 107, value: 5 },
                BonusEffect { effect: 108, value: 30 },
            ],
        },
        Item {
            index: 3985,
            effects: [
                BonusEffect { effect: 106, value: 12 },
                BonusEffect { effect: 109, value: 8 },
                BonusEffect { effect: 110, value: 26 },
            ],
        },
        Item {
            index: 5005,
            effects: [BonusEffect::default(); 3],
        },
    ]
    .into_iter()
    .enumerate()
    {
        belt.add_item(it, vis, x as i32, 0);
        assert_eq!(
            evaluate_tooltip_hover(&mut panel, &mut belt, x as i32, 0, true, &ctx, &mut pkts),
            1
        );
    }

    // 4) Unrefineable equip, plain ref_lvl>=65 equip, 668 skill book, Sell 413, UndoShopList, and volatile rules
    let undo_ctx = TooltipContext {
        is_undo_shoplist: true,
        item_soa: None,
        ..ctx
    };
    assert_eq!(
        evaluate_tooltip_hover(&mut panel, &mut shop, 0, 0, true, &undo_ctx, &mut pkts),
        1
    );

    let mut sell_grid = InventoryGrid::new(0, 3, 5, GridItemType::None, GridKind::Sell);
    sell_grid.add_item(
        Item {
            index: 413,
            effects: [BonusEffect::default(); 3],
        },
        vis,
        0,
        0,
    );
    sell_grid.add_item(
        Item {
            index: 1500,
            effects: [BonusEffect { effect: 2, value: 5 }; 3],
        },
        vis,
        1,
        0,
    );
    sell_grid.add_item(
        Item {
            index: 1500,
            effects: [BonusEffect::default(); 3],
        },
        vis,
        2,
        0,
    );
    for x in 0..3 {
        assert_eq!(
            evaluate_tooltip_hover(&mut panel, &mut sell_grid, x, 0, true, &undo_ctx, &mut pkts),
            1
        );
    }

    let mut inv_book = InventoryGrid::new(67072, 1, 1, GridItemType::None, GridKind::Default);
    inv_book.add_item(
        Item {
            index: 668,
            effects: [BonusEffect::default(); 3],
        },
        vis,
        0,
        0,
    );
    assert_eq!(
        evaluate_tooltip_hover(&mut panel, &mut inv_book, 0, 0, true, &undo_ctx, &mut pkts),
        1
    );

    let coat11 = Item {
        index: 1600,
        effects: [
            BonusEffect {
                effect: EF_SANC as u8,
                value: 234,
            },
            BonusEffect::default(),
            BonusEffect::default(),
        ],
    };
    let coat0 = Item {
        index: 1600,
        effects: [BonusEffect::default(); 3],
    };
    let vol16 = Item {
        index: 4203,
        effects: [BonusEffect::default(); 3],
    };
    let book = Item {
        index: 668,
        effects: [BonusEffect::default(); 3],
    };
    for (src_idx, dst_it, expected) in [
        (4016i16, coat11, ENABLE_COLOR_RED),
        (4016, book, ENABLE_COLOR_RED),
        (4016, coat0, ENABLE_COLOR_BLUE),
        (4200, coat11, ENABLE_COLOR_GREEN),
        (4201, coat11, ENABLE_COLOR_GREEN),
        (4202, vol16, ENABLE_COLOR_GREEN),
        (4202, coat11, ENABLE_COLOR_RED),
    ] {
        let mut eq_slot = InventoryGrid::new(65540, 1, 1, GridItemType::Coat, GridKind::Default);
        eq_slot.add_item(dst_it, vis, 0, 0);
        let drag = Item {
            index: src_idx,
            effects: [BonusEffect::default(); 3],
        };
        let _ = evaluate_pickup_hover(&mut eq_slot, 0, 0, &drag, 1, 1, 1, 0, &mob, 1, &items);
        assert_eq!(eq_slot.enable_color, expected);
    }

    for &(vt, sidx) in &[
        (172, 100),
        (192, 100),
        (198, 100),
        (202, 100),
        (208, 100),
        (210, 100),
        (0, 4045),
        (0, 4905),
        (0, 5454),
    ] {
        assert_eq!(check_item_right_click(vt, sidx), 1);
    }

    // Skill 22 (item 5022) in snow zone (28*128, 22*128) + grid empty() & negative bounds
    let snow_ctx = TooltipContext {
        human_pos: [28.0 * 128.0 + 10.0, 22.0 * 128.0 + 10.0],
        ..undo_ctx
    };
    belt.empty();
    assert!(!belt.bitboard.can_it_add(-1, 0, 1, 1));
    assert!(belt.bitboard.find_empty_slot(0, 1).is_none());
    assert!(!belt.can_it_add_scalar(-1, 0, 1, 1));
    belt.add_item(
        Item {
            index: 5022,
            effects: [BonusEffect::default(); 3],
        },
        vis,
        0,
        0,
    );
    assert_eq!(
        evaluate_tooltip_hover(&mut panel, &mut belt, 0, 0, true, &snow_ctx, &mut pkts),
        1
    );
}
