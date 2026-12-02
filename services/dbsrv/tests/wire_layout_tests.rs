//! Wire struct size, offset, and roundtrip codec tests against C++ `g++ -std=c++17` baselines.

use dbsrv::wire::account_packets::*;
use dbsrv::wire::admin_packets::*;
use dbsrv::wire::login_packets::*;
use dbsrv::wire::misc_packets::*;
use dbsrv::wire::world_packets::*;
use dbsrv::wire::*;
use dbsrv_core::guild::GuildInfo;
use dbsrv_core::protocol::account_types::{AccountFile, Mob, MobExtra, SelChar};
use dbsrv_core::protocol::types::{Affect, Item, ItemEffect};
use dbsrv_core::protocol::{ACCOUNTNAME_LENGTH, ACCOUNTPASS_LENGTH, MAX_AFFECT, MAX_CARGO, NAME_LENGTH};
use dbsrv_core::ranking::RankEntry;

#[test]
fn wire_struct_sizes_match_cpp_abi() {
    assert_eq!(dbsrv_core::protocol::HEADER_SIZE, 12);
    assert_eq!(SZ_ACCOUNT_LOGIN, 120);
    assert_eq!(SZ_CNF_ACCOUNT_LOGIN, 1928);
    assert_eq!(SZ_CHARACTER_LOGIN, 36);
    assert_eq!(SZ_CNF_CHARACTER_LOGIN, 2632);
    assert_eq!(SZ_CREATE_CHARACTER, 36);
    assert_eq!(SZ_CNF_NEW_CHARACTER, 856);
    assert_eq!(SZ_DELETE_CHARACTER, 48);
    assert_eq!(SZ_CNF_DELETE_CHARACTER, 856);
    assert_eq!(SZ_SAVE_MOB, 3352);
    assert_eq!(SZ_DB_SAVING_QUIT, 32);
    assert_eq!(SZ_ACCOUNT_SECURE, 32);
    assert_eq!(SZ_CREATE_ARCH_CHARACTER, 40);
    assert_eq!(SZ_NEW_ACCOUNT, 236);
    assert_eq!(SZ_DB_BUG_REPORT, 184);
    assert_eq!(SZ_UPDATE_EXP_RANKING, 64);
    assert_eq!(SZ_SEND_EXP_RANKING, 172);
    assert_eq!(SZ_GUILD_ZONE_REPORT, 32);
    assert_eq!(SZ_GUILD_REPORT, 212);
    assert_eq!(SZ_GUILD_ALLY, 20);
    assert_eq!(SZ_GUILD_INFO, 24);
    assert_eq!(SZ_DB_SERVER_CHANGE, 20);
    assert_eq!(SZ_DB_CNF_SERVER_CHANGE, 80);
    assert_eq!(SZ_NP_ID_PASS, 52);
    assert_eq!(SZ_NP_REQ_ACCOUNT, 44);
    assert_eq!(SZ_NP_ACCOUNT_INFO, 8664);
    assert_eq!(SZ_NP_ENABLE, 36);
    assert_eq!(SZ_NP_NOTICE, 132);
    assert_eq!(SZ_NP_DONATE, 32);
    assert_eq!(SZ_NP_CREATE_CHARACTER, 1056);
    assert_eq!(SZ_NP_CREATE_CHARACTER_REPLY, 52);
    assert_eq!(SZ_DB_CHECK_PRIMARY_ACCOUNT, 44);
    assert_eq!(SZ_DB_PRIMARY_ACCOUNT, 32);
    assert_eq!(SZ_DB_SEND_ITEM, 40);
    assert_eq!(SZ_DB_SEND_DONATE, 36);
    assert_eq!(SZ_DB_CLIENT_MESSAGE, 108);
    assert_eq!(SZ_DB_NOTICE, 108);
    assert_eq!(SZ_MAGIC_TRUMPET, 160);
    assert_eq!(SZ_MESSAGE_DB_IMPLE, 112);
    assert_eq!(SZ_MESSAGE_DB_RECORD, 268);
    assert_eq!(SZ_DB_ACTIVATE_PIN_CODE, 104);
    assert_eq!(SZ_DB_OUT_CAPSULE, 56);
    assert_eq!(SZ_CNF_CAPSULE_INFO, 56);
    assert_eq!(SZ_REQ_TRANSPER, 52);
}

#[test]
fn cstr_and_affects_helpers() {
    let up: [u8; ACCOUNTNAME_LENGTH] = write_upper_cstr(b"derust_01\0garbage");
    assert_eq!(read_cstr(&up), "DERUST_01");
    let raw: [u8; 6] = write_cstr(b"123456789");
    assert_eq!(&raw, b"12345\0");

    let mut enc = [0u8; SZ_CNF_CHARACTER_LOGIN];
    let mut affects = [Affect::default(); MAX_AFFECT];
    affects[0] = Affect {
        kind: 7,
        level: 3,
        value: 513,
        time: 900,
    };
    let cl = MsgCnfCharacterLogin {
        header: MsgHeader::new(SZ_CNF_CHARACTER_LOGIN, opcodes::DB_CNF_CHARACTER_LOGIN, 7),
        pos_x: 2100,
        pos_y: 2100,
        mob: Mob::default(),
        slot: 0,
        client_id: 7,
        weather: 0,
        short_skill: [0; 16],
        unk: [0; 2],
        unk2: [0; 765],
        affect: affects,
        mob_extra: MobExtra::default(),
        donate: 0,
    };
    cl.encode(&mut enc).expect("encode cl");
    assert_eq!(
        MsgCnfCharacterLogin::decode(&enc).expect("decode cl").affect[0],
        affects[0]
    );

    let sig = encode_signal(opcodes::WAR, 15, &[101, 202]);
    assert_eq!(sig.len(), 20);
    let hdr = MsgHeader::decode(&sig).expect("hdr");
    assert_eq!(hdr.kind, opcodes::WAR);
    assert_eq!(hdr.id, 15);
    assert_eq!(i32::from_le_bytes(sig[12..16].try_into().unwrap()), 101);
    assert_eq!(i32::from_le_bytes(sig[16..20].try_into().unwrap()), 202);
}

#[test]
fn login_and_account_packet_roundtrips() {
    let mut buf = vec![0u8; SZ_ACCOUNT_LOGIN];
    let login = MsgAccountLogin {
        header: MsgHeader::new(SZ_ACCOUNT_LOGIN, opcodes::DB_ACCOUNT_LOGIN, 7),
        account_pass: write_cstr::<ACCOUNTPASS_LENGTH>(b"PASS"),
        account_name: write_upper_cstr::<ACCOUNTNAME_LENGTH>(b"alice"),
        tid: [0xAB; 52],
        version: 7556,
        force: 1,
        mac: [1, 2, 3, 4],
    };
    login.encode(&mut buf).expect("encode login");
    assert_eq!(MsgAccountLogin::decode(&buf).expect("decode login"), login);

    let mut cargo = [Item::empty(); MAX_CARGO];
    cargo[0] = Item::new(712, [ItemEffect { effect: 43, value: 9 }; 3]);
    let mut cnf_buf = vec![0u8; SZ_CNF_ACCOUNT_LOGIN];
    let cnf = MsgDbCnfAccountLogin {
        header: MsgHeader::new(SZ_CNF_ACCOUNT_LOGIN, opcodes::DB_CNF_ACCOUNT_LOGIN, 7),
        hash_key_table: [5; 16],
        unknow_28: 99,
        sel: SelChar::default(),
        cargo,
        coin: 4242,
        account_name: write_upper_cstr::<ACCOUNTNAME_LENGTH>(b"alice"),
        keys: [3; 12],
    };
    cnf.encode(&mut cnf_buf).expect("encode cnf");
    assert_eq!(MsgDbCnfAccountLogin::decode(&cnf_buf).expect("decode cnf"), cnf);

    let mut save_buf = vec![0u8; SZ_SAVE_MOB];
    let mut handoff = [dbsrv_core::protocol::types::ItemHandoff {
        from_account: [0; ACCOUNTNAME_LENGTH],
        from_char: 0,
        from_carry: 0,
        item: Item::empty(),
    }; MAX_ITEM_HANDOFF];
    handoff[0] = dbsrv_core::protocol::types::ItemHandoff {
        from_account: write_cstr::<ACCOUNTNAME_LENGTH>(b"BOB"),
        from_char: 0,
        from_carry: 3,
        item: cargo[0],
    };
    let mut save = MsgSaveMob {
        header: MsgHeader::new(SZ_SAVE_MOB, opcodes::DB_SAVE_MOB, 7),
        slot: 2,
        mob: Mob::default(),
        cargo,
        coin: 777,
        short_skill: [4; 16],
        account_name: write_upper_cstr::<ACCOUNTNAME_LENGTH>(b"alice"),
        export: 1,
        extra: MobExtra::default(),
        affect: [Affect::default(); MAX_AFFECT],
        donate: 88,
        handoff_count: 1,
        handoff,
    };
    save.mob.mob_name = write_cstr::<NAME_LENGTH>(b"Knight");
    save.encode(&mut save_buf).expect("encode save");
    assert_eq!(MsgSaveMob::decode(&save_buf).expect("decode save"), save);
}

#[test]
fn world_admin_and_misc_codecs_plus_truncation_errors() {
    let mut b_bug = vec![0u8; SZ_DB_BUG_REPORT];
    let bug = MsgDbBugReport {
        header: MsgHeader::new(SZ_DB_BUG_REPORT, opcodes::DB_BUG_REPORT, 5),
        account_name: write_cstr::<ACCOUNTNAME_LENGTH>(b"ALICE"),
        mob_name: write_cstr::<NAME_LENGTH>(b"Hero"),
        server: 0,
        pos_x: 2100,
        pos_y: 2100,
        text: write_cstr::<128>(b"/bug stuck"),
    };
    bug.encode(&mut b_bug).expect("encode bug");
    assert_eq!(MsgDbBugReport::decode(&b_bug).expect("decode bug"), bug);

    let mut b_gi = vec![0u8; SZ_GUILD_INFO];
    let gi = MsgGuildInfo {
        header: MsgHeader::new(SZ_GUILD_INFO, opcodes::GUILD_INFO, 0),
        guild: 12,
        info: GuildInfo {
            fame: 100,
            clan: 7,
            citizen: 1,
            sub1: 2,
            sub2: 3,
            sub3: 4,
        },
    };
    gi.encode(&mut b_gi).expect("encode gi");
    assert_eq!(MsgGuildInfo::decode(&b_gi).expect("decode gi"), gi);

    let mut b_rk = vec![0u8; SZ_SEND_EXP_RANKING];
    let mut entries: [RankEntry; 3] =
        std::array::from_fn(|i| RankEntry::from_parts(&write_cstr::<NAME_LENGTH>(b"Hero"), 1000 + i as i64, 2, 400, 1));
    entries[0].value = 9999;
    let sr = MsgSendExpRanking {
        header: MsgHeader::new(SZ_SEND_EXP_RANKING, opcodes::GRIND_RANKING_DATA, 3),
        rank_position: 5,
        player_above: entries[0],
        player_rank: entries[1],
        player_under: entries[2],
    };
    sr.encode(&mut b_rk).expect("encode ranking");

    let mut b_np = vec![0u8; SZ_NP_ACCOUNT_INFO];
    let np = MsgNpAccountInfo {
        header: MsgHeader::new(SZ_NP_ACCOUNT_INFO, opcodes::NP_ACCOUNT_INFO, 0),
        account: AccountFile::default(),
        session: 1,
        state: 2,
    };
    np.encode(&mut b_np).expect("encode np");
    assert_eq!(MsgNpAccountInfo::decode(&b_np).expect("decode np"), np);

    let it = Item::new(712, [ItemEffect { effect: 43, value: 9 }; 3]);
    let sitem = encode_db_send_item(3, 1, &write_cstr::<ACCOUNTNAME_LENGTH>(b"ALICE"), &it);
    let (_, res, acc, dec_it) = decode_db_send_item(&sitem).expect("decode send item");
    assert_eq!(res, 1);
    assert_eq!(read_cstr(&acc), "ALICE");
    assert_eq!(dec_it, it);

    let tr = encode_magic_trumpet(4, &write_cstr::<NAME_LENGTH>(b"GM"), "hello", 0xFF00);
    assert_eq!(tr.len(), SZ_MAGIC_TRUMPET);
    assert!(matches!(MsgHeader::decode(&[0u8; 4]), Err(WireError::Truncated { .. })));
    assert!(matches!(
        MsgAccountLogin::decode(&[0u8; 20]),
        Err(WireError::Truncated { .. })
    ));

    // Remaining misc_packets coverage
    let cpa = encode_check_primary_account(9, &write_cstr::<ACCOUNTNAME_LENGTH>(b"ALICE"), &[1, 2, 3, 4]);
    assert_eq!(cpa.len(), SZ_DB_CHECK_PRIMARY_ACCOUNT);
    let mut prim = vec![0u8; SZ_DB_PRIMARY_ACCOUNT];
    MsgHeader::new(SZ_DB_PRIMARY_ACCOUNT, opcodes::DB_PRIMARY_ACCOUNT, 9).encode(&mut prim);
    prim[12..16].copy_from_slice(&10i32.to_le_bytes());
    prim[28..32].copy_from_slice(&0x0100_007Fu32.to_le_bytes());
    let (ph, mac, ip) = decode_primary_account(&prim).expect("prim");
    assert_eq!(ph.id, 9);
    assert_eq!(mac[0], 10);
    assert_eq!(ip, 0x0100_007F);

    let sd = encode_db_send_donate(1, 2, &write_cstr::<ACCOUNTNAME_LENGTH>(b"ALICE"), 500);
    assert_eq!(sd.len(), SZ_DB_SEND_DONATE);
    assert_eq!(encode_db_text_96(opcodes::DB_NOTICE, 0, "hi").len(), SZ_DB_NOTICE);

    let mut imp = vec![0u8; SZ_MESSAGE_DB_IMPLE];
    MsgHeader::new(SZ_MESSAGE_DB_IMPLE, opcodes::MESSAGE_DB_IMPLE, 1).encode(&mut imp);
    imp[12..16].copy_from_slice(&7i32.to_le_bytes());
    imp[16..20].copy_from_slice(b"cmd\0");
    let (_, lvl, txt) = decode_message_db_imple(&imp).expect("imple");
    assert_eq!(lvl, 7);
    assert_eq!(read_cstr(&txt), "cmd");

    let mut rec = vec![0u8; SZ_MESSAGE_DB_RECORD];
    MsgHeader::new(SZ_MESSAGE_DB_RECORD, opcodes::MESSAGE_DB_RECORD, 1).encode(&mut rec);
    rec[12..19].copy_from_slice(b"record\0");
    let (_, rtxt) = decode_message_db_record(&rec).expect("rec");
    assert_eq!(read_cstr(&rtxt), "record");

    let mut cap_out = vec![0u8; SZ_CNF_CAPSULE_INFO];
    let cap = MsgCnfCapsuleInfo {
        header: MsgHeader::new(SZ_CNF_CAPSULE_INFO, opcodes::CNF_CAPSULE_INFO, 2),
        c_index: 3,
        class: 2,
        level: 400,
        s_str: 100,
        s_int: 200,
        s_dex: 300,
        s_con: 400,
        mastery: [1, 2, 3, 4],
        skill: [5; 9],
        quest: 1,
    };
    cap.encode(&mut cap_out).expect("enc cap");
    assert_eq!(cap_out.len(), SZ_CNF_CAPSULE_INFO);

    let mut docap = vec![0u8; SZ_DB_OUT_CAPSULE];
    MsgHeader::new(SZ_DB_OUT_CAPSULE, opcodes::DB_OUT_CAPSULE, 2).encode(&mut docap);
    docap[12..16].copy_from_slice(&1i32.to_le_bytes());
    docap[38..43].copy_from_slice(b"Hero\0");
    assert_eq!(read_cstr(&decode_db_out_capsule(&docap).expect("out cap").4), "Hero");

    assert!(validate_activate_pin_size(&[0u8; SZ_DB_ACTIVATE_PIN_CODE]).is_ok());

    let mut rt = vec![0u8; SZ_REQ_TRANSPER];
    MsgHeader::new(SZ_REQ_TRANSPER, opcodes::REQ_TRANSPER, 5).encode(&mut rt);
    rt[20..24].copy_from_slice(b"Old\0");
    rt[36..40].copy_from_slice(b"New\0");
    let (_, _, _, old_n, new_n) = decode_req_transper(&rt).expect("transper");
    assert_eq!(read_cstr(&old_n), "Old");
    assert_eq!(read_cstr(&new_n), "New");

    // world_packets & admin_packets remaining helpers
    let mut charged = [[0i32; MAX_GUILDZONE]; dbsrv_core::protocol::MAX_SERVER];
    charged[0][0] = 77;
    let gr = encode_guild_report(0, &charged);
    assert_eq!(gr.len(), SZ_GUILD_REPORT);

    let mut gz = vec![0u8; SZ_GUILD_ZONE_REPORT];
    MsgHeader::new(SZ_GUILD_ZONE_REPORT, opcodes::GUILD_ZONE_REPORT, 0).encode(&mut gz);
    gz[12..16].copy_from_slice(&9i32.to_le_bytes());
    assert_eq!(decode_guild_zone_report(&gz).expect("gz").1[0], 9);

    let mut ga = vec![0u8; SZ_GUILD_ALLY];
    MsgHeader::new(SZ_GUILD_ALLY, opcodes::GUILD_ALLY, 0).encode(&mut ga);
    ga[12..16].copy_from_slice(&10i32.to_le_bytes());
    ga[16..20].copy_from_slice(&20i32.to_le_bytes());
    let (_, g1, g2) = decode_guild_ally(&ga).expect("ga");
    assert_eq!((g1, g2), (10, 20));

    let sc = encode_cnf_server_change(1, &write_cstr::<ACCOUNTNAME_LENGTH>(b"ALICE"), &[b'X'; 52]);
    assert_eq!(sc.len(), SZ_DB_CNF_SERVER_CHANGE);
    let si = encode_db_set_index(1, 0, 8, 1);
    assert_eq!(si.len(), 24);
    let rep = encode_np_create_character_reply(1, 0, &write_cstr::<ACCOUNTNAME_LENGTH>(b"ALICE"), 1, &[0; 16]);
    assert_eq!(rep.len(), SZ_NP_CREATE_CHARACTER_REPLY);
}
