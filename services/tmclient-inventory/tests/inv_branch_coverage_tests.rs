//! Exhaustive branch coverage suite for `tmclient-inventory` (`grid_types`, `trade_packets`,
//! `volatile_rules`, and `tooltip_*` edge branches).

#![forbid(unsafe_code)]

use tmclient_common::basedef_help::{ITEMHELP_ENTRY_BYTES, MIXHELP_ENTRY_BYTES, RawItemHelpView, RawMixHelpView};
use tmclient_common::effects::{
    EF_AC, EF_CLASS, EF_DAMAGE, EF_HP, EF_HWORDGUILD, EF_LWORDGUILD, EF_REFLEVEL, EF_SANC, EF_SAVEMANA, EF_SPECIALALL,
    EF_TRANS, EF_VOLATILE, EF_WTYPE,
};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{
    BonusEffect, Item, ItemListEntry, MAX_ITEMLIST, MAX_SPELL_LIST, Mob, SpellEntry, StaticEffect,
};
use tmclient_inventory::cp1252_fmt::{FmtArg, InlineText, MessageTableView, c_snprintf};
use tmclient_inventory::grid_bits::{GridItemType, GridKind, InventoryGrid};
use tmclient_inventory::item_visual::{GridItemVisual, resolve_grid_item_visual};
use tmclient_inventory::tooltip::{TooltipContext, evaluate_tooltip_hover};
use tmclient_inventory::tooltip_special::{CapsuleInfo, TooltipPanel};
use tmclient_inventory::trade_packets::{
    BuyAction, delete_selected_short_skill, plan_automove, plan_buy_item, plan_ctrl_right_click_equip,
};
use tmclient_inventory::volatile_rules::{
    ENABLE_COLOR_GREEN, ENABLE_COLOR_RED, can_change_item_check, evaluate_pickup_hover, is_quickslot_eligible,
    is_shift_splittable, validate_combine_item4_slot,
};

#[test]
fn enum_discriminants_and_cp1252_edge_cases() {
    for p in 0..17 {
        let v = if p == 0 { 0 } else { 1 << p };
        let gt = GridItemType::from_i32(v);
        let _ = GridKind::Default.is_single_slot_container(gt);
    }
    for k in -1..=30 {
        let gk = GridKind::from_i32(k);
        let _ = gk.is_single_slot_container(GridItemType::None);
    }

    let mut line = InlineText::new();
    line.set_bytes(&[b'A'; 200]); // Safely truncates at 159
    assert_eq!(line.as_bytes().len(), 159);
    line.push_byte(b'Z'); // At capacity, ignored safely
    line.clear();
    c_snprintf(&mut line, b"%d %03d %x", &[FmtArg::Int(0), FmtArg::Int(7)]);
    assert_eq!(line.as_bytes(), b"0 007 ");
    let short_msgs = [0u8; 64];
    assert!(MessageTableView::new(&short_msgs).get(5).is_empty());
}

#[test]
fn trade_planners_offhand_dual_wield_and_full_inventory_branches() {
    let mut items = vec![ItemListEntry::default(); MAX_ITEMLIST];
    // 1H sword (1200, pos=64), 2H sword (1201, pos=64), Dual sword (1202, pos=192), Shield (1300, pos=128)
    for (idx, pos, uniq, wtype) in [
        (1200, 64, 45, 1),
        (1201, 64, 48, 3),
        (1202, 192, 45, 1),
        (1300, 128, 51, 0),
    ] {
        items[idx].pos = pos;
        items[idx].unique = uniq;
        items[idx].grade = 6;
        items[idx].effects[0] = StaticEffect {
            effect: i16::from(EF_CLASS),
            value: 15,
        };
        items[idx].effects[1] = StaticEffect {
            effect: i16::from(EF_WTYPE),
            value: wtype,
        };
        items[idx].effects[2] = StaticEffect {
            effect: i16::from(EF_REFLEVEL),
            value: 6,
        };
    }
    items[1200].effects[4] = StaticEffect {
        effect: i16::from(EF_TRANS),
        value: 1,
    };
    items[1300].effects[4] = StaticEffect {
        effect: i16::from(EF_TRANS),
        value: 1,
    };

    let vis1 = GridItemVisual {
        cell_w: 1,
        cell_h: 1,
        ..GridItemVisual::default()
    };
    let mut invs = [
        InventoryGrid::new(67072, 1, 1, GridItemType::None, GridKind::Default),
        InventoryGrid::new(67073, 1, 1, GridItemType::None, GridKind::Default),
        InventoryGrid::new(67074, 1, 1, GridItemType::None, GridKind::Default),
        InventoryGrid::new(67075, 1, 1, GridItemType::None, GridKind::Default),
    ];
    let mut cargos = [
        InventoryGrid::new(67328, 1, 1, GridItemType::None, GridKind::Cargo),
        InventoryGrid::new(67329, 1, 1, GridItemType::None, GridKind::Cargo),
        InventoryGrid::new(67330, 1, 1, GridItemType::None, GridKind::Cargo),
    ];

    // Non-shop buy, empty slot buy, ReqShopList at (4, 7), undo_shoplist, and InventoryFull
    assert_eq!(
        plan_buy_item(&invs[0], 0, 0, 0, &invs, 100, false, 0, &items, false),
        BuyAction::NoOp
    );
    let mut shop = InventoryGrid::new(0, 8, 5, GridItemType::None, GridKind::Shop);
    shop.merchant_id = 1050;
    assert_eq!(
        plan_buy_item(&shop, 0, 0, 0, &invs, 100, false, 0, &items, false),
        BuyAction::NoOp
    );
    shop.add_item(
        Item {
            index: 1200,
            effects: [BonusEffect::default(); 3],
        },
        vis1,
        4,
        7,
    );
    assert!(
        matches!(plan_buy_item(&shop, 4, 7, 0, &invs, 100, false, 3, &items, false), BuyAction::SendPacket(p) if p.len() == 16)
    );
    shop.add_item(
        Item {
            index: 1200,
            effects: [BonusEffect::default(); 3],
        },
        vis1,
        0,
        0,
    );
    assert!(matches!(
        plan_buy_item(&shop, 0, 0, 0, &invs, 100, true, 0, &items, true),
        BuyAction::SendPacket(_)
    ));

    let sword = Item {
        index: 1200,
        effects: [
            BonusEffect {
                effect: EF_SANC as u8,
                value: 9,
            },
            BonusEffect::default(),
            BonusEffect::default(),
        ],
    };
    for g in &mut invs {
        g.add_item(sword, vis1, 0, 0);
    }
    assert_eq!(
        plan_buy_item(&shop, 0, 0, 0, &invs, 100, false, 0, &items, false),
        BuyAction::InventoryFull
    );

    // Automove cargo -> inv when inv full returns (0, None), then after freeing inv[2] succeeds!
    cargos[0].add_item(sword, vis1, 0, 0);
    assert_eq!(
        plan_automove(&cargos[0], 0, 0, 0, &invs, 0, &cargos, 100, 0, &items, true),
        (0, None)
    );
    let _ = invs[2].pickup_item(0, 0);
    assert!(
        plan_automove(&cargos[0], 0, 0, 0, &invs, 0, &cargos, 100, 0, &items, false)
            .1
            .is_some()
    );
    // Locked red item returns (1, None)
    invs[0].items[0].dw_color = 0xFFFF_0000;
    assert_eq!(
        plan_automove(&invs[0], 0, 0, 0, &invs, 0, &cargos, 100, 0, &items, false),
        (1, None)
    );
    invs[0].items[0].dw_color = 0xFFFF_FFFF;

    // Ctrl+Right-Click equip from inventory (64/128/192 weapon combos + bag 3467 missing check)
    let mut mob = Mob::default();
    mob.equip[0].index = 7;
    mob.current_score.level = 300;
    mob.learned_skill[0] = 0xFFFF_FFFF;
    // Page 3 without bag 3467 rejected
    assert!(plan_ctrl_right_click_equip(&invs[3], 0, 0, 0, &invs, &mob, 1, 0, 0, 100, 0, &items, false).is_none());
    mob.carry[60].index = 3467;
    mob.carry[61].index = 3467;
    assert!(
        plan_ctrl_right_click_equip(&invs[0], 0, 0, 0, &invs, &mob, 7, 1200, 1300, 100, 0, &items, false).is_some()
    );
    invs[1].empty();
    invs[1].add_item(
        Item {
            index: 1202,
            effects: [BonusEffect::default(); 3],
        },
        vis1,
        0,
        0,
    );
    assert!(plan_ctrl_right_click_equip(&invs[1], 0, 0, 0, &invs, &mob, 7, 1200, 0, 100, 0, &items, false).is_some());

    // Offhand control 65556 can_change_item_check & volatile drops on Left/Right
    let mut offhand = InventoryGrid::new(65556, 1, 1, GridItemType::Right, GridKind::Default);
    let shield_ok = Item {
        index: 1300,
        effects: [
            BonusEffect {
                effect: EF_SANC as u8,
                value: 6,
            },
            BonusEffect::default(),
            BonusEffect::default(),
        ],
    };
    let shield = Item {
        index: 1300,
        effects: [
            BonusEffect {
                effect: EF_SANC as u8,
                value: 234,
            },
            BonusEffect::default(),
            BonusEffect::default(),
        ],
    };
    assert!(can_change_item_check(&offhand, &shield_ok, 1, 0, &mob, 7, &items));
    assert!(!can_change_item_check(&offhand, &sword, 1, 0, &mob, 1, &items)); // equip[6] empty!
    mob.equip[6] = sword;
    assert!(!can_change_item_check(&offhand, &sword, 0, 6, &mob, 1, &items)); // from slot 6!
    offhand.add_item(shield, vis1, 0, 0);

    items[3314].effects[0] = StaticEffect {
        effect: i16::from(EF_VOLATILE),
        value: 180,
    };
    items[3315].effects[0] = StaticEffect {
        effect: i16::from(EF_VOLATILE),
        value: 186,
    };
    items[3318].effects[0] = StaticEffect {
        effect: i16::from(EF_VOLATILE),
        value: 241,
    };
    let gem180 = Item {
        index: 3314,
        effects: [BonusEffect::default(); 3],
    };
    let gem186 = Item {
        index: 3315,
        effects: [BonusEffect::default(); 3],
    };
    evaluate_pickup_hover(&mut offhand, 0, 0, &gem180, 1, 1, 1, 0, &mob, 1, &items);
    assert_eq!(offhand.enable_color, ENABLE_COLOR_GREEN);
    evaluate_pickup_hover(&mut offhand, 0, 0, &gem186, 1, 1, 1, 0, &mob, 1, &items);
    assert_eq!(offhand.enable_color, ENABLE_COLOR_GREEN);
    // Out-of-bounds cell resets enable_color = 0; oversized cell_w > 16 returns 2 early
    evaluate_pickup_hover(&mut offhand, 9, 9, &gem186, 1, 1, 1, 0, &mob, 1, &items);
    assert_eq!(offhand.enable_color, 0);
    assert_eq!(
        evaluate_pickup_hover(&mut offhand, 0, 0, &gem186, 20, 1, 1, 0, &mob, 1, &items),
        2
    );
    let mut belt = InventoryGrid::new(65644, 1, 10, GridItemType::None, GridKind::SkillBelt);
    evaluate_pickup_hover(
        &mut belt,
        0,
        0,
        &Item {
            index: 5001,
            effects: [BonusEffect::default(); 3],
        },
        1,
        1,
        1,
        0,
        &mob,
        1,
        &items,
    );
    assert_eq!(belt.enable_color, ENABLE_COLOR_RED);
    let _ = delete_selected_short_skill(&mut belt, false, &mut [-1; 20], 100, 0);

    // CombineItem4 rejection error codes (302, 276, 192)
    let bad_sanc = Item {
        index: 1200,
        effects: [
            BonusEffect {
                effect: EF_SANC as u8,
                value: 5,
            },
            BonusEffect::default(),
            BonusEffect::default(),
        ],
    };
    assert_eq!(validate_combine_item4_slot(0, &bad_sanc, None, &items), Err(192));
    let sword2 = Item {
        index: 1201,
        effects: [
            BonusEffect {
                effect: EF_SANC as u8,
                value: 9,
            },
            BonusEffect::default(),
            BonusEffect::default(),
        ],
    };
    assert_eq!(validate_combine_item4_slot(1, &sword2, Some(&sword), &items), Ok(())); // 45 + 48 pair!
    assert_eq!(validate_combine_item4_slot(1, &sword2, None, &items), Err(276));
    assert_eq!(
        validate_combine_item4_slot(
            0,
            &Item {
                index: 9999,
                effects: [BonusEffect::default(); 3]
            },
            None,
            &items
        ),
        Err(192)
    );
    assert!(!is_quickslot_eligible(400, 1));
    assert!(!is_shift_splittable(&sword));
}

#[test]
fn tooltip_armor_shield_ring_sell_coupon_and_skill_master_branches() {
    let mut items = vec![ItemListEntry::default(); MAX_ITEMLIST];
    // +10 Coat armor (1100), +10 Shield (1300), Ring (1600), Unrefinable [B] (1700), Coupon/4107/4147/4998
    items[1100].name[..4].copy_from_slice(b"Cota");
    items[1100].pos = 4;
    items[1100].grade = 3;
    items[1100].price = 50_000;
    items[1100].effects[0] = StaticEffect {
        effect: i16::from(EF_AC),
        value: 120,
    };
    items[1100].effects[1] = StaticEffect {
        effect: i16::from(EF_HP),
        value: 80,
    };
    items[1100].effects[2] = StaticEffect {
        effect: i16::from(EF_CLASS),
        value: 255,
    };

    items[1300].name[..6].copy_from_slice(b"Escudo");
    items[1300].pos = 128;
    items[1300].unique = 51;
    items[1300].grade = 4;
    items[1300].price = 40_000;
    items[1300].effects[0] = StaticEffect {
        effect: i16::from(EF_AC),
        value: 90,
    };

    items[1600].name[..4].copy_from_slice(b"Anel");
    items[1600].pos = 256;
    items[1600].price = 25_000;
    items[1600].effects[0] = StaticEffect {
        effect: i16::from(EF_SPECIALALL),
        value: 15,
    };
    items[1600].effects[1] = StaticEffect {
        effect: i16::from(EF_SAVEMANA),
        value: 10,
    };

    items[1700].name[..5].copy_from_slice(b"Relic");
    items[1700].pos = 2;
    items[1700].effects[0] = StaticEffect {
        effect: i16::from(EF_REFLEVEL),
        value: 2,
    };
    items[1700].effects[1] = StaticEffect {
        effect: i16::from(EF_DAMAGE),
        value: 40,
    };

    items[2400].name[..4].copy_from_slice(b"Cria");
    items[2400].pos = 4096;
    items[2395].name[..3].copy_from_slice(b"Ovo");
    items[2395].pos = 4096;
    items[2365].name[..6].copy_from_slice(b"Fenrir");
    items[2365].pos = 4096;
    items[753].name[..4].copy_from_slice(b"Ouro");
    // Dual-wield pos=192 with req_lvl & wtype=3 and wtype=63 for format_two_handed_req
    for (id, wt, rl) in [(1750usize, 3i16, 2i16), (1751, 63, 0)] {
        items[id].name[..4].copy_from_slice(b"Dual");
        items[id].pos = 192;
        items[id].req_lvl = 60;
        items[id].req_str = 80;
        items[id].effects[0] = StaticEffect {
            effect: i16::from(EF_WTYPE),
            value: wt,
        };
        items[id].effects[1] = StaticEffect {
            effect: i16::from(EF_REFLEVEL),
            value: rl,
        };
    }
    items[5002].req_lvl = 50;
    items[5002].effects[0] = StaticEffect {
        effect: i16::from(EF_CLASS),
        value: 15,
    };
    items[5002].effects[1] = StaticEffect { effect: 22, value: 12 };
    // Grade 5..=26 & gloves (pos=16) & staff (pos=64, unique=47) items
    for (k, &gr) in [5i16, 6, 7, 8, 9, 10, 20, 21, 22, 24, 25, 26].iter().enumerate() {
        let id = 1800 + k;
        items[id].name[..4].copy_from_slice(b"Grad");
        items[id].pos = if k == 0 { 16 } else { 64 };
        items[id].unique = if k == 1 { 47 } else { 45 };
        items[id].grade = gr;
        items[id].price = 10_000;
    }

    for sk in [5002usize, 5026, 5050, 5074, 5402] {
        items[sk].name[..5].copy_from_slice(b"Magia");
    }

    let soa = ItemTableSoA::from_aos(&items);
    let mut spells = vec![SpellEntry::default(); MAX_SPELL_LIST];
    for s in [2usize, 26, 50, 74, 202] {
        spells[s].skill_point = 12;
        spells[s].mana_spent = 25;
        spells[s].range = 4;
        spells[s].party = 1;
        spells[s].passive = i32::from(s == 202);
        spells[s].affect_type = 2;
        spells[s].affect_value = 30;
        spells[s].affect_time = 60;
    }

    let mut msg_raw = vec![0u8; 2000 * 128];
    for (i, txt) in [
        (27, &b"Preco %d"[..]),
        (48, b"%s (Fixo)"),
        (138, b"Venda %d"),
        (282, b"%dBi"),
        (283, b"%d0000"),
        (284, b"G"),
        (285, b"Auto %s"),
        (601, b"Cupom %d"),
    ] {
        msg_raw[i * 128..i * 128 + txt.len()].copy_from_slice(txt);
    }
    let ih_raw = vec![0u8; MAX_ITEMLIST * ITEMHELP_ENTRY_BYTES];
    let mh_raw = vec![0u8; 11500 * MIXHELP_ENTRY_BYTES];
    let mut mob = Mob::default();
    mob.current_score.special = [80, 90, 100, 110];
    let icons = vec![5i32; MAX_ITEMLIST];
    let _ = resolve_grid_item_visual(
        &Item {
            index: 1300,
            effects: [
                BonusEffect {
                    effect: EF_SANC as u8,
                    value: 230,
                },
                BonusEffect::default(),
                BonusEffect::default(),
            ],
        },
        &items,
        &icons,
        RawMixHelpView::new(&mh_raw),
    );

    for is_mp in [0, 1, 2] {
        let ctx = TooltipContext {
            mob: &mob,
            original_face: 7, // Trans class
            skill_bonus: 5,
            tax: 10,
            is_mp,
            is_undo_shoplist: is_mp == 2,
            event_coupon_open: is_mp == 1,
            repurchase_indices: [0; 10],
            server_time: 200_000,
            weather: 2,
            human_pos: [2100.0, 2100.0],
            my_human_id: 100,
            char_id: 100,
            weapon_damage: 150,
            need_update: true,
            items: &items,
            item_soa: if is_mp == 0 { Some(&soa) } else { None },
            spells: &spells,
            item_help: RawItemHelpView::new(&ih_raw),
            mix_help: RawMixHelpView::new(&mh_raw),
            capsules: &[CapsuleInfo::default()],
            msgs: MessageTableView::new(&msg_raw),
        };
        let mut panel = TooltipPanel::default();
        let mut pkts = Vec::new();
        let vis = GridItemVisual {
            cell_w: 1,
            cell_h: 1,
            ..GridItemVisual::default()
        };

        for kind in [
            GridKind::Shop,
            GridKind::Sell,
            GridKind::TradeMy2,
            GridKind::SkillMaster,
        ] {
            let mut g = InventoryGrid::new(0, 4, 4, GridItemType::None, kind);
            g.trade_money = 125_000;
            for (x, it) in [
                Item {
                    index: 1100,
                    effects: [
                        BonusEffect {
                            effect: EF_SANC as u8,
                            value: 230,
                        },
                        BonusEffect {
                            effect: EF_HWORDGUILD as u8,
                            value: 2,
                        },
                        BonusEffect {
                            effect: EF_LWORDGUILD as u8,
                            value: 10,
                        },
                    ],
                },
                Item {
                    index: 1300,
                    effects: [
                        BonusEffect {
                            effect: EF_SANC as u8,
                            value: 9,
                        },
                        BonusEffect::default(),
                        BonusEffect::default(),
                    ],
                },
                Item {
                    index: 1600,
                    effects: [
                        BonusEffect {
                            effect: EF_SANC as u8,
                            value: 9,
                        },
                        BonusEffect::default(),
                        BonusEffect::default(),
                    ],
                },
                Item {
                    index: 1700,
                    effects: [
                        BonusEffect { effect: 126, value: 1 },
                        BonusEffect::default(),
                        BonusEffect::default(),
                    ],
                },
            ]
            .into_iter()
            .enumerate()
            {
                g.add_item(it, vis, x as i32, 0);
                let _ = evaluate_tooltip_hover(&mut panel, &mut g, x as i32, 0, true, &ctx, &mut pkts);
            }
            for (x, it) in [
                Item {
                    index: 2400,
                    effects: [
                        BonusEffect {
                            effect: EF_SANC as u8,
                            value: 5,
                        },
                        BonusEffect::default(),
                        BonusEffect::default(),
                    ],
                },
                Item {
                    index: 4107,
                    effects: [BonusEffect::default(); 3],
                },
                Item {
                    index: 4147,
                    effects: [BonusEffect::default(); 3],
                },
                Item {
                    index: 4998,
                    effects: [BonusEffect::default(); 3],
                },
            ]
            .into_iter()
            .enumerate()
            {
                g.add_item(it, vis, x as i32, 1);
                let _ = evaluate_tooltip_hover(&mut panel, &mut g, x as i32, 1, true, &ctx, &mut pkts);
            }
            for (x, sk_id) in [5002i16, 5026, 5050, 5074].into_iter().enumerate() {
                g.add_item(
                    Item {
                        index: sk_id,
                        effects: [BonusEffect::default(); 3],
                    },
                    vis,
                    x as i32,
                    2,
                );
                let _ = evaluate_tooltip_hover(&mut panel, &mut g, x as i32, 2, true, &ctx, &mut pkts);
            }
            g.add_item(
                Item {
                    index: 5402,
                    effects: [BonusEffect::default(); 3],
                },
                vis,
                0,
                3,
            );
            let _ = evaluate_tooltip_hover(&mut panel, &mut g, 0, 3, true, &ctx, &mut pkts);
        }
        // Sweep all grade 5..=26 and +10 sanc_calc 0..=3 branches
        let mut g_gr = InventoryGrid::new(0, 4, 4, GridItemType::None, GridKind::Default);
        for k in 0..12usize {
            let sval = if k < 4 { 230 + k as u8 } else { 9 };
            g_gr.empty();
            g_gr.add_item(
                Item {
                    index: (1800 + k) as i16,
                    effects: [
                        BonusEffect {
                            effect: EF_SANC as u8,
                            value: sval,
                        },
                        BonusEffect::default(),
                        BonusEffect::default(),
                    ],
                },
                vis,
                0,
                0,
            );
            let _ = evaluate_tooltip_hover(&mut panel, &mut g_gr, 0, 0, true, &ctx, &mut pkts);
        }

        // Cover header variants, two-handed reqs, sanc_succ %, and nightmare ticket variants
        for it in [
            Item {
                index: 411,
                effects: [BonusEffect::default(); 3],
            },
            Item {
                index: 412,
                effects: [BonusEffect::default(); 3],
            },
            Item {
                index: 753,
                effects: [BonusEffect::default(); 3],
            },
            Item {
                index: 2395,
                effects: [
                    BonusEffect {
                        effect: EF_SANC as u8,
                        value: 5,
                    },
                    BonusEffect { effect: 0, value: 3 },
                    BonusEffect::default(),
                ],
            },
            Item {
                index: 2365,
                effects: [
                    BonusEffect { effect: 2, value: 5 },
                    BonusEffect::default(),
                    BonusEffect { effect: 0, value: 12 },
                ],
            },
            Item {
                index: 1100,
                effects: [
                    BonusEffect {
                        effect: EF_SANC as u8,
                        value: 5,
                    },
                    BonusEffect { effect: 56, value: 1 },
                    BonusEffect { effect: 57, value: 2 },
                ],
            },
            Item {
                index: 1750,
                effects: [
                    BonusEffect {
                        effect: EF_SANC as u8,
                        value: 45,
                    },
                    BonusEffect::default(),
                    BonusEffect::default(),
                ],
            },
            Item {
                index: 1751,
                effects: [
                    BonusEffect {
                        effect: EF_SANC as u8,
                        value: 45,
                    },
                    BonusEffect::default(),
                    BonusEffect::default(),
                ],
            },
            Item {
                index: 3325,
                effects: [BonusEffect::default(); 3],
            },
            Item {
                index: 3326,
                effects: [BonusEffect::default(); 3],
            },
            Item {
                index: 3328,
                effects: [BonusEffect::default(); 3],
            },
        ] {
            panel.last_nightmare_time = 0;
            g_gr.empty();
            g_gr.add_item(it, vis, 0, 0);
            let _ = evaluate_tooltip_hover(&mut panel, &mut g_gr, 0, 0, true, &ctx, &mut pkts);
        }
    }

    // Cover page spill in plan_buy_item (inv[0] full, inv[1] open) & plan_automove (cargo[0] full, cargo[1] open)
    let vis1 = GridItemVisual {
        cell_w: 1,
        cell_h: 1,
        ..GridItemVisual::default()
    };
    let dummy = Item {
        index: 412,
        effects: [BonusEffect::default(); 3],
    };
    let mut invs2 = [
        InventoryGrid::new(67072, 1, 1, GridItemType::None, GridKind::Default),
        InventoryGrid::new(67073, 1, 1, GridItemType::None, GridKind::Default),
        InventoryGrid::new(67074, 1, 1, GridItemType::None, GridKind::Default),
        InventoryGrid::new(67075, 1, 1, GridItemType::None, GridKind::Default),
    ];
    invs2[0].add_item(dummy, vis1, 0, 0);
    let mut shop2 = InventoryGrid::new(0, 4, 4, GridItemType::None, GridKind::Shop);
    shop2.add_item(dummy, vis1, 0, 0);
    assert!(matches!(
        plan_buy_item(&shop2, 0, 0, 0, &invs2, 100, false, 0, &items, false),
        BuyAction::SendPacket(_)
    ));

    let mut cargos2 = [
        InventoryGrid::new(67328, 1, 1, GridItemType::None, GridKind::Cargo),
        InventoryGrid::new(67329, 1, 1, GridItemType::None, GridKind::Cargo),
        InventoryGrid::new(67330, 1, 1, GridItemType::None, GridKind::Cargo),
    ];
    cargos2[0].add_item(dummy, vis1, 0, 0);
    assert!(
        plan_automove(&invs2[0], 0, 0, 0, &invs2, 0, &cargos2, 100, 0, &items, false)
            .1
            .is_some()
    );

    // Cover volatile drops 180/235/239/241 on GridItemType::Left
    items[1250].pos = 64;
    items[1250].grade = 6;
    items[3320].effects[0] = StaticEffect {
        effect: i16::from(EF_VOLATILE),
        value: 235,
    };
    items[3321].effects[0] = StaticEffect {
        effect: i16::from(EF_VOLATILE),
        value: 239,
    };
    items[3322].effects[0] = StaticEffect {
        effect: i16::from(EF_VOLATILE),
        value: 241,
    };
    let mut left_g = InventoryGrid::new(0, 1, 1, GridItemType::Left, GridKind::Default);
    left_g.add_item(
        Item {
            index: 1250,
            effects: [BonusEffect::default(); 3],
        },
        vis1,
        0,
        0,
    );
    for g_id in [3320i16, 3321, 3322] {
        let _ = evaluate_pickup_hover(
            &mut left_g,
            0,
            0,
            &Item {
                index: g_id,
                effects: [BonusEffect::default(); 3],
            },
            1,
            1,
            1,
            0,
            &mob,
            1,
            &items,
        );
    }
    for id in [
        415i16, 430, 646, 685, 1739, 3205, 3311, 3320, 3370, 3383, 3431, 3472, 3477, 4097, 4145,
    ] {
        assert!(is_quickslot_eligible(id, 0));
    }
}
