//! Property-based invariants for core `tmsrv-core` formulas, tables, rate limits, and rejects.

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::Score;
use proptest::prelude::*;
use tmsrv_core::combat::{get_damage, get_hit_rate, get_skill_damage_raw};
use tmsrv_core::metrics::rejects::{TmRejects, W2_REJECT_SLOTS};
use tmsrv_core::netguard::RateLimit;
use tmsrv_core::strings::EnglishTable;
use tmsrv_core::world::get_distance;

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
}
