//! Wave 4 Front 3 (`tmclient-combat`) comprehensive unit and `proptest` coverage suite.

#![forbid(unsafe_code)]

use proptest::prelude::*;
use tmclient_combat::area_targets::{
    append_send_area_attack, collect_cone_targets_auto, collect_cone_targets_manual, collect_party_targets,
};
use tmclient_combat::arena_soa::{CasterState, CombatArenaSoA, CombatEntity, CombatSceneState};
use tmclient_combat::autoskill_engine::{auto_skill_use, auto_skill_use_with_move};
use tmclient_combat::melee_move::mob_attack;
use tmclient_combat::movement::{mob_move, mob_move2, mob_stop};
use tmclient_combat::packets::{
    AttackPacket, MoveStopState, OPCODE_ACTION2, OPCODE_ATTACK_MULTI, OPCODE_ATTACK_ONE, OPCODE_ATTACK_TWO,
    OPCODE_MOVESTOP,
};
use tmclient_combat::rules::{
    approach_target_coords, compute_weapon_damage, effective_skill_delay, inc_skill_sel, resolve_skill_swing_color,
    skill_special_points,
};
use tmclient_combat::skill_engine::skill_use;
use tmclient_common::effects::{EF_DAMAGE, EF_POS, EF_SANC, EF_WTYPE};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{
    BonusEffect, HeightGridInfo, ItemListEntry, MAX_ITEMLIST, MAX_SPELL_LIST, Mob, SpellEntry, StaticEffect,
};

type CombatFixture = (
    Vec<ItemListEntry>,
    ItemTableSoA,
    Vec<SpellEntry>,
    HeightGridInfo,
    Vec<i8>,
    Box<[[u8; 1024]; 1024]>,
);

fn setup_combat_fixture() -> CombatFixture {
    let mut items = vec![ItemListEntry::default(); MAX_ITEMLIST];
    // Bow/claw with EF_WTYPE(21) == 103 & mesh 875, range(27) == 5, damage == 180
    items[1400].pos = 64;
    items[1400].unique = 45;
    items[1400].index_mesh = 875;
    items[1400].effects[0] = StaticEffect {
        effect: i16::from(EF_POS),
        value: 64,
    };
    items[1400].effects[1] = StaticEffect {
        effect: i16::from(EF_DAMAGE),
        value: 180,
    };
    items[1400].effects[2] = StaticEffect {
        effect: i16::from(EF_WTYPE),
        value: 103,
    };
    items[1400].effects[3] = StaticEffect { effect: 27, value: 5 };
    let soa = ItemTableSoA::from_aos(&items);

    let mut spells = vec![SpellEntry::default(); MAX_SPELL_LIST];
    // Skill 12: single-target + cleave (`SendAreaAttack`), aggressive
    spells[12] = SpellEntry {
        target_type: 1,
        mana_spent: 10,
        delay: 2,
        range: 4,
        aggressive: 1,
        max_target: 2,
        ..SpellEntry::default()
    };
    // Skill 3: TargetType 5 cone
    spells[3] = SpellEntry {
        target_type: 5,
        mana_spent: 10,
        delay: 2,
        range: 4,
        aggressive: 1,
        max_target: 6,
        ..SpellEntry::default()
    };
    // Skill 7: TargetType 4 grid AoE (target-centered)
    spells[7] = SpellEntry {
        target_type: 4,
        mana_spent: 10,
        delay: 1,
        range: 5,
        aggressive: 1,
        max_target: 8,
        ..SpellEntry::default()
    };
    // Skill 27: AutoSkill special single-target
    spells[27] = SpellEntry {
        target_type: 0,
        mana_spent: 10,
        delay: 1,
        range: 6,
        aggressive: 0,
        max_target: 1,
        ..SpellEntry::default()
    };
    // Skill 29: Party heal
    spells[29] = SpellEntry {
        target_type: 0,
        mana_spent: 10,
        delay: 1,
        range: 8,
        aggressive: 0,
        max_target: 6,
        ..SpellEntry::default()
    };
    // Skill 73: Dash (`0x368`)
    spells[73] = SpellEntry {
        target_type: 0,
        mana_spent: 15,
        delay: 1,
        range: 8,
        aggressive: 0,
        max_target: 1,
        ..SpellEntry::default()
    };
    // Skill 98: Ground check
    spells[98] = SpellEntry {
        target_type: 0,
        mana_spent: 10,
        delay: 1,
        range: 6,
        aggressive: 0,
        max_target: 1,
        ..SpellEntry::default()
    };

    let hgrid = HeightGridInfo {
        pos_x: 2000,
        pos_y: 2000,
        width: 256,
        height: 256,
    };
    let hmap = vec![10i8; 256 * 256];
    let mut attr = Box::new([[0u8; 1024]; 1024]);
    attr[2100 / 4][2100 / 4] = 0x40; // PK zone, non-town
    (items, soa, spells, hgrid, hmap, attr)
}

#[test]
fn rules_swing_colors_belt_rotation_and_oob_fixes() {
    assert_eq!(effective_skill_delay(4, 10, true), 2);
    // Bug #15: mismatched skill_idx=2 vs mob.class=3 never underflows Special[..]
    let mut mob = Mob {
        class: 3,
        ..Mob::default()
    };
    mob.current_score.special = [11, 22, 33, 44];
    assert_eq!(skill_special_points(2, 150, &mob), 11);
    assert_eq!(skill_special_points(102, 150, &mob), 150);

    let (items, soa, _, _, _, _) = setup_combat_fixture();
    mob.equip[6].index = 1400;
    mob.equip[6].effects[0] = BonusEffect {
        effect: EF_SANC as u8,
        value: 9,
    };
    mob.equip[7].index = -1; // Negative sIndex safely handled
    assert_eq!(compute_weapon_damage(&mob, &items, Some(&soa)), 382);

    // Swing colors across player + music indices 2..=9
    assert_eq!(resolve_skill_swing_color(100, 1, 75, 0), Some((216, true)));
    assert_eq!(resolve_skill_swing_color(100, 1, -1, 0), Some((221, false)));
    for (music, head, exp) in [
        (2, 0, 222),
        (3, 0, 221),
        (4, 0, 223),
        (5, 287, 226),
        (7, 283, 227),
        (9, 175, 228),
        (9, 1, 225),
    ] {
        assert_eq!(resolve_skill_swing_color(1200, head, 0, music), Some((exp, false)));
    }
    assert_eq!(resolve_skill_swing_color(1200, 0, 0, 99), None);

    // Belt rotation on belt3 with sparse slots
    let mut sc = CombatSceneState {
        belt3_visible: true,
        auto_attack: 1,
        auto_skill_num: 4,
        select_short_skill: 16,
        ..CombatSceneState::default()
    };
    sc.belt3_has_item[6] = true;
    sc.belt3_has_item[9] = true;
    inc_skill_sel(&mut sc);
    assert_eq!(sc.select_short_skill, 19);
    assert_eq!(sc.belt3_tex_set[9], 200);
    inc_skill_sel(&mut sc);
    assert_eq!(sc.select_short_skill, 16);

    assert_eq!(approach_target_coords(0, 0, 1000, 1000, 1), None);
    assert_eq!(approach_target_coords(2100, 2100, 2105, 2100, 2), Some([2103, 2100]));
}

#[test]
fn cone_los_cleave_last_node_and_null_target_bug_fixes() {
    let (items, soa, spells, hgrid, mut hmap, attr) = setup_combat_fixture();
    let mut mob = Mob::default();
    mob.current_score.mp = 2000;
    mob.learned_skill = [0xFFFF_FFFF, 0xFFFF_FFFF];

    let mut caster = CasterState {
        id: 100,
        pos: [2100.0, 2100.0],
        party: true,
        ..CasterState::default()
    };
    let mut scene = CombatSceneState {
        pk_enabled: true,
        move_stop: MoveStopState {
            next_x: 2100,
            next_y: 2100,
            ..MoveStopState::default()
        },
        ..CombatSceneState::default()
    };
    scene.short_skills[0] = 12;

    // Place a steep cliff (h=50 > 10+8) along X at (2102, 2100) before target (2103, 2100)
    // so get_hit_position clamps dtx = 2102 != 2103 while dty = 2100 == 2100!
    hmap[100 * 256 + 102] = 50;
    let ents = [
        CombatEntity {
            id: 1100,
            pos: [2103.0, 2100.0],
            mouse_over: true,
            ..CombatEntity::default()
        },
        // Tail entity directly behind (2100, 2101) at (2100, 2102) to verify Bug #17!
        CombatEntity {
            id: 1101,
            pos: [2100.0, 2101.0],
            mouse_over: true,
            ..CombatEntity::default()
        },
        CombatEntity {
            id: 1102,
            pos: [2100.0, 2102.0],
            mouse_over: true,
            ..CombatEntity::default()
        },
    ];
    let mut arena = CombatArenaSoA::default();
    arena.rebuild_from_slice(&ents, &attr);

    // Bug #14: auto_skill_use with target_idx = None returns 0 cleanly without null crash
    assert_eq!(
        auto_skill_use(
            &arena,
            &[],
            &mut caster,
            &mut scene,
            None,
            [2100.0, 2100.0],
            5000,
            &mob,
            &items,
            Some(&soa),
            &spells,
            hgrid,
            &hmap,
            &attr,
            false,
            false
        ),
        0
    );

    // Bug #16: TargetType 5 cone LOS check — axis-aligned wall blocks in production (`legacy_compat=false`)
    // Aim South (2100, 2095) so East target (2102, 2100) has |angle_diff| > pi/4
    let mut pkt_legacy = AttackPacket::new(OPCODE_ATTACK_MULTI, 100, 2100, 2100, 3);
    let mut pkt_fixed = AttackPacket::new(OPCODE_ATTACK_MULTI, 100, 2100, 2100, 3);
    collect_cone_targets_manual(
        &arena,
        &caster,
        &scene,
        [2100.0, 2095.0],
        75,
        &spells[3],
        hgrid,
        &hmap,
        &attr,
        false,
        true,
        &mut pkt_legacy,
    );
    collect_cone_targets_manual(
        &arena,
        &caster,
        &scene,
        [2100.0, 2095.0],
        75,
        &spells[3],
        hgrid,
        &hmap,
        &attr,
        false,
        false,
        &mut pkt_fixed,
    );
    assert_eq!(pkt_legacy.dam[0].target_id, 1100); // Legacy bug hit through X-axis wall!
    assert_ne!(pkt_fixed.dam[0].target_id, 1100); // Production fix blocks wall!
    let mut pkt_auto = AttackPacket::new(OPCODE_ATTACK_MULTI, 100, 2100, 2100, 3);
    collect_cone_targets_auto(
        &arena,
        &caster,
        &scene,
        [2100.0, 2095.0],
        75,
        &spells[3],
        hgrid,
        &hmap,
        &attr,
        false,
        &mut pkt_auto,
    );

    // Bug #17: SendAreaAttack hits the LAST node (1102) when legacy_compat == false!
    let mut pkt_cleave = AttackPacket::new(OPCODE_ATTACK_TWO, 100, 2100, 2100, 12);
    let mut slot = 1usize;
    append_send_area_attack(
        &arena,
        &caster,
        &scene,
        1,
        12,
        &attr,
        false,
        true,
        &mut pkt_cleave,
        &mut slot,
    );
    assert_eq!(slot, 1); // Legacy skipped tail node 1102
    append_send_area_attack(
        &arena,
        &caster,
        &scene,
        1,
        12,
        &attr,
        false,
        false,
        &mut pkt_cleave,
        &mut slot,
    );
    assert_eq!((slot, pkt_cleave.dam[1].target_id), (2, 1102));

    // Party targets sort
    let mut pkt_party = AttackPacket::new(OPCODE_ATTACK_MULTI, 100, 2100, 2100, 29);
    collect_party_targets(
        &arena,
        &[1102, 1101],
        &caster,
        &scene,
        0,
        &spells[29],
        &attr,
        false,
        &mut pkt_party,
    );
    assert_eq!(pkt_party.dam[0].target_id, 1101);
}

#[test]
fn skill_autoskill_melee_and_movement_state_machines() {
    let (items, soa, spells, hgrid, hmap, attr) = setup_combat_fixture();
    let mut mob = Mob {
        class: 0,
        ..Mob::default()
    };
    mob.current_score.mp = 2000;
    mob.learned_skill = [0xFFFF_FFFF, 0xFFFF_FFFF];
    mob.equip[6].index = 1400;

    let ents = [
        CombatEntity {
            id: 1101,
            pos: [2101.0, 2100.0],
            mouse_over: true,
            ..CombatEntity::default()
        },
        CombatEntity {
            id: 1102,
            pos: [2102.0, 2100.0],
            mouse_over: true,
            ..CombatEntity::default()
        },
        CombatEntity {
            id: 205,
            pos: [2101.0, 2101.0],
            party: true,
            mouse_over: true,
            ..CombatEntity::default()
        },
    ];
    let mut arena = CombatArenaSoA::default();
    arena.rebuild_from_slice(&ents, &attr);

    let mut caster = CasterState {
        id: 100,
        pos: [2100.0, 2100.0],
        last_send_target_pos: [2100, 2100],
        party: true,
        moving: true,
        ..CasterState::default()
    };
    let mut scene = CombatSceneState {
        pk_enabled: true,
        move_stop: MoveStopState {
            next_x: 2100,
            next_y: 2100,
            ..MoveStopState::default()
        },
        ..CombatSceneState::default()
    };
    scene.belt2_has_item = [true; 10];

    // Execute AutoSkillUse for Skill 7 (grid AoE), Skill 12 (single+cleave)
    let mut t = 10_000u32;
    for sk in [7i8, 12] {
        t += 5_000;
        scene.short_skills[0] = sk;
        scene.select_short_skill = 0;
        assert_eq!(
            auto_skill_use(
                &arena,
                &[205],
                &mut caster,
                &mut scene,
                Some(0),
                [2101.0, 2100.0],
                t,
                &mob,
                &items,
                Some(&soa),
                &spells,
                hgrid,
                &hmap,
                &attr,
                false,
                false
            ),
            1
        );
    }

    // Execute AutoSkillUse for Skill 29 & Skill 27 (BM class = 1 -> skills 24..47)
    mob.class = 1;
    for (sk, tidx) in [(29i8, 2usize), (27, 2)] {
        t += 5_000;
        scene.short_skills[0] = sk;
        scene.select_short_skill = 0;
        assert_eq!(
            auto_skill_use(
                &arena,
                &[205],
                &mut caster,
                &mut scene,
                Some(tidx),
                [2101.0, 2101.0],
                t,
                &mob,
                &items,
                Some(&soa),
                &spells,
                hgrid,
                &hmap,
                &attr,
                false,
                false
            ),
            1
        );
    }

    // Skill 73 Dash (HT class = 3 -> skills 72..95) emits MSG_Action2 (0x368)
    mob.class = 3;
    t += 5_000;
    scene.short_skills[0] = 73;
    scene.select_short_skill = 0;
    assert_eq!(
        skill_use(
            &arena,
            &[205],
            &mut caster,
            &mut scene,
            Some(0),
            [2104.0, 2100.0],
            t,
            true,
            &mob,
            &items,
            Some(&soa),
            &spells,
            hgrid,
            &hmap,
            &attr,
            false,
            false
        ),
        1
    );
    let dash_pkt = scene.sent_packets.last().unwrap();
    assert_eq!(u16::from_le_bytes([dash_pkt[4], dash_pkt[5]]), OPCODE_ACTION2);

    // Skill 98 ground target
    t += 5_000;
    scene.short_skills[0] = 98;
    scene.select_short_skill = 0;
    assert_eq!(
        skill_use(
            &arena,
            &[205],
            &mut caster,
            &mut scene,
            Some(0),
            [2102.0, 2100.0],
            t,
            true,
            &mob,
            &items,
            Some(&soa),
            &spells,
            hgrid,
            &hmap,
            &attr,
            false,
            false
        ),
        1
    );

    // MobAttack with Class 3 + WeaponSkill 103 + moving (emits 0x2CB movestop + 0x39E attack!)
    t += 5_000;
    scene.sent_packets.clear();
    scene.mouse_over_idx = Some(0);
    assert_eq!(
        mob_attack(
            &arena,
            &mut caster,
            &mut scene,
            0,
            [2101.0, 2100.0],
            t,
            &mob,
            &items,
            Some(&soa),
            hgrid,
            &hmap,
            &attr,
            false,
            false
        ),
        1
    );
    assert_eq!(scene.sent_packets.len(), 2);
    assert_eq!(
        u16::from_le_bytes([scene.sent_packets[0][4], scene.sent_packets[0][5]]),
        OPCODE_MOVESTOP
    );
    let atk_op = u16::from_le_bytes([scene.sent_packets[1][4], scene.sent_packets[1][5]]);
    assert!(matches!(atk_op, OPCODE_ATTACK_ONE | OPCODE_ATTACK_TWO));

    // MobMove, MobMove2, and MobStop (with >30 mask height diff fallback)
    assert_eq!(
        mob_move(&mut caster, &mut scene, [2105.0, 0.0, 2105.0], t + 5_000),
        (1, true)
    );
    assert_eq!(
        mob_move2(&mut caster, &mut scene, [2106.0, 2106.0], t + 6_000),
        (1, true)
    );
    scene.last_stop_opcode = 0;
    mob_stop(
        &mut caster,
        &mut scene,
        [2102.0, 2100.0],
        t + 7_000,
        hgrid,
        &hmap,
        |p| {
            if p[0] > 2100.5 { 80 } else { 10 }
        },
    );
}

proptest! {
    #[test]
    fn soa_and_scalar_combat_produce_identical_packets(
        dx in -3i32..=3,
        dy in -3i32..=3,
        sk_slot in 0usize..3,
    ) {
        let (items, soa, spells, hgrid, hmap, attr) = setup_combat_fixture();
        let mut mob = Mob { class: 0, ..Mob::default() };
        mob.current_score.mp = 2000;
        mob.learned_skill = [0xFFFF_FFFF, 0xFFFF_FFFF];
        let skills = [3i8, 7, 12];

        let tx = 2100.0 + (if dx == 0 && dy == 0 { 1 } else { dx }) as f32;
        let ty = 2100.0 + dy as f32;
        let ents = [CombatEntity { id: 1150, pos: [tx, ty], mouse_over: true, ..CombatEntity::default() }];
        let mut arena = CombatArenaSoA::default();
        arena.rebuild_from_slice(&ents, &attr);

        let mut c1 = CasterState { id: 100, pos: [2100.0, 2100.0], ..CasterState::default() };
        let mut s1 = CombatSceneState::default();
        s1.move_stop.next_x = 2100;
        s1.move_stop.next_y = 2100;
        s1.short_skills[0] = skills[sk_slot];
        let mut c2 = c1;
        let mut s2 = s1.clone();

        let r1 = skill_use(&arena, &[], &mut c1, &mut s1, Some(0), [tx, ty], 20_000, true, &mob, &items, Some(&soa), &spells, hgrid, &hmap, &attr, false, false);
        let r2 = skill_use(&arena, &[], &mut c2, &mut s2, Some(0), [tx, ty], 20_000, true, &mob, &items, None, &spells, hgrid, &hmap, &attr, true, false);
        prop_assert_eq!(r1, r2);
        prop_assert_eq!(s1.sent_packets, s2.sent_packets);
    }
}

#[test]
fn gate_and_ground_item_fallback_triggered_when_no_hovered_human() {
    let (items, soa, spells, hgrid, hmap, attr) = setup_combat_fixture();
    let mut mob = Mob {
        class: 0,
        learned_skill: [0xFFFF_FFFF, 0xFFFF_FFFF],
        ..Mob::default()
    };
    mob.current_score.mp = 500;
    let arena = CombatArenaSoA::default();
    let mut caster = CasterState {
        id: 100,
        pos: [2075.0, 2016.0],
        ..CasterState::default()
    };
    let mut scene = CombatSceneState::default();
    scene.short_skills[0] = 3;

    let r_attack = mob_attack(
        &arena,
        &mut caster,
        &mut scene,
        0,
        [2075.0, 2015.0],
        10_000,
        &mob,
        &items,
        Some(&soa),
        hgrid,
        &hmap,
        &attr,
        false,
        false,
    );
    assert_eq!(r_attack, 0);
    assert!(scene.try_get_item_from_ground && !scene.ignore_ground_item_ret);

    let mut scene_sk = CombatSceneState::default();
    scene_sk.short_skills[0] = 12;
    let r_skill = skill_use(
        &arena,
        &[],
        &mut caster,
        &mut scene_sk,
        None,
        [2075.0, 2015.0],
        10_000,
        true,
        &mob,
        &items,
        Some(&soa),
        &spells,
        hgrid,
        &hmap,
        &attr,
        false,
        false,
    );
    assert_eq!(r_skill, 0);
    assert!(scene_sk.try_get_item_from_ground && scene_sk.clear_target_item);
}

#[test]
fn autoskill_approaches_skill_range_for_targeted_cone_and_aoe_when_moving_allowed() {
    let (items, soa, spells, hgrid, hmap, attr) = setup_combat_fixture();
    let mut mob = Mob {
        class: 0,
        learned_skill: [0xFFFF_FFFF, 0xFFFF_FFFF],
        ..Mob::default()
    };
    mob.current_score.mp = 500;

    let ents = [CombatEntity {
        id: 1200,
        pos: [2107.0, 2100.0],
        ..CombatEntity::default()
    }];
    let mut arena = CombatArenaSoA::default();
    arena.rebuild_from_slice(&ents, &attr);

    for (sk, expected_x) in [(12i8, 2102), (7, 2101), (3, 2105)] {
        let mut caster = CasterState {
            id: 100,
            pos: [2100.0, 2100.0],
            ..CasterState::default()
        };
        let mut stationary_scene = CombatSceneState::default();
        stationary_scene.move_stop.next_x = 2100;
        stationary_scene.move_stop.next_y = 2100;
        stationary_scene.short_skills[0] = sk;

        // b_moving = false (Fixa / Imóvel): never moves when target is outside skill range.
        let r_fixed = auto_skill_use_with_move(
            &arena,
            &[],
            &mut caster,
            &mut stationary_scene,
            Some(0),
            [2107.0, 2100.0],
            10_000,
            false,
            &mob,
            &items,
            Some(&soa),
            &spells,
            hgrid,
            &hmap,
            &attr,
            false,
            false,
        );
        assert_eq!(r_fixed, 0, "skill {sk} should not cast or move when fixed");
        assert!(!stationary_scene.request_approach_route);

        // b_moving = true (Contínua / Área): steps up to effective skill range and returns 2.
        let mut mobile_scene = CombatSceneState::default();
        mobile_scene.move_stop.next_x = 2100;
        mobile_scene.move_stop.next_y = 2100;
        mobile_scene.short_skills[0] = sk;
        let r_move = auto_skill_use_with_move(
            &arena,
            &[],
            &mut caster,
            &mut mobile_scene,
            Some(0),
            [2107.0, 2100.0],
            10_000,
            true,
            &mob,
            &items,
            Some(&soa),
            &spells,
            hgrid,
            &hmap,
            &attr,
            false,
            false,
        );
        assert_eq!(r_move, 2, "skill {sk} should approach target when mobile");
        assert!(mobile_scene.request_approach_route);
        assert_eq!(mobile_scene.vec_my_next, [expected_x, 2100]);
    }
}
