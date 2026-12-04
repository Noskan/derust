//! Integration tests for Safe Rust `loadbot` against the real `build/linux/game-tree`.

use std::path::PathBuf;

use dbsrv_core::protocol::types::{Item, ItemEffect};
use loadbot::bot::{Bot, FinalSnapshot, STEP_TILES};
use loadbot::cli::{parse_args, run_selftest};
use loadbot::net::bot_source_ip;
use loadbot::plan::make_plans;
use loadbot::protocol::{
    ServerPacket, decode_server_packet, encode_account_login, encode_attack_one, encode_move, encode_trade,
};
use loadbot::report::build_report;
use loadbot::world::World;
use tmsrv_core::tables::{MAX_CARRY, MAX_EQUIP};

fn repo_game_tree() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/linux/game-tree")
}

#[test]
fn world_selftest_and_high_level_newbie_zone_route_geometry() {
    let tree = repo_game_tree();
    let world = World::load(&tree).expect("load game-tree");
    run_selftest(&world, &tree, 1).expect("selftest passes");

    // Regression: high-level cross-map route must never emit a Newbie_zone (0x80) waypoint.
    let route = world.route(2110, 2110, 2100, 1700, 216, STEP_TILES);
    assert!(!route.is_empty(), "expected route across Armia");
    for &(x, y) in &route {
        assert!(
            !world.forbidden(x, y, 216),
            "route emitted forbidden Newbie_zone waypoint ({x}, {y})"
        );
    }
}

#[test]
fn wire_codecs_and_bot_source_ips_match_protocol() {
    assert_eq!(bot_source_ip(0).octets(), [127, 10, 0, 2]);
    assert_eq!(bot_source_ip(249).octets(), [127, 10, 0, 251]);
    assert_eq!(bot_source_ip(250).octets(), [127, 10, 1, 2]);

    let login = encode_account_login("LB00001", "carga00001", 1234);
    assert_eq!(login.len(), 120);
    assert_eq!(&login[12..22], b"carga00001");
    assert_eq!(&login[28..35], b"LB00001");

    let mv = encode_move(7, 2100, 2100, 2105, 2100, 3, 555);
    match decode_server_packet(&mv) {
        ServerPacket::Action {
            mob_id,
            pos_x,
            pos_y,
            target_x,
            target_y,
            speed,
            ..
        } => {
            assert_eq!(
                (mob_id, pos_x, pos_y, target_x, target_y, speed),
                (7, 2100, 2100, 2105, 2100, 3)
            );
        }
        other => panic!("unexpected packet: {other:?}"),
    }

    let atk = encode_attack_one(7, 2100, 2100, 2101, 2100, 1500, 777);
    assert_eq!(atk.len(), 72);

    let carry = [Item::empty(); MAX_CARRY];
    let trade = encode_trade(7, 8, &carry, &[], 500, true, 888);
    match decode_server_packet(&trade) {
        ServerPacket::Trade { opponent_id } => assert_eq!(opponent_id, 8),
        other => panic!("unexpected trade decode: {other:?}"),
    }
}

#[test]
fn report_json_schema_matches_load_bots_py_expectations() {
    let world = World::load(&repo_game_tree()).expect("load game-tree");
    let plans = make_plans(&world, 0, 2, 1);
    let mut b0 = Bot::new(0, plans[0].clone(), 1);
    b0.stats.inc("logins");
    b0.stats.inc_race("pickup_race");
    let mut carry = [Item::empty(); MAX_CARRY];
    carry[0] = Item::new(
        world.potion,
        [
            ItemEffect { effect: 61, value: 40 },
            ItemEffect::default(),
            ItemEffect::default(),
        ],
    );
    b0.final_snapshot = Some(FinalSnapshot {
        carry,
        equip: [Item::empty(); MAX_EQUIP],
        coin: 123_456,
    });
    let b1 = Bot::new(1, plans[1].clone(), 1);

    let rep = build_report(&[b0, b1], 12.34, 1);
    let val = serde_json::to_value(&rep).expect("serialize report");
    assert_eq!(val["bots"], 2);
    assert_eq!(val["seed"], 1);
    assert_eq!(val["count"]["logins"], 1);
    assert_eq!(val["races"]["pickup_race"], 1);
    assert_eq!(val["final"].as_array().unwrap().len(), 1);
    assert_eq!(val["final"][0]["account"], "LB00000");
    assert_eq!(val["final"][0]["coin"], 123_456);
    assert_eq!(
        val["final"][0]["carry"][0],
        serde_json::json!([0, world.potion, 61, 40, 0, 0, 0, 0])
    );
}

#[test]
fn cli_parser_supports_all_load_bots_py_flags() {
    let args = parse_args([
        "run".to_owned(),
        "--tree".to_owned(),
        "/tmp/tree".to_owned(),
        "--host".to_owned(),
        "127.0.0.1".to_owned(),
        "--port".to_owned(),
        "8281".to_owned(),
        "--count".to_owned(),
        "30".to_owned(),
        "--seed".to_owned(),
        "7".to_owned(),
        "--duration".to_owned(),
        "600".to_owned(),
        "--login-rate".to_owned(),
        "5".to_owned(),
        "--ramp-step".to_owned(),
        "100".to_owned(),
        "--ramp-interval".to_owned(),
        "300".to_owned(),
        "--no-races".to_owned(),
        "--same-source".to_owned(),
        "--report".to_owned(),
        "/tmp/bots.json".to_owned(),
        "--verbose".to_owned(),
    ])
    .expect("parse args");
    assert_eq!(args.mode, "run");
    assert_eq!(args.count, 30);
    assert_eq!(args.seed, 7);
    assert!(!args.options.races);
    assert!(!args.options.source_net);
    assert!(args.options.verbose);
}
