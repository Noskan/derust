//! End-to-end C ABI FFI integration tests for `tmclient-ffi` Wave 5 (`Frente 1`) scene entrypoints.

use std::ptr;

use tmclient_common::codecs::ITEMLIST_ENTRY_BYTES;
use tmclient_common::types::{Item, MAX_ITEMLIST};
use tmclient_ffi::scene_attack_ffi::{
    TmTargetHpC, tmclient_scene_apply_hp_impact, tmclient_scene_check_offscreen_req_mob,
    tmclient_scene_clamp_post_attack_req, tmclient_scene_compute_punch_delay_ms, tmclient_scene_format_pvp_killer_memo,
};
use tmclient_ffi::scene_autohunt_ffi::{
    TmAutoHuntCtxC, TmAutoHuntStateC, tmclient_scene_gameauto_mount_max_hp, tmclient_scene_gameauto_upkeep,
    tmclient_scene_mauto_attack,
};
use tmclient_ffi::scene_look_ffi::{
    TmResolvedHumanEquipC, tmclient_scene_affect_skill_type, tmclient_scene_apply_color_item,
    tmclient_scene_apply_mount_costume, tmclient_scene_check_affect, tmclient_scene_mirror_dual_wield,
    tmclient_scene_resolve_packet_equip_item, tmclient_scene_resolve_packet_mob_item, tmclient_scene_step_affect_blink,
    tmclient_scene_update_affect,
};
use tmclient_ffi::scene_pkt_ffi::{
    tmclient_scene_apply_trade_mannequin, tmclient_scene_compute_boss_big_hp, tmclient_scene_compute_resale_price,
    tmclient_scene_normalize_shop_5027, tmclient_scene_resolve_create_mob_meta, tmclient_scene_validate_slot_bank,
};
use tmclient_ffi::scene_route_ffi::{
    TmGetRouteIoC, TmHumanMoveStateC, tmclient_scene_apply_packet_move, tmclient_scene_change_route_buffer,
    tmclient_scene_generate_route_table, tmclient_scene_plan_get_route, tmclient_scene_straight_route_table,
};
use tmclient_scene::auto_hunt_soa::VisibleHumanEntity;
use tmclient_scene::human_affects::{AffectEntry, HumanAffectFlags};
use tmclient_scene::human_look::{HumanLookInfo, HumanSancInfo};
use tmclient_scene::human_mount::{MountLook, MountSanc};
use tmclient_scene::human_route::Vec2f;

#[test]
fn ffi_look_affect_and_null_guards_work() {
    let raw_items = vec![0u8; MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES];
    let mut equip16 = [0u8; 16 * 8];
    // Equip[13] = +0 item 786 (must produce damage_rate = 2, never 0!)
    equip16[13 * 8..13 * 8 + 2].copy_from_slice(&786i16.to_le_bytes());

    let mut res = TmResolvedHumanEquipC::default();
    assert_eq!(
        unsafe { tmclient_scene_resolve_packet_mob_item(ptr::null(), equip16.as_ptr(), 0, 0, 0, 0, 0, 0, 1, &mut res) },
        0
    );
    assert_eq!(
        unsafe {
            tmclient_scene_resolve_packet_mob_item(raw_items.as_ptr(), equip16.as_ptr(), 0, 0, 0, 0, 0, 0, 1, &mut res)
        },
        1
    );
    assert_eq!(res.damage_rate, 2);

    let s_equip = [1u16; 16];
    assert_eq!(
        unsafe { tmclient_scene_resolve_packet_equip_item(raw_items.as_ptr(), s_equip.as_ptr(), 3000, &mut res) },
        1
    );

    let (mut look, mut sanc, mut col) = (
        HumanLookInfo::default(),
        HumanSancInfo::default(),
        HumanSancInfo::default(),
    );
    sanc.sanc[6] = 11;
    sanc.legend[6] = 4;
    let mut eq2 = [0u8; 16];
    eq2[7] = 0x24;
    unsafe {
        tmclient_scene_mirror_dual_wield(raw_items.as_ptr(), 0, &mut look, &mut sanc);
        tmclient_scene_apply_color_item(&mut sanc, &mut col, eq2.as_ptr());
    }
    assert_eq!((col.sanc[6], sanc.legend[6]), (4 + 115, 6));

    let (mut ml, mut ms, mut mos, mut st, mut sc) =
        (MountLook::default(), MountSanc::default(), MountSanc::default(), 0, 1.0);
    unsafe { tmclient_scene_apply_mount_costume(18, &mut ml, &mut ms, &mut mos, &mut st, &mut sc) };
    assert_eq!((st, ml.mesh0, ms.sanc0), (31, 14, 13));

    let mut us = [0u16; 32];
    let st_aff = [AffectEntry::default(); 32];
    let mut flags = HumanAffectFlags {
        dilpunch_jewel: 1,
        ..HumanAffectFlags::default()
    };
    unsafe { tmclient_scene_check_affect(us.as_ptr(), st_aff.as_ptr(), 0, 0, 0, 0, 0, &mut flags) };
    assert_eq!(flags.dilpunch_jewel, 0);
    us[0] = 2u16 << 8;
    unsafe { tmclient_scene_check_affect(us.as_ptr(), st_aff.as_ptr(), 0, 0, 0, 0, 0, &mut flags) };
    assert_eq!(flags.haste, 1);

    let mut cur_aff = [AffectEntry::default(); 32];
    let mut starts = [0u32; 32];
    let mut ev = 0u32;
    assert_eq!(
        unsafe {
            tmclient_scene_update_affect(
                st_aff.as_ptr(),
                cur_aff.as_mut_ptr(),
                starts.as_mut_ptr(),
                &mut flags,
                1000,
                0,
                0,
                &mut ev,
            )
        },
        1
    );
    assert_eq!(tmclient_scene_affect_skill_type(16), 71);
    assert_eq!(tmclient_scene_affect_skill_type(-5), 0);

    let (mut bt, mut vis) = (0u32, 1i32);
    unsafe { tmclient_scene_step_affect_blink(5, 1, 1000, &mut bt, &mut vis) };
    assert_eq!(bt, 1000);
}

#[test]
fn ffi_route_pkt_attack_and_autohunt_work() {
    let mut table = [Vec2f::default(); 48];
    let mut route_in = [0u8; 24];
    route_in[..2].copy_from_slice(b"66");
    let max_idx = unsafe { tmclient_scene_generate_route_table(2100, 2100, route_in.as_ptr(), 24, table.as_mut_ptr()) };
    assert_eq!(max_idx, 4);

    let flat = vec![0i8; 64 * 64];
    assert!(
        unsafe {
            tmclient_scene_straight_route_table(
                2010.5,
                2010.5,
                2010,
                2010,
                2015,
                2012,
                table.as_mut_ptr(),
                2000,
                2000,
                64,
                64,
                flat.as_ptr(),
                8,
            )
        } > 0
    );
    assert_eq!(
        unsafe {
            tmclient_scene_change_route_buffer(2010, 2011, table.as_mut_ptr(), 2000, 2000, 64, 64, flat.as_ptr())
        },
        1
    );

    let mut mv = TmHumanMoveStateC {
        is_dead: 0,
        is_my_human: 1,
        is_field_scene: 1,
        only_move: 0,
        same_height: 0,
        pad0: [0; 3],
        sliding: 0,
        max_speed: 5.0,
        last_route_index: 0,
        progress_rate: 0.0,
        target_x: 0,
        target_y: 0,
        max_route_index: 0,
        route_bytes: [0; 48],
        route_table: [Vec2f { x: 2010.5, y: 2010.5 }; 48],
    };
    let mut r24 = [0u8; 24];
    r24[..2].copy_from_slice(b"68");
    let mut ms4 = [0i32; 4];
    assert_eq!(
        unsafe {
            tmclient_scene_apply_packet_move(
                &mut mv,
                2010,
                2010,
                2,
                5,
                r24.as_ptr(),
                2011,
                2011,
                2000,
                2000,
                64,
                64,
                flat.as_ptr(),
                ms4.as_mut_ptr(),
            )
        },
        1
    );

    let mut io: TmGetRouteIoC = unsafe { core::mem::zeroed() };
    io.entity_id = 100;
    io.is_my_human = 1;
    io.scene_type = 3;
    io.pos_x = 2010.5;
    io.pos_y = 2010.5;
    io.max_speed = 6.0;
    io.my_human_speed = 6;
    let mut rb48 = [0u8; 48];
    let mut rt48 = [Vec2f { x: 2010.5, y: 2010.5 }; 48];
    unsafe {
        tmclient_scene_plan_get_route(
            &mut io,
            rb48.as_mut_ptr(),
            rt48.as_mut_ptr(),
            2014,
            2010,
            0,
            5000,
            2000,
            2000,
            64,
            64,
            flat.as_ptr(),
            ptr::null(),
            0,
            ptr::null_mut(),
            None,
        );
    }
    assert_eq!(io.has_wire_pkt, 1);

    let (mut big, mut max_big) = (0u32, 0u32);
    unsafe { tmclient_scene_compute_boss_big_hp((12u16 << 12) | 1937, 20_000, 30_000, &mut big, &mut max_big) };
    assert_eq!(max_big, 360_000_000);

    let (mut eq, mut eq2, mut aff, mut con) = ([1u16; 16], [1u8; 16], [1u16; 32], 100i16);
    let mut desc24 = [0u8; 24];
    desc24[..5].copy_from_slice(b"Trade");
    assert_eq!(
        unsafe {
            tmclient_scene_apply_trade_mannequin(
                eq.as_mut_ptr(),
                eq2.as_mut_ptr(),
                aff.as_mut_ptr(),
                &mut con,
                desc24.as_ptr(),
            )
        },
        1
    );
    let (mut g4, mut ang) = ([0i32; 4], 0.0f32);
    assert_eq!(
        unsafe { tmclient_scene_resolve_create_mob_meta(0x1005, 3, 0x60, g4.as_mut_ptr(), &mut ang) },
        1
    );
    assert_eq!(
        unsafe { tmclient_scene_validate_slot_bank(2, 125, ptr::null_mut(), ptr::null_mut(), ptr::null_mut()) },
        0
    );

    let mut shop27 = [0u8; 27 * 8];
    shop27[26 * 8..26 * 8 + 2].copy_from_slice(&5027i16.to_le_bytes());
    unsafe { tmclient_scene_normalize_shop_5027(shop27.as_mut_ptr()) };
    assert_eq!(
        Item::from_le_bytes(shop27[26 * 8..27 * 8].try_into().unwrap()).index,
        5027
    );
    assert_eq!(tmclient_scene_compute_resale_price(20_000), 5_000);

    let mut dam8 = [0u8; 8];
    dam8[..2].copy_from_slice(&2050u16.to_le_bytes());
    assert_eq!(
        unsafe { tmclient_scene_check_offscreen_req_mob(dam8.as_ptr(), 0x39D, 100, -1) },
        0
    );

    let mut hp_c = TmTargetHpC {
        hp: 2000,
        max_hp: 4000,
        mp: 1000,
        max_mp: 2000,
        big_hp: 0,
        max_big_hp: 0,
        damage_rate: 0,
        pad0: [0; 3],
    };
    let (mut rhp, mut rmp, mut ui_code) = (2000u16, 1000u32, 0u32);
    unsafe { tmclient_scene_apply_hp_impact(0, &mut hp_c, 1, 0, -500, 100, 0, &mut rhp, &mut rmp) };
    assert_eq!((hp_c.hp, rhp), (2500, 2500));
    assert_eq!(
        unsafe {
            tmclient_scene_clamp_post_attack_req(0, 1, 0, 900, 2500, 4000, 900, 2000, &mut rhp, &mut rmp, &mut ui_code)
        },
        1
    );
    assert_eq!(tmclient_scene_compute_punch_delay_ms(0, 1, 11, -1, 5), 700);

    let mut memo = [0u8; 64];
    let mlen = unsafe { tmclient_scene_format_pvp_killer_memo(12, 30, 5, ptr::null(), memo.as_mut_ptr(), 64) } as usize;
    assert_eq!(&memo[..mlen], b"[12:30:05] Killer[] ");

    assert_eq!(tmclient_scene_gameauto_mount_max_hp(2990), 0);
    let raw_items = vec![0u8; MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES];
    let raw_spells = vec![0u8; 248 * 92];
    let raw_mob = [0u8; 1024];
    let mut ast = TmAutoHuntStateC {
        game_auto_mode: 1,
        ..TmAutoHuntStateC::default()
    };
    let mut actx: TmAutoHuntCtxC = unsafe { core::mem::zeroed() };
    actx.my_id = 100;
    actx.my_x = 2010;
    actx.my_y = 2010;
    actx.last_send_target_x = 2010;
    actx.last_send_target_y = 2010;
    actx.server_time = 5000;
    actx.short_skills = [-1; 20];
    let mut slot = 0u8;
    assert_eq!(
        unsafe {
            tmclient_scene_gameauto_upkeep(
                &mut ast,
                &actx,
                raw_mob.as_ptr(),
                raw_items.as_ptr(),
                raw_spells.as_ptr(),
                1,
                &mut slot,
            )
        },
        0
    );

    let tgt = VisibleHumanEntity {
        id: 1500,
        x: 2010,
        y: 2010,
        class_id: 10,
        head_index: 100,
        guild: 0,
        mantua: 0,
        flags: 0,
    };
    let (mut w168, mut wlen, mut l168) = ([0u8; 168], 0i32, [0u8; 168]);
    assert_eq!(
        unsafe {
            tmclient_scene_mauto_attack(
                &mut ast,
                &actx,
                &tgt,
                &tgt,
                1,
                1,
                raw_mob.as_ptr(),
                raw_items.as_ptr(),
                2000,
                2000,
                64,
                64,
                flat.as_ptr(),
                w168.as_mut_ptr(),
                &mut wlen,
                l168.as_mut_ptr(),
            )
        },
        1
    );
    assert_eq!(wlen, 72); // exact 72-byte MSG_AttackOne!
}
