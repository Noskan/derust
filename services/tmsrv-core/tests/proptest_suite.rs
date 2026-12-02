//! Property-based invariants for core `tmsrv-core` formulas, tables, rate limits, and rejects.

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::{Affect, Item, ItemEffect, Score};
use proptest::prelude::*;
use tmsrv_core::combat::{get_damage, get_hit_rate, get_skill_damage_raw};
use tmsrv_core::items::ability::{get_item_ability, get_item_ability_soa};
use tmsrv_core::items::inventory::{can_cargo, can_carry};
use tmsrv_core::items::sanc::{get_item_sanc, set_item_sanc};
use tmsrv_core::loaders::guild_names::get_first_key;
use tmsrv_core::loaders::world_tables::ServerListTable;
use tmsrv_core::loaders::{get_sum_simd, get_sum2_simd, xor_bytes_scalar, xor_bytes_simd};
use tmsrv_core::metrics::rejects::{TmRejects, W2_REJECT_SLOTS};
use tmsrv_core::netguard::RateLimit;
use tmsrv_core::scores::current_score::{get_current_score, get_current_score_soa};
use tmsrv_core::strings::{EnglishTable, get_sum, get_sum2};
use tmsrv_core::tables::effects::{EF_AC, EF_DAMAGE, EF_HP, EF_SANC, EffectTable};
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::{MAX_AFFECT, MAX_CARGO, MAX_CARRY};
use tmsrv_core::world::attribute_io::{apply_attribute_scalar, apply_attribute_soa, attribute_map_from_bytes};
use tmsrv_core::world::get_distance;
use tmsrv_core::world::terrain::HeightMap;

proptest! {
    #[test]
    fn prop_get_distance_symmetric_and_non_negative(
        x1 in 0i32..4096,
        y1 in 0i32..4096,
        x2 in 0i32..4096,
        y2 in 0i32..4096,
    ) {
        let d12 = get_distance(x1, y1, x2, y2);
        let d21 = get_distance(x2, y2, x1, y1);
        prop_assert_eq!(d12, d21);
        prop_assert!(d12 >= 0);
    }

    #[test]
    fn prop_combat_never_panics_and_stays_in_bounds(
        dam in -2000i32..8000,
        ac in -500i32..6000,
        combat in 0i32..32,
        adx in -10i16..4000,
        ddx in -10i16..4000,
        alv in 0i16..500,
        dlv in 0i16..500,
        seed in any::<u32>(),
    ) {
        let mut r1 = W2Rng::new(seed);
        let mut r2 = W2Rng::new(seed);
        prop_assert!(get_damage(dam, ac, combat, &mut r1) >= 1);
        prop_assert!(get_skill_damage_raw(dam, ac, combat, &mut r2) >= 1);

        let att = Score { dex_stat: adx, level: alv, ..Score::default() };
        let def = Score { dex_stat: ddx, level: dlv, ..Score::default() };
        let hr = get_hit_rate(&att, &def);
        prop_assert!(hr == 0 || (40..=95).contains(&hr));
    }

    #[test]
    fn prop_english_table_soa_matches_scalar(
        key in "[a-zA-Z0-9_]{1,14}",
        rep in "[a-zA-Z0-9_]{1,14}",
        probe in "[a-zA-Z0-9_]{0,18}",
    ) {
        let mut tbl = EnglishTable::new();
        tbl.set(0, key.as_bytes(), b"", rep.as_bytes());
        let mut b1 = [0u8; 20];
        let mut b2 = [0u8; 20];
        let n = probe.len().min(19);
        b1[..n].copy_from_slice(&probe.as_bytes()[..n]);
        b2[..n].copy_from_slice(&probe.as_bytes()[..n]);
        let r1 = tbl.translate_in_place(&mut b1);
        let r2 = tbl.translate_in_place_soa(&mut b2);
        prop_assert_eq!(r1, r2);
        prop_assert_eq!(b1, b2);
    }

    #[test]
    fn prop_rate_limit_caps_within_window(
        ip in any::<u32>(),
        start in any::<u32>(),
        limit in 1i32..16,
    ) {
        let mut rl = RateLimit::new(limit, 5000);
        for i in 0..limit {
            prop_assert!(rl.allow(ip, start.wrapping_add(i as u32)));
        }
        prop_assert!(!rl.allow(ip, start.wrapping_add(limit as u32)));
    }

    #[test]
    fn prop_tm_rejects_bounded_on_arbitrary_strings(
        pairs in proptest::collection::vec((any::<u16>(), ".*"), 1..800),
    ) {
        let mut rej = TmRejects::new();
        for (opc, raw) in &pairs {
            rej.record_motivo(*opc, raw);
        }
        let mut prom = String::new();
        rej.render_into(&mut prom);
        let series = prom.lines().filter(|l| l.starts_with("w2_tmsrv_rejects_total{")).count();
        prop_assert!(series <= W2_REJECT_SLOTS);
    }

    #[test]
    fn prop_item_sanc_roundtrip_and_ability_soa_parity(
        idx in 41i16..100,
        eff in prop_oneof![Just(EF_DAMAGE), Just(EF_AC), Just(EF_HP)],
        val in any::<u8>(),
        sanc in 0i32..=15,
        succ in 0i32..=20,
    ) {
        let mut list = ItemList::new();
        let efx = EffectTable::parse_header("#define EF_DAMAGE 2\n#define EF_AC 3\n#define EF_HP 4\n");
        list.apply_csv("50,TestItem,1.0,0.0.0.0.0,0,10,64,0,0,EF_DAMAGE,20,EF_AC,15,EF_HP,10\n", &efx);

        let mut it = Item::new(idx, [
            ItemEffect { effect: eff, value: val },
            ItemEffect { effect: EF_SANC, value: 0 },
            ItemEffect::default(),
        ]);
        prop_assert!(set_item_sanc(&mut it, sanc, succ));
        if idx < 2330 && (sanc < 10 || succ < 4) {
            let expected_sanc = if idx == 786 || idx == 1936 || idx == 1937 {
                i32::from(it.effects[1].value)
            } else {
                sanc
            };
            prop_assert_eq!(get_item_sanc(&it), expected_sanc);
        }
        prop_assert_eq!(
            get_item_ability(&it, eff, &list),
            get_item_ability_soa(&it, eff, &list)
        );
    }

    #[test]
    fn prop_carry_cargo_and_current_score_soa_never_panic(
        dx in -4i32..16,
        dy in -4i32..18,
        cls in 0u8..4,
        soul in 0i8..18,
        lvl in 1i16..400,
    ) {
        let list = ItemList::new();
        let carry = [Item::empty(); MAX_CARRY];
        let cargo = [Item::empty(); MAX_CARGO];
        let it = Item::new(50, Default::default());
        let _ = can_carry(&it, &carry, dx, dy, &list);
        let _ = can_cargo(&it, &cargo, dx, dy, &list);

        let mut m1 = Mob { class: cls, ..Mob::default() };
        m1.base_score.level = lvl;
        m1.base_score.damage = 300;
        m1.base_score.max_hp = 1000;
        m1.base_score.max_mp = 500;
        let mut m2 = m1.clone();
        let mut extra = dbsrv_core::protocol::account_types::MobExtra { soul, ..Default::default() };
        extra.class_master = 3;
        let aff = [Affect::default(); MAX_AFFECT];
        let o1 = get_current_score(&mut m1, &aff, &extra, false, &list);
        let o2 = get_current_score_soa(&mut m2, &aff, &extra, false, &list);
        prop_assert_eq!(m1, m2);
        prop_assert_eq!(o1, o2);
    }

    #[test]
    fn prop_xor_bytes_simd_matches_scalar(
        data in proptest::collection::vec(any::<u8>(), 0..512),
        key in any::<u8>(),
    ) {
        let mut a = data.clone();
        let mut b = data;
        xor_bytes_scalar(&mut a, key);
        xor_bytes_simd(&mut b, key);
        prop_assert_eq!(a, b);
    }

    #[test]
    fn prop_get_sum_and_get_sum2_simd_match_scalar(
        data in proptest::collection::vec(any::<u8>(), 0..512),
    ) {
        prop_assert_eq!(get_sum_simd(&data), get_sum(&data));
        prop_assert_eq!(get_sum2_simd(&data), get_sum2(&data));
    }

    #[test]
    fn prop_apply_attribute_soa_matches_scalar(
        pos_x in 0i32..4060,
        pos_y in 0i32..4060,
        size in 0i32..32,
        width in 1i32..40,
        seed_bytes in proptest::collection::vec(any::<u8>(), 128..512),
    ) {
        let mut raw = vec![0u8; 1024 * 1024];
        let base_off = (((pos_y >> 2) & 0x3FF) as usize) << 10 | (((pos_x >> 2) & 0x3FF) as usize);
        for (i, &b) in seed_bytes.iter().enumerate() {
            raw[(base_off + i * 7) & ((1024 * 1024) - 1)] = b;
        }
        let attr = attribute_map_from_bytes(&raw);
        let mut h1 = HeightMap::new(pos_x, pos_y, width, size.max(1));
        let mut h2 = HeightMap::new(pos_x, pos_y, width, size.max(1));
        h1.cells_mut().fill(10);
        h2.cells_mut().fill(10);
        apply_attribute_scalar(&attr, &mut h1, size);
        apply_attribute_soa(&attr, &mut h2, size);
        prop_assert_eq!(h1.cells(), h2.cells());
    }

    #[test]
    fn prop_server_list_bin_roundtrip(
        group in 0usize..10,
        server in 0usize..10,
        addr in "[0-9A-Za-z.]{1,32}",
    ) {
        let line = format!("{group} {server} {addr}\n");
        let parsed = ServerListTable::from_txt_bytes(line.as_bytes());
        let bin = parsed.encode_bin();
        let decoded = ServerListTable::decode_bin(&bin);
        prop_assert_eq!(decoded.get(group, server), Some(addr.as_bytes()));
    }

    #[test]
    fn prop_get_first_key_never_panics(
        name in proptest::collection::vec(any::<u8>(), 0..32),
    ) {
        let key = get_first_key(&name);
        prop_assert!(key.contains(&0));
    }
}
