//! Comprehensive unit, edge-case, NPC `HardCode`, QoL state, error-path, and
//! `proptest` property tests for `tmclient-gameplay`.

#![forbid(unsafe_code)]

use std::path::Path;

use proptest::prelude::*;
use tmclient_common::codecs::ITEMLIST_ENTRY_BYTES;
use tmclient_common::effects::{EF_AMOUNT, EF_CLASS, EF_MAXCOL, EF_SANC, EF_STARTCOL, EF_TRANS};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::raw_view::RawItemListView;
use tmclient_common::types::{
    BonusEffect, Item, ItemListEntry, MAX_ITEMLIST, MAX_MIX_NEED, MAX_MIX_RESULT, MAX_STRING, MIX_NEED_RECORD_BYTES,
    MIX_RESULT_RECORD_BYTES, MIXLIST_EXPECTED_BYTES, StaticEffect,
};
use tmclient_gameplay::mix_inventory::InventoryGrid;
use tmclient_gameplay::mix_predicates::{
    is_celestial_mix_stone, is_item_option_satisfaction_aos, is_item_option_satisfaction_soa, is_need16_target_item,
    is_same_item, is_same_myitem, my_get_item_sanc,
};
use tmclient_gameplay::mix_raw::{
    check_inv_raw, click_inv_item_raw, decode_my_item_bytes, decode_split_mixlist, do_combine_raw,
    is_item_option_satisfaction_raw,
};
use tmclient_gameplay::mix_session::MixSession;
use tmclient_gameplay::mix_soa::MixTableSoA;
use tmclient_gameplay::mix_types::{
    COLOR_INV_SELECTED, COLOR_TEXT_MISSING, COLOR_TEXT_READY, CombinePacket, MixNeedRule, MixOption, MixResultRecipe,
    MyBonusEffect, MyItem, NeedItemRef, decode_mixlist_bytes,
};
use tmclient_gameplay::qol_catalog::{
    DESTINATIONS, LOOT_CAT_ALL, LOOT_CAT_POTIONS, LOOT_GRADE_ALL, LOOT_HELP, LOOT_QUALITY_ALL, QolCatalogSoA,
    find_destination_by_id,
};
use tmclient_gameplay::qol_engine::{LootFilterPacket, PlayerSnapshot, QolEngine};
use tmclient_gameplay::qol_format::{
    contains_case_insensitive, format_grade_summary, format_hud_tooltip, format_quality_summary, format_uint_with_dots,
    matches_search_scalar,
};
use tmclient_gameplay::qol_packets::decode_loot_filter_packet;
use tmclient_gameplay::workload::{Fnv1a64, GameplayAssets, Lcg, run_seed};

#[test]
fn mix_types_and_predicates_cover_all_refinement_and_option_branches() {
    assert!(decode_mixlist_bytes(&[0u8; 128]).is_none());
    let empty_raw = vec![0u8; MIXLIST_EXPECTED_BYTES];
    let (recipes, mut needs) = decode_mixlist_bytes(&empty_raw).unwrap();
    assert_eq!(recipes.len(), MAX_MIX_RESULT);

    let mut pkt = CombinePacket {
        size: 84,
        msg_type: 0x3A6,
        char_id: 55,
        ..Default::default()
    };
    pkt.carry_pos[0] = 12;
    let wire = pkt.to_le_bytes();
    assert_eq!(u16::from_le_bytes([wire[4], wire[5]]), 0x3A6);
    assert_eq!(wire[76], 12);

    // Excluded refinement ranges & painted slots 0, 1, 2
    for excluded in [2335i16, 3250, 3990] {
        let m = MyItem {
            index: excluded,
            effects: [MyBonusEffect {
                effect: EF_SANC,
                value: 9,
                s_value: 9,
            }; 3],
        };
        assert_eq!(my_get_item_sanc(&m), 0);
    }
    for slot in 0..3 {
        let mut effects = [MyBonusEffect::default(); 3];
        effects[slot] = MyBonusEffect {
            effect: (EF_STARTCOL + slot as u8) as i8,
            value: 7,
            s_value: 7,
        };
        assert_eq!(my_get_item_sanc(&MyItem { index: 804, effects }), 7);

        let mut sanc_effs = [MyBonusEffect::default(); 3];
        sanc_effs[slot] = MyBonusEffect {
            effect: EF_SANC,
            value: 9,
            s_value: 9,
        };
        assert_eq!(
            my_get_item_sanc(&MyItem {
                index: 804,
                effects: sanc_effs
            }),
            9
        );
    }
    let special_786 = MyItem {
        index: 786,
        effects: [
            MyBonusEffect {
                effect: EF_SANC,
                value: 25,
                s_value: 25,
            },
            MyBonusEffect::default(),
            MyBonusEffect::default(),
        ],
    };
    assert_eq!(my_get_item_sanc(&special_786), 25);
    const { assert!(EF_MAXCOL >= EF_STARTCOL) };

    // IsSameItem & IsSameMyItem edge branches
    let my_req = MyItem {
        index: 413,
        effects: [
            MyBonusEffect {
                effect: EF_AMOUNT,
                value: 10,
                s_value: 10,
            },
            MyBonusEffect {
                effect: EF_SANC,
                value: 5,
                s_value: 5,
            },
            MyBonusEffect::default(),
        ],
    };
    let mut cand = Item::empty();
    cand.index = 412;
    assert_eq!(is_same_myitem(&my_req, &cand, 4), 0);
    cand.index = 413;
    assert_eq!(is_same_myitem(&my_req, &cand, 4), 0); // missing EF_AMOUNT
    cand.effects[0] = BonusEffect {
        effect: EF_AMOUNT as u8,
        value: 9,
    };
    assert_eq!(is_same_myitem(&my_req, &cand, 4), 0); // wrong value
    cand.effects[0].value = 10;
    assert_eq!(is_same_myitem(&my_req, &cand, 4), 0); // sanc 0 < 5
    cand.effects[1] = BonusEffect {
        effect: EF_SANC as u8,
        value: 6,
    };
    assert_eq!(is_same_myitem(&my_req, &cand, 4), 1);
    assert_eq!(is_same_item(&cand, &cand, 4), 1);

    // IsItemOption_Satisfaction on 15, 16, 20, class, pos, OOB
    let mut item_list = vec![ItemListEntry::default(); MAX_ITEMLIST];
    item_list[2500].unique = 47; // grade = 7
    item_list[2500].pos = 4;
    item_list[2500].effects[0] = StaticEffect {
        effect: EF_CLASS as i16,
        value: 1,
    };
    item_list[2501].unique = 45; // grade = 5 (fails look != 1 && grade <= 5)
    item_list[2501].pos = 4;
    item_list[2502].unique = 0; // fails unique == 0

    needs[30].option = MixOption {
        d_class: [1, 2],
        d_pos: [2, 8],
    };
    let mix_soa = MixTableSoA::from_aos(&recipes, &needs);
    let item_soa = ItemTableSoA::from_aos(&item_list);

    for idx in [1234i16, 1370, 1520, 1670, 1714, 1905, 800] {
        let mut it = Item::empty();
        it.index = idx;
        assert_eq!(is_celestial_mix_stone(idx), idx != 800);
        assert_eq!(
            is_item_option_satisfaction_aos(15, &it, &needs, &item_list),
            is_item_option_satisfaction_soa(15, &it, &mix_soa, &item_soa)
        );
    }
    for idx in [
        1221i16, 1356, 1506, 1656, 1711, 2491, 2552, 2613, 2674, 2731, 2792, 2860, 2864, 2896, 2937, 999,
    ] {
        let mut it = Item::empty();
        it.index = idx;
        assert_eq!(is_need16_target_item(idx), idx != 999);
        assert_eq!(
            is_item_option_satisfaction_aos(16, &it, &needs, &item_list),
            is_item_option_satisfaction_soa(16, &it, &mix_soa, &item_soa)
        );
    }
    for idx in [-5i16, 2500, 2501, 2502] {
        let mut it = Item::empty();
        it.index = idx;
        assert_eq!(
            is_item_option_satisfaction_aos(20, &it, &needs, &item_list),
            is_item_option_satisfaction_soa(20, &it, &mix_soa, &item_soa)
        );
    }
    let mut trans_it = Item::empty();
    trans_it.index = 2500;
    trans_it.effects[0] = BonusEffect {
        effect: EF_TRANS as u8,
        value: 1,
    };
    assert_eq!(is_item_option_satisfaction_soa(30, &trans_it, &mix_soa, &item_soa), 1);
    trans_it.effects[0].value = 3;
    assert_eq!(is_item_option_satisfaction_soa(30, &trans_it, &mix_soa, &item_soa), 0);
}

#[test]
fn mix_session_hard_code_npcs_54_55_56_67_and_submenu_branches() {
    let mut recipes = vec![MixResultRecipe::default(); MAX_MIX_RESULT];
    let mut needs = vec![MixNeedRule::default(); MAX_MIX_NEED];
    let mut items = vec![ItemListEntry::default(); MAX_ITEMLIST];
    let mut msgs = vec![[0u8; 128]; MAX_STRING];
    msgs[262][..4].copy_from_slice(b"E262");
    msgs[273][..4].copy_from_slice(b"E273");
    msgs[274][..4].copy_from_slice(b"E274");
    msgs[275][..4].copy_from_slice(b"E275");
    msgs[276][..4].copy_from_slice(b"E276");
    msgs[359][..4].copy_from_slice(b"E359");
    msgs[412][..4].copy_from_slice(b"E412");
    msgs[413][..4].copy_from_slice(b"E413");
    msgs[414][..4].copy_from_slice(b"E414");

    items[804].name[..5].copy_from_slice(b"Sword");
    items[805].name[..3].copy_from_slice(b"Axe");
    items[3000].unique = 49; // grade 9
    items[3000].pos = 4;
    items[3000].effects[0] = StaticEffect {
        effect: EF_CLASS as i16,
        value: 1,
    };
    items[3001].unique = 47; // grade 7 (valid look=1 && grade>6 && grade!=9)
    items[3001].pos = 4;
    items[3001].effects[0] = StaticEffect {
        effect: EF_CLASS as i16,
        value: 1,
    };
    items[3002].unique = 49; // grade 9 invalid as target2
    items[3002].pos = 4;
    items[3002].effects[0] = StaticEffect {
        effect: EF_CLASS as i16,
        value: 1,
    };

    // Submenu recipe (Access == 2) + NPC 54, 55, 56, 67
    recipes[8].npc_head = 68;
    recipes[8].need_list[0] = NeedItemRef { access: 2, d_index: 1 };
    recipes[27].npc_head = 1;
    recipes[27].item_info.index = 2441;
    recipes[27].need_list[0] = NeedItemRef { access: 1, d_index: 1 };
    needs[1].volume = 2;
    needs[1].grid_item.index = 2441;

    recipes[10].npc_head = 54;
    recipes[10].npc_x = 19;
    recipes[10].npc_y = 13;
    recipes[10].msg_opcode = 934;
    recipes[10].need_list[0] = NeedItemRef {
        access: 0,
        d_index: 804,
    };
    recipes[10].need_list[1] = NeedItemRef {
        access: 0,
        d_index: 804,
    };

    recipes[11].npc_head = 55;
    recipes[11].msg_opcode = 949;
    recipes[11].cost = 500;
    recipes[11].need_list[0] = NeedItemRef {
        access: 0,
        d_index: 804,
    };
    recipes[11].need_list[1] = NeedItemRef {
        access: 0,
        d_index: 805,
    };

    recipes[9].npc_head = 56;
    recipes[9].msg_opcode = 954;
    recipes[9].need_list[0] = NeedItemRef {
        access: 0,
        d_index: 3000,
    };
    recipes[9].need_list[1] = NeedItemRef {
        access: 0,
        d_index: 3001,
    };

    recipes[20].npc_head = 67;
    recipes[20].npc_x = 25;
    recipes[20].npc_y = 13;
    recipes[20].msg_opcode = 738;
    recipes[20].need_list[0] = NeedItemRef {
        access: 0,
        d_index: 1901,
    };
    recipes[20].need_list[1] = NeedItemRef {
        access: 0,
        d_index: 2491,
    };
    recipes[20].need_list[2] = NeedItemRef {
        access: 0,
        d_index: 772,
    };

    let mix_soa = MixTableSoA::from_aos(&recipes, &needs);
    let item_soa = ItemTableSoA::from_aos(&items);
    let mut s = MixSession::new(77);
    let mut inv = InventoryGrid::new();

    // Count == 0 -> msg 412; set_text_list when result_index == -1 -> safe "0"
    s.clear_grid_list();
    s.set_text_list_soa(&mix_soa, &items, &msgs);
    assert_eq!(s.cost_slice(), b"0");
    assert!(
        s.do_combine_soa(&inv, 1000, &mix_soa, &item_soa, &items, &msgs)
            .is_none()
    );
    assert_eq!(s.msg_slice(), b"E412");

    // Access == 2 transition -> NPC 1, then count == 1 insufficient volume -> msg 413
    s.set_need_item_recipe_soa(8, false, &mix_soa);
    assert_eq!(s.npc_head, 1);
    s.select_result_soa(Some(0), 0, false, &mix_soa);
    assert!(
        s.do_combine_soa(&inv, 1000, &mix_soa, &item_soa, &items, &msgs)
            .is_none()
    );
    assert_eq!(s.msg_slice(), b"E413");

    // NPC 54: stone in slot 0 -> 274; missing slot 1 -> 274; valid -> Some
    s.result_item_list_set_soa(54, 19, 13, false, &mix_soa);
    s.set_need_item_recipe_soa(10, false, &mix_soa);
    inv.clear();
    let mut st = Item::empty();
    st.index = 1901;
    inv.set_cell(0, 0, 0, Some(st));
    s.combine_pkt.carry_pos[0] = 0;
    assert!(
        s.do_combine_soa(&inv, 1000, &mix_soa, &item_soa, &items, &msgs)
            .is_none()
    );
    let mut ok_it = Item::empty();
    ok_it.index = 804;
    inv.set_cell(0, 0, 0, Some(ok_it));
    assert!(
        s.do_combine_soa(&inv, 1000, &mix_soa, &item_soa, &items, &msgs)
            .is_none()
    ); // item2 missing
    inv.set_cell(0, 0, 1, Some(ok_it));
    s.combine_pkt.carry_pos[1] = 1;
    assert!(
        s.do_combine_soa(&inv, 1000, &mix_soa, &item_soa, &items, &msgs)
            .is_some()
    );

    // NPC 55: insufficient coin -> 414; mismatched names -> 262; EF_TRANS==3 -> 359; matching names -> Some
    s.result_item_list_set_soa(55, 0, 0, false, &mix_soa);
    s.set_need_item_recipe_soa(11, false, &mix_soa);
    inv.clear();
    let mut axe = Item::empty();
    axe.index = 805;
    inv.set_cell(0, 0, 0, Some(ok_it));
    inv.set_cell(0, 0, 1, Some(axe));
    s.check_inv_soa(&mut inv, &mix_soa, &items, &msgs);
    assert_eq!(s.rows[0].name_color, COLOR_TEXT_READY);
    assert_eq!(inv.cell_color(0, 0, 0), COLOR_INV_SELECTED);
    assert!(
        s.do_combine_soa(&inv, 100, &mix_soa, &item_soa, &items, &msgs)
            .is_none()
    );
    assert_eq!(s.msg_slice(), b"E414");
    assert!(
        s.do_combine_soa(&inv, 1000, &mix_soa, &item_soa, &items, &msgs)
            .is_none()
    );
    assert_eq!(s.msg_slice(), b"E262");
    let mut trans3 = ok_it;
    trans3.effects[0] = BonusEffect {
        effect: EF_TRANS as u8,
        value: 3,
    };
    inv.set_cell(0, 0, 0, Some(trans3));
    assert!(
        s.do_combine_soa(&inv, 1000, &mix_soa, &item_soa, &items, &msgs)
            .is_none()
    );
    assert_eq!(s.msg_slice(), b"E359");
    inv.set_cell(0, 0, 0, Some(ok_it));
    inv.set_cell(0, 0, 1, Some(ok_it));
    assert!(
        s.do_combine_soa(&inv, 1000, &mix_soa, &item_soa, &items, &msgs)
            .is_some()
    );

    // NPC 56: valid grade9 + grade7 -> Some; target2 grade9 -> 275
    s.result_item_list_set_soa(56, 0, 0, false, &mix_soa);
    s.set_need_item_recipe_soa(9, false, &mix_soa);
    inv.clear();
    let mut i3000 = Item::empty();
    i3000.index = 3000;
    let mut i3001 = Item::empty();
    i3001.index = 3001;
    inv.set_cell(0, 0, 0, Some(i3000));
    inv.set_cell(0, 0, 1, Some(i3001));
    s.check_inv_soa(&mut inv, &mix_soa, &items, &msgs);
    assert!(
        s.do_combine_soa(&inv, 1000, &mix_soa, &item_soa, &items, &msgs)
            .is_some()
    );
    let mut i3002 = Item::empty();
    i3002.index = 3002;
    inv.set_cell(0, 0, 1, Some(i3002));
    assert!(
        s.do_combine_soa(&inv, 1000, &mix_soa, &item_soa, &items, &msgs)
            .is_none()
    );
    assert_eq!(s.msg_slice(), b"E275");

    // NPC 67 (25, 13): Celestial stone 1901 +9, armor 2491 +15 (250), catalyst 772 -> Some
    s.result_item_list_set_soa(67, 25, 13, false, &mix_soa);
    s.set_need_item_recipe_soa(20, false, &mix_soa);
    inv.clear();
    let mut stone9 = Item::empty();
    stone9.index = 1901;
    stone9.effects[0] = BonusEffect {
        effect: EF_SANC as u8,
        value: 9,
    };
    let mut arm15 = Item::empty();
    arm15.index = 2491;
    arm15.effects[0] = BonusEffect {
        effect: EF_SANC as u8,
        value: 250,
    };
    let mut cat772 = Item::empty();
    cat772.index = 772;
    inv.set_cell(0, 0, 0, Some(stone9));
    inv.set_cell(0, 0, 1, Some(arm15));
    inv.set_cell(0, 0, 2, Some(cat772));
    s.combine_pkt.carry_pos[0] = 0;
    s.combine_pkt.carry_pos[1] = 1;
    s.combine_pkt.carry_pos[2] = 2;
    assert!(
        s.do_combine_soa(&inv, 1000, &mix_soa, &item_soa, &items, &msgs)
            .is_some()
    );
    assert!(s.do_combine_aos(&inv, 1000, &recipes, &needs, &items, &msgs).is_some());

    // Exhaustive NPC 67 armor + catalyst pairs & negative cases, plus NPC 56 273/276
    let npc67_pairs: [(i16, i16, i16); 27] = [
        (1901, 2491, 772),
        (1902, 2551, 772),
        (1903, 2611, 772),
        (1904, 2671, 772),
        (1905, 2731, 772),
        (1906, 2791, 772),
        (1907, 2859, 772),
        (1908, 2863, 772),
        (1909, 2895, 772),
        (1910, 2935, 772),
        (1234, 1221, 542),
        (1235, 1222, 542),
        (1236, 1223, 542),
        (1237, 1224, 542),
        (1369, 1356, 542),
        (1370, 1357, 542),
        (1371, 1358, 542),
        (1372, 1359, 542),
        (1519, 1506, 542),
        (1520, 1507, 542),
        (1521, 1508, 542),
        (1522, 1509, 542),
        (1669, 1656, 542),
        (1670, 1657, 542),
        (1671, 1658, 542),
        (1672, 1659, 542),
        (1714, 1711, 772),
    ];
    for (st_id, arm_id, cat_id) in npc67_pairs {
        stone9.index = st_id;
        arm15.index = arm_id;
        cat772.index = cat_id;
        inv.set_cell(0, 0, 0, Some(stone9));
        inv.set_cell(0, 0, 1, Some(arm15));
        inv.set_cell(0, 0, 2, Some(cat772));
        assert!(
            s.do_combine_soa(&inv, 1000, &mix_soa, &item_soa, &items, &msgs)
                .is_some()
        );
        let mut wrong_cat = cat772;
        wrong_cat.index = 999;
        inv.set_cell(0, 0, 2, Some(wrong_cat));
        assert!(
            s.do_combine_soa(&inv, 1000, &mix_soa, &item_soa, &items, &msgs)
                .is_none()
        );
    }
    stone9.index = 999; // invalid non-stone at NPC 67
    inv.set_cell(0, 0, 0, Some(stone9));
    assert!(
        s.do_combine_soa(&inv, 1000, &mix_soa, &item_soa, &items, &msgs)
            .is_none()
    );

    // NPC 56 grade1 != 9 (273), pos & 63 == 0 (276), look1 != look2 (276)
    items[3010].unique = 45;
    items[3010].pos = 4;
    items[3011].unique = 49;
    items[3011].pos = 64; // & 63 == 0
    items[3012].unique = 47;
    items[3012].pos = 4;
    items[3012].effects[0] = StaticEffect {
        effect: EF_CLASS as i16,
        value: 2,
    };
    let item_soa2 = ItemTableSoA::from_aos(&items);
    s.result_item_list_set_soa(56, 0, 0, false, &mix_soa);
    s.set_need_item_recipe_soa(9, false, &mix_soa);
    let mut t1 = Item::empty();
    t1.index = 3010;
    let mut t2 = Item::empty();
    t2.index = 3001;
    inv.set_cell(0, 0, 0, Some(t1));
    inv.set_cell(0, 0, 1, Some(t2));
    s.combine_pkt.carry_pos[0] = 0;
    s.combine_pkt.carry_pos[1] = 1;
    assert!(
        s.do_combine_soa(&inv, 1000, &mix_soa, &item_soa2, &items, &msgs)
            .is_none()
    );
    assert_eq!(s.msg_slice(), b"E273");
    t1.index = 3011;
    inv.set_cell(0, 0, 0, Some(t1));
    assert!(
        s.do_combine_soa(&inv, 1000, &mix_soa, &item_soa2, &items, &msgs)
            .is_none()
    );
    assert_eq!(s.msg_slice(), b"E276");
    t1.index = 3000;
    t2.index = 3012;
    inv.set_cell(0, 0, 0, Some(t1));
    inv.set_cell(0, 0, 1, Some(t2));
    assert!(
        s.do_combine_soa(&inv, 1000, &mix_soa, &item_soa2, &items, &msgs)
            .is_none()
    );
    assert_eq!(s.msg_slice(), b"E276");
    assert_eq!(COLOR_TEXT_MISSING, 0xFFAA_0000);
}

#[test]
fn qol_engine_catalog_packets_and_config_cover_all_paths() {
    assert_eq!(DESTINATIONS.len(), 28);
    assert_eq!(LOOT_HELP.len(), 10);
    assert!(find_destination_by_id(999).is_none());
    assert!(decode_loot_filter_packet(&[0u8; 10]).is_none());
    let mut raw28 = [0u8; 28];
    raw28[12] = 1;
    raw28[13] = 0x15;
    raw28[16] = 0x7F;
    let dec = decode_loot_filter_packet(&raw28).unwrap();
    assert_eq!((dec.enabled, dec.grade_mask, dec.category_mask), (1, 0x15, 0x7F));

    let soa = QolCatalogSoA::new();
    for (idx, d) in DESTINATIONS.iter().enumerate() {
        for q in ["", "Armia", "Kefra", "Gelo", "Dungeon", "Zakum", "XYZ_NO_MATCH"] {
            assert_eq!(soa.matches_search(idx, q), matches_search_scalar(d, q));
        }
    }
    assert!(contains_case_insensitive("Área de Farm", "farm"));
    assert!(!contains_case_insensitive("abc", "abcdef"));
    assert_eq!(format_uint_with_dots(1_000), "1.000");
    assert_eq!(format_grade_summary(0), "Grades: Nenhuma");
    assert_eq!(format_quality_summary(0), "Qualidades: Nenhuma");
    assert!(format_hud_tooltip(false, 0, 0).contains("Desativado"));

    let mut qol = QolEngine::default();
    qol.init_with_config(Some("enabled=1\ncategory_mask=127\ngrade_mask=63\nquality_mask=15\n"));
    qol.init_with_config(Some("enabled=0\n")); // idempotent once initialized
    assert!(qol.loot_enabled);
    assert!(qol.update_periodic(0, true).is_none());
    assert!(qol.update_periodic(12, true).is_some());
    assert!(qol.update_periodic(12, true).is_none()); // already synced

    // Multi-byte UTF-8 search truncation at 63 bytes
    let long_utf8 = "Á".repeat(40); // 80 UTF-8 bytes
    qol.set_search(&long_utf8);
    assert!(qol.search_query.len() <= 63);

    // Dead, under-leveled Mortal, Evolved override, Cooldown, GM override
    let dead = PlayerSnapshot {
        char_id: 5,
        hp: 0,
        raw_level: -1,
        equip0_index: 0,
    };
    assert_eq!(dead.display_level(), 1);
    assert_eq!(qol.can_teleport_to_id(29, &dead, 10_000).reason, "Personagem morto");
    assert_eq!(
        qol.can_teleport_to_id(999, &dead, 10_000).reason,
        "Selecione um destino"
    );

    let low_mortal = PlayerSnapshot {
        char_id: 5,
        hp: 500,
        raw_level: 10,
        equip0_index: 1,
    };
    let chk_low = qol.can_teleport_to_id(29, &low_mortal, 10_000);
    assert!(!chk_low.allowed);
    assert_eq!(chk_low.reason, "Nível mínimo: 350");

    let evolved = PlayerSnapshot {
        char_id: 5,
        hp: 500,
        raw_level: 10,
        equip0_index: 6,
    };
    assert!(qol.try_teleport_id(29, &evolved, 10_000, Some(&soa)).is_some());
    let cd_chk = qol.can_teleport_to_id(1, &evolved, 12_000);
    assert!(!cd_chk.allowed);
    assert_eq!(cd_chk.reason, "Aguarde 3s...");
    assert_eq!(cd_chk.cooldown_permille, 400);

    let gm = PlayerSnapshot {
        char_id: 5,
        hp: 500,
        raw_level: 1005,
        equip0_index: 1,
    };
    assert!(qol.can_teleport_to_id(29, &gm, 12_000).allowed);

    assert!(qol.apply_loot_preset(0));
    assert!(qol.apply_loot_preset(1));
    assert!(qol.apply_loot_preset(2));
    assert!(!qol.apply_loot_preset(9));
    qol.reset();
    assert!(!qol.initialized);
    assert_eq!(LOOT_CAT_POTIONS & LOOT_CAT_ALL, LOOT_CAT_POTIONS);
    assert_eq!(LOOT_GRADE_ALL, 0x3F);
    assert_eq!(LOOT_QUALITY_ALL, 0x0F);
}

#[test]
fn real_assets_aos_and_soa_match_across_seeds() {
    let layer = Path::new("../..").join("build/migration-tmclient-common/client-layer");
    assert!(GameplayAssets::load(Path::new("/nonexistent_derust_dir")).is_err());
    if !layer.exists() {
        return;
    }
    let assets = GameplayAssets::load(&layer).expect("load real client-layer");
    let mut mix_a = MixSession::new(1001);
    let mut mix_s = MixSession::new(1001);
    let mut inv_a = InventoryGrid::new();
    let mut inv_s = InventoryGrid::new();
    let mut pkts_a = Vec::new();
    let mut pkts_s = Vec::new();

    for seed in 0..16 {
        let da = run_seed(seed, &assets, &mut mix_a, &mut inv_a, &mut pkts_a, false, true);
        let ds = run_seed(seed, &assets, &mut mix_s, &mut inv_s, &mut pkts_s, true, true);
        assert_eq!(da, ds, "AoS vs SoA mismatch at seed {seed}");
    }

    let mut rng = Lcg(7);
    let mut fnv = Fnv1a64::default();
    fnv.i32(rng.range(0, 10));
    assert_ne!(fnv.0, 0);
}

#[test]
fn mix_raw_zero_copy_adapters_cover_check_click_and_combine() {
    assert!(decode_split_mixlist(&[0u8; 8], &[0u8; 8]).is_none());
    let res_raw = vec![0u8; MAX_MIX_RESULT * MIX_RESULT_RECORD_BYTES];
    let need_raw = vec![0u8; MAX_MIX_NEED * MIX_NEED_RECORD_BYTES];
    let mut soa = decode_split_mixlist(&res_raw, &need_raw).unwrap();
    let my = decode_my_item_bytes(&[12, 0, 43, 9, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(my.index, 12);

    let mut raw_items = vec![0u8; MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES];
    raw_items[804 * ITEMLIST_ENTRY_BYTES..804 * ITEMLIST_ENTRY_BYTES + 5].copy_from_slice(b"Blade");
    raw_items[805 * ITEMLIST_ENTRY_BYTES..805 * ITEMLIST_ENTRY_BYTES + 3].copy_from_slice(b"Bow");
    raw_items[3000 * ITEMLIST_ENTRY_BYTES + 132..3000 * ITEMLIST_ENTRY_BYTES + 134]
        .copy_from_slice(&49i16.to_le_bytes());
    raw_items[3000 * ITEMLIST_ENTRY_BYTES + 134..3000 * ITEMLIST_ENTRY_BYTES + 136]
        .copy_from_slice(&4i16.to_le_bytes());
    raw_items[3001 * ITEMLIST_ENTRY_BYTES + 132..3001 * ITEMLIST_ENTRY_BYTES + 134]
        .copy_from_slice(&47i16.to_le_bytes());
    raw_items[3001 * ITEMLIST_ENTRY_BYTES + 134..3001 * ITEMLIST_ENTRY_BYTES + 136]
        .copy_from_slice(&4i16.to_le_bytes());

    let raw_msgs = vec![0u8; MAX_STRING * 128];
    let view = RawItemListView::new(&raw_items);

    for idx in [1234i16, 2491, 3001, -1] {
        let mut it = Item::empty();
        it.index = idx;
        let _ = is_item_option_satisfaction_raw(15, &it, &soa, &view);
        let _ = is_item_option_satisfaction_raw(16, &it, &soa, &view);
        let _ = is_item_option_satisfaction_raw(20, &it, &soa, &view);
    }

    soa.need_list[1][0] = NeedItemRef {
        access: 0,
        d_index: 804,
    };
    soa.need_list[1][1] = NeedItemRef { access: 1, d_index: 2 };
    soa.need_meta[2].volume = 1;
    soa.need_meta[2].list_index_arr = [800, 900, 0, 0, 0, 0];
    soa.msg_opcode[1] = 723;

    let mut s = MixSession::new(99);
    s.set_need_item_recipe_soa(1, false, &soa);
    let mut inv = InventoryGrid::new();
    let mut b1 = Item::empty();
    b1.index = 804;
    let mut b2 = Item::empty();
    b2.index = 805;
    inv.set_cell(0, 0, 0, Some(b1));
    inv.set_cell(0, 0, 1, Some(b2));
    check_inv_raw(&mut s, &mut inv, &soa, &view, &raw_msgs);
    let clicked = click_inv_item_raw(&mut s, &mut inv, 0, 0, 1, &soa, &view, &raw_msgs);
    assert_eq!(clicked.map(|c| c.0), Some(1));
    assert!(do_combine_raw(&mut s, &inv, 1000, &soa, &view, &raw_msgs).is_some());

    // Exercise raw NPC 54, 55, 56, 67 paths
    s.npc_head = 54;
    s.npc_x = 19;
    s.npc_y = 13;
    assert!(do_combine_raw(&mut s, &inv, 1000, &soa, &view, &raw_msgs).is_some());
    s.npc_head = 55;
    assert!(do_combine_raw(&mut s, &inv, 1000, &soa, &view, &raw_msgs).is_none()); // Blade != Bow
    inv.set_cell(0, 0, 1, Some(b1));
    assert!(do_combine_raw(&mut s, &inv, 1000, &soa, &view, &raw_msgs).is_some());

    s.npc_head = 56;
    let mut g9 = Item::empty();
    g9.index = 3000;
    let mut g7 = Item::empty();
    g7.index = 3001;
    inv.set_cell(0, 0, 0, Some(g9));
    inv.set_cell(0, 0, 1, Some(g7));
    assert!(do_combine_raw(&mut s, &inv, 1000, &soa, &view, &raw_msgs).is_some());

    s.npc_head = 67;
    s.npc_x = 25;
    s.npc_y = 13;
    let mut st9 = Item::empty();
    st9.index = 1234;
    st9.effects[0] = BonusEffect {
        effect: EF_SANC as u8,
        value: 9,
    };
    let mut ar15 = Item::empty();
    ar15.index = 1221;
    ar15.effects[0] = BonusEffect {
        effect: EF_SANC as u8,
        value: 250,
    };
    let mut c542 = Item::empty();
    c542.index = 542;
    inv.set_cell(0, 0, 0, Some(st9));
    inv.set_cell(0, 0, 1, Some(ar15));
    inv.set_cell(0, 0, 2, Some(c542));
    s.combine_pkt.carry_pos[0] = 0;
    s.combine_pkt.carry_pos[1] = 1;
    s.combine_pkt.carry_pos[2] = 2;
    assert!(do_combine_raw(&mut s, &inv, 1000, &soa, &view, &raw_msgs).is_some());

    // Cover remaining mix_raw & mix_raw_combine error and match arms
    for (st_id, arm_id, cat_id) in [
        (1901i16, 2491, 772),
        (1902, 2551, 772),
        (1903, 2611, 772),
        (1904, 2671, 772),
        (1905, 2731, 772),
        (1906, 2791, 772),
        (1907, 2859, 772),
        (1908, 2863, 772),
        (1909, 2895, 772),
        (1910, 2935, 772),
        (1369, 1356, 542),
        (1519, 1506, 542),
        (1669, 1656, 542),
        (1714, 1711, 772),
    ] {
        st9.index = st_id;
        ar15.index = arm_id;
        c542.index = cat_id;
        inv.set_cell(0, 0, 0, Some(st9));
        inv.set_cell(0, 0, 1, Some(ar15));
        inv.set_cell(0, 0, 2, Some(c542));
        assert!(do_combine_raw(&mut s, &inv, 1000, &soa, &view, &raw_msgs).is_some());
    }
    let mut bad_cat = c542;
    bad_cat.index = 1;
    inv.set_cell(0, 0, 2, Some(bad_cat));
    assert!(do_combine_raw(&mut s, &inv, 1000, &soa, &view, &raw_msgs).is_none());

    // Cost failure (414), count==1 insufficient vol (413), negative carry_pos (412)
    soa.cost[1] = 5000;
    s.npc_head = 68;
    assert!(do_combine_raw(&mut s, &inv, 100, &soa, &view, &raw_msgs).is_none());
    s.combine_pkt.carry_pos[0] = -1;
    assert!(do_combine_raw(&mut s, &inv, 9999, &soa, &view, &raw_msgs).is_none());

    // Raw option d_class + d_pos + click branches (grid_item, single-ID arr[1]==0, index 27)
    soa.need_meta[3].option = MixOption {
        d_class: [1, 2],
        d_pos: [2, 8],
    };
    soa.need_meta[3].no_class_or_pos_filter = false;
    let mut tr = Item::empty();
    tr.index = 3001;
    tr.effects[0] = BonusEffect {
        effect: EF_TRANS as u8,
        value: 1,
    };
    assert_eq!(is_item_option_satisfaction_raw(3, &tr, &soa, &view), 1);
    tr.effects[0].value = 3;
    assert_eq!(is_item_option_satisfaction_raw(3, &tr, &soa, &view), 0);

    soa.need_list[2][0] = NeedItemRef { access: 1, d_index: 4 };
    soa.need_list[2][1] = NeedItemRef { access: 1, d_index: 5 };
    soa.need_list[2][2] = NeedItemRef { access: 1, d_index: 27 };
    soa.need_meta[4].grid_item.index = 804;
    soa.need_meta[4].volume = 1;
    soa.need_meta[5].list_index_arr = [805, 0, 0, 0, 0, 0];
    soa.need_meta[5].volume = 1;
    soa.need_meta[27].list_index_arr = [413, 413, 0, 0, 0, 0];
    soa.need_meta[27].volume = 1;
    s.set_need_item_recipe_soa(2, false, &soa);
    s.need_slot_items[0] = None;
    inv.clear();
    inv.set_cell(0, 0, 0, Some(b1));
    inv.set_cell(0, 0, 1, Some(b2));
    let mut ori_bad = Item::empty();
    ori_bad.index = 413;
    inv.set_cell(0, 0, 2, Some(ori_bad));
    assert!(click_inv_item_raw(&mut s, &mut inv, 0, 0, 0, &soa, &view, &raw_msgs).is_some());
    assert!(click_inv_item_raw(&mut s, &mut inv, 0, 0, 1, &soa, &view, &raw_msgs).is_some());
    assert!(click_inv_item_raw(&mut s, &mut inv, 0, 0, 2, &soa, &view, &raw_msgs).is_none());
}

proptest! {
    #[test]
    fn prop_loot_config_roundtrip_and_mask_sanitization(
        en in any::<bool>(),
        cat in 0u32..1024,
        gr in 0u32..256,
        qu in 0u32..256,
        sold in any::<u32>(),
        gold in any::<u32>(),
    ) {
        let raw = format!("enabled={}\ncategory_mask={cat}\ngrade_mask={gr}\nquality_mask={qu}\n", u32::from(en));
        let mut a = QolEngine::new();
        a.load_config_str(&raw);
        prop_assert_eq!(a.loot_enabled, en);
        prop_assert_eq!(a.loot_category_mask, (cat as u16) & LOOT_CAT_ALL);
        prop_assert_eq!(a.loot_grade_mask, (gr as u8) & LOOT_GRADE_ALL);
        prop_assert_eq!(a.loot_quality_mask, (qu as u8) & LOOT_QUALITY_ALL);

        let serialized = a.serialize_config_str();
        let mut b = QolEngine::new();
        b.load_config_str(&serialized);
        prop_assert_eq!(a.loot_enabled, b.loot_enabled);
        prop_assert_eq!(a.loot_category_mask, b.loot_category_mask);
        prop_assert_eq!(a.loot_grade_mask, b.loot_grade_mask);
        prop_assert_eq!(a.loot_quality_mask, b.loot_quality_mask);

        let pkt = LootFilterPacket {
            enabled: u8::from(en),
            grade_mask: gr as u8,
            quality_mask: qu as u8,
            flags: 0,
            category_mask: cat as u16,
            sold_count: sold,
            gold_earned: gold,
        };
        b.on_packet_loot_filter(&pkt);
        prop_assert_eq!(b.loot_sold_count, sold);
        prop_assert_eq!(b.loot_gold_earned, gold);
        let _ = format_hud_tooltip(b.loot_enabled, sold, gold);
    }

    #[test]
    fn prop_qol_bloom_matches_scalar_on_arbitrary_ascii(q in "[A-Za-z0-9 /().-]{0,16}") {
        let soa = QolCatalogSoA::new();
        for (i, d) in DESTINATIONS.iter().enumerate() {
            prop_assert_eq!(soa.matches_search(i, &q), matches_search_scalar(d, &q));
        }
    }
}
