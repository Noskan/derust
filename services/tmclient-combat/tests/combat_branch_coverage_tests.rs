//! Exhaustive tactical gate & branch coverage suite for `tmclient-combat`.

#![forbid(unsafe_code)]

use tmclient_combat::area_targets::{append_send_area_attack, collect_cone_targets_auto, collect_cone_targets_manual};
use tmclient_combat::arena_soa::{CasterState, CombatArenaSoA, CombatEntity, CombatSceneState};
use tmclient_combat::autoskill_engine::auto_skill_use;
use tmclient_combat::melee_move::mob_attack;
use tmclient_combat::movement::{mob_move, mob_move2};
use tmclient_combat::packets::{AttackPacket, MoveStopState, OPCODE_ATTACK_MULTI};
use tmclient_combat::skill_engine::skill_use;
use tmclient_common::effects::{EF_DAMAGE, EF_POS, EF_WTYPE};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{
    HeightGridInfo, ItemListEntry, MAX_ITEMLIST, MAX_SPELL_LIST, Mob, SpellEntry, StaticEffect,
};

#[test]
fn pk_castle_war_summon_weapon_skill_and_approach_branches() {
    let mut items = vec![ItemListEntry::default(); MAX_ITEMLIST];
    // Weapon skills 101, 102 (871, 872), 103 (all 12 meshes), 104 (878, 879) + bow 41
    let meshes = [873i16, 874, 875, 876, 877, 892, 907, 908, 909, 37, 767, 2814];
    for (k, &m) in meshes.iter().enumerate() {
        let idx = 100 + k;
        items[idx].pos = 64;
        items[idx].index_mesh = m;
        items[idx].effects[0] = StaticEffect {
            effect: i16::from(EF_POS),
            value: 64,
        };
        items[idx].effects[1] = StaticEffect {
            effect: i16::from(EF_WTYPE),
            value: 103,
        };
        items[idx].effects[2] = StaticEffect { effect: 27, value: 4 };
        items[idx].effects[3] = StaticEffect {
            effect: i16::from(EF_DAMAGE),
            value: 50,
        };
    }
    for (idx, wt, mesh) in [
        (200, 101, 0),
        (201, 102, 871),
        (202, 102, 872),
        (203, 104, 878),
        (204, 104, 879),
        (205, 41, 0),
    ] {
        items[idx].pos = 64;
        items[idx].index_mesh = mesh;
        items[idx].effects[0] = StaticEffect {
            effect: i16::from(EF_WTYPE),
            value: wt,
        };
        items[idx].effects[1] = StaticEffect { effect: 27, value: 3 };
    }
    let soa = ItemTableSoA::from_aos(&items);

    let mut spells = vec![SpellEntry::default(); MAX_SPELL_LIST];
    // Populate diverse TargetTypes: 0, 1, 2 (self-fallback), 3 (radius 1), 4 (radius 2), 5 (cone), 6 (radius 3)
    for (sk, tt, aggr, rng, max_t) in [
        (0usize, 3, 1, 2, 8),
        (1, 1, 1, -1, 1),
        (2, 2, 0, 4, 1),
        (6, 1, 1, 4, 1),
        (16, 4, 1, -1, 4),
        (35, 6, 1, 3, 10),
        (42, 0, 0, 1, 1),
        (56, 0, 0, 1, 1),
        (64, 1, 1, 4, 1),
        (75, 1, 1, 4, 1),
        (79, 3, 1, 4, 4),
        (83, 0, 0, 1, 1),
        (84, 0, 0, 1, 1),
        (85, 0, 1, 4, 1),
        (86, 1, 1, 4, 1),
        (92, 1, 1, 5, 1),
        (95, 4, 1, 4, 6),
        (97, 6, 1, 5, 8),
        (99, 0, 0, 1, 1),
        (102, 0, 0, 1, 1),
    ] {
        spells[sk] = SpellEntry {
            target_type: tt,
            mana_spent: 20,
            delay: 1,
            range: rng,
            aggressive: aggr,
            max_target: max_t,
            ..SpellEntry::default()
        };
    }

    let hgrid = HeightGridInfo {
        pos_x: 2000,
        pos_y: 2000,
        width: 256,
        height: 256,
    };
    let hmap = vec![10i8; 256 * 256];
    let mut attr = Box::new([[0u8; 1024]; 1024]);
    attr[2100 / 4][2100 / 4] = 0x40;
    attr[2110 / 4][2100 / 4] = 0x40;

    // Diverse entity roster: players, summons (with/without guild), merchants, tower 15, stealth class 66, large gate 56
    let ents = [
        CombatEntity {
            id: 1200,
            pos: [2101.0, 2100.0],
            mouse_over: true,
            ..CombatEntity::default()
        },
        CombatEntity {
            id: 1201,
            pos: [2102.0, 2100.0],
            guild: 40,
            mouse_over: true,
            ..CombatEntity::default()
        },
        CombatEntity {
            id: 1202,
            pos: [2108.0, 2100.0],
            mouse_over: true,
            ..CombatEntity::default()
        }, // Far -> triggers ApproachTarget!
        CombatEntity {
            id: 210,
            pos: [2101.0, 2101.0],
            guild: 40,
            mantua: 1,
            mouse_over: true,
            ..CombatEntity::default()
        },
        CombatEntity {
            id: 211,
            pos: [2101.0, 2101.0],
            guild: 30,
            mantua: 2,
            in_castle_zone: true,
            mouse_over: true,
            ..CombatEntity::default()
        },
        CombatEntity {
            id: 1203,
            pos: [2101.0, 2100.0],
            summons: 1,
            guild: 40,
            mantua: 1,
            mouse_over: true,
            ..CombatEntity::default()
        },
        CombatEntity {
            id: 1204,
            pos: [2101.0, 2100.0],
            summons: 1,
            guild: 0,
            mantua: 1,
            mouse_over: true,
            ..CombatEntity::default()
        },
        CombatEntity {
            id: 1205,
            pos: [2101.0, 2100.0],
            merchant_nibble: 2,
            mouse_over: true,
            ..CombatEntity::default()
        },
        CombatEntity {
            id: 1206,
            pos: [2101.0, 2100.0],
            merchant_nibble: 15,
            mantua: 1,
            mouse_over: true,
            ..CombatEntity::default()
        },
        CombatEntity {
            id: 1207,
            pos: [2101.0, 2100.0],
            class: 66,
            shadow: 1,
            mouse_over: true,
            ..CombatEntity::default()
        },
        CombatEntity {
            id: 1208,
            pos: [2109.0, 2100.0],
            class: 56,
            face_mesh: 0,
            mouse_over: true,
            ..CombatEntity::default()
        },
        CombatEntity {
            id: 1209,
            pos: [2101.0, 2100.0],
            has_trade_desc: true,
            mouse_over: true,
            ..CombatEntity::default()
        },
    ];
    let mut arena = CombatArenaSoA::default();
    arena.rebuild_from_slice(&ents, &attr);
    assert!(!arena.is_empty());
    assert!(arena.is_in_pk_zone(0));
    assert!(!arena.is_in_town(0));

    let mut mob = Mob {
        class: 3,
        ..Mob::default()
    };
    mob.current_score.mp = 2000;
    mob.current_score.special = [100, 100, 100, 100];
    mob.learned_skill = [0xFFFF_FFFF, 0xFFFF_FFFF];

    let mut caster = CasterState {
        id: 100,
        pos: [2100.0, 2100.0],
        guild: 10,
        ..CasterState::default()
    };
    let mut scene = CombatSceneState {
        ally_guild: 20,
        war_guild: 30,
        coin: 1_000_000,
        move_stop: MoveStopState {
            next_x: 2100,
            next_y: 2100,
            ..MoveStopState::default()
        },
        ..CombatSceneState::default()
    };

    // Sweep WeaponSkills 101..=104 + all 12 meshes + Class 33 + Class3Rule + PK/CastleWar/Mantua=0,1,3
    let mut t = 10_000u32;
    for eq_idx in (100..112).chain(200..=205) {
        t += 2_000;
        mob.equip[6].index = eq_idx as i16;
        scene.mouse_over_idx = Some(0);
        let _ = mob_attack(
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
            false,
        );
    }
    // Class 33 close & ranged + ApproachTarget on far entity 2
    caster.class = 33;
    for tidx in [0usize, 2, 10] {
        t += 2_000;
        scene.mouse_over_idx = Some(tidx);
        let _ = mob_attack(
            &arena,
            &mut caster,
            &mut scene,
            0,
            ents[tidx].pos,
            t,
            &mob,
            &items,
            None,
            hgrid,
            &hmap,
            &attr,
            true,
            false,
        );
    }
    caster.class = 3;

    // Sweep PK / CastleWar / Mantua combinations across all 12 target archetypes
    for pk in [false, true] {
        for cw in [false, true] {
            for mantua in [0i8, 1, 3] {
                scene.pk_enabled = pk;
                scene.castle_war = cw;
                caster.mantua = mantua;
                let mut cone_pkt = AttackPacket::new(OPCODE_ATTACK_MULTI, 100, 2100, 2100, 0);
                let _ = collect_cone_targets_auto(
                    &arena,
                    &caster,
                    &scene,
                    [2095.0, 2095.0],
                    225,
                    &spells[0],
                    hgrid,
                    &hmap,
                    &attr,
                    false,
                    &mut cone_pkt,
                );
                let _ = collect_cone_targets_manual(
                    &arena,
                    &caster,
                    &scene,
                    [2095.0, 2095.0],
                    225,
                    &spells[0],
                    hgrid,
                    &hmap,
                    &attr,
                    false,
                    false,
                    &mut cone_pkt,
                );
                let mut cleave_slot = 1usize;
                append_send_area_attack(
                    &arena,
                    &caster,
                    &scene,
                    0,
                    16,
                    &attr,
                    false,
                    false,
                    &mut cone_pkt,
                    &mut cleave_slot,
                );
                for (tidx, ent) in ents.iter().enumerate() {
                    t += 2_000;
                    scene.mouse_over_idx = Some(tidx);
                    let _ = mob_attack(
                        &arena,
                        &mut caster,
                        &mut scene,
                        0,
                        ent.pos,
                        t,
                        &mob,
                        &items,
                        Some(&soa),
                        hgrid,
                        &hmap,
                        &attr,
                        false,
                        false,
                    );

                    for &(cls, sk) in &[
                        (0u8, 0i8),
                        (0, 1),
                        (0, 2),
                        (0, 6),
                        (0, 16),
                        (1, 35),
                        (1, 42),
                        (2, 56),
                        (2, 64),
                        (3, 75),
                        (3, 79),
                        (3, 83),
                        (3, 84),
                        (3, 85),
                        (3, 86),
                        (3, 92),
                        (3, 95),
                        (3, 97),
                        (3, 99),
                        (3, 102),
                    ] {
                        t += 2_000;
                        mob.class = cls;
                        mob.equip[6].index = if sk == 79 || sk == 75 {
                            200
                        } else if sk == 92 {
                            205
                        } else {
                            100
                        };
                        scene.short_skills[0] = sk;
                        scene.select_short_skill = 0;
                        let _ = auto_skill_use(
                            &arena,
                            &[210],
                            &mut caster,
                            &mut scene,
                            Some(tidx),
                            ent.pos,
                            t,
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
                        t += 2_000;
                        let _ = skill_use(
                            &arena,
                            &[210],
                            &mut caster,
                            &mut scene,
                            Some(tidx),
                            ent.pos,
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
                            false,
                        );
                    }
                }
            }
        }
    }

    // Self-cast TargetType 2 with target_idx = None, insufficient MP, costume block, & MobMove gates
    mob.class = 0;
    scene.short_skills[0] = 2;
    scene.mouse_over_idx = None;
    t += 5_000;
    let _ = skill_use(
        &arena,
        &[],
        &mut caster,
        &mut scene,
        None,
        [2100.0, 2100.0],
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
        false,
    );

    mob.current_score.mp = 0; // Triggers insufficient MP chat message 30!
    scene.short_skills[0] = 1;
    t += 5_000;
    let _ = auto_skill_use(
        &arena,
        &[],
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
        false,
    );
    let _ = skill_use(
        &arena,
        &[],
        &mut caster,
        &mut scene,
        Some(0),
        [2101.0, 2100.0],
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
        false,
    );

    caster.sliding = true;
    assert_eq!(mob_move(&mut caster, &mut scene, [2105.0, 0.0, 2105.0], t), (0, false));
    assert_eq!(mob_move2(&mut caster, &mut scene, [2105.0, 2105.0], t), (1, false));
    caster.sliding = false;
    scene.cargo_visible = true;
    assert_eq!(
        mob_move(&mut caster, &mut scene, [2105.0, 0.0, 2105.0], t + 5_000),
        (1, false)
    );
    scene.cargo_visible = false;
    assert_eq!(
        mob_move(&mut caster, &mut scene, [2105.0, -6000.0, 2105.0], t + 5_000),
        (0, false)
    );

    // Cover TargetType 5 cone in AutoSkillUse, Skill 29/44 in SkillUse, Skill 85 low coin,
    // Skill 102 unlearned, town block, hide/costume/safe-zone gates, and Class3Rule player behind target!
    spells[3] = SpellEntry {
        target_type: 5,
        mana_spent: 10,
        delay: 1,
        range: 4,
        aggressive: 1,
        max_target: 6,
        ..SpellEntry::default()
    };
    spells[29] = SpellEntry {
        target_type: 0,
        mana_spent: 10,
        delay: 1,
        range: 6,
        aggressive: 0,
        max_target: 6,
        ..SpellEntry::default()
    };
    let ents_c3 = [
        CombatEntity {
            id: 1300,
            pos: [2101.0, 2100.0],
            guild: 30,
            mouse_over: true,
            ..CombatEntity::default()
        },
        CombatEntity {
            id: 220,
            pos: [2102.0, 2100.0],
            guild: 40,
            mantua: 1,
            mouse_over: true,
            ..CombatEntity::default()
        },
    ];
    arena.rebuild_from_slice(&ents_c3, &attr);
    mob.current_score.mp = 2000;
    mob.class = 0;
    scene.short_skills[0] = 3;
    t += 10_000;
    let _ = auto_skill_use(
        &arena,
        &[],
        &mut caster,
        &mut scene,
        Some(0),
        [2095.0, 2095.0],
        t,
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

    // Insufficient MP on TargetType 0/5 in AutoSkill & SkillUse
    mob.current_score.mp = 0;
    t += 5_000;
    let _ = auto_skill_use(
        &arena,
        &[],
        &mut caster,
        &mut scene,
        Some(0),
        [2095.0, 2095.0],
        t,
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
    let _ = skill_use(
        &arena,
        &[],
        &mut caster,
        &mut scene,
        Some(0),
        [2095.0, 2095.0],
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
        false,
    );
    mob.current_score.mp = 2000;

    // Skill 29 party in SkillUse, Skill 85 insufficient coin, Skill 102 unlearned
    mob.class = 1;
    caster.party = true;
    scene.short_skills[0] = 29;
    t += 5_000;
    let _ = skill_use(
        &arena,
        &[220],
        &mut caster,
        &mut scene,
        Some(0),
        [2101.0, 2100.0],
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
        false,
    );

    mob.class = 3;
    scene.coin = 0;
    scene.short_skills[0] = 85;
    t += 5_000;
    let _ = skill_use(
        &arena,
        &[],
        &mut caster,
        &mut scene,
        Some(0),
        [2101.0, 2100.0],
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
        false,
    );

    mob.learned_skill = [0, 0];
    scene.short_skills[0] = 102;
    t += 5_000;
    let _ = skill_use(
        &arena,
        &[],
        &mut caster,
        &mut scene,
        Some(0),
        [2101.0, 2100.0],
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
        false,
    );
    mob.learned_skill = [0xFFFF_FFFF, 0xFFFF_FFFF];

    // Class3Rule with player at (2102, 2100) behind mob (2101, 2100)
    scene.pk_enabled = false;
    scene.castle_war = true;
    caster.mantua = 3;
    scene.mouse_over_idx = Some(0);
    t += 5_000;
    let _ = mob_attack(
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
        false,
    );

    // Hide, costume 4160, and safe-zone (2365, 3930) early-return gates
    mob.class = 2;
    caster.costume = 4160;
    scene.short_skills[0] = 64;
    let _ = auto_skill_use(
        &arena,
        &[],
        &mut caster,
        &mut scene,
        Some(0),
        [2101.0, 2100.0],
        t + 5_000,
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
    let _ = skill_use(
        &arena,
        &[],
        &mut caster,
        &mut scene,
        Some(0),
        [2101.0, 2100.0],
        t + 5_000,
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
    caster.costume = 0;
    caster.pos = [2365.0, 3930.0];
    let _ = auto_skill_use(
        &arena,
        &[],
        &mut caster,
        &mut scene,
        Some(0),
        [2366.0, 3930.0],
        t + 5_000,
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
    let _ = skill_use(
        &arena,
        &[],
        &mut caster,
        &mut scene,
        Some(0),
        [2366.0, 3930.0],
        t + 5_000,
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

    // AutoSkill Skill 27 on PK player + raw_sk > 104 wrap + hide=1 + class 44 head 219 + sk 79 wrong weapon
    caster.pos = [2100.0, 2100.0];
    spells[27] = SpellEntry {
        target_type: 1,
        mana_spent: 10,
        delay: 1,
        range: 5,
        aggressive: 1,
        max_target: 1,
        ..SpellEntry::default()
    };
    mob.class = 1;
    scene.pk_enabled = false;
    scene.castle_war = false;
    scene.short_skills[0] = 27;
    let _ = auto_skill_use(
        &arena,
        &[],
        &mut caster,
        &mut scene,
        Some(1),
        [2102.0, 2100.0],
        t + 15_000,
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

    caster.hide = 1;
    let _ = auto_skill_use(
        &arena,
        &[],
        &mut caster,
        &mut scene,
        Some(0),
        [2101.0, 2100.0],
        t + 20_000,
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
    caster.hide = 0;
    mob.class = 3;
    mob.equip[6].index = 100; // wtype 103 != 101 -> sk 79 early return
    scene.short_skills[0] = 79;
    let _ = auto_skill_use(
        &arena,
        &[],
        &mut caster,
        &mut scene,
        Some(0),
        [2101.0, 2100.0],
        t + 25_000,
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
    scene.short_skills[0] = -100; // (raw_sk as u8) > 104 wrap
    let _ = auto_skill_use(
        &arena,
        &[],
        &mut caster,
        &mut scene,
        Some(0),
        [2101.0, 2100.0],
        t + 30_000,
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
    let _ = skill_use(
        &arena,
        &[],
        &mut caster,
        &mut scene,
        Some(0),
        [2101.0, 2100.0],
        t + 35_000,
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
}
