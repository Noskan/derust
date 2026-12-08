//! Branch-completeness tests for `auto_hunt_soa`, `game_auto_loop`, `mauto_attack`,
//! `attack_impact`, `pkt_wire`, and `pkt_items`.

#![forbid(unsafe_code)]

use tmclient_combat::packets::{AttackPacket, MoveStopState, OPCODE_ATTACK_TWO};
use tmclient_common::effects::{EF_MOUNTHP, EF_RANGE, EF_WTYPE};
use tmclient_common::types::{
    BonusEffect, HeightGridInfo, Item, ItemListEntry, MAX_CARRY, MAX_EQUIP, MAX_ITEMLIST, Mob, SpellEntry, StaticEffect,
};
use tmclient_scene::attack_impact::{
    TargetHpState, apply_area_damage_hp, apply_area_heal_hp, apply_direct_damage_hp, apply_direct_heal_hp,
    clamp_post_attack_req_hp_mp, finalize_target_hp_bounds,
};
use tmclient_scene::auto_hunt_soa::{
    AutoHuntAction, AutoHuntContext, AutoHuntState, FLAG_CASTLE_ZONE, FLAG_PARTY, FLAG_PK_ZONE, FLAG_SHADOW,
    FLAG_SUMMONS, VisibleArenaSoA, VisibleHumanEntity, step_game_auto_upkeep,
};
use tmclient_scene::game_auto_loop::step_game_auto_full;
use tmclient_scene::human_affects::AffectEntry;
use tmclient_scene::human_route::IVec2;
use tmclient_scene::item_look_soa::LookTableView;
use tmclient_scene::mauto_attack::{MAutoOutcome, evaluate_mauto_attack, resolve_ranged_weapon_skill};
use tmclient_scene::pkt_items::apply_packet_sell_backing;
use tmclient_scene::pkt_wire::{DecodedAttackPacket, compute_boss_big_hp, decode_attack_wire};

#[test]
fn game_auto_upkeep_magical_mode_and_ranged_pvp_piercing_branches() {
    let mut items = vec![ItemListEntry::default(); MAX_ITEMLIST];
    items[2365].effects[0] = StaticEffect {
        effect: i16::from(EF_MOUNTHP),
        value: 1000,
    };
    items[860].effects[0] = StaticEffect {
        effect: i16::from(EF_WTYPE),
        value: 103,
    };
    items[860].effects[1] = StaticEffect {
        effect: i16::from(EF_RANGE),
        value: 5,
    };
    let spells = vec![SpellEntry::default(); 248];
    let grid = HeightGridInfo {
        pos_x: 2000,
        pos_y: 2000,
        width: 64,
        height: 64,
    };
    let flat = vec![0i8; 64 * 64];

    let mut mob = Mob {
        class: 3,
        ..Mob::default()
    };
    mob.learned_skill[0] = 0x2020_0040;
    mob.equip[6].index = 860;
    mob.equip[14].index = 2365;
    mob.equip[14].effects[0] = BonusEffect::from_svalue(500);
    mob.current_score.hp = 1000;
    mob.current_score.max_hp = 5000;
    mob.current_score.mp = 500;
    mob.current_score.max_mp = 5000;

    let mut short_skills = [-1i8; 20];
    short_skills[0] = 64;
    short_skills[1] = 58;
    let skill_times = [0u32; 248];
    let affects = [AffectEntry::default(); 32];

    for (wt, mesh) in [
        (101, 10),
        (102, 871),
        (102, 872),
        (103, 873),
        (103, 874),
        (103, 876),
        (103, 877),
        (103, 892),
        (103, 907),
        (103, 908),
        (103, 909),
        (103, 37),
        (103, 767),
        (103, 2814),
        (104, 878),
        (104, 879),
    ] {
        items[860].index_mesh = mesh;
        items[860].effects[0].value = wt;
        let ctx = AutoHuntContext {
            my_id: 100,
            scene_id: 3,
            my_x: 2010,
            my_y: 2010,
            last_send_target: IVec2 { x: 2010, y: 2010 },
            move_stop: MoveStopState {
                next_x: 2010,
                next_y: 2010,
                ..MoveStopState::default()
            },
            my_mantua: 1,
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
            castle_war: true,
            war_guild: 10,
            shift_held: false,
            server_time: 3000,
            short_skills: &short_skills,
            skill_last_time: &skill_times,
            my_affects: &affects,
            mob: &mob,
            look_table: LookTableView::Aos(&items),
            spells: &spells,
            height_grid: grid,
            height_buf: &flat,
            tick_cache: None,
        };
        let _ = resolve_ranged_weapon_skill(&ctx);
    }

    let mut ctx = AutoHuntContext {
        my_id: 100,
        scene_id: 3,
        my_x: 2010,
        my_y: 2010,
        last_send_target: IVec2 { x: 2010, y: 2010 },
        move_stop: MoveStopState::default(),
        my_mantua: 1,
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
        castle_war: true,
        war_guild: 10,
        shift_held: false,
        server_time: 3000,
        short_skills: &short_skills,
        skill_last_time: &skill_times,
        my_affects: &affects,
        mob: &mob,
        look_table: LookTableView::Aos(&items),
        spells: &spells,
        height_grid: grid,
        height_buf: &flat,
        tick_cache: None,
    };
    let mut st = AutoHuntState {
        game_auto_mode: 1,
        hp_pct_threshold: 80,
        mount_pct_threshold: 80,
        skill_belt_switch: 9,
        ..AutoHuntState::default()
    };
    assert_eq!(
        step_game_auto_upkeep(&mut st, &ctx, false, false),
        Some(AutoHuntAction::FeedMount)
    );
    st.mount_pct_threshold = 0;
    assert_eq!(
        step_game_auto_upkeep(&mut st, &ctx, false, false),
        Some(AutoHuntAction::UseHpPotion)
    );

    ctx.server_time = 3001;
    assert_eq!(
        step_game_auto_upkeep(&mut st, &ctx, false, false),
        Some(AutoHuntAction::CastBuffSlot(0))
    );

    let no_skills = [-1i8; 20];
    ctx.short_skills = &no_skills;
    let ents = [
        VisibleHumanEntity {
            id: 1200,
            x: 2017,
            y: 2010,
            class_id: 10,
            head_index: 100,
            guild: 0,
            mantua: 0,
            flags: 0,
        },
        VisibleHumanEntity {
            id: 250,
            x: 2014,
            y: 2010,
            class_id: 1,
            head_index: 1,
            guild: 20,
            mantua: 4,
            flags: FLAG_PK_ZONE | FLAG_CASTLE_ZONE,
        },
        VisibleHumanEntity {
            id: 251,
            x: 2014,
            y: 2010,
            class_id: 1,
            head_index: 1,
            guild: 10,
            mantua: 2,
            flags: FLAG_PK_ZONE | FLAG_PARTY,
        },
        VisibleHumanEntity {
            id: 1300,
            x: 2013,
            y: 2010,
            class_id: 66,
            head_index: 100,
            guild: 99,
            mantua: 0,
            flags: FLAG_SHADOW | FLAG_SUMMONS,
        },
    ];
    let mut soa = VisibleArenaSoA::default();
    soa.load_from_slice(&ents);

    assert!(matches!(
        step_game_auto_full(&mut st, &ctx, None, &ents, |_, _, _| 0, false),
        AutoHuntAction::MoveTowards { target_id: 1200, .. }
    ));
    st.auto_target_id = 0;
    assert!(matches!(
        step_game_auto_full(&mut st, &ctx, Some(&soa), &ents, |_, _, _| 0, false),
        AutoHuntAction::MoveTowards { target_id: 1200, .. }
    ));

    let close_tgt = VisibleHumanEntity {
        id: 1205,
        x: 2013,
        y: 2010,
        class_id: 10,
        head_index: 100,
        guild: 0,
        mantua: 0,
        flags: 0,
    };
    assert!(matches!(
        evaluate_mauto_attack(&mut st, &ctx, &close_tgt, None, &ents, true, false),
        MAutoOutcome::Attacked { .. }
    ));

    st.game_auto_mode = 2;
    st.auto_target_id = 1200;
    let _ = step_game_auto_full(&mut st, &ctx, None, &ents, |_, _, allow| i32::from(allow), false);

    let ap = AttackPacket::new(OPCODE_ATTACK_TWO, 100, 2010, 2010, 10);
    assert_eq!(DecodedAttackPacket::from_attack_packet(&ap).target_count, 2);
    assert!(decode_attack_wire(&[0, 0, 0, 0, 0xFF, 0xFF, 0, 0]).is_none());
    assert!(decode_attack_wire(&ap.to_wire_bytes(80)[..70]).is_none());
    let _ = compute_boss_big_hp((15u16 << 12) | 1937, 30_000, 30_000, true);

    let (mut eq, mut ca, mut coin) = ([Item::empty(); MAX_EQUIP], [Item::empty(); MAX_CARRY], 0);
    assert!(
        apply_packet_sell_backing(
            LookTableView::Aos(&items),
            99,
            1,
            2,
            0,
            0,
            1,
            0,
            &mut eq,
            &mut ca,
            &mut coin
        )
        .is_none()
    );
    assert!(
        apply_packet_sell_backing(
            LookTableView::Aos(&items),
            1,
            1,
            2,
            0,
            0,
            2,
            0,
            &mut eq,
            &mut ca,
            &mut coin
        )
        .is_none()
    );

    let mut boss = TargetHpState {
        hp: 100,
        max_hp: 1000,
        mp: 100,
        max_mp: 1000,
        big_hp: 500,
        max_big_hp: 1000,
        damage_rate: 2,
    };
    let (mut rhp, mut rmp) = (100u16, 100u32);
    apply_direct_heal_hp(&mut boss, true, true, -100, &mut rhp, true);
    apply_direct_heal_hp(&mut boss, true, false, 500, &mut rhp, true);
    boss.big_hp = 500;
    apply_direct_damage_hp(&mut boss, true, true, 100, 100, 0, &mut rhp, &mut rmp, false);
    apply_direct_damage_hp(&mut boss, true, false, 2_000_000, 1500, 10, &mut rhp, &mut rmp, false);
    apply_area_heal_hp(&mut boss, true, true, -50, &mut rhp);
    apply_area_damage_hp(&mut boss, true, true, 50, &mut rhp, false);
    apply_area_damage_hp(&mut boss, true, false, 500, &mut rhp, true);
    finalize_target_hp_bounds(&mut boss, true, &mut rhp);
    let _ = clamp_post_attack_req_hp_mp(false, false, true, 0, 100, 50, 100, 50, &mut rhp, &mut rmp);
}
