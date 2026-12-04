use dbsrv_core::prng::Fnv1a64;
use dbsrv_core::protocol::{
    CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL, MAX_RANK_INDEX, MAX_SERVER, MAX_USER,
};
use dbsrv_core::ranking::{GrindRanking, RANK_FIRST, RANK_LAST, RankConnId, RankEntry, normalize_class_master};

#[test]
fn rank_conn_bounds_and_class_master_normalization() {
    let fnv = Fnv1a64::default();
    assert_eq!(fnv.finish(), Fnv1a64::OFFSET);
    let e = RankEntry::from_parts(b"TestHero", 42, 1, 10, 0);
    assert_eq!(e.value, 42);
    // Bug #8: tmsrv_id == MAX_SERVER is rejected strictly.
    assert!(!RankConnId::validated(MAX_SERVER as i32, 1).is_online());
    assert!(!RankConnId::validated(-1, 1).is_online());
    assert!(!RankConnId::validated(0, 0).is_online());
    assert!(!RankConnId::validated(0, MAX_USER as i32).is_online());
    assert!(RankConnId::validated(0, 1).is_online());

    assert!(
        normalize_class_master(i32::from(CLASS_MASTER_ARCH)) > normalize_class_master(i32::from(CLASS_MASTER_MORTAL))
    );
}

#[test]
fn insert_displacement_64bit_exp_and_affected_range() {
    let mut rank = GrindRanking::default();

    for i in 0..MAX_RANK_INDEX {
        let name = format!("P{i:03}");
        let res = rank.try_insert(
            name.as_bytes(),
            (i as i64 + 1) * 1000,
            i32::from(CLASS_MASTER_MORTAL),
            100,
            0,
            RankConnId::validated((i % MAX_SERVER) as i32, 1 + (i % 900) as i32),
        );
        assert!(res.new_rank.is_some());
    }

    // Weak entrant cannot enter slot 0.
    let rejected = rank.try_insert(
        b"Weak",
        500,
        i32::from(CLASS_MASTER_MORTAL),
        10,
        0,
        RankConnId::offline(),
    );
    assert!(rejected.new_rank.is_none());

    // Bug #7: 64-bit EXP > i32::MAX must NOT truncate and must climb to #1 (slot 499).
    let slot0_idx = rank.find_index(b"P000").unwrap();
    assert_eq!(slot0_idx, RANK_LAST);
    let promoted = rank.increase_value(slot0_idx, 10_000_000_000i64, i32::from(CLASS_MASTER_MORTAL));
    assert_eq!(promoted, RANK_FIRST);
    assert_eq!(rank.entry(RANK_FIRST).value, 10_000_000_000i64);

    // Out-of-bounds rank_id returns unchanged; valid set_conn updates conn.
    assert_eq!(rank.increase_value(9999, 10, 1), 9999);
    rank.set_conn(RANK_FIRST, RankConnId::validated(1, 55));
    assert_eq!(rank.conns()[RANK_FIRST], RankConnId::validated(1, 55));

    // Celestial entrant displaces top mortal cleanly.
    let res = rank.try_insert(
        b"Celestial",
        100,
        i32::from(CLASS_MASTER_CELESTIAL),
        1,
        1,
        RankConnId::validated(0, 77),
    );
    assert_eq!(res.new_rank, Some(RANK_FIRST));
    assert!(res.displaced.is_some());

    // Affected notification range clamps at 0 and 499 cleanly without panicking.
    let range_edge = rank.affected_notification_indices(RANK_LAST, RANK_FIRST);
    assert!(!range_edge.is_empty());
    assert!(rank.affected_notification_indices(10, 5).is_empty());
}
