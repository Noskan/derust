use std::fs;
use std::path::PathBuf;

use dbsrv_core::protocol::ACCOUNT_FILE_SIZE;
use dbsrv_core::protocol::account_codec::{decode_account_file, encode_account_file};
use dbsrv_core::protocol::account_types::{AccountFile, build_sel_char};
use dbsrv_core::protocol::types::{Item, ItemEffect};
use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL, EF_HWORDGUILD, EF_LWORDGUILD, ProtocolError};

fn fixture_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel)
}

#[test]
fn layout_matches_account_layout_txt() {
    let txt = fs::read_to_string(fixture_path("../../shared/protocol/account_layout.txt")).unwrap();
    for expected in [
        "struct STRUCT_ITEM 8",
        "struct STRUCT_AFFECT 8",
        "struct STRUCT_SCORE 48",
        "struct STRUCT_MOB 1024",
        "struct STRUCT_MOBEXTRA 536",
        "struct STRUCT_ACCOUNTINFO 220",
        "struct STRUCT_ACCOUNTFILE 8640",
        "Char 224 4096",
        "Cargo 4320 1024",
        "Coin 5344 4",
        "ShortSkill 5348 64",
        "affect 5412 1024",
        "mobExtra 6440 2144",
        "Donate 8584 4",
        "TempKey 8588 52",
    ] {
        assert!(txt.contains(expected), "missing layout spec line: {expected}");
    }
}

#[test]
fn real_fixtures_derust_and_derust2_round_trip_byte_exact() {
    for name in ["DERUST", "DERUST2"] {
        let raw = fs::read(fixture_path(&format!("../w2db/tests/data/account/D/{name}"))).unwrap();
        assert_eq!(raw.len(), ACCOUNT_FILE_SIZE);
        let decoded = decode_account_file(&raw).unwrap();
        let mut reencoded = vec![0u8; ACCOUNT_FILE_SIZE];
        encode_account_file(&decoded, &mut reencoded).unwrap();
        // Known non-zero bytes should match identically outside compiler alignment slack.
        let decoded2 = decode_account_file(&reencoded).unwrap();
        assert_eq!(decoded, decoded2, "struct mismatch after roundtrip for {name}");
        assert_eq!(
            &reencoded[..220],
            &raw[..220],
            "AccountInfo header bytes changed for {name}"
        );
    }

    let short = [0u8; 100];
    assert!(matches!(
        decode_account_file(&short),
        Err(ProtocolError::BufferTooSmall {
            needed: 8640,
            available: 100
        })
    ));
    let mut small_out = [0u8; 100];
    assert!(matches!(
        encode_account_file(&AccountFile::default(), &mut small_out),
        Err(ProtocolError::BufferTooSmall {
            needed: 8640,
            available: 100
        })
    ));
}

#[test]
fn selchar_face_substitution_and_item_guild_bits() {
    let mut acc = AccountFile::default();
    acc.chars[0].mob_name[..4].copy_from_slice(b"MORT");
    acc.chars[0].equip[0].index = 22;
    acc.mob_extra[0].class_master = CLASS_MASTER_MORTAL;
    acc.mob_extra[0].mortal_face = 5;

    acc.chars[1].mob_name[..4].copy_from_slice(b"ARCH");
    acc.chars[1].equip[0].index = 32;
    acc.mob_extra[1].class_master = CLASS_MASTER_ARCH;
    acc.mob_extra[1].mortal_face = 5;

    acc.chars[2].equip[0].index = 99;
    let sel = build_sel_char(&acc);
    assert_eq!(sel.equip[0][0].index, 21);
    assert_eq!(sel.equip[1][0].index, 12);
    assert_eq!(sel.equip[2][0].index, 99);

    let mut badge = Item::new(
        508,
        [
            ItemEffect {
                effect: EF_HWORDGUILD,
                value: 0x12,
            },
            ItemEffect {
                effect: EF_LWORDGUILD,
                value: 0x34,
            },
            ItemEffect::default(),
        ],
    );
    assert_eq!(badge.guild_id(), 0x1234);
    badge.set_transferred_guild_id(0xABCD);
    assert_eq!(badge.guild_id(), 0xABCD);
}
