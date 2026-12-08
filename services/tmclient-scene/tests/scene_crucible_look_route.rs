//! Verification Crucible unit tests for `tmclient-scene` visual equipment, mounts, affects,
//! waypoint routes, and movement state machines (verifying latent C++17 bug fixes #2-#8).

#![forbid(unsafe_code)]

use tmclient_combat::packets::MoveStopState;
use tmclient_common::effects::{EF_CLASS, EF_MOUNTHP, EF_MOUNTSANC, EF_WTYPE};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{BonusEffect, HeightGridInfo, Item, ItemListEntry, MAX_ITEMLIST, StaticEffect};
use tmclient_inventory::cp1252_fmt::MessageTableView;
use tmclient_scene::human_affects::{
    AffectEntry, HumanAffectFlags, apply_packet_update_affect, build_active_buff_skill_mask, evaluate_check_affect,
    format_affect_time_string, step_affect_icon_blink,
};
use tmclient_scene::human_get_route::{GetRouteState, OccupiedTile, plan_get_route};
use tmclient_scene::human_look::{
    HumanSancInfo, mirror_dual_wield_if_wtype_41, resolve_damage_rate, resolve_packet_mob_item,
};
use tmclient_scene::human_look_wire::{apply_color_item, resolve_packet_equip_item};
use tmclient_scene::human_mount::{
    MountLook, MountSanc, apply_mount_costume, compute_char_height_and_race, mantua_faction_from_texture,
    resolve_gameauto_mount_max_hp, resolve_mount_base_item_index,
};
use tmclient_scene::human_move::{ActionMovePacket, HumanMoveState, apply_packet_move, change_route_buffer};
use tmclient_scene::human_route::{IVec2, Vec2f, generate_route_table, straight_route_table};
use tmclient_scene::item_look_soa::{LookTableView, SceneItemLookSoA, affect_skill_type_at, mount_max_hp_at};

fn sample_item_tables() -> (Vec<ItemListEntry>, SceneItemLookSoA, ItemTableSoA) {
    let mut items = vec![ItemListEntry::default(); MAX_ITEMLIST];
    items[1].index_mesh = 1;
    items[1].index_texture = 2;
    items[1].grade = 2;
    items[1].effects[0] = StaticEffect {
        effect: i16::from(EF_CLASS),
        value: 0,
    };
    items[110].index_mesh = 14;
    items[110].index_texture = 3;
    items[110].grade = 4;
    items[800].index_mesh = 55;
    items[800].index_texture = 7;
    items[800].grade = 3;
    items[800].effects[0] = StaticEffect {
        effect: i16::from(EF_WTYPE),
        value: 41,
    };
    items[3197].index_mesh = 90;
    items[3197].index_texture = 12;
    items[3197].grade = 4;
    items[2365].effects[0] = StaticEffect {
        effect: i16::from(EF_MOUNTHP),
        value: 5000,
    };
    items[2387].effects[0] = StaticEffect {
        effect: i16::from(EF_MOUNTHP),
        value: 15000,
    };
    for (m, entry) in items.iter_mut().enumerate().take(347).skip(315) {
        entry.index_mesh = (m - 310) as i16;
        entry.index_texture = 2;
        entry.effects[0] = StaticEffect {
            effect: i16::from(EF_CLASS),
            value: 31,
        };
    }
    let look_soa = SceneItemLookSoA::from_aos(&items);
    let item_soa = ItemTableSoA::from_aos(&items);
    (items, look_soa, item_soa)
}

#[test]
fn bug2_and_bug3_damage_rate_zero_and_mount_hp_oob_fixed() {
    // Bug #2: +0 item 786 gave rate=0 in legacy C++ (causing SIGFPE); production returns 2.
    assert_eq!(resolve_damage_rate(786, 0, 0, 0, true), 0);
    assert_eq!(resolve_damage_rate(786, 0, 0, 0, false), 2);
    assert_eq!(resolve_damage_rate(786, 1, 0, 0, false), 2);
    assert_eq!(resolve_damage_rate(786, 3, 786, 2, false), 35);

    // Bug #3: Newer mounts (2960..2999, 3989..3998) read past g_nMountHPTable[28].
    assert_eq!(mount_max_hp_at(-3, false), 0);
    assert_eq!(mount_max_hp_at(0, false), 7_000);
    assert_eq!(mount_max_hp_at(21, false), 25_000);
    assert_eq!(mount_max_hp_at(28, false), 0);
    assert_eq!(resolve_gameauto_mount_max_hp(2380, false), 25_000);
    assert_eq!(resolve_gameauto_mount_max_hp(2985, false), 0);
    assert_eq!(resolve_gameauto_mount_max_hp(3994, false), 0);
    assert_eq!(affect_skill_type_at(16), 71);
    assert_eq!(affect_skill_type_at(255), 0);
}

#[test]
fn mob_and_wire_equip_match_between_aos_and_soa_plus_mounts_and_costumes() {
    let (items, look_soa, item_soa) = sample_item_tables();
    let aos = LookTableView::Aos(&items);
    let soa = LookTableView::Soa(&look_soa, &item_soa);

    let mut equip = [Item::empty(); 16];
    equip[0].index = 1;
    equip[0].effects[2].value = 2;
    equip[1].index = 3501; // special hidden helm
    equip[2].index = 110;
    equip[2].effects[0] = BonusEffect { effect: 43, value: 234 }; // > +9 celestial
    equip[6].index = 800; // EF_WTYPE == 41 dual-wield
    equip[13].index = 786; // +0 familiar 786
    equip[14].index = 2387; // Svadilfari
    equip[14].effects[0] = BonusEffect::from_svalue(12_000);
    equip[14].effects[1] = BonusEffect {
        effect: EF_MOUNTSANC as u8,
        value: 90,
    };
    equip[14].effects[2].value = 18; // costume 18
    equip[15].index = 3197;

    let r_aos = resolve_packet_mob_item(aos, &equip, 7500, 0, 0, 0, 0, 0, true, false);
    let mut r_soa = resolve_packet_mob_item(soa, &equip, 7500, 0, 0, 0, 0, 0, true, false);
    assert_eq!(r_aos, r_soa);
    assert_eq!(r_soa.look.helm_mesh, 0);
    assert_eq!(r_soa.damage_rate, 2);
    assert_eq!(r_soa.mantua, 2);
    assert_eq!(r_soa.mantua_sanc, 7);
    assert_eq!(r_soa.mount.mounted, 1);
    assert_eq!(r_soa.mount.look.mesh0, 14); // costume 18 applied!
    assert_eq!(r_soa.mount.sanc.sanc0, 13);

    mirror_dual_wield_if_wtype_41(soa, 800, &mut r_soa.look, &mut r_soa.sanc_info);
    assert_eq!(r_soa.look.right_mesh, r_soa.look.left_mesh);

    let mut s_equip = [0u16; 16];
    s_equip[0] = 1;
    s_equip[1] = 110;
    s_equip[12] = 4160;
    s_equip[13] = (3u16 << 12) | 769;
    s_equip[14] = (5u16 << 12) | 3994;
    s_equip[15] = 3197;
    let wire_eq = resolve_packet_equip_item(soa, &s_equip, 15_000, &r_soa, false);
    assert_eq!(wire_eq.costume, 4160);
    assert_eq!(wire_eq.fam_count, 4);
    assert_eq!(wire_eq.mantua_sanc, 12);
    assert_eq!(wire_eq.mount.look.skin0, 8);

    for code in [2378, 2388, 2389, 2960, 3981, 3984, 3987, 3989, 3990, 3991, 3992, 3993] {
        assert!(resolve_mount_base_item_index(code) >= 200);
    }
    for c in 10..=22 {
        let (mut l, mut s, mut os, mut st, mut sc) =
            (MountLook::default(), MountSanc::default(), MountSanc::default(), 0, 1.0);
        apply_mount_costume(c, &mut l, &mut s, &mut os, &mut st, &mut sc);
    }
    assert_eq!(mantua_faction_from_texture(0), 1);
    assert_eq!(mantua_faction_from_texture(19), 3);
    assert_eq!(mantua_faction_from_texture(99), 4);
    let (h_scale, _, _) = compute_char_height_and_race(soa, 50, false, 100, 900, 25, 10, true);
    assert!(h_scale > 0.8);
}

#[test]
fn bug8_set_color_item_fixes_legend6_accumulation_and_signed_shift() {
    let mut sanc_leg = HumanSancInfo::default();
    sanc_leg.sanc[6] = 11;
    sanc_leg.legend[6] = 4;
    let mut sanc_prod = sanc_leg;
    let mut col_leg = HumanSancInfo::default();
    let mut col_prod = HumanSancInfo::default();
    let mut eq2 = [0u8; 16];
    eq2[7] = 0x93; // high nibble 9 (>= 0x80 triggers negative arithmetic right shift in C++!)

    apply_color_item(&mut sanc_leg, &mut col_leg, &eq2, true);
    apply_color_item(&mut sanc_prod, &mut col_prod, &eq2, false);

    assert_eq!(col_prod.sanc[6], 3 + 115);
    assert_eq!(sanc_prod.legend[6], 9 + 4); // clean unsigned 9 + 4 = 13!
    assert_ne!(sanc_leg.legend[6], sanc_prod.legend[6]);
}

#[test]
fn bug7_affects_clear_sticky_dilpunch_and_format_timers_and_blink() {
    let mut us = [0u16; 32];
    let mut st = [AffectEntry::default(); 32];
    for code in 1..=31u16 {
        us[(code - 1) as usize] = code << 8;
    }
    st[1] = AffectEntry {
        affect_type: 16,
        value: 1,
        level: 1,
        time: 10,
    };
    st[7] = AffectEntry {
        affect_type: 8,
        value: 0x1F,
        level: 1,
        time: 10,
    };
    let mut flags = HumanAffectFlags {
        speed_up: 1,
        ..HumanAffectFlags::default()
    };
    evaluate_check_affect(&us, &st, 34, 1, 800, 801, 0, &mut flags, false);
    assert_eq!(flags.dilpunch_jewel, 1);
    assert_eq!(flags.dodge, 1);
    assert_eq!(flags.swing_magic_right, 1);
    assert_eq!(flags.swing_magic_left, 1);

    // Expire all affects (and test 32, 37, 39, 40, 44, 45 first, then empty):
    us.fill(0);
    for (idx, code) in [32u16, 37, 39, 40, 44, 45].into_iter().enumerate() {
        us[idx] = code << 8;
    }
    evaluate_check_affect(&us, &st, 34, 1, 0, 0, 1, &mut flags, false);
    assert_eq!(flags.dilpunch_jewel, 0); // sticky dilpunch cleared!
    assert_eq!(flags.dodge, 1); // class 34 retains innate dodge!
    assert_eq!(flags.cant_move, 1);
    assert_eq!(flags.cant_attk, 1);

    let mut cur = [AffectEntry::default(); 32];
    let mut starts = [0u32; 32];
    let mut ev_time = 0u32;
    let send_day = apply_packet_update_affect(&st, &mut cur, &mut starts, &mut flags, 5000, 0, 0, &mut ev_time);
    assert!(send_day);
    assert_eq!(flags.jewel_glasses, 1);
    assert_ne!(build_active_buff_skill_mask(&cur), 0);

    let mut raw_msgs = vec![0u8; 300 * 128];
    raw_msgs[291 * 128..291 * 128 + 3].copy_from_slice(b"%dd");
    raw_msgs[292 * 128..292 * 128 + 3].copy_from_slice(b"%dh");
    raw_msgs[293 * 128..293 * 128 + 3].copy_from_slice(b"%dm");
    let mview = MessageTableView::new(&raw_msgs);
    assert_eq!(
        format_affect_time_string(120, 15, 0, 26, 100, &mview).as_bytes(),
        b"  120"
    );
    assert_eq!(
        format_affect_time_string(900, 120, 0, 26, 100, &mview).as_bytes(),
        b"15m"
    );
    assert_eq!(
        format_affect_time_string(7200, 900, 0, 26, 100, &mview).as_bytes(),
        b"2h"
    );
    assert_eq!(
        format_affect_time_string(172_800, 25_000, 0, 26, 100, &mview).as_bytes(),
        b"2d"
    );
    assert_eq!(
        format_affect_time_string(0, 6_260_100, 6_260_100, 26, 110, &mview).as_bytes(),
        b"20d"
    );

    let (mut blink, mut vis) = (0u32, true);
    step_affect_icon_blink(5, 1, 1000, &mut blink, &mut vis);
    assert_eq!(blink, 1000);
    step_affect_icon_blink(5, 1, 1300, &mut blink, &mut vis);
    assert!(!vis);
    step_affect_icon_blink(90, 12, 1500, &mut blink, &mut vis);
    assert!(vis && blink == 0);
}

#[test]
fn bugs_4_5_6_route_bounds_axis_typo_shadowed_splice_and_get_route() {
    // Bug #4: 24-byte MSG_Action::Route buffer stops at NUL without reading garbage past byte 23.
    let mut r24 = [b'6'; 24];
    r24[3] = 0; // NUL at index 3, trailing '6's must NOT move the entity in production!
    let mut table = [Vec2f::default(); 48];
    let max_idx = generate_route_table(2100, 2100, &r24, &mut table, false);
    assert_eq!(max_idx, 5);
    assert_eq!(table[47], Vec2f { x: 2103.5, y: 2100.5 });

    // Bug #6: StraightRouteTable axis typo `(int)pos.y == target_x` vs `(int)pos.x == target_x` + OOB safety.
    let grid = HeightGridInfo {
        pos_x: 2000,
        pos_y: 2000,
        width: 128,
        height: 128,
    };
    let flat = vec![0i8; 128 * 128];
    let pos = Vec2f { x: 2050.5, y: 2060.5 };
    assert!(straight_route_table(pos, 2050, 2060, 2060, 2060, &mut table, grid, &flat, 8, true).is_none());
    assert!(straight_route_table(pos, 2050, 2060, 2060, 2060, &mut table, grid, &flat, 8, false).is_some());
    assert!(straight_route_table(pos, 1900, 1900, 1910, 1910, &mut table, grid, &flat, 8, false).is_none());

    // Bug #5: ChangeRouteBuffer splices real prefix instead of shadowed zeroed szBuffer[48].
    generate_route_table(2050, 2050, b"66666\0", &mut table, false);
    assert!(change_route_buffer(2050, 2052, &mut table, grid, &flat, false));
    assert_eq!(table[0], Vec2f { x: 2050.5, y: 2052.5 });
    assert_ne!(table[1], table[0]);

    // OnPacketMove + GetRoute
    let mut mst = HumanMoveState::default();
    mst.route_table.fill(Vec2f { x: 2050.5, y: 2050.5 });
    let mut route = [0u8; 24];
    route[..4].copy_from_slice(b"6897");
    let pkt = ActionMovePacket {
        pos_x: 2052,
        pos_y: 2051,
        effect: 2,
        speed: 5,
        route,
        target_x: 2056,
        target_y: 2055,
    };
    let mut ms = MoveStopState::default();
    assert!(apply_packet_move(&mut mst, &pkt, grid, &flat, &mut ms, false).is_some());
    assert_eq!(mst.sliding, 1);

    let (mut rbytes, mut rtab) = ([0u8; 48], [Vec2f { x: 2050.5, y: 2050.5 }; 48]);
    let (mut last_send, mut lms, mut old_t, mut my_next, mut stop_op) =
        (IVec2::default(), 0i8, 0u32, IVec2::default(), 0u16);
    let mut gr = GetRouteState {
        entity_id: 100,
        is_my_human: true,
        scene_type: 3,
        pos: Vec2f { x: 2050.5, y: 2050.5 },
        max_speed: 6.0,
        my_human_speed: 6,
        progress_rate: 0.2,
        last_route_index: 0,
        route_bytes: &mut rbytes,
        route_table: &mut rtab,
        cur_target_pos: IVec2::default(),
        last_send_target_pos: &mut last_send,
        last_move_stop: &mut lms,
        old_move_packet_time: &mut old_t,
        vec_my_next: &mut my_next,
        move_stop: &mut ms,
        last_stop_opcode: &mut stop_op,
    };
    let occ = [OccupiedTile {
        x: 2055,
        y: 2050,
        alive: true,
    }];
    let out = plan_get_route(
        &mut gr,
        IVec2 { x: 2055, y: 2050 },
        0,
        5000,
        false,
        grid,
        &flat,
        &occ,
        |_, _| 10,
        false,
    );
    assert!(out.wire_packet.is_some());
    assert_eq!(my_next.x, 2054); // backed off 1 tile from occupied (2055, 2050)!
}
