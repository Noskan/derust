//! Integration & real game-tree compatibility tests for TMSrv Slice 3 (`loaders`, `world::attribute_io`, CLI).

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use tmsrv_core::loaders::binary::{
    apply_extra_item_bin, decode_item_list_bin, decode_skill_bin, encode_item_list_bin, encode_skill_bin,
};
use tmsrv_core::loaders::config::GameConfig;
use tmsrv_core::loaders::guild_names::{GuildNameTable, get_first_key, get_kor_first};
use tmsrv_core::loaders::language::{LangArg, LanguageTable, load_mobname_bytes};
use tmsrv_core::loaders::level_item::LevelItemTable;
use tmsrv_core::loaders::npc_gen::{NpcGenEntry, parse_npc_gener_bytes, parse_npc_line_scalar, set_act};
use tmsrv_core::loaders::runtime_files::{
    GuildZoneState, format_challenger_bytes, parse_admin_bytes, parse_challenger_bytes, parse_mac_block_bytes,
    parse_mob_merc_bytes,
};
use tmsrv_core::loaders::settings::{CompRateConfig, QuestsRateConfig, SancRateConfig};
use tmsrv_core::loaders::world_tables::{
    ServerListTable, SummonTable, decode_init_item_bin, encode_init_item_bin, parse_init_item_csv, parse_regions_bytes,
};
use tmsrv_core::loaders::{
    _checksum_parity_check, ascii_upper_in_place, eq_ascii_upper, get_sum_simd, get_sum2_simd, get_week_number,
    is_clear_string3, parse_c_int_bytes, read_mob_bytes, read_mob_file, xor_bytes_scalar, xor_bytes_simd,
};
use tmsrv_core::strings::{EnglishTable, get_sum, get_sum2};
use tmsrv_core::tables::effects::EffectTable;
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::spell::load_skill_data_file;
use tmsrv_core::world::attribute_io::{
    apply_attribute_scalar, apply_attribute_soa, attribute_map_from_bytes, load_attribute_map_file,
};
use tmsrv_core::world::terrain::HeightMap;

fn game_tree_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("build")
        .join("linux")
        .join("game-tree")
}

#[test]
fn binary_xor_checksums_and_item_skill_codecs_roundtrip() {
    let mut a = vec![0x12u8; 197];
    for (i, b) in a.iter_mut().enumerate() {
        *b = (i.wrapping_mul(37)) as u8;
    }
    let mut b = a.clone();
    xor_bytes_scalar(&mut a, 0x5A);
    xor_bytes_simd(&mut b, 0x5A);
    assert_eq!(a, b);
    assert_eq!(get_sum_simd(&a), get_sum(&a));
    assert_eq!(get_sum2_simd(&a), get_sum2(&a));
    assert_eq!(_checksum_parity_check(&a), (get_sum(&a), get_sum2(&a)));
    assert!(is_clear_string3(b"abc", 2));
    assert!(!is_clear_string3(b"ab\0", 2));
    assert_eq!(get_week_number(86_400 * 10), 7);
    assert_eq!(get_week_number(-86_400), -4);
    assert_eq!(parse_c_int_bytes(b"  -42abc"), -42);
    assert_eq!(parse_c_int_bytes(b"+17"), 17);
    let mut upper = *b"Ehre_Test";
    ascii_upper_in_place(&mut upper);
    assert!(eq_ascii_upper(&upper, b"EHRE_TEST"));

    assert!(decode_item_list_bin(&[0u8; 100], false).is_err());
    assert!(decode_skill_bin(&[0u8; 100]).is_err());

    let tree = game_tree_dir();
    if !tree.join("Common").join("itemlist.csv").is_file() {
        return;
    }
    let eff_hdr = fs::read_to_string(tree.join("Common").join("ItemEffect.h")).expect("ItemEffect.h");
    let effects = EffectTable::parse_header(&eff_hdr);
    let list = ItemList::load_common_dir(&tree.join("Common"), &effects).expect("ItemList");

    let (enc_scalar, sum_s) = encode_item_list_bin(&list, 77, false);
    let (enc_soa, sum_v) = encode_item_list_bin(&list, 77, true);
    assert_eq!(enc_scalar, enc_soa);
    assert_eq!(sum_s, sum_v);
    let (dec_s, ds) = decode_item_list_bin(&enc_scalar, false).expect("decode scalar");
    let (dec_v, dv) = decode_item_list_bin(&enc_soa, true).expect("decode simd");
    assert_eq!((ds, dv), (sum_s, sum_v));
    assert_eq!(dec_s.populated_indices(), list.populated_indices());
    assert_eq!(dec_v.populated_indices(), list.populated_indices());

    let mut extra_buf = vec![0u8; 142];
    extra_buf[..2].copy_from_slice(&50i16.to_le_bytes());
    extra_buf[2..9].copy_from_slice(b"CustomX");
    let mut list_mod = dec_v;
    assert_eq!(apply_extra_item_bin(&extra_buf, &mut list_mod), 1);
    assert_eq!(list_mod.get(50).expect("item 50").name_bytes(), b"CustomX");

    let spells = load_skill_data_file(&tree.join("Common").join("SkillData.csv")).expect("SkillData.csv");
    let (s_bin, s_sum) = encode_skill_bin(&spells, 123);
    let (s_dec, d_sum) = decode_skill_bin(&s_bin).expect("decode SkillData");
    assert_eq!(s_sum, d_sum);
    assert_eq!(s_dec.as_slice(), spells.as_slice());
}

#[test]
fn language_guilds_world_tables_and_mobs_cover_real_and_edge_cases() {
    let raw_lang = b"1 _NN_Test\tLevel %d -> %s (100%%)\n2 _NN_Fmt\tHello %n %s\n3000 _NN_OOB\tIgnore\n";
    let lang = LanguageTable::from_txt_bytes(raw_lang);
    assert_eq!(
        lang.format(1, &[LangArg::Int(355), LangArg::Str(b"Arch")]),
        b"Level 355 -> Arch (100%)"
    );
    assert_eq!(lang.format(2, &[LangArg::Str(b"Safe")]), b"Hello %n Safe");
    assert_eq!(lang.format(-1, &[]), b"[UNHANDLED]");
    assert!(LanguageTable::decode_strdef_bin(&[0u8; 16]).is_err());

    let (str_bin, s_sum) = lang.encode_strdef_bin();
    let (str_dec, d_sum) = LanguageTable::decode_strdef_bin(&str_bin).expect("decode strdef");
    assert_eq!(s_sum, d_sum);
    assert_eq!(str_dec.get_raw(1), lang.get_raw(1));

    let mut eng = EnglishTable::new();
    load_mobname_bytes(&mut eng, b"Porco_K\tPorcoKR\nJavali_K\tJavaliKR\n", 0);
    load_mobname_bytes(&mut eng, b"PorcoKR\tBoar\nMissing\tSkip\n", 1);
    let mut name_buf = *b"Porco_K\0\0\0\0\0\0\0\0\0";
    assert!(eng.translate_in_place_soa(&mut name_buf));
    assert!(name_buf.starts_with(b"Boar\0"));

    assert_eq!(get_kor_first(0x400), 0);
    assert_eq!(&get_first_key(b""), b"etc\0");
    assert_eq!(&get_first_key(b"99"), b"etc\0");
    assert_eq!(&get_first_key(b"Zeta"), b"Z\0\0\0");
    assert_ne!(&get_first_key(b"\xB0\xA1"), b"etc\0");
    assert_eq!(&get_first_key(b"\x80\xA1"), b"etc\0");

    let mut g_tbl = GuildNameTable::new();
    g_tbl.load_server_guilds_bytes(b"0 0 12 Alpha_Guild\n");
    g_tbl.load_client_guilds_bytes(0, b"0 0 12 Main Sub1 Sub2 Sub3\n9 0 1 Skip\n");
    let mut gname = [0u8; 32];
    g_tbl.get_guild_name_into(0, 12, &mut gname);
    assert!(gname.starts_with(b"Alpha Guild\0"));
    g_tbl.get_guild_name_into(0, 123, &mut gname);
    assert_eq!(gname[2], b'-');
    g_tbl.get_guild_name_into(-1, 12, &mut gname);
    assert_eq!(gname[0], 0);
    assert!(g_tbl.get_client_guild_name(0, 12, 2).starts_with(b"Alpha Guild-Sub2"));
    let fb = g_tbl.get_client_guild_name(0, 777, 1);
    assert_eq!(fb[2], b'-');

    let srv = ServerListTable::from_txt_bytes(b"0 0 127.0.0.1\n0 1 10.0.0.2\n");
    assert_eq!(srv.get(0, 0), Some(b"127.0.0.1".as_slice()));
    let srv_bin = srv.encode_bin();
    let srv_dec = ServerListTable::decode_bin(&srv_bin);
    assert_eq!(srv_dec.get(0, 1), Some(b"10.0.0.2".as_slice()));

    let tree = game_tree_dir();
    if !tree.join("TMSRV").join("Run").join("Language.txt").is_file() {
        return;
    }
    let real_lang_raw = fs::read(tree.join("TMSRV").join("Run").join("Language.txt")).expect("Language.txt");
    let real_lang = LanguageTable::from_txt_bytes(&real_lang_raw);
    assert!(real_lang.populated_indices().len() > 100);

    let init_raw = fs::read(tree.join("Common").join("InitItem.csv")).expect("InitItem.csv");
    let init_entries = parse_init_item_csv(&init_raw);
    assert!(!init_entries.is_empty());
    let init_bin = encode_init_item_bin(&init_entries);
    assert_eq!(decode_init_item_bin(&init_bin), init_entries);

    let (summons, loaded) = SummonTable::load_from_dir(&tree.join("TMSRV").join("Run").join("BaseSummon"), Some(&eng));
    assert_eq!(loaded, 40);
    assert!(summons.get(0).is_some());
    assert!(read_mob_bytes(&[], b"Empty", None).is_none());
    assert!(read_mob_file(&tree.join("TMSRV").join("Run").join("npc"), "Missing_File", None).is_none());
}

#[test]
fn config_settings_npcgener_and_attribute_map_match_real_game_tree() {
    let def_cfg = GameConfig::default_legacy();
    let reparsed = GameConfig::from_bytes(&def_cfg.to_bytes()).expect("roundtrip default config");
    assert_eq!(reparsed, def_cfg);
    assert!(GameConfig::from_bytes(b"BadHeader").is_err());

    let reg = parse_regions_bytes(b"2052, 2052, 2171, 2163 = Armia\nBadLine\n");
    assert_eq!(reg.len(), 1);
    assert_eq!((reg[0].min_x, reg[0].max_x), (2052, 2171));

    let admins = parse_admin_bytes(b"0 127.0.0.1\n99 1.2.3.4\n");
    assert_eq!(admins[0], u32::from_le_bytes([127, 0, 0, 1]));
    let macs = parse_mac_block_bytes(b"1 11.22.33.44\n");
    assert_eq!(macs[1], [11, 22, 33, 44]);
    let ch = parse_challenger_bytes(b"100 200 300\n", 4);
    assert_eq!(ch, vec![100, 200, 300, 0]);
    assert_eq!(parse_challenger_bytes(&format_challenger_bytes(&ch), 4), ch);

    let gst = GuildZoneState::from_bytes(b"5 1 2 3 4 5 0 0 0 0 0 99 10 10 10 10 1 1 1 1 1 2 2 2 2 2");
    assert_eq!(gst.tax[0], 10);
    assert_eq!(GuildZoneState::from_bytes(&gst.to_bytes()), gst);
    let champ = gst.format_champion_city_bytes(0, &GuildNameTable::new());
    assert!(champ.windows(5).any(|w| w == b"Armia"));

    let mut act_buf = [0u8; 80];
    assert!(set_act(&mut act_buf, b"Attack_Msg"));
    assert!(!set_act(&mut act_buf, &[b'x'; 80]));
    let mut e_tmp = NpcGenEntry::default();
    assert!(!parse_npc_line_scalar(&mut e_tmp, b"// comment"));
    assert!(!parse_npc_line_scalar(&mut e_tmp, b"Leader:\t0"));
    assert!(parse_npc_line_scalar(&mut e_tmp, b"StartAction:\tHello"));

    let tree = game_tree_dir();
    if !tree.join("TMSRV").join("Run").join("NPCGener.txt").is_file() {
        return;
    }
    let gc_raw = fs::read(tree.join("TMSRV").join("Run").join("gameconfig.txt")).expect("gameconfig.txt");
    let gc = GameConfig::from_bytes(&gc_raw).expect("parse gameconfig.txt");
    assert_eq!(
        GameConfig::from_bytes(&gc.to_bytes()).expect("roundtrip gameconfig"),
        gc
    );

    let li_raw = fs::read(tree.join("TMSRV").join("Run").join("LevelItem.txt")).expect("LevelItem.txt");
    let li = LevelItemTable::from_bytes(&li_raw);
    assert!(li.loaded_rules > 10);
    assert!(li.get_rewards(2, 1, 29).is_some());

    let sanc_raw = fs::read(tree.join("Common").join("Settings").join("SancRate.txt")).expect("SancRate.txt");
    let sanc = SancRateConfig::from_bytes(&sanc_raw);
    assert_eq!(sanc.sanc_rate[2][1], 80);
    let q_raw = fs::read(tree.join("Common").join("Settings").join("QuestsRate.txt")).expect("QuestsRate.txt");
    let q = QuestsRateConfig::from_bytes(&q_raw);
    assert_eq!(q.quest_coin[0], 4000);
    let c_raw = fs::read(tree.join("Common").join("Settings").join("CompRate.txt")).expect("CompRate.txt");
    let c = CompRateConfig::from_bytes(&c_raw);
    // Legacy C++ calls W2StrUpper(str1) but leaves str2 case-sensitive, so mixed-case keys stay 0.
    assert_eq!(c.tiny_base, 0);
    assert_eq!(c.odin_rate[1], 0);
    let c_upper = CompRateConfig::from_bytes(
        b"Tiny CHANCEBASE 15\nShany CHANCEBASE 20\nAilyn CHANCEBASE 10\nAgatha CHANCEBASE 15\n\
          Ehre PACOTE_ORI 100\nEhre MISTERIOSA 90\nEhre ESPIRITUAL 40\nEhre AMUNRA 10\n\
          Ehre TRAJE_MONTARIA 100\nEhre RETIRAR_TRAJE_MONTARIA 100\nEhre SOUL 80\n\
          Compositor ITEM_+7 2\nCompositor ITEM_+8 4\nCompositor ITEM_+9 10\n\
          Odin ITEM_CELESTIAL 5\nOdin PISTA 100\n",
    );
    assert_eq!(c_upper.tiny_base, 15);
    assert_eq!(c_upper.odin_rate[1], 5);
    assert_eq!(c_upper.ehre_rate[8], 80);

    let merc_raw = fs::read(tree.join("Common").join("Settings").join("MobMerc.txt")).expect("MobMerc.txt");
    let mercs = parse_mob_merc_bytes(&merc_raw);
    assert!(!mercs.is_empty());
    assert_eq!(mercs[0].carry[0].index, 5338);
    assert_eq!(mercs[0].max_stock[0], 5);

    let npc_raw = fs::read(tree.join("TMSRV").join("Run").join("NPCGener.txt")).expect("NPCGener.txt");
    let npc_scalar = parse_npc_gener_bytes(&npc_raw, false);
    let npc_soa = parse_npc_gener_bytes(&npc_raw, true);
    assert_eq!(npc_scalar.len(), npc_soa.len());
    assert!(npc_scalar.len() > 100);
    assert_eq!(npc_scalar[0], npc_soa[0]);
    assert_eq!(npc_scalar, npc_soa);

    let attr = load_attribute_map_file(&tree.join("TMSRV").join("Run").join("AttributeMap.dat")).expect("attr");
    let attr_b = attribute_map_from_bytes(attr.as_slice());
    assert_eq!(attr.as_slice(), attr_b.as_slice());
    for (px, py) in [(2051, 2051), (2433, 1673), (1001, 1002)] {
        let mut h1 = HeightMap::new(px, py, 64, 64);
        let mut h2 = HeightMap::new(px, py, 64, 64);
        apply_attribute_scalar(&attr, &mut h1, 64);
        apply_attribute_soa(&attr, &mut h2, 64);
        assert_eq!(h1.cells(), h2.cells());
    }
    let mut small = HeightMap::new(0, 0, 16, 16);
    apply_attribute_soa(&attr, &mut small, 32);
    apply_attribute_scalar(&attr, &mut small, 0);

    let bin = env!("CARGO_BIN_EXE_tmsrv-core-cli");
    let tree_str = tree.to_str().expect("utf8 path");
    for extra_args in [
        &["--slice3", tree_str, "2", "1"][..],
        &["--slice3", "--soa", tree_str, "2", "1"][..],
        &["--slice3", "--parity", tree_str, "2", "1"][..],
        &["--slice3", "--soa", "--parity", tree_str, "2", "1"][..],
    ] {
        let out = Command::new(bin).args(extra_args).output().expect("run cli");
        assert!(out.status.success(), "{extra_args:?} failed");
        assert!(String::from_utf8_lossy(&out.stdout).contains("COMBINED "));
    }
}
