#![forbid(unsafe_code)]

use std::process::Command;

use proptest::prelude::*;
use tmclient_common::types::{BonusEffect, Item};
use tmclient_gameplay::mission_combine::{
    DEFAULT_COST_TEXT_COLOR, MISSION_NEED_SLOTS, MSG_MISSION_BYTES, MissionCombineError, MissionCombineRequest,
    MissionVolumeSlot, decode_mission_items, init_mission_resource, reset_mission_packet_bytes, validate_ailyn_combine,
    validate_and_encode_mission, validate_tiny_combine4,
};
use tmclient_gameplay::workload_wave11::run_wave11_mission_seed;

fn sample_valid_request() -> MissionCombineRequest {
    let mut items = [Item::empty(); MISSION_NEED_SLOTS];
    items[0] = Item {
        index: 413,
        effects: [
            BonusEffect { effect: 43, value: 9 },
            BonusEffect { effect: 61, value: 12 },
            BonusEffect { effect: 0, value: 0 },
        ],
    };
    items[1].index = 1774;
    let mut carry_pos = [-1_i8; MISSION_NEED_SLOTS];
    carry_pos[0] = 4;
    carry_pos[1] = 19;
    let mut volumes = [MissionVolumeSlot::default(); MISSION_NEED_SLOTS];
    volumes[0] = MissionVolumeSlot {
        have_volume: 5,
        need_volume: [3, 0],
    };
    MissionCombineRequest {
        char_id: 512,
        opcode: 0x03B5,
        mission_no: 7,
        is_2nd_class: true,
        require_2nd_class: true,
        player_level: 255,
        min_level: 200,
        player_coin: 1_000_000,
        required_coin: 250_000,
        items,
        carry_pos,
        volumes,
    }
}

#[test]
fn mission_combine_validates_all_nine_error_guards_and_roundtrips_packet() {
    let init = init_mission_resource(900, 1.5, 2.0);
    assert_eq!((init.panel_pos_x, init.panel_pos_y), (240.0, 70.0));
    assert_eq!(init.cost_text_color, DEFAULT_COST_TEXT_COLOR);
    assert_eq!(init.carry_pos, [-1_i8; 8]);

    let mut empty_pkt = [0_u8; MSG_MISSION_BYTES];
    reset_mission_packet_bytes(900, 0x03B5, &mut empty_pkt);
    assert_eq!(u16::from_le_bytes([empty_pkt[0], empty_pkt[1]]), 88);
    assert_eq!(u16::from_le_bytes([empty_pkt[4], empty_pkt[5]]), 0x03B5);
    assert_eq!(u16::from_le_bytes([empty_pkt[6], empty_pkt[7]]), 900);
    assert_eq!(&empty_pkt[80..88], &[0xFF; 8]);

    // 1. InvalidMissionIndex
    let mut req = sample_valid_request();
    req.mission_no = -1;
    assert_eq!(
        validate_and_encode_mission(&req),
        Err(MissionCombineError::InvalidMissionIndex)
    );
    req.mission_no = 100;
    assert_eq!(
        validate_and_encode_mission(&req),
        Err(MissionCombineError::InvalidMissionIndex)
    );

    // 2. EvolutionClassRequired
    req = sample_valid_request();
    req.is_2nd_class = false;
    assert_eq!(
        validate_and_encode_mission(&req),
        Err(MissionCombineError::EvolutionClassRequired)
    );

    // 3. InsufficientLevel
    req = sample_valid_request();
    req.player_level = 150;
    assert_eq!(
        validate_and_encode_mission(&req),
        Err(MissionCombineError::InsufficientLevel)
    );

    // 4. InsufficientGold
    req = sample_valid_request();
    req.player_coin = 100;
    assert_eq!(
        validate_and_encode_mission(&req),
        Err(MissionCombineError::InsufficientGold)
    );

    // 5. InsufficientVolume
    req = sample_valid_request();
    req.volumes[0].have_volume = 1;
    assert_eq!(
        validate_and_encode_mission(&req),
        Err(MissionCombineError::InsufficientVolume)
    );

    // 6. CarryPosOutOfRange
    req = sample_valid_request();
    req.carry_pos[0] = 60;
    assert_eq!(
        validate_and_encode_mission(&req),
        Err(MissionCombineError::CarryPosOutOfRange)
    );
    req.carry_pos[0] = -5;
    assert_eq!(
        validate_and_encode_mission(&req),
        Err(MissionCombineError::CarryPosOutOfRange)
    );

    // 7. DuplicateCarrySlot
    req = sample_valid_request();
    req.carry_pos[1] = req.carry_pos[0];
    assert_eq!(
        validate_and_encode_mission(&req),
        Err(MissionCombineError::DuplicateCarrySlot)
    );

    // 8. InvalidItemIndex
    req = sample_valid_request();
    req.items[0].index = 0;
    assert_eq!(
        validate_and_encode_mission(&req),
        Err(MissionCombineError::InvalidItemIndex)
    );
    req.items[0].index = 6500;
    assert_eq!(
        validate_and_encode_mission(&req),
        Err(MissionCombineError::InvalidItemIndex)
    );

    // 9. NoIngredientBound
    req = sample_valid_request();
    req.carry_pos = [-1; 8];
    req.volumes = [MissionVolumeSlot::default(); 8];
    assert_eq!(
        validate_and_encode_mission(&req),
        Err(MissionCombineError::NoIngredientBound)
    );

    // Valid roundtrip encode -> decode_mission_items
    let valid = sample_valid_request();
    let pkt = validate_and_encode_mission(&valid).expect("valid mission packet");
    assert_eq!(i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]), 7);
    let mut raw_64 = [0_u8; 64];
    raw_64.copy_from_slice(&pkt[16..80]);
    let decoded = decode_mission_items(&raw_64);
    assert_eq!(decoded[0], valid.items[0]);
    assert_eq!(decoded[1].index, 1774);
    assert_eq!(pkt[80], 4);
    assert_eq!(pkt[81], 19);
    assert_eq!(&pkt[82..88], &[0xFF; 6]);
}

#[test]
fn ailyn_and_tiny_combine_guards_and_wave11_cli() {
    let full_6 = [413_i16, 413, 413, 413, 413, 413, 0, 0];
    let partial = [413_i16, 0, 0, 0, 0, 0, 0, 0];
    let carry_ok = [0_i8, 1, -1, -1, -1, -1, -1, -1];
    let carry_empty = [-1_i8; 8];

    assert_eq!(validate_ailyn_combine(1, &partial, &carry_ok), Err(274));
    assert_eq!(validate_ailyn_combine(1, &full_6, &carry_ok), Ok(true));
    assert_eq!(validate_ailyn_combine(0, &partial, &carry_empty), Ok(false));
    assert_eq!(validate_ailyn_combine(0, &partial, &carry_ok), Ok(true));

    assert_eq!(validate_tiny_combine4(&partial, &carry_ok), Err(274));
    assert_eq!(validate_tiny_combine4(&full_6, &carry_empty), Ok(false));
    assert_eq!(validate_tiny_combine4(&full_6, &carry_ok), Ok(true));

    for seed in 0..8 {
        assert_eq!(
            run_wave11_mission_seed(seed, true),
            run_wave11_mission_seed(seed, false)
        );
    }

    let bin = env!("CARGO_BIN_EXE_tmclient-gameplay-cli");
    let out_p = Command::new(bin)
        .args(["--mode", "soa", "--seeds", "4", "--parity"])
        .output()
        .expect("run gameplay wave11 cli");
    assert!(out_p.status.success());
    assert!(String::from_utf8_lossy(&out_p.stdout).contains("seed=000"));
    let out_b = Command::new(bin)
        .args(["--bench", "--mode", "scalar", "--seeds", "4", "--iters", "2"])
        .output()
        .expect("run gameplay wave11 bench");
    assert!(out_b.status.success());
    assert!(String::from_utf8_lossy(&out_b.stdout).contains("wall_ms="));
}

proptest! {
    #[test]
    fn prop_mission_combine_never_panics_and_preserves_header(
        mission_no in -5..105_i32,
        lvl in 0..450_i32,
        coin in -100..500_000_i32,
        pos0 in -5..65_i8,
        pos1 in -5..65_i8,
        idx0 in -10..6600_i16,
        idx1 in -10..6600_i16,
    ) {
        let mut req = sample_valid_request();
        req.mission_no = mission_no;
        req.player_level = lvl;
        req.player_coin = coin;
        req.carry_pos[0] = pos0;
        req.carry_pos[1] = pos1;
        req.items[0].index = idx0;
        req.items[1].index = idx1;
        if let Ok(pkt) = validate_and_encode_mission(&req) {
            prop_assert_eq!(u16::from_le_bytes([pkt[0], pkt[1]]), 88);
            prop_assert_eq!(i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]), mission_no);
        }
    }
}
