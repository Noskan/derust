//! Verification Crucible unit tests for `tmclient-scene` S->C wire decoders, item/commerce
//! reducers, `OnPacketAttack` HP/MP/`BigHp` transitions, `GameAuto`, and `MAutoAttack`
//! (verifying latent C++17 bug fixes #1 and #9-#12).

#![forbid(unsafe_code)]

use tmclient_combat::packets::{
    AttackPacket, DamEntry, MoveStopState, OPCODE_ACTION, OPCODE_ATTACK_MULTI, OPCODE_ATTACK_ONE, OPCODE_ATTACK_TWO,
    encode_msg_action,
};
use tmclient_common::effects::{EF_RANGE, EF_VOLATILE, EF_WTYPE};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{
    HeightGridInfo, Item, ItemListEntry, MAX_CARGO, MAX_CARRY, MAX_EQUIP, MAX_ITEMLIST, Mob, SpellEntry, StaticEffect,
};
use tmclient_scene::attack_impact::{
    TargetHpState, apply_area_damage_hp, apply_area_heal_hp, apply_direct_damage_hp, apply_direct_heal_hp,
    check_offscreen_attacker_should_req_mob, clamp_post_attack_req_hp_mp, compute_punch_extra_delay_ms,
    finalize_target_hp_bounds, format_pvp_killer_memo,
};
use tmclient_scene::auto_hunt_soa::{
    AutoHuntAction, AutoHuntContext, AutoHuntState, VisibleArenaSoA, VisibleHumanEntity,
};
use tmclient_scene::game_auto_loop::step_game_auto_full;
use tmclient_scene::human_affects::AffectEntry;
use tmclient_scene::human_route::IVec2;
use tmclient_scene::item_look_soa::{LookTableView, SceneItemLookSoA};
use tmclient_scene::pkt_items::{
    GetItemOutcome, SlotBank, apply_cnf_drop_item_backing, apply_cnf_get_item_backing, apply_packet_sell_backing,
    apply_swap_item_backing, compute_resale_price, normalize_shop_skill_5027_order, paginated_grid_coords,
    skill_master_grid_cell, validate_slot_bank,
};
use tmclient_scene::pkt_wire::{
    apply_trade_mannequin_override, compute_boss_big_hp, decode_action_wire, decode_attack_wire,
    decode_create_mob_identity, resolve_guild_mark_meta, resolve_merchant_facing_radians,
};

#[test]
fn bug11_wire_decoders_and_boss_big_hp_overflow_fixed() {
    assert!(decode_attack_wire(&[0u8; 40]).is_none());
    let mut p1 = AttackPacket::new(OPCODE_ATTACK_ONE, 100, 2100, 2105, -1);
    p1.dam[0] = DamEntry {
        target_id: 1500,
        damage: 999,
    };
    let d1 = decode_attack_wire(&p1.to_wire_bytes(72)).unwrap();
    assert_eq!(
        (d1.target_count, d1.dam[0].target_id, d1.dam[1].target_id),
        (1, 1500, 0)
    );

    let p2 = AttackPacket::new(OPCODE_ATTACK_TWO, 100, 2100, 2105, 153);
    assert_eq!(decode_attack_wire(&p2.to_wire_bytes(80)).unwrap().target_count, 2);
    let p13 = AttackPacket::new(OPCODE_ATTACK_MULTI, 100, 2100, 2105, 30);
    assert_eq!(decode_attack_wire(&p13.to_wire_bytes(168)).unwrap().target_count, 13);

    let act52 = encode_msg_action(100, OPCODE_ACTION, 2100, 2102, 2, 6, &[b'6'; 24], 2105, 2102);
    let (op, sid, dec_act) = decode_action_wire(&act52).unwrap();
    assert_eq!((op, sid, dec_act.pos_x, dec_act.effect), (OPCODE_ACTION, 100, 2100, 2));

    // Bug #11a: Item 1937 (+12 -> sanc=12000) * 30_000 = 360_000_000; +15 * 200_000 clamps at 2B without i32 overflow.
    assert_eq!(
        compute_boss_big_hp((12u16 << 12) | 1937, 25_000, 30_000, false),
        (300_000_000, 360_000_000)
    );
    assert_eq!(
        compute_boss_big_hp((15u16 << 12) | 1937, 30_000, 32_000, false),
        (450_000_000, 480_000_000)
    );

    let (mut eq, mut eq2, mut aff, mut con) = ([15u16; 16], [9u8; 16], [7u16; 32], 500i16);
    assert!(!apply_trade_mannequin_override(
        &mut eq, &mut eq2, &mut aff, &mut con, b"\0"
    ));
    assert!(apply_trade_mannequin_override(
        &mut eq, &mut eq2, &mut aff, &mut con, b"Shop\0"
    ));
    assert_eq!((eq[0], eq[6], con, aff[1]), (230, 0, 15_000, 0));

    let mut raw_name = *b"Hero\0\0\0\0\0\0\0\0\x4B\x05\xE8\x03";
    let raw_nick = [b'A'; 26];
    let (_, nick, ck, tk, ch, cit) = decode_create_mob_identity(120, &raw_name, &raw_nick, 2);
    assert_eq!((nick[25], ck, tk, ch, cit), (0, 5, 1000, 75, 2));
    raw_name[0] = b'M';
    assert_eq!(decode_create_mob_identity(1500, &raw_name, &raw_nick, 2).5, 0);

    for gl in 0..=9u8 {
        assert!(resolve_guild_mark_meta(0x2005, gl).is_some());
    }
    for dir in 0..=9u8 {
        let _ = resolve_merchant_facing_radians(dir << 4);
    }
}

#[test]
fn bug12_item_and_shop_reducers_reject_oob_and_prevent_5027_corruption() {
    assert_eq!(validate_slot_bank(0, 16), None);
    assert_eq!(validate_slot_bank(1, 60), None);
    assert_eq!(validate_slot_bank(2, 120), None);
    assert_eq!(paginated_grid_coords(SlotBank::Carry, 17), (1, 2, 0));
    assert_eq!(paginated_grid_coords(SlotBank::Cargo, 46), (1, 1, 1));

    let mut equip = [Item::empty(); MAX_EQUIP];
    let mut carry = [Item::empty(); MAX_CARRY];
    let mut cargo = [Item::empty(); MAX_CARGO];
    equip[0].index = 1; // face <= 40
    carry[5].index = 850;
    assert!(!apply_cnf_drop_item_backing(0, 0, &mut equip, &mut carry, &mut cargo)); // face protected!
    assert!(apply_swap_item_backing(1, 5, 2, 40, &mut equip, &mut carry, &mut cargo));
    assert_eq!((carry[5].index, cargo[40].index), (0, 850));
    assert!(!apply_swap_item_backing(
        1, 99, 2, 0, &mut equip, &mut carry, &mut cargo
    ));

    let mut items = vec![ItemListEntry::default(); MAX_ITEMLIST];
    items[400].effects[0] = StaticEffect {
        effect: i16::from(EF_VOLATILE),
        value: 2,
    };
    items[400].effects[1] = StaticEffect { effect: 37, value: 250 };
    items[850].price = 100_000;
    let mut coin = 1000;
    let mut gold_item = Item::empty();
    gold_item.index = 400;
    assert_eq!(
        apply_cnf_get_item_backing(&items, 0, gold_item, &mut coin, &mut carry),
        GetItemOutcome::GoldAdded(250)
    );
    assert_eq!(coin, 1250);

    let mut sword = Item::empty();
    sword.index = 850;
    assert_eq!(
        apply_cnf_get_item_backing(&items, 99, sword, &mut coin, &mut carry),
        GetItemOutcome::InvalidSlot
    );
    assert!(matches!(
        apply_cnf_get_item_backing(&items, 3, sword, &mut coin, &mut carry),
        GetItemOutcome::PlacedInCarry { dest_pos: 3, .. }
    ));

    // Bug #12a: Skill 5027 at j=25 and j=26 never swaps past index 26.
    for pos in [10usize, 25, 26] {
        let mut shop = [Item::empty(); 27];
        shop[pos].index = 5027;
        normalize_shop_skill_5027_order(&mut shop);
        assert!(shop.iter().any(|it| it.index == 5027));
    }
    assert_eq!(skill_master_grid_cell(0), (0, 0));
    assert_eq!(compute_resale_price(12_000), 3_000);
    assert_eq!(compute_resale_price(32_000), 5_333);
    assert_eq!(compute_resale_price(100_000), 12_500);

    let gained = apply_packet_sell_backing(
        LookTableView::Aos(&items),
        0,
        10,
        20,
        3,
        0x1000,
        1,
        3,
        &mut equip,
        &mut carry,
        &mut coin,
    );
    assert_eq!(gained, Some(12_500));
}

#[test]
fn bugs_1_2_10_11_attack_impacts_offscreen_req_and_pvp_memo() {
    // Bug #1: offscreen check never mutates Dam[0].TargetID.
    let dam = [DamEntry {
        target_id: 2048,
        damage: 300,
    }; 13];
    assert!(!check_offscreen_attacker_should_req_mob(&dam, 1, 100, -1));
    assert!(check_offscreen_attacker_should_req_mob(&dam, 1, 2048, -1));
    assert!(check_offscreen_attacker_should_req_mob(&dam, 1, 100, 70));

    // Direct heal & damage with damage_rate == 0 (no SIGFPE!) + negative heal increases req_hp!
    let mut me = TargetHpState {
        hp: 3000,
        max_hp: 5000,
        mp: 2000,
        max_mp: 3000,
        big_hp: 0,
        max_big_hp: 0,
        damage_rate: 0,
    };
    let (mut req_hp, mut req_mp) = (3000u16, 2000u32);
    apply_direct_heal_hp(&mut me, true, false, -1200, &mut req_hp, false);
    assert_eq!((me.hp, req_hp), (4200, 4200));
    apply_direct_damage_hp(&mut me, true, false, 1000, 1500, 200, &mut req_hp, &mut req_mp, false);
    assert_eq!((me.hp, me.mp, req_hp, req_mp), (3200, 1800, 3200, 1800));
    apply_area_heal_hp(&mut me, true, false, -500, &mut req_hp);
    assert_eq!((me.hp, req_hp), (3700, 3700));

    // Bug #11b: AoE damage on BigHp boss divides by damage_rate instead of raw (short)m_BigHp cast!
    let mut boss = TargetHpState {
        hp: 25_000,
        max_hp: 30_000,
        mp: 0,
        max_mp: 0,
        big_hp: 100_000,
        max_big_hp: 120_000,
        damage_rate: 4,
    };
    apply_area_damage_hp(&mut boss, false, false, 20_000, &mut req_hp, false);
    assert_eq!((boss.big_hp, boss.hp), (80_000, 20_000));
    finalize_target_hp_bounds(&mut boss, false, &mut req_hp);
    assert_eq!(
        clamp_post_attack_req_hp_mp(
            false,
            true,
            false,
            1500,
            3700,
            5000,
            1500,
            3000,
            &mut req_hp,
            &mut req_mp
        ),
        Some(0)
    );
    assert_eq!(compute_punch_extra_delay_ms(1, None, -1, 7), 1000);
    assert_eq!(compute_punch_extra_delay_ms(0, Some(11), -1, 4), 700);

    // Bug #10: Off-screen killer (`None`) formats cleanly instead of dereferencing nullptr.
    assert_eq!(
        format_pvp_killer_memo(9, 4, 2, None).as_bytes(),
        b"[09:04:02] Killer[] "
    );
    assert_eq!(
        format_pvp_killer_memo(9, 4, 2, Some(b"PKer\0")).as_bytes(),
        b"[09:04:02] Killer[PKer] "
    );
}

#[test]
fn bug9_game_auto_cc_modes_and_huntress_wild_monster_piercing() {
    let mut items = vec![ItemListEntry::default(); MAX_ITEMLIST];
    items[850].index_mesh = 875; // bow mesh -> SkillParm 2
    items[850].effects[0] = StaticEffect {
        effect: i16::from(EF_WTYPE),
        value: 103,
    };
    items[850].effects[1] = StaticEffect {
        effect: i16::from(EF_RANGE),
        value: 6,
    };
    let look_soa = SceneItemLookSoA::from_aos(&items);
    let item_soa = ItemTableSoA::from_aos(&items);
    let mut spells = vec![SpellEntry::default(); 248];
    spells[41].affect_time = 20;

    let mut mob = Mob {
        class: 3, // Huntress with piercing (0x40), WITHOUT 2-target passive (0x200000)
        ..Mob::default()
    };
    mob.learned_skill[0] = 0x40;
    mob.equip[6].index = 850;
    mob.current_score.hp = 9000;
    mob.current_score.max_hp = 10_000;
    mob.current_score.mp = 5000;
    mob.current_score.max_mp = 5000;

    let ents = [
        VisibleHumanEntity {
            id: 1200,
            x: 2103,
            y: 2100,
            class_id: 10,
            head_index: 100,
            guild: 0,
            mantua: 0,
            flags: 0,
        },
        VisibleHumanEntity {
            id: 1201,
            x: 2104,
            y: 2100,
            class_id: 10,
            head_index: 100,
            guild: 0, // wild monster (`guild == 0`) directly behind 1200!
            mantua: 0,
            flags: 0,
        },
    ];
    let mut soa = VisibleArenaSoA::default();
    soa.load_from_slice(&ents);

    let grid = HeightGridInfo {
        pos_x: 2000,
        pos_y: 2000,
        width: 256,
        height: 256,
    };
    let flat = vec![0i8; 256 * 256];
    let short_skills = [-1i8; 20];
    let skill_times = [0u32; 248];
    let affects = [AffectEntry::default(); 32];
    let ctx = AutoHuntContext {
        my_id: 100,
        scene_id: 3,
        my_x: 2100,
        my_y: 2100,
        last_send_target: IVec2 { x: 2100, y: 2100 },
        move_stop: MoveStopState::default(),
        my_mantua: 0,
        my_merchant_nibble: 0,
        my_hide: false,
        my_die: false,
        my_delay_del: false,
        my_skill_black: false,
        my_jewel_glasses: false,
        my_in_town: false,
        my_motion: 0,
        has_pending_transition: false,
        pk_enabled: false,
        castle_war: false,
        war_guild: 0,
        shift_held: false,
        server_time: 5000,
        short_skills: &short_skills,
        skill_last_time: &skill_times,
        my_affects: &affects,
        mob: &mob,
        look_table: LookTableView::Soa(&look_soa, &item_soa),
        spells: &spells,
        height_grid: grid,
        height_buf: &flat,
        tick_cache: None,
    };

    let mut st = AutoHuntState {
        game_auto_mode: 1,
        position_mode: 1,
        anchor: IVec2 { x: 2100, y: 2100 },
        ..AutoHuntState::default()
    };
    let act = step_game_auto_full(&mut st, &ctx, Some(&soa), &ents, |_, _, _| 0, false);
    match act {
        AutoHuntAction::PhysicalAttack {
            target_id, wire_packet, ..
        } => {
            assert_eq!(target_id, 1200);
            assert_eq!(wire_packet.len(), 80); // MSG_AttackTwo with wild monster pierced!
            let dec = decode_attack_wire(&wire_packet).unwrap();
            assert_eq!((dec.dam[0].target_id, dec.dam[1].target_id), (1200, 1201));
        }
        other => panic!("expected PhysicalAttack, got {other:?}"),
    }

    // Once monsters die and player stands away from anchor in position_mode == 1, ReturnToAnchor fires:
    soa.mark_dead(1200);
    soa.mark_dead(1201);
    let mut away_ctx = ctx;
    away_ctx.my_x = 2105;
    away_ctx.server_time = 8000;
    assert_eq!(
        step_game_auto_full(&mut st, &away_ctx, Some(&soa), &[], |_, _, _| 0, false),
        AutoHuntAction::ReturnToAnchor(IVec2 { x: 2100, y: 2100 })
    );
}
