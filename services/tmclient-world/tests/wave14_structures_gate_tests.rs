//! Wave 14 unit and `proptest` tests for `structures_soa` and `structures_gate_tree`
//! (`TMHouse`, `TMGate`, `TMTree`, `TMShip`, `TMSun`).

use proptest::prelude::*;
use tmclient_world::{
    GATE_STATE_CLOSED, GATE_STATE_CLOSING, GATE_STATE_LOCKED, GATE_STATE_LOCKING, GATE_STATE_OPEN, GATE_STATE_OPENING,
    StructureBatchSoA, compute_house_dual_wheel_offsets, compute_ship_heading_and_bob, compute_windmill_angle,
    evaluate_house_roof_fade, evaluate_house_waterfall_timer, evaluate_sun_occlusion_and_alpha, evaluate_tree_frame,
    hit_test_gate_ray, resolve_gate_profile, resolve_house_water_index, resolve_tree_look, resolve_war_clan_tree_type,
    step_gate_interpolation, transition_gate_state,
};

#[test]
fn structures_house_waterfall_ship_and_sun_coverage() {
    for (t, w) in [
        (273, 280),
        (274, 281),
        (195, 196),
        (292, 293),
        (697, 698),
        (699, 700),
        (490, 491),
        (1520, 1521),
        (1526, 1527),
        (1535, 1536),
        (1695, 1696),
        (1665, 1666),
        (2005, 2006),
        (1993, 1994),
        (999, 280),
    ] {
        assert_eq!(resolve_house_water_index(t), w);
    }
    let (p1, p2) = compute_house_dual_wheel_offsets(0.5);
    assert!((p1[0].hypot(p1[1]) - 1.8).abs() < 1e-4 && (p2[0].hypot(p2[1]) - 1.8).abs() < 1e-4);
    assert!(!evaluate_house_roof_fade(0, true, [10.0, 10.0], [10.0, 10.0]).render_roof);
    assert!(evaluate_house_roof_fade(11, false, [10.0, 10.0], [12.0, 12.0]).alpha_blend);
    assert!(!evaluate_house_roof_fade(0, false, [10.0, 10.0], [30.0, 30.0]).alpha_blend);

    for obj in [273, 274, 195, 697, 699, 1520, 1993] {
        let tk = evaluate_house_waterfall_timer(
            2,
            obj,
            true,
            500,
            100,
            [10.0, 10.0],
            0.0,
            [10.0, 10.0],
            [10.0, 10.0],
            [0, 0],
        );
        assert_eq!(tk.next_last_particle, 500);
    }
    let tk3 = evaluate_house_waterfall_timer(
        3,
        2005,
        true,
        1000,
        100,
        [10.0, 10.0],
        0.0,
        [10.0, 10.0],
        [10.0, 10.0],
        [9, 28],
    );
    assert!(tk3.should_spawn && tk3.play_sound_id == 6 && tk3.y_offset == 0.0);
    let tk3_std = evaluate_house_waterfall_timer(
        3,
        490,
        true,
        500,
        100,
        [10.0, 10.0],
        0.0,
        [10.0, 10.0],
        [10.0, 10.0],
        [0, 0],
    );
    assert!(tk3_std.should_spawn && tk3_std.slot_max == 2);
    let tk3_cool = evaluate_house_waterfall_timer(
        3,
        1526,
        true,
        250,
        100,
        [10.0, 10.0],
        0.0,
        [50.0, 50.0],
        [50.0, 50.0],
        [1, 1],
    );
    assert!(!tk3_cool.should_spawn);
    let tk4 = evaluate_house_waterfall_timer(
        4,
        300,
        true,
        500,
        100,
        [10.0, 10.0],
        0.0,
        [10.0, 10.0],
        [11.0, 11.0],
        [0, 0],
    );
    assert_eq!(tk4.play_sound_id, 39);
    let tk4_far = evaluate_house_waterfall_timer(
        4,
        300,
        true,
        500,
        100,
        [10.0, 10.0],
        0.0,
        [10.0, 10.0],
        [30.0, 30.0],
        [0, 0],
    );
    assert_eq!(tk4_far.play_sound_id, 0);
    let tk_idle = evaluate_house_waterfall_timer(
        0,
        300,
        false,
        150,
        100,
        [10.0, 10.0],
        0.0,
        [10.0, 10.0],
        [10.0, 10.0],
        [0, 0],
    );
    assert!(!tk_idle.should_spawn && tk_idle.next_last_particle == 100);

    let (ca, ma, bob) = compute_ship_heading_and_bob([0.0, 0.0], [-1.0, -1.0], 3.0, 1000, 0.0);
    assert!((ca - ma).abs() <= 3.15 && bob.abs() <= 0.151);
    let (ca2, ma2, _) = compute_ship_heading_and_bob([0.0, 0.0], [1.0, -1.0], -3.0, 1000, 0.0);
    assert!((ca2 - ma2).abs() <= 3.15);
    assert!(!evaluate_sun_occlusion_and_alpha(false, 0, [100.0, 100.0, 1.2], [800, 600], 1.0).0);
    assert!(!evaluate_sun_occlusion_and_alpha(true, 0, [100.0, 100.0, 0.5], [800, 600], 1.0).0);
    let (vis, ivp, dir, a) = evaluate_sun_occlusion_and_alpha(false, 0, [400.0, 300.0, 0.5], [800, 600], 0.8);
    assert!(vis && ivp && (dir[1] - 0.56).abs() < 1e-5 && (a - 0.8).abs() < 1e-5);

    let mut batch = StructureBatchSoA::default();
    batch.step_batch(7, [50.0, 50.0]);
    assert!((batch.windmill_angles[0] - compute_windmill_angle(1000 + 7 * 131)).abs() < 1e-6);
}

#[test]
fn structures_gate_and_tree_full_branch_coverage() {
    assert!(resolve_gate_profile(-1, 121).is_none() && resolve_gate_profile(6500, 121).is_none());
    for mesh in [121, 136, 141, 989, 990, 991, 992, 148, 480, 1749, 2784, 999] {
        assert!(resolve_gate_profile(773, mesh).is_some());
        assert!(resolve_gate_profile(400, mesh).is_some());
    }
    assert!(resolve_gate_profile(800, 121).is_some());
    assert_eq!(
        transition_gate_state(GATE_STATE_OPEN, GATE_STATE_OPENING, 141, 500, 100),
        (GATE_STATE_OPEN, 100, false)
    );
    assert_eq!(
        transition_gate_state(GATE_STATE_CLOSED, GATE_STATE_CLOSING, 141, 500, 100),
        (GATE_STATE_CLOSED, 100, false)
    );
    assert_eq!(
        transition_gate_state(GATE_STATE_LOCKED, GATE_STATE_LOCKING, 141, 500, 100),
        (GATE_STATE_LOCKED, 100, false)
    );
    assert_eq!(
        transition_gate_state(GATE_STATE_CLOSED, GATE_STATE_OPENING, 141, 500, 100),
        (GATE_STATE_OPENING, 500, true)
    );

    assert!(
        step_gate_interpolation(
            GATE_STATE_OPENING,
            100,
            600,
            [10.0, 10.0],
            0.0,
            100,
            0,
            Some([12.0, 12.0])
        )
        .needs_mask_stamp
    );
    assert_eq!(
        step_gate_interpolation(GATE_STATE_OPENING, 100, 1200, [10.0, 10.0], 0.0, 100, 1, None).state,
        GATE_STATE_OPEN
    );
    assert_eq!(
        step_gate_interpolation(GATE_STATE_CLOSING, 100, 1200, [10.0, 10.0], 0.0, 100, 1, None).state,
        GATE_STATE_CLOSED
    );
    assert_eq!(
        step_gate_interpolation(GATE_STATE_CLOSING, 100, 500, [10.0, 10.0], 0.0, 100, 1, None).state,
        GATE_STATE_CLOSING
    );
    assert_eq!(
        step_gate_interpolation(GATE_STATE_LOCKING, 100, 1200, [10.0, 10.0], 0.0, 100, 1, None).state,
        GATE_STATE_LOCKED
    );
    assert_eq!(
        step_gate_interpolation(GATE_STATE_LOCKING, 100, 500, [10.0, 10.0], 0.0, 100, 1, None).state,
        GATE_STATE_LOCKING
    );
    assert!(
        step_gate_interpolation(
            GATE_STATE_OPEN,
            100,
            500,
            [10.0, 10.0],
            1.6,
            100,
            1,
            Some([100.0, 100.0])
        )
        .out_of_range
    );

    let gp_x = resolve_gate_profile(100, 121).unwrap();
    assert!(hit_test_gate_ray(
        &gp_x,
        GATE_STATE_LOCKED,
        [10.0, 0.0, 10.0],
        0.0,
        [10.0, 1.0, 5.0],
        [0.0, 0.0, 1.0]
    ));
    assert!(hit_test_gate_ray(
        &gp_x,
        GATE_STATE_LOCKED,
        [10.0, 0.0, 10.0],
        1.6,
        [5.0, 1.0, 10.0],
        [1.0, 0.0, 0.0]
    ));
    assert!(!hit_test_gate_ray(
        &gp_x,
        GATE_STATE_OPEN,
        [10.0, 0.0, 10.0],
        0.0,
        [10.0, 1.0, 5.0],
        [0.0, 0.0, 1.0]
    ));
    assert!(!hit_test_gate_ray(
        &gp_x,
        GATE_STATE_LOCKED,
        [10.0, 0.0, 10.0],
        0.0,
        [10.0, 1.0, 5.0],
        [0.0; 3]
    ));

    let tf_no = evaluate_tree_frame(365, 78, 32, 8, 1050, 1000, [0.5; 3], [0.5; 3], [0.2; 3]);
    assert!(!tf_no.spawn_leaf && tf_no.alpha_ref == 0xAA);
    let tf_yes = evaluate_tree_frame(365, 87, 16, 8, 2500, 1000, [0.5; 3], [0.5; 3], [0.2; 3]);
    assert!(tf_yes.spawn_leaf && tf_yes.alpha_ref == 0xFF && tf_yes.emissive_rgb == [1.0, 0.9, 0.9]);
    let tf_low = evaluate_tree_frame(342, 68, 16, 8, 2500, 1000, [0.5; 3], [0.5; 3], [0.2; 3]);
    assert_eq!(tf_low.alpha_ref, 0xFF);

    assert_eq!(resolve_tree_look(350, false), (0, 0, 0));
    for (t, sp) in [(342, false), (361, true), (361, false), (375, false), (359, true)] {
        assert!(resolve_tree_look(t, sp).0 > 0);
    }
    assert_eq!(resolve_war_clan_tree_type(false, 354, 7), None);
    assert_eq!(resolve_war_clan_tree_type(true, 354, 7), Some(378));
    assert_eq!(resolve_war_clan_tree_type(true, 378, 8), Some(377));
    assert_eq!(resolve_war_clan_tree_type(true, 377, 0), Some(354));
    assert_eq!(resolve_war_clan_tree_type(true, 342, 7), None);
}

proptest! {
    #[test]
    fn prop_gate_and_windmill_angles_remain_bounded(t in 0_u32..5_000_000, st in 1_u8..=6) {
        let wm = compute_windmill_angle(t);
        prop_assert!((0.0..=core::f32::consts::TAU + 1e-4).contains(&wm));
        let out = step_gate_interpolation(st, 1000, 1000_u32.wrapping_add(t % 2500), [0.0, 0.0], 0.0, 100, 0, None);
        prop_assert!((0.0..=core::f32::consts::FRAC_PI_2 + 1e-4).contains(&out.open_angle));
    }
}
