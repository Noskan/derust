use dbsrv_core::guild::GuildTransferTable;
use dbsrv_core::protocol::ACCOUNT_FILE_SIZE;
use dbsrv_core::protocol::account_codec::{decode_account_file, encode_account_file};
use dbsrv_core::protocol::account_types::AccountFile;
use dbsrv_core::protocol::cipher::{decrypt_packet, encrypt_packet};
use dbsrv_core::protocol::types::{Item, ItemEffect};
use dbsrv_core::ranking::GrindRanking;
use dbsrv_core::serials::{AccountSerialState, SerialSlots, infer_serials};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_cipher_round_trip_and_tamper_detection(
        payload in proptest::collection::vec(any::<u8>(), 0..=512),
        keyword in any::<u8>(),
        tick in any::<u32>(),
        tamper_byte in 0usize..524,
    ) {
        let size = 12 + payload.len();
        let mut plain = vec![0u8; size];
        plain[12..].copy_from_slice(&payload);
        let mut wire = vec![0u8; size];
        encrypt_packet(&mut plain, &mut wire, keyword, tick).unwrap();

        let mut out = vec![0u8; size];
        prop_assert!(decrypt_packet(&wire, &mut out).unwrap());
        prop_assert_eq!(&out[12..], &payload[..]);

        if size > 12 {
            let mask = ((tamper_byte % 255) + 1) as u8;
            wire[3] ^= mask;
            prop_assert!(!decrypt_packet(&wire, &mut out).unwrap());
        }
    }

    #[test]
    fn prop_item_bits_and_account_round_trip(
        s_index in any::<i16>(),
        e0 in any::<u8>(), v0 in any::<u8>(),
        e1 in any::<u8>(), v1 in any::<u8>(),
        e2 in any::<u8>(), v2 in any::<u8>(),
        coin in any::<i32>(),
        exp in any::<i64>(),
    ) {
        let it = Item::new(s_index, [
            ItemEffect { effect: e0, value: v0 },
            ItemEffect { effect: e1, value: v1 },
            ItemEffect { effect: e2, value: v2 },
        ]);
        prop_assert_eq!(Item::from_bits(it.to_bits()), it);

        let mut acc = AccountFile {
            coin,
            ..Default::default()
        };
        acc.chars[0].mob_name[..4].copy_from_slice(b"PROP");
        acc.chars[0].exp = exp;
        acc.chars[0].carry[0] = it;
        let mut buf = vec![0u8; ACCOUNT_FILE_SIZE];
        encode_account_file(&acc, &mut buf).unwrap();
        let back = decode_account_file(&buf).unwrap();
        prop_assert_eq!(back, acc);
    }

    #[test]
    fn prop_serial_inference_never_duplicates_existing_serials(
        moves in proptest::collection::vec((0usize..32, 0usize..32), 1..=12),
    ) {
        let mut before = AccountSerialState { version: 1, ..Default::default() };
        let mut now = [0u64; 448];
        for i in 0..32usize {
            let slot = SerialSlots::carry_offset(0, i);
            let it = Item::new(400 + i as i16, [ItemEffect { effect: 61, value: (i + 1) as u8 }, Default::default(), Default::default()]);
            before.items[slot] = it.to_bits();
            before.serials[slot] = 1000 + i as u64;
            now[slot] = it.to_bits();
        }
        for (a, b) in moves {
            let sa = SerialSlots::carry_offset(0, a);
            let sb = SerialSlots::carry_offset(0, b);
            now.swap(sa, sb);
        }
        let mut out = SerialSlots::default();
        let (_taken, _used) = infer_serials(&now, &before, &[], &mut out);
        let mut seen = std::collections::HashSet::new();
        for s in out.serials {
            if s != 0 {
                prop_assert!(seen.insert(s), "duplicate serial inferred: {}", s);
            }
        }
    }

    #[test]
    fn prop_ranking_maintains_sorted_invariant(
        ops in proptest::collection::vec((0usize..50, 1i64..10_000_000_000i64, 1i32..=5i32), 1..=80),
    ) {
        let mut rank = GrindRanking::new();
        for (id, exp, cm) in ops {
            let name = format!("Prop_{id}");
            if let Some(pos) = rank.find_index(name.as_bytes()) {
                rank.increase_value(pos, exp, cm);
            } else {
                rank.try_insert(name.as_bytes(), exp, cm, 200, 0, Default::default());
            }
        }
        for i in 0..499 {
            let lo = rank.entry(i);
            let hi = rank.entry(i + 1);
            if lo.name[0] != 0 && hi.name[0] != 0 {
                prop_assert!(
                    (hi.class_master > lo.class_master)
                    || (hi.class_master == lo.class_master && hi.value >= lo.value)
                );
            }
        }
    }

    #[test]
    fn prop_guild_transfer_bijective_per_pair(
        pairs in proptest::collection::vec((0i32..10, 1u16..2000u16), 1..=60),
    ) {
        let mut table = GuildTransferTable::new();
        let mut map = std::collections::HashMap::new();
        for (group, gid) in pairs {
            let mut it = Item::new(508, [
                ItemEffect { effect: 56, value: (gid >> 8) as u8 },
                ItemEffect { effect: 57, value: (gid & 0xFF) as u8 },
                ItemEffect::default(),
            ]);
            let mapped = table.convert_guild_item(group, &mut it).unwrap();
            if let Some(&prev) = map.get(&(group, gid)) {
                prop_assert_eq!(mapped, prev);
            } else {
                map.insert((group, gid), mapped);
            }
        }
    }
}
