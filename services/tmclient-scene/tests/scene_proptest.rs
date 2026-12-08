//! Property-based (`proptest`) boundary and equivalence suite for `tmclient-scene`.

#![forbid(unsafe_code)]

use proptest::prelude::*;
use tmclient_common::effects::{EF_CLASS, EF_MOUNTHP, EF_WTYPE};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{BonusEffect, HeightGridInfo, Item, ItemListEntry, MAX_ITEMLIST, StaticEffect};
use tmclient_scene::attack_impact::{
    TargetHpState, apply_area_damage_hp, apply_area_heal_hp, apply_direct_damage_hp, apply_direct_heal_hp,
    finalize_target_hp_bounds,
};
use tmclient_scene::human_look::{HumanSancInfo, resolve_packet_mob_item};
use tmclient_scene::human_look_wire::apply_color_item;
use tmclient_scene::human_route::{Vec2f, generate_route_table};
use tmclient_scene::item_look_soa::{LookTableView, SceneItemLookSoA, affect_skill_type_at, mount_max_hp_at};
use tmclient_scene::pkt_items::{normalize_shop_skill_5027_order, validate_slot_bank};
use tmclient_scene::pkt_wire::{compute_boss_big_hp, decode_action_wire, decode_attack_wire};

fn build_synthetic_tables() -> (Vec<ItemListEntry>, SceneItemLookSoA, ItemTableSoA) {
    let mut items = vec![ItemListEntry::default(); MAX_ITEMLIST];
    for (i, entry) in items.iter_mut().enumerate().skip(1) {
        entry.index_mesh = ((i * 7) % 900) as i16;
        entry.index_texture = (i % 40) as i16;
        entry.grade = (i % 6) as i16;
        entry.price = ((i * 350) % 250_000) as i32;
        entry.effects[0] = StaticEffect {
            effect: if i % 3 == 0 {
                i16::from(EF_WTYPE)
            } else {
                i16::from(EF_CLASS)
            },
            value: ((i * 11) % 105) as i16,
        };
        if (2360..2390).contains(&i) {
            entry.effects[1] = StaticEffect {
                effect: i16::from(EF_MOUNTHP),
                value: 5000,
            };
        }
    }
    let look_soa = SceneItemLookSoA::from_aos(&items);
    let item_soa = ItemTableSoA::from_aos(&items);
    (items, look_soa, item_soa)
}

proptest! {
    #[test]
    fn aos_and_soa_look_views_are_bit_identical(
        raw_indices in proptest::collection::vec(-50i16..6600i16, 16),
        sanc_vals in proptest::collection::vec(0u8..255u8, 16),
        total_kill in 0u16..20_000u16,
        is_me in any::<bool>(),
    ) {
        let (items, look_soa, item_soa) = build_synthetic_tables();
        let mut equip = [Item::empty(); 16];
        for i in 0..16 {
            equip[i].index = raw_indices[i];
            equip[i].effects[0] = BonusEffect { effect: 43, value: sanc_vals[i] };
            equip[i].effects[2].value = sanc_vals[15 - i] % 25;
        }
        let r_aos = resolve_packet_mob_item(
            LookTableView::Aos(&items), &equip, total_kill, 0, 0, 0, 0, 0, is_me, false
        );
        let r_soa = resolve_packet_mob_item(
            LookTableView::Soa(&look_soa, &item_soa), &equip, total_kill, 0, 0, 0, 0, 0, is_me, false
        );
        prop_assert_eq!(r_aos, r_soa);
        prop_assert!(r_soa.damage_rate != 0);
    }

    #[test]
    fn color_item_and_lookup_tables_never_panic_or_sign_corrupt(
        sanc_arr in proptest::collection::vec(0u8..16u8, 8),
        leg_arr in proptest::collection::vec(0u8..8u8, 8),
        eq2_vec in proptest::collection::vec(any::<u8>(), 16),
        mount_idx in -1000isize..5000isize,
        aff_idx in 0usize..512usize,
    ) {
        let mut sanc = HumanSancInfo::default();
        sanc.sanc.copy_from_slice(&sanc_arr);
        sanc.legend.copy_from_slice(&leg_arr);
        let mut color = HumanSancInfo::default();
        let mut eq2 = [0u8; 16];
        eq2.copy_from_slice(&eq2_vec);

        apply_color_item(&mut sanc, &mut color, &eq2, false);
        for &l in &sanc.legend {
            prop_assert!(l <= 24);
        }
        let _ = mount_max_hp_at(mount_idx, false);
        let _ = affect_skill_type_at(aff_idx);
    }

    #[test]
    fn route_and_wire_decoders_never_panic_on_arbitrary_bytes(
        sx in -5000i32..5000i32,
        sy in -5000i32..5000i32,
        rbuf in proptest::collection::vec(any::<u8>(), 0..64),
        wire in proptest::collection::vec(any::<u8>(), 0..200),
        bank_type in -4i32..8i32,
        slot_pos in -20i32..200i32,
    ) {
        let mut table = [Vec2f::default(); 48];
        let max_idx = generate_route_table(sx, sy, &rbuf, &mut table, false);
        prop_assert!((2..=66).contains(&max_idx));
        let _ = decode_attack_wire(&wire);
        let _ = decode_action_wire(&wire);
        if let Some((_, u)) = validate_slot_bank(bank_type, slot_pos) {
            prop_assert!(u < 120);
        }
        let grid = HeightGridInfo { pos_x: 0, pos_y: 0, width: 16, height: 16 };
        let hmap = [0i8; 256];
        let _ = tmclient_scene::human_route::straight_route_table(
            Vec2f { x: sx as f32, y: sy as f32 }, sx, sy, sx + 3, sy + 2, &mut table, grid, &hmap, 8, false
        );
    }

    #[test]
    fn attack_hp_impacts_and_boss_bighp_never_divide_by_zero_or_overflow(
        hp in -1000i16..32_000i16,
        max_hp in 1i16..32_000i16,
        big_hp in 0u32..500_000_000u32,
        max_big_hp in 0u32..500_000_000u32,
        rate in any::<i8>(),
        raw_dam in -500_000i32..2_000_000i32,
        equip13 in any::<u16>(),
        shop_indices in proptest::collection::vec(0i16..6000i16, 27),
    ) {
        let mut t = TargetHpState { hp, max_hp, mp: 1000, max_mp: 2000, big_hp, max_big_hp, damage_rate: rate };
        let (mut rhp, mut rmp) = (1000u16, 1000u32);
        apply_direct_heal_hp(&mut t, true, false, raw_dam, &mut rhp, false);
        apply_direct_damage_hp(&mut t, true, false, raw_dam, 1500, 50, &mut rhp, &mut rmp, false);
        apply_area_heal_hp(&mut t, true, false, raw_dam, &mut rhp);
        apply_area_damage_hp(&mut t, true, false, raw_dam, &mut rhp, false);
        finalize_target_hp_bounds(&mut t, false, &mut rhp);
        prop_assert!(t.hp >= 0 && t.hp <= max_hp);

        let (b, mb) = compute_boss_big_hp(equip13, hp, max_hp, false);
        prop_assert!(b <= 2_000_000_000 && mb <= 2_000_000_000);

        let mut shop = [Item::empty(); 27];
        for (dst, &idx) in shop.iter_mut().zip(&shop_indices) {
            dst.index = idx;
        }
        normalize_shop_skill_5027_order(&mut shop);
    }
}
