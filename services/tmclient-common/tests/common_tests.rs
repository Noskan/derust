#![forbid(unsafe_code)]

use std::path::Path;
use std::process::Command;

use proptest::prelude::*;
use tmclient_common::assets::{ARMIA_HEIGHT_SIZE, WorkloadAssets};
use tmclient_common::checksum::{DEFAULT_HIT_RATE, get_sum, get_sum_scalar, get_sum2, get_sum2_scalar};
use tmclient_common::codecs::{
    ITEMLIST_ENTRY_BYTES, SPELL_ENTRY_BYTES, apply_extra_item_bytes, decode_item_list_bytes, decode_item_name_field,
    decode_message_bin_in_place, decode_server_list_in_place, decode_skill_bin_bytes, is_valid_mixlist_size,
    item_icon_sheet_coord, parse_item_help_line, parse_user_count, verify_attribute_map_bytes, xor_5a_in_place,
};
use tmclient_common::combat::{
    MsvcrtRng, get_mana_spent, get_skill_damage_by_spell, get_skill_damage_pvp, get_skill_index, get_speed,
    is_passive_skill, is_skill, is_valid_class_skill, is_valid_skill,
};
use tmclient_common::combat_mob::{
    get_double_critical, get_max_ability, get_max_ability_soa, get_mob_ability, get_mob_ability_soa,
};
use tmclient_common::effects::*;
use tmclient_common::item_ability::{
    get_bonus_item_ability, get_bonus_item_ability_nosanc, get_item_ability, get_item_ability_nosanc,
    get_static_item_ability,
};
use tmclient_common::item_color::{
    get_color_count, get_item_color, get_item_color_soa, get_mesh_index, get_mesh_index_soa, get_option_color,
};
use tmclient_common::item_equip::{can_equip, can_equip_recv_res, can_equip_recv_res_soa, can_equip_soa};
use tmclient_common::item_grid::{
    can_cargo, can_cargo_soa, can_carry, can_trade, can_trade_soa, sort_trade_items, sort_trade_items_soa,
};
use tmclient_common::item_sanc::{
    can_refine, change_or_add_effect_value, clear_item, get_effect_value, get_item_amount, get_item_color_effect,
    get_item_sanc, get_item_sanc_success, get_item_ten_color, get_sanc_eff_value, get_sub_guild, has_sanc_add,
    is_quest_stack_item, remove_effect, set_item_amount,
};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::raycast::{get_hit_position, get_hit_position2};
use tmclient_common::route::get_route;
use tmclient_common::strings::{
    c_str_bytes, check_chat_valid, check_guild_name, check_valid_string, is_clear_string, is_clear_string2_ansi,
    trans_curse, underbar_to_space, wrap_chat_text_into,
};
use tmclient_common::tables::{DEFAULT_GUILD_ZONES, SERVER_LIST_CIPHER_KEY};
use tmclient_common::types::*;
use tmclient_common::workload::run_seed;
use tmclient_common::world::{
    apply_attribute, apply_attribute_scalar, check_low_zone, define_skin_mesh_type, get_attr, get_attribute,
    get_distance, get_mount_scale, get_village, set_bit, update_item2,
};

fn build_synthetic_item_table() -> (Vec<ItemListEntry>, ItemTableSoA) {
    let mut aos = vec![ItemListEntry::default(); MAX_ITEMLIST];
    for (idx, e) in aos.iter_mut().enumerate().skip(1) {
        e.name[0] = b'I';
        e.index_mesh = ((idx % 55) as i16).max(1);
        e.req_lvl = (idx % 350) as i16;
        e.req_str = (idx % 200) as i16;
        e.req_int = ((idx * 3) % 200) as i16;
        e.req_dex = ((idx * 5) % 200) as i16;
        e.req_con = ((idx * 7) % 200) as i16;
        e.unique = ((idx % 52) as i16).max(1);
        e.pos = match idx % 8 {
            0 => 2,
            1 => 4,
            2 => 8,
            3 => 16,
            4 => 32,
            5 => 64,
            6 => 128,
            _ => 0x100 | 64,
        };
        e.effects[0] = StaticEffect {
            effect: EF_DAMAGE as i16,
            value: (idx % 90) as i16,
        };
        e.effects[1] = StaticEffect {
            effect: EF_AC as i16,
            value: (idx % 60) as i16,
        };
        e.effects[2] = StaticEffect {
            effect: EF_CLASS as i16,
            value: ((idx % 15) + 1) as i16,
        };
        e.effects[3] = StaticEffect {
            effect: EF_WTYPE as i16,
            value: ((idx % 64) + 1) as i16,
        };
        e.effects[4] = StaticEffect {
            effect: EF_GRID as i16,
            value: (idx % 9) as i16,
        };
        e.effects[5] = StaticEffect {
            effect: EF_HPADD as i16,
            value: 12,
        };
        e.effects[6] = StaticEffect {
            effect: EF_RUNSPEED as i16,
            value: (idx % 5) as i16,
        };
        e.effects[7] = StaticEffect {
            effect: EF_REGENHP as i16,
            value: 4,
        };
        e.effects[8] = StaticEffect {
            effect: EF_ATTSPEED as i16,
            value: 1,
        };
        e.effects[9] = StaticEffect {
            effect: EF_TRANS as i16,
            value: (idx % 4) as i16,
        };
    }
    let soa = ItemTableSoA::from_aos(&aos);
    (aos, soa)
}

proptest! {
    #[test]
    fn prop_checksum_lut_matches_scalar(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
        prop_assert_eq!(get_sum(&bytes), get_sum_scalar(&bytes));
        prop_assert_eq!(get_sum2(&bytes), get_sum2_scalar(&bytes));
    }

    #[test]
    fn prop_apply_attribute_soa_matches_scalar(
        pos_x in 2000i32..2012,
        pos_y in 2000i32..2012,
        size in 1i32..48,
        attr_seed in any::<u8>(),
    ) {
        let mut attr = Box::new([[0i8; 1024]; 1024]);
        for (y, row) in attr.iter_mut().enumerate().take(520).skip(495) {
            for (x, cell) in row.iter_mut().enumerate().take(520).skip(495) {
                *cell = (((x * 13 + y * 7) as u8) ^ attr_seed) as i8;
            }
        }
        let grid = HeightGridInfo { pos_x, pos_y, width: 64, height: 64 };
        let mut h_scalar = vec![15i8; 64 * 64];
        let mut h_soa = h_scalar.clone();
        apply_attribute_scalar(&attr, grid, &mut h_scalar, size);
        apply_attribute(&attr, grid, &mut h_soa, size);
        prop_assert_eq!(h_soa, h_scalar);
    }

    #[test]
    fn prop_item_soa_matches_aos(
        index in -5i16..6505i16,
        e0 in 0u8..130, v0 in any::<u8>(),
        e1 in 0u8..130, v1 in any::<u8>(),
        e2 in 0u8..130, v2 in any::<u8>(),
        ty in -5i8..126i8,
    ) {
        let (aos, soa) = build_synthetic_item_table();
        let item = Item {
            index,
            effects: [
                BonusEffect { effect: e0, value: v0 },
                BonusEffect { effect: e1, value: v1 },
                BonusEffect { effect: e2, value: v2 },
            ],
        };
        prop_assert_eq!(soa.get_item_ability(&item, ty), get_item_ability(&aos, &item, ty));
        prop_assert_eq!(soa.get_static_item_ability(&item, ty), get_static_item_ability(&aos, &item, ty));
        prop_assert_eq!(soa.get_bonus_item_ability(&item, ty), get_bonus_item_ability(&aos, &item, ty));
        prop_assert_eq!(soa.get_item_ability_nosanc(&item, ty), get_item_ability_nosanc(&aos, &item, ty));
        prop_assert_eq!(get_item_color_soa(&soa, Some(&item)), get_item_color(&aos, Some(&item)));
        prop_assert_eq!(get_mesh_index_soa(&soa, index), get_mesh_index(&aos, index));
    }
}

#[test]
fn codecs_and_strings_cover_all_edge_branches() {
    assert_eq!(decode_item_list_bytes(&[0u8; 10]), None);
    let mut raw_items = vec![0u8; MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES];
    raw_items[0] = b'A';
    xor_5a_in_place(&mut raw_items);
    let mut items = decode_item_list_bytes(&raw_items).unwrap();
    assert_eq!(items[0].name[0], b'A');
    assert!(!apply_extra_item_bytes(&mut items, &[1, 2, 3]));
    let mut extra = vec![0u8; ITEMLIST_ENTRY_BYTES + 2];
    extra[0..2].copy_from_slice(&5i16.to_le_bytes());
    extra[2] = b'Z';
    assert!(apply_extra_item_bytes(&mut items, &extra));
    assert_eq!(items[5].name[0], b'Z');

    assert_eq!(decode_skill_bin_bytes(&[0u8; 4]), None);
    let raw_spells = vec![0x5Au8; MAX_SPELL_LIST * SPELL_ENTRY_BYTES];
    assert_eq!(decode_skill_bin_bytes(&raw_spells).unwrap().len(), MAX_SPELL_LIST);

    let mut msg = vec![0x5Au8; 256_000];
    let csum = get_sum(&msg);
    assert!(!decode_message_bin_in_place(&mut [0u8; 10], 0));
    assert!(!decode_message_bin_in_place(&mut msg, csum + 1));
    assert!(decode_message_bin_in_place(&mut msg, csum));
    assert_eq!(msg[0], 0);

    let mut attr_buf = vec![3u8; 1024 * 1024 + 4];
    let asum = get_sum(&attr_buf[..1024 * 1024]);
    attr_buf[1024 * 1024..].copy_from_slice(&asum.to_le_bytes());
    assert!(verify_attribute_map_bytes(&attr_buf).is_some());
    attr_buf[0] ^= 1;
    assert!(verify_attribute_map_bytes(&attr_buf).is_none());
    assert!(verify_attribute_map_bytes(&[0u8; 16]).is_none());
    assert!(is_valid_mixlist_size(MIXLIST_EXPECTED_BYTES));
    assert!(!is_valid_mixlist_size(100));

    assert!(!decode_server_list_in_place(&mut [0u8; 32]));
    let mut slist = vec![0u8; MAX_SERVERGROUP * MAX_SERVERNUMBER * 64];
    slist[0] = SERVER_LIST_CIPHER_KEY[63].wrapping_add(b'G');
    assert!(decode_server_list_in_place(&mut slist));
    assert_eq!(slist[0], b'G');

    let mut iname = [b'X'; 64];
    decode_item_name_field(&mut iname);
    assert_eq!((iname[62], iname[63]), (0, 0));

    let mut counts = [0i32; 11];
    let (mut wk, mut dy) = (0, 0);
    assert_eq!(parse_user_count(b"", &mut [], None, None), 0);
    assert_eq!(
        parse_user_count(b"<html>", &mut counts, Some(&mut wk), Some(&mut dy)),
        0
    );
    assert_eq!(
        parse_user_count(
            b"1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7\r\n8\r\n9\r\n10\r\n4\r\n2\r\n",
            &mut counts,
            Some(&mut wk),
            Some(&mut dy)
        ),
        12
    );
    assert_eq!((counts[10], wk, dy), (10, 4, 2));

    assert_eq!(
        parse_item_help_line(b"FFAA00 Texto\r\n"),
        Some((0xFFFF_AA00, &b"Texto"[..]))
    );
    assert_eq!(parse_item_help_line(b"FFFFFFFF\n"), Some((0xFFFF_FFFF, &b""[..])));
    assert_eq!(parse_item_help_line(b"ZZZZ bad"), None);
    assert_eq!(item_icon_sheet_coord(-1, 1000), None);
    assert_eq!(item_icon_sheet_coord(10_000, 1000), None);
    assert_eq!(item_icon_sheet_coord(11, 350), Some((1, 35, 35, 35)));

    let mut s = *b"ab_cd\0ef";
    underbar_to_space(&mut s);
    assert_eq!(c_str_bytes(&s), b"ab cd");
    assert_eq!(is_clear_string(b"a\xb0\xc1b\0", 1), 0);
    assert_eq!(is_clear_string(b"a\xb0\xc1b\0", 2), 1);
    assert_eq!(is_clear_string2_ansi(b"abc\0", 1), 1);
    assert_eq!(is_clear_string2_ansi(b"abc\0", 99), 1);
    assert_eq!(check_valid_string(b"a\xb0\0\0\0"), 0);
    assert_eq!(check_valid_string(b"a\xb0\xc1z9"), 1);
    assert_eq!(check_valid_string(b"bad!name"), 0);
    assert_eq!(check_chat_valid(b"anything"), 1);

    let mut orig = [0u8; 16];
    orig[..3].copy_from_slice(b"bad");
    let mut rep = [0u8; 16];
    rep[..3].copy_from_slice(b"***");
    let rules = [
        CurseRule {
            original: orig,
            replacement: rep,
        },
        CurseRule {
            original: [0; 16],
            replacement: [0; 16],
        },
    ];
    let mut chat = [0u8; 128];
    chat[..12].copy_from_slice(b"very bad day");
    trans_curse(&mut chat, &rules);
    assert_eq!(c_str_bytes(&chat), b"very *** day");

    let mut lines = [[0u8; 128]; 4];
    assert_eq!(wrap_chat_text_into(b"", 42, &mut lines), 0);
    let unbroken = [b'A'; 90];
    assert_eq!(wrap_chat_text_into(&unbroken, 42, &mut lines), 3);
    assert_eq!(check_guild_name(b"a", false), 1);
    assert_eq!(check_guild_name(b"a_b", true), 1);
    assert_eq!(check_guild_name(b"x\xa1\xa1y", true), 0);
}

#[test]
fn items_combat_world_route_and_raycast_branches() {
    let (aos, soa) = build_synthetic_item_table();
    assert_eq!(get_item_color(&aos, None), 0xFF99_EE99);
    assert_eq!(get_item_color_soa(&soa, None), 0xFF99_EE99);
    for (pos, parm, val) in [
        (64, 2, 40),
        (64, 2, 50),
        (64, 2, 60),
        (64, 60, 10),
        (64, 60, 22),
        (64, 60, 30),
        (64, 26, 15),
        (64, 26, 22),
        (64, 26, 30),
        (65, 2, 50),
        (2, 60, 10),
        (2, 60, 13),
        (2, 60, 20),
        (4, 60, 6),
        (4, 60, 9),
        (4, 42, 55),
        (4, 42, 65),
        (4, 26, 12),
        (4, 26, 15),
        (16, 3, 30),
        (16, 3, 35),
        (4, 3, 15),
        (32, 2, 25),
        (32, 2, 35),
        (4, 2, 18),
        (4, 4, 40),
        (4, 4, 50),
    ] {
        let c = get_option_color(pos, parm, val);
        assert!(get_color_count(c) >= 2);
    }

    // Sanc, mounts, quest stacks, effect mutators, equip, cargo, trade
    let mut mount = Item {
        index: 2365,
        effects: [
            BonusEffect::from_svalue(5000),
            BonusEffect { effect: 50, value: 80 },
            BonusEffect { effect: 20, value: 10 },
        ],
    };
    for ty in [
        EF_MOUNTHP,
        EF_MOUNTSANC,
        EF_MOUNTLIFE,
        EF_MOUNTFEED,
        EF_MOUNTKILL,
        EF_DAMAGE,
        EF_MAGIC,
        EF_PARRY,
        EF_RESISTALL,
    ] {
        assert_eq!(soa.get_item_ability(&mount, ty), get_item_ability(&aos, &mount, ty));
        assert_eq!(
            soa.get_static_item_ability(&mount, ty),
            get_static_item_ability(&aos, &mount, ty)
        );
        assert_eq!(
            soa.get_item_ability_nosanc(&mount, ty),
            get_item_ability_nosanc(&aos, &mount, ty)
        );
    }
    mount.index = 3982;
    for ty in [EF_DAMAGE, EF_MAGIC, EF_PARRY, EF_RESISTALL] {
        assert_eq!(soa.get_item_ability(&mount, ty), get_item_ability(&aos, &mount, ty));
    }

    for s_val in [230u8, 234, 238, 242, 246, 250, 254] {
        let hi_item = Item {
            index: 105,
            effects: [
                BonusEffect {
                    effect: EF_DAMAGE as u8,
                    value: 40,
                },
                BonusEffect {
                    effect: EF_SANC as u8,
                    value: s_val,
                },
                BonusEffect::default(),
            ],
        };
        assert_eq!(
            soa.get_item_ability(&hi_item, EF_DAMAGE),
            get_item_ability(&aos, &hi_item, EF_DAMAGE)
        );
        assert!(get_item_ten_color(&hi_item) >= 5);
    }

    let mut stack = Item {
        index: 4039,
        effects: [
            BonusEffect { effect: 120, value: 95 },
            BonusEffect::default(),
            BonusEffect::default(),
        ],
    };
    assert!(is_quest_stack_item(stack.index));
    assert!(!is_quest_stack_item(4080));
    assert_eq!(get_sub_guild(5), 3);
    assert_eq!(get_sub_guild(1), 0);
    assert_eq!(get_item_color_effect(&stack), 120);
    assert_eq!(get_sanc_eff_value(&stack), 95);
    assert_eq!(get_item_sanc_success(&stack), 9);
    assert!(has_sanc_add(stack.effects[0]));
    assert_eq!(get_item_sanc(&stack), 5);
    assert!(can_refine(&stack));
    assert_eq!(get_bonus_item_ability_nosanc(&stack, EF_DAMAGE), 0);
    set_item_amount(&mut stack, 42);
    assert_eq!(get_item_amount(&stack), 42);
    change_or_add_effect_value(&mut stack, EF_AMOUNT as i32, 99);
    assert_eq!(get_effect_value(&stack, EF_AMOUNT as i32), 99);
    remove_effect(&mut stack, EF_AMOUNT as i32);
    clear_item(&mut stack);
    assert_eq!(stack, Item::empty());

    let mut trade = [Item::empty(); MAX_TRADE];
    trade[0].index = 10;
    trade[2].index = 25;
    let mut trade_soa = trade;
    sort_trade_items(&aos, &mut trade, EF_LEVEL as i32);
    sort_trade_items_soa(&soa, &mut trade_soa, EF_LEVEL as i32);
    assert_eq!(trade, trade_soa);

    let carry = [Item::empty(); MAX_CARRY];
    let my_trade = [-1i8; MAX_TRADE];
    let mut dest1 = [Item::empty(); MAX_CARRY];
    let mut dest2 = [Item::empty(); MAX_CARRY];
    assert_eq!(
        can_trade(&aos, &mut dest1, &carry, &my_trade, &trade),
        can_trade_soa(&soa, &mut dest2, &carry, &my_trade, &trade_soa)
    );
    let cargo = [Item::empty(); MAX_CARGO];
    assert_eq!(
        can_cargo(&aos, &trade[0], &cargo, 0, 0),
        can_cargo_soa(&soa, &trade[0], &cargo, 0, 0)
    );
    assert_eq!(can_carry(&carry, 48), 0);

    let score = Score {
        level: 300,
        str_stat: 300,
        int_stat: 300,
        dex_stat: 300,
        con_stat: 300,
        ..Default::default()
    };
    let equip = [Item::empty(); MAX_EQUIP];
    let mut req1 = EquipReq::default();
    let mut req2 = EquipReq::default();
    for pos in [-1, 1, 6, 7, 15] {
        assert_eq!(
            can_equip(&aos, &trade[0], &score, pos, 23, &equip, 7, true),
            can_equip_soa(&soa, &trade[0], &score, pos, 23, &equip, 7, true)
        );
        assert_eq!(
            can_equip_recv_res(&aos, &mut req1, &trade[0], &score, pos, 23, &equip, 7),
            can_equip_recv_res_soa(&soa, &mut req2, &trade[0], &score, pos, 23, &equip, 7)
        );
        assert_eq!(req1, req2);
    }

    // Combat & spells
    assert_eq!(is_skill(5410), 1);
    assert_eq!(is_skill(999), 0);
    assert_eq!(get_skill_index(5005), 5);
    assert_eq!(is_valid_skill(98, [1u32 << 26, 0]), 1);
    assert_eq!(is_valid_skill(205, [0, 0x20]), 1);
    assert_eq!(is_valid_skill(233, [0, 0x200]), 1);
    assert_eq!(is_valid_skill(238, [0, 0x04]), 1);
    assert_eq!(is_valid_skill(212, [0, 1u32 << 12]), 1);
    assert_eq!(is_valid_class_skill(5, 0, 1u32 << 5), 1);
    assert_eq!(is_valid_class_skill(5, 1, 1u32 << 5), 0);

    let mut spells = vec![SpellEntry::default(); MAX_SPELL_LIST];
    spells[11].instance_type = 0;
    spells[11].affect_value = 20;
    spells[29].instance_type = 6;
    spells[29].instance_value = 50;
    spells[30].instance_type = 11;
    spells[30].instance_value = 99;
    spells[31].instance_type = 9;
    spells[31].passive = 1;
    for s in [8usize, 16, 79, 97] {
        spells[s].instance_type = 2;
        spells[s].instance_value = 40;
        spells[s].mana_spent = 30;
    }
    assert_eq!(is_passive_skill(&spells, 5031), 1);
    assert_eq!(get_mana_spent(&spells, 8, 10, 40), 32);
    let mut rng = MsvcrtRng::new(1234);
    assert!(get_skill_damage_pvp(10, 500, 20, rng.next_rand()) >= 1);
    assert!(get_skill_damage_pvp(100, 190, 5, rng.next_rand()) >= 1);

    let mut mob = Mob {
        current_score: score,
        learned_skill: [0xFFFF_FFFF, 0],
        ..Default::default()
    };
    mob.equip[6].index = 5;
    mob.equip[7].index = 13;
    for cls in 0..=3u8 {
        mob.class = cls;
        for &sk in &[8, 11, 16, 29, 30, 31, 79, 97] {
            let _ = get_skill_damage_by_spell(&spells, sk, &mob, 1, 100, 7);
            let _ = get_skill_damage_by_spell(&spells, sk, &mob, 2, 100, 2);
        }
        assert_eq!(get_mob_ability(&aos, &mob, 2), get_mob_ability_soa(&soa, &mob, 2));
        assert_eq!(get_mob_ability(&aos, &mob, 27), get_mob_ability_soa(&soa, &mob, 27));
        assert_eq!(get_max_ability(&aos, &mob, 3), get_max_ability_soa(&soa, &mob, 3));
    }
    let mut sp = 1030u16;
    let mut cp = 1040u16;
    let mut dc = 0i8;
    assert_eq!(
        get_double_critical(&DEFAULT_HIT_RATE, &mob, Some(&mut sp), None, &mut dc),
        0
    );
    assert_eq!(
        get_double_critical(&DEFAULT_HIT_RATE, &mob, Some(&mut sp), Some(&mut cp), &mut dc),
        0
    );
    let _ = get_speed(&mob.current_score);

    // World, route & raycast
    for c in -1..=75 {
        let _ = define_skin_mesh_type(c);
    }
    for &(st, mi) in &[(28, 0), (25, 1), (20, 7), (20, 0), (29, 4), (1, 1)] {
        assert!(get_mount_scale(st, mi) > 0.5);
    }
    assert_eq!(get_distance(10, 10, 30, 20), 21);
    assert_eq!(get_village(&DEFAULT_GUILD_ZONES, 10, 10), 5);
    let attr = Box::new([[-1i8; 1024]; 1024]);
    assert_eq!(get_attribute(&attr, -1, 0), 0);
    assert_eq!(get_attr(&attr, -1, 0), 0);
    assert_eq!(check_low_zone(&attr, 100, 100), Some(true));
    assert_eq!(check_low_zone(&attr, 99999, 0), None);
    let mut bits = [0u8; 4];
    set_bit(&mut bits, 9);
    assert_eq!(bits[1], 2);

    let grid = HeightGridInfo {
        pos_x: 2000,
        pos_y: 2000,
        width: 32,
        height: 32,
    };
    let mut hbuf = vec![10i8; 32 * 32];
    assert_eq!(update_item2(1, 0, 1, 2010, 2010, grid, &mut hbuf, 0, 50), 1);
    for &(tx, ty) in &[
        (2005, 2012),
        (2005, 2001),
        (2012, 2001),
        (2012, 2012),
        (2001, 2012),
        (2001, 2005),
        (2001, 2001),
    ] {
        let (mut rtx, mut rty) = (tx, ty);
        let mut route = [0u8; 24];
        let _ = get_route(2005, 2005, &mut rtx, &mut rty, &mut route, 12, grid, &hbuf, 45);
        let (mut hx, mut hy) = (tx, ty);
        get_hit_position(2005, 2005, &mut hx, &mut hy, grid, &hbuf, 20);
        let (mut hx2, mut hy2) = (tx, ty);
        get_hit_position2(2005, 2005, &mut hx2, &mut hy2, grid, &hbuf, 20);
    }

    // Cliff, wall (127), out-of-window, and >30 distance raycast branches
    let (mut lx, mut ly) = (2100, 2100);
    get_hit_position(2005, 2005, &mut lx, &mut ly, grid, &hbuf, 10);
    assert_eq!((lx, ly), (0, 0));
    let (mut ox, mut oy) = (1990, 2005);
    get_hit_position(2001, 2005, &mut ox, &mut oy, grid, &hbuf, 10);
    let (mut ox2, mut oy2) = (1990, 2005);
    get_hit_position2(2001, 2005, &mut ox2, &mut oy2, grid, &hbuf, 10);
    hbuf[8 + 32 * 5] = 80; // cliff along +X
    hbuf[5 + 32 * 8] = 80; // cliff along +Y
    let (mut cx, mut cy) = (2012, 2005);
    get_hit_position(2005, 2005, &mut cx, &mut cy, grid, &hbuf, 5);
    assert_eq!(cx, 2008);
    let (mut cyx, mut cyy) = (2005, 2012);
    get_hit_position(2005, 2005, &mut cyx, &mut cyy, grid, &hbuf, 5);
    assert_eq!(cyy, 2008);
    let (mut c2x, mut c2y) = (2012, 2005);
    get_hit_position2(2005, 2005, &mut c2x, &mut c2y, grid, &hbuf, 5);
    assert_eq!((c2x, c2y), (0, 0));
    let (mut c2yx, mut c2yy) = (2005, 2012);
    get_hit_position2(2005, 2005, &mut c2yx, &mut c2yy, grid, &hbuf, 5);
    assert_eq!((c2yx, c2yy), (0, 0));
    hbuf[7 + 32 * 5] = 127; // wall along +X
    hbuf[5 + 32 * 7] = 127; // wall along +Y
    let (mut wx, mut wy) = (2012, 2005);
    get_hit_position(2005, 2005, &mut wx, &mut wy, grid, &hbuf, 50);
    assert_eq!((wx, wy), (0, 0));
    let (mut wyx, mut wyy) = (2005, 2012);
    get_hit_position(2005, 2005, &mut wyx, &mut wyy, grid, &hbuf, 50);
    assert_eq!((wyx, wyy), (0, 0));

    // Dual-wield, mount 19/20, and transitem equip branches
    let mut dw_aos = aos.clone();
    dw_aos[600].pos = 64;
    dw_aos[600].unique = 46;
    dw_aos[600].effects[2].value = 15;
    dw_aos[601].pos = 128;
    dw_aos[601].unique = 41;
    dw_aos[601].effects[2].value = 15;
    dw_aos[2319].pos = 16384;
    dw_aos[2319].effects[2].value = 15;
    let dw_soa = ItemTableSoA::from_aos(&dw_aos);
    let mut eq_dw = [Item::empty(); MAX_EQUIP];
    eq_dw[7] = Item {
        index: 601,
        effects: [BonusEffect::default(); 3],
    };
    let it600 = Item {
        index: 600,
        effects: [BonusEffect::default(); 3],
    };
    let it2319 = Item {
        index: 2319,
        effects: [BonusEffect::default(); 3],
    };
    assert_eq!(
        can_equip(&dw_aos, &it600, &score, 6, 6, &eq_dw, 6, true),
        can_equip_soa(&dw_soa, &it600, &score, 6, 6, &eq_dw, 6, true)
    );
    assert_eq!(
        can_equip_recv_res(&dw_aos, &mut req1, &it600, &score, 6, 6, &eq_dw, 6),
        can_equip_recv_res_soa(&dw_soa, &mut req2, &it600, &score, 6, 6, &eq_dw, 6)
    );
    assert_eq!(
        can_equip_recv_res(&dw_aos, &mut req1, &it2319, &score, 14, 2, &eq_dw, 2),
        0
    );
}

#[test]
fn real_wyd_assets_scalar_vs_soa_parity() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let layer = root.join("build/migration-tmclient-common/client-layer");
    let global = root.join("data/global");
    let tree = root.join("build/migration-tmclient-common/game-tree");
    if !layer.exists() || !global.exists() || !tree.exists() {
        return;
    }
    let assets = WorkloadAssets::load(&layer, &global, &tree).expect("load real WYD assets");
    let mut wh1 = vec![0i8; ARMIA_HEIGHT_SIZE * ARMIA_HEIGHT_SIZE];
    let mut wh2 = vec![0i8; ARMIA_HEIGHT_SIZE * ARMIA_HEIGHT_SIZE];
    for seed in 0..8 {
        let d_scalar = run_seed(&assets, seed, true, &mut wh1);
        let d_soa = run_seed(&assets, seed, false, &mut wh2);
        assert_eq!(d_soa, d_scalar, "seed {seed} scalar vs soa diverged");
    }

    let bin = env!("CARGO_BIN_EXE_tmclient-common-cli");
    assert_eq!(Command::new(bin).status().unwrap().code(), Some(2));
    let out_p = Command::new(bin)
        .args([
            layer.as_os_str(),
            global.as_os_str(),
            tree.as_os_str(),
            "--parity".as_ref(),
            "2".as_ref(),
        ])
        .output()
        .unwrap();
    assert!(out_p.status.success());
    let out_b = Command::new(bin)
        .args([
            layer.as_os_str(),
            global.as_os_str(),
            tree.as_os_str(),
            "--bench".as_ref(),
            "1".as_ref(),
            "--scalar".as_ref(),
        ])
        .output()
        .unwrap();
    assert!(out_b.status.success());
}
