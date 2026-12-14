//! Domain model conversion (`w2db::model::Account`), binary fixture parity, and FlatFile/Memory storage tests.

use std::path::PathBuf;

use dbsrv::storage::{FlatFileStore, MemoryStore, StorageBackend, StoreStatus, resolve_database_url};
use dbsrv::wire::{read_cstr, write_cstr};
use dbsrv_core::protocol::ACCOUNT_FILE_SIZE;
use dbsrv_core::protocol::account_codec::{decode_account_file, encode_account_file};
use dbsrv_core::protocol::account_types::AccountFile;
use dbsrv_core::protocol::types::{Affect, Item, ItemEffect};
use dbsrv_core::protocol::{ACCOUNTNAME_LENGTH, NAME_LENGTH};
use dbsrv_core::serials::SerialSlots;
use w2db::model::{Account, Character, EmptySlot, ModelError, StoredItem};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("repo root")
        .to_path_buf()
}

#[test]
fn golden_derust_accounts_roundtrip_through_w2db_model() {
    let base = repo_root().join("services/w2db/tests/data");
    for name in ["DERUST", "DERUST2"] {
        let raw_path = base.join("account/D").join(name);
        if !raw_path.exists() {
            continue;
        }
        let raw = std::fs::read(&raw_path).expect("read raw account");
        let acc = decode_account_file(&raw[..ACCOUNT_FILE_SIZE]).expect("decode account");

        let mut serials = SerialSlots::default();
        let mut next_ser = 100u64;
        for (c, ch) in acc.chars.iter().enumerate() {
            if ch.mob_name[0] == 0 {
                continue;
            }
            for (s, it) in ch.equip.iter().enumerate() {
                if it.index != 0 {
                    serials.serials[SerialSlots::equip_offset(c, s)] = next_ser;
                    next_ser += 1;
                }
            }
            for (s, it) in ch.carry.iter().enumerate() {
                if it.index != 0 {
                    serials.serials[SerialSlots::carry_offset(c, s)] = next_ser;
                    next_ser += 1;
                }
            }
        }
        for (s, it) in acc.cargo.iter().enumerate() {
            if it.index != 0 {
                serials.serials[SerialSlots::cargo_offset(s)] = next_ser;
                next_ser += 1;
            }
        }

        let model = Account::from_account_file(&acc, &serials, 7);
        let (mut rt_acc, rt_ser) = model.to_account_file().expect("roundtrip fixture");
        assert_eq!(rt_ser, serials);
        // Copy PII/credential header fields not stored in Account domain struct to assert zero-diff binary parity.
        rt_acc.info.account_pass = acc.info.account_pass;
        rt_acc.info.real_name = acc.info.real_name;
        rt_acc.info.ssn1 = acc.info.ssn1;
        rt_acc.info.ssn2 = acc.info.ssn2;
        rt_acc.info.email = acc.info.email;
        rt_acc.info.telephone = acc.info.telephone;
        rt_acc.info.address = acc.info.address;
        rt_acc.info.numeric_token = acc.info.numeric_token;
        let mut raw_orig = [0u8; ACCOUNT_FILE_SIZE];
        let mut raw_rt = [0u8; ACCOUNT_FILE_SIZE];
        encode_account_file(&acc, &mut raw_orig).expect("enc orig");
        encode_account_file(&rt_acc, &mut raw_rt).expect("enc rt");
        assert_eq!(raw_orig, raw_rt, "binary mismatch for {name}");
    }
}

#[test]
fn account_model_roundtrip_preserves_empty_slots_and_json_serde() {
    let mut acc = AccountFile::default();
    let mut ser = SerialSlots::default();
    acc.info.account_name = write_cstr::<ACCOUNTNAME_LENGTH>(b"TESTER");
    acc.coin = 55_000;
    acc.donate = 123;
    acc.temp_key[0] = 0x77;

    acc.chars[0].mob_name = write_cstr::<NAME_LENGTH>(b"Alpha");
    acc.chars[0].equip[1] = Item::new(501, [ItemEffect { effect: 43, value: 9 }; 3]);
    ser.serials[SerialSlots::equip_offset(0, 1)] = 9001;
    acc.chars[0].carry[2] = Item::new(401, [ItemEffect { effect: 61, value: 4 }; 3]);
    ser.serials[SerialSlots::carry_offset(0, 2)] = 9002;
    acc.affects[0][0] = Affect {
        kind: 2,
        level: 1,
        value: 10,
        time: 100,
    };
    acc.mob_extra[0].fame = 808;
    acc.mob_extra[0].save_celestial[0].exp = 999_999;

    // Populated data in an empty slot (slot 3 has no mob_name but non-zero short_skill/coin)
    acc.chars[3].coin = 44;
    acc.short_skill[3][0] = 9;
    acc.cargo[4] = Item::new(777, [ItemEffect { effect: 2, value: 5 }; 3]);
    ser.serials[SerialSlots::cargo_offset(4)] = 9003;

    let model = Account::from_account_file(&acc, &ser, 42);
    assert_eq!(model.empty_slots.len(), 1);
    assert_eq!(model.empty_slots[0].slot, 3);

    // JSON roundtrip (used by account_versions.snapshot and w2db_pending/*.json)
    let json = serde_json::to_string(&model).expect("serialize");
    let decoded: Account = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(decoded, model);

    let (out_acc, out_ser) = decoded.to_account_file().expect("roundtrip");
    assert_eq!(out_ser, ser);
    assert_eq!(out_acc.chars[0].mob_name, acc.chars[0].mob_name);
    assert_eq!(out_acc.chars[3].coin, 44);
    assert_eq!(out_acc.short_skill[3][0], 9);
    assert_eq!(out_acc.cargo[4], acc.cargo[4]);
}

#[test]
fn model_error_validation_guards() {
    let too_long = Account {
        name: vec![b'A'; ACCOUNTNAME_LENGTH],
        ..Default::default()
    };
    assert!(matches!(
        too_long.to_account_file(),
        Err(ModelError::AccountNameTooLong(_))
    ));

    let bad_slot = Account {
        name: b"OK".to_vec(),
        characters: vec![Character {
            slot: 9,
            name: b"Hero".to_vec(),
            ..Default::default()
        }],
        ..Default::default()
    };
    assert!(matches!(
        bad_slot.to_account_file(),
        Err(ModelError::InvalidCharSlot(9))
    ));

    let long_char = Account {
        name: b"OK".to_vec(),
        characters: vec![Character {
            slot: 0,
            name: vec![b'C'; NAME_LENGTH],
            ..Default::default()
        }],
        ..Default::default()
    };
    assert!(matches!(
        long_char.to_account_file(),
        Err(ModelError::CharacterNameTooLong(_))
    ));

    let empty_collision = Account {
        name: b"OK".to_vec(),
        characters: vec![Character {
            slot: 1,
            name: b"Hero".to_vec(),
            ..Default::default()
        }],
        empty_slots: vec![EmptySlot {
            slot: 1,
            ..Default::default()
        }],
        ..Default::default()
    };
    assert!(matches!(
        empty_collision.to_account_file(),
        Err(ModelError::EmptySlotCollision(1))
    ));

    let bad_item_slot = Account {
        name: b"OK".to_vec(),
        cargo: vec![StoredItem {
            slot: 200,
            serial: 1,
            item: Item::empty(),
        }],
        ..Default::default()
    };
    assert!(matches!(
        bad_item_slot.to_account_file(),
        Err(ModelError::ItemSlotOutOfBounds { container: "cargo", .. })
    ));
}

#[tokio::test]
async fn flatfile_and_memory_storage_roundtrip() {
    let dir = std::env::temp_dir().join(format!("dbsrv_fs_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    std::fs::write(dir.join("w2db.txt"), "  postgres://w2@localhost/w2db \n").expect("write w2db.txt");
    if std::env::var_os("DATABASE_URL").is_none() {
        assert_eq!(
            resolve_database_url(&dir).as_deref(),
            Some("postgres://w2@localhost/w2db")
        );
    }

    let mut store = StorageBackend::FlatFile(FlatFileStore::new(&dir));
    let mut acc = AccountFile::default();
    acc.info.account_name = write_cstr::<ACCOUNTNAME_LENGTH>(b"alpha");
    acc.info.account_pass = write_cstr::<ACCOUNTNAME_LENGTH>(b"pw123");
    assert_eq!(
        store.create_account("ALPHA", "pw123", Some(&acc), false).await.0,
        StoreStatus::Ok
    );
    assert_eq!(
        store.create_account("ALPHA", "pw123", Some(&acc), false).await.0,
        StoreStatus::Exists
    );

    let (st, loaded, _, _) = store.login("ALPHA", "pw123").await;
    assert_eq!(st, StoreStatus::Ok);
    assert_eq!(read_cstr(&loaded.expect("file").info.account_name), "ALPHA");
    assert_eq!(store.login("ALPHA", "wrong").await.0, StoreStatus::WrongPassword);
    assert_eq!(store.set_password("ALPHA", "pw2").await.0, StoreStatus::Ok);
    assert_eq!(store.login("ALPHA", "pw2").await.0, StoreStatus::Ok);
    assert_eq!(store.check_numeric("ALPHA", "1234").await.0, StoreStatus::Ok);

    let mut mem = StorageBackend::Memory(MemoryStore::default());
    assert_eq!(
        mem.create_account("alpha", "pw123", Some(&acc), false).await.0,
        StoreStatus::Ok
    );
    assert_eq!(
        mem.create_account("alpha", "pw123", Some(&acc), false).await.0,
        StoreStatus::Exists
    );
    assert_eq!(mem.login("alpha", "wrong").await.0, StoreStatus::WrongPassword);
    assert_eq!(mem.login("missing", "x").await.0, StoreStatus::NoAccount);
    assert_eq!(mem.login("alpha", "pw123").await.0, StoreStatus::Ok);
    assert_eq!(mem.load("alpha", false).await.0, StoreStatus::Ok);
    assert_eq!(mem.load("missing", false).await.0, StoreStatus::NoAccount);
    assert_eq!(mem.set_password("missing", "x").await.0, StoreStatus::NoAccount);
    assert_eq!(mem.set_password("alpha", "pw2").await.0, StoreStatus::Ok);
    assert!(mem.create_character("alpha", "HeroMem").await.0);
    assert!(!mem.create_character("alpha", "HeroMem").await.0);
    assert_eq!(
        mem.find_character("HeroMem").await.map(|t| t.0).as_deref(),
        Some("ALPHA")
    );
    assert!(mem.delete_character("alpha", "HeroMem").await.0);
    assert_eq!(
        mem.report_bug("alpha", "HeroMem", 0, 100, 200, "test").await.0,
        StoreStatus::Ok
    );
    let _ = mem.save(&acc, true, &[]).await;
    let _ = mem.set_session("alpha", false).await;
    mem.forget("alpha");

    // FlatFileStore character & sanitize_upper / first_key coverage
    let fs = FlatFileStore::new(&dir);
    assert!(fs.create_character("ALPHA", "FsChar1"));
    assert!(!fs.create_character("ALPHA", "FsChar1"));
    assert_eq!(fs.find_account_by_char("FsChar1").as_deref(), Some("ALPHA"));
    assert!(fs.delete_character("FsChar1"));
    assert_eq!(dbsrv::storage::flatfile::sanitize_upper(""), None);
    assert_eq!(dbsrv::storage::flatfile::sanitize_upper("COM3"), None);
    assert_eq!(dbsrv::storage::flatfile::sanitize_upper("LPT1"), None);
    assert_eq!(dbsrv::storage::flatfile::sanitize_upper("bad/name"), None);
    assert_eq!(dbsrv::storage::flatfile::first_key("9NUM"), "etc");
    assert_eq!(dbsrv::storage::flatfile::first_key("Alpha"), "A");
    assert_eq!(store.find_character("NoneSuch").await, None);
    assert!(store.report_bug("ALPHA", "C", 0, 1, 1, "bug").await.0 == StoreStatus::Ok);
    assert!(store.load("MISSING", false).await.0 == StoreStatus::NoAccount);
    assert!(store.set_password("MISSING", "pw").await.0 == StoreStatus::NoAccount);
    assert!(store.create_character("ALPHA", "StoreChar").await.0);
    assert_eq!(
        store.find_character("StoreChar").await.map(|x| x.0).as_deref(),
        Some("ALPHA")
    );
    assert!(store.delete_character("ALPHA", "StoreChar").await.0);
    assert!(!fs.delete_character("COM1"));
    assert!(fs.read_account("COM1").unwrap().is_none());
    let bad_file = dir.join("account/B/BADLEN");
    std::fs::create_dir_all(bad_file.parent().unwrap()).unwrap();
    std::fs::write(&bad_file, b"short").unwrap();
    assert!(fs.read_account("BADLEN").unwrap().is_none());
    let mut com_acc = AccountFile::default();
    com_acc.info.account_name = write_cstr::<ACCOUNTNAME_LENGTH>(b"COM1");
    assert!(fs.write_account(&com_acc).is_err());
    assert_eq!(store.save(&com_acc, false, &[]).await.0, StoreStatus::Fail);
    assert!(store.reset_sessions().await.is_empty());
    store.forget("ALPHA");

    let _ = std::fs::remove_dir_all(&dir);
}
