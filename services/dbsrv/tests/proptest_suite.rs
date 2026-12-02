//! Property-based tests over binary codecs, proto roundtrips, and deterministic workloads.

use dbsrv::storage::w2db_from_proto::proto_to_account;
use dbsrv::storage::w2db_to_proto::account_to_proto;
use dbsrv::wire::account_packets::{MsgSaveMob, SZ_SAVE_MOB};
use dbsrv::wire::login_packets::{MsgAccountLogin, MsgDbCnfAccountLogin, SZ_ACCOUNT_LOGIN, SZ_CNF_ACCOUNT_LOGIN};
use dbsrv::wire::{MAX_ITEM_HANDOFF, MsgHeader, opcodes, read_cstr, write_cstr, write_upper_cstr};
use dbsrv::workload::run_workload;
use dbsrv_core::protocol::account_types::{AccountFile, MobExtra, SelChar};
use dbsrv_core::protocol::types::{Affect, Item, ItemEffect, ItemHandoff};
use dbsrv_core::protocol::{ACCOUNTNAME_LENGTH, ACCOUNTPASS_LENGTH, MAX_AFFECT, MAX_CARGO, NAME_LENGTH};
use dbsrv_core::serials::SerialSlots;
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_write_upper_cstr_always_nul_terminated_and_uppercased(bytes in proptest::collection::vec(1u8..127, 0..32)) {
        let buf: [u8; ACCOUNTNAME_LENGTH] = write_upper_cstr(&bytes);
        prop_assert_eq!(buf[ACCOUNTNAME_LENGTH - 1], 0);
        let s = read_cstr(&buf);
        prop_assert!(s.len() < ACCOUNTNAME_LENGTH);
        prop_assert!(!s.bytes().any(|b| b.is_ascii_lowercase()));
    }

    #[test]
    fn prop_account_proto_roundtrip_exact(
        coin in any::<i32>(),
        donate in 0i32..100_000,
        item_idx in 1i16..4000,
        eff_val in any::<u8>(),
        ser_base in 1u64..1_000_000,
        fame in 0i32..50_000,
    ) {
        let mut acc = AccountFile::default();
        let mut ser = SerialSlots::default();
        acc.info.account_name = write_upper_cstr::<ACCOUNTNAME_LENGTH>(b"PROPUSER");
        acc.coin = coin;
        acc.donate = donate;
        acc.chars[0].mob_name = write_cstr::<NAME_LENGTH>(b"PropHero");
        acc.chars[0].carry[0] = Item::new(item_idx, [ItemEffect { effect: 43, value: eff_val }; 3]);
        ser.serials[SerialSlots::carry_offset(0, 0)] = ser_base;
        acc.mob_extra[0].fame = fame;

        let pb_acc = account_to_proto(&acc, &ser, 11);
        let (rt_acc, rt_ser) = proto_to_account(&pb_acc).expect("proto roundtrip");
        prop_assert_eq!(rt_ser, ser);
        prop_assert_eq!(rt_acc.coin, coin);
        prop_assert_eq!(rt_acc.donate, donate);
        prop_assert_eq!(rt_acc.chars[0].carry[0], acc.chars[0].carry[0]);
        prop_assert_eq!(rt_acc.mob_extra[0].fame, fame);
    }

    #[test]
    fn prop_wire_login_cnf_save_roundtrip(
        id in any::<u16>(),
        version in any::<i32>(),
        coin in any::<i32>(),
        slot in 0i32..4,
        item_idx in 0i16..5000,
    ) {
        let mut buf_l = vec![0u8; SZ_ACCOUNT_LOGIN];
        let m_l = MsgAccountLogin {
            header: MsgHeader::new(SZ_ACCOUNT_LOGIN, opcodes::DB_ACCOUNT_LOGIN, id),
            account_pass: write_cstr::<ACCOUNTPASS_LENGTH>(b"PW"),
            account_name: write_upper_cstr::<ACCOUNTNAME_LENGTH>(b"USR"),
            tid: [1; 52],
            version,
            force: 0,
            mac: [10, 20, 30, 40],
        };
        m_l.encode(&mut buf_l).expect("enc");
        prop_assert_eq!(MsgAccountLogin::decode(&buf_l).expect("dec"), m_l);

        let mut buf_c = vec![0u8; SZ_CNF_ACCOUNT_LOGIN];
        let mut cargo = [Item::empty(); MAX_CARGO];
        cargo[0].index = item_idx;
        let m_c = MsgDbCnfAccountLogin {
            header: MsgHeader::new(SZ_CNF_ACCOUNT_LOGIN, opcodes::DB_CNF_ACCOUNT_LOGIN, id),
            hash_key_table: [0; 16],
            unknow_28: 0,
            sel: SelChar::default(),
            cargo,
            coin,
            account_name: write_upper_cstr::<ACCOUNTNAME_LENGTH>(b"USR"),
            keys: [0; 12],
        };
        m_c.encode(&mut buf_c).expect("enc");
        prop_assert_eq!(MsgDbCnfAccountLogin::decode(&buf_c).expect("dec"), m_c);

        let mut buf_s = vec![0u8; SZ_SAVE_MOB];
        let m_s = MsgSaveMob {
            header: MsgHeader::new(SZ_SAVE_MOB, opcodes::DB_SAVE_MOB, id),
            slot,
            mob: Default::default(),
            cargo,
            coin,
            short_skill: [0; 16],
            account_name: write_upper_cstr::<ACCOUNTNAME_LENGTH>(b"USR"),
            export: 0,
            extra: MobExtra::default(),
            affect: [Affect::default(); MAX_AFFECT],
            donate: 0,
            handoff_count: 0,
            handoff: [ItemHandoff {
                from_account: [0; 16],
                from_char: 0,
                from_carry: 0,
                item: Item::empty(),
            }; MAX_ITEM_HANDOFF],
        };
        m_s.encode(&mut buf_s).expect("enc");
        prop_assert_eq!(MsgSaveMob::decode(&buf_s).expect("dec"), m_s);
    }
}

#[test]
fn workload_is_deterministic_across_repeated_runs() {
    let (d1, c1) = run_workload(12, 2);
    let (d2, c2) = run_workload(12, 2);
    assert_eq!(d1, d2);
    assert_eq!(c1, c2);
}
