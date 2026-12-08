//! Unit, latent-bug regression, and `proptest` tests for Wave 12
//! `human_auras` and `human_lifecycle`.

use proptest::prelude::*;
use tmclient_entities::human_auras::{
    EyeFireSetupInput, MonsterBreathInput, RefineAuraInput, clamp_bone_slot, guard_mount_rider_motion,
    guard_skill_effect_index, resolve_eye_fire_setup, resolve_monster_breath, resolve_refine_aura,
};
use tmclient_entities::human_lifecycle::{
    HumanFrameStepInput, clamp_route_pair, compute_char_height_scale, compute_minimap_pos, human_pick_size,
    is_merchant_entity, resolve_chaos_name_color, resolve_human_shade_spec, should_enable_mantua, split_summon_name,
    step_human_frame_move,
};

#[test]
fn refine_auras_cover_plus9_to_plus15_anct_dye_tencolor_mount_and_godcos() {
    let hidden = resolve_refine_aura(&RefineAuraInput {
        sanc_level: 15,
        god_cos: 1,
        is_shadow_or_hidden: 1,
        ..RefineAuraInput::default()
    });
    assert_eq!(
        (hidden.effect_tex_index, hidden.enable_multi_tex, hidden.glow_argb),
        (-1, 0, 0)
    );

    let plain = resolve_refine_aura(&RefineAuraInput::default());
    assert_eq!((plain.effect_tex_index, plain.glow_argb), (-1, 0));
    let god_plain = resolve_refine_aura(&RefineAuraInput {
        god_cos: 1,
        ..Default::default()
    });
    assert_eq!((god_plain.effect_tex_index, god_plain.glow_argb), (-1, 0xFFFF_D700));

    for (sanc, is_mnt, exp_tex) in [
        (3_u8, 0_u8, 236),
        (8, 0, 241),
        (9, 0, 242),
        (10, 0, 243),
        (12, 0, 245),
        (14, 0, 456),
        (15, 0, 456),
        (9, 1, 449),
        (15, 1, 456),
    ] {
        let out = resolve_refine_aura(&RefineAuraInput {
            sanc_level: sanc,
            is_mount: is_mnt,
            ..RefineAuraInput::default()
        });
        assert_eq!((out.effect_tex_index, out.enable_multi_tex), (exp_tex, 1));
    }

    assert_eq!(
        resolve_refine_aura(&RefineAuraInput {
            legend_type: 4,
            ..Default::default()
        })
        .effect_tex_index,
        179
    );
    for (leg, base) in [
        (5_u8, 153),
        (6, 166),
        (7, 246),
        (8, 260),
        (9, 153),
        (10, 166),
        (11, 246),
        (12, 440),
    ] {
        let out = resolve_refine_aura(&RefineAuraInput {
            sanc_level: 10,
            legend_type: leg,
            ..RefineAuraInput::default()
        });
        assert_eq!(out.effect_tex_index, base + 10);
    }
    let dye = resolve_refine_aura(&RefineAuraInput {
        sanc_level: 11,
        legend_type: 5,
        color_effect: 124,
        god_cos: 1,
        ..RefineAuraInput::default()
    });
    assert_eq!(
        (dye.effective_legend, dye.effect_tex_index, dye.glow_argb),
        (124, 435, 0xFFFF_D700)
    );
}

#[test]
fn latent_bug_human_effects_bounds_and_ice_golem_emitters() {
    assert_eq!(
        (clamp_bone_slot(-99), clamp_bone_slot(10), clamp_bone_slot(11)),
        (0, 10, 10)
    );
    assert_eq!(guard_skill_effect_index(-1), None);
    assert_eq!(guard_skill_effect_index(0), Some(0));
    assert_eq!(guard_skill_effect_index(247), Some(247));
    assert_eq!(guard_skill_effect_index(248), None);
    assert_eq!((guard_mount_rider_motion(40), guard_mount_rider_motion(-50)), (55, 0));

    let magma = resolve_monster_breath(&MonsterBreathInput {
        class_id: 32,
        scale: 1.0,
        face_mesh: 1,
        face_skin: 0,
        ..Default::default()
    });
    let ice = resolve_monster_breath(&MonsterBreathInput {
        class_id: 32,
        scale: 1.0,
        face_mesh: 1,
        face_skin: 2,
        ..Default::default()
    });
    assert_eq!(
        (magma.tex_index, magma.interval_ms, magma.particle_count),
        (119, 500, 6)
    );
    assert_eq!(
        (ice.tex_index, ice.interval_ms, ice.vel_y, ice.particle_count),
        (152, 600, -1.0, 6)
    );

    assert_eq!(
        resolve_monster_breath(&MonsterBreathInput {
            class_id: 16,
            face_mesh: 6,
            ..Default::default()
        })
        .particle_count,
        7
    );
    assert_eq!(
        resolve_monster_breath(&MonsterBreathInput {
            class_id: 16,
            face_skin: 1,
            ..Default::default()
        })
        .particle_count,
        1
    );
    for (fps, exp_ms) in [(5.0_f32, 1000_u32), (15.0, 600), (25.0, 300), (60.0, 100)] {
        assert_eq!(
            resolve_monster_breath(&MonsterBreathInput {
                class_id: 23,
                device_fps: fps,
                ..Default::default()
            })
            .interval_ms,
            exp_ms
        );
    }
    assert_eq!(
        resolve_monster_breath(&MonsterBreathInput {
            class_id: 25,
            face_mesh: 12,
            ..Default::default()
        })
        .spawn_crater,
        1
    );
    assert_eq!(
        resolve_monster_breath(&MonsterBreathInput {
            costume: 4161,
            ..Default::default()
        })
        .bone_base_slot,
        10
    );
    assert_eq!(resolve_monster_breath(&MonsterBreathInput::default()).particle_count, 0);

    for inp in [
        EyeFireSetupInput {
            class_id: 36,
            helm_mesh: 10,
            ..Default::default()
        },
        EyeFireSetupInput {
            class_id: 36,
            helm_mesh: 11,
            ..Default::default()
        },
        EyeFireSetupInput {
            class_id: 37,
            ..Default::default()
        },
        EyeFireSetupInput {
            class_id: 38,
            mantua: 1,
            left_mesh: 930,
            ..Default::default()
        },
        EyeFireSetupInput {
            class_id: 16,
            face_skin: 1,
            ..Default::default()
        },
        EyeFireSetupInput {
            class_id: 39,
            ..Default::default()
        },
        EyeFireSetupInput {
            class_id: 32,
            face_mesh: 2,
            ..Default::default()
        },
        EyeFireSetupInput {
            class_id: 33,
            face_mesh: 1,
            dungeon_mode: 2,
            ..Default::default()
        },
        EyeFireSetupInput {
            class_id: 34,
            ..Default::default()
        },
        EyeFireSetupInput {
            class_id: 23,
            ..Default::default()
        },
        EyeFireSetupInput {
            class_id: 21,
            face_mesh: 10,
            ..Default::default()
        },
        EyeFireSetupInput {
            class_id: 29,
            face_mesh: 1,
            ..Default::default()
        },
    ] {
        assert_ne!(resolve_eye_fire_setup(&inp).active_mask, 0);
    }
}

#[test]
fn human_lifecycle_route_oob_fix_mantua_precedence_and_frame_move() {
    assert_eq!(clamp_route_pair(47, 47), (47, 47, false));
    assert_eq!(clamp_route_pair(46, 47), (46, 47, true));
    assert_eq!(clamp_route_pair(-5, 10), (0, 1, true));

    assert!(!should_enable_mantua(0, 1) && !should_enable_mantua(0, 8));
    assert!(should_enable_mantua(1, 0) && should_enable_mantua(1, 8) && !should_enable_mantua(1, 20));
    assert_eq!(human_pick_size(-1, false), [0.0, 0.0]);
    assert_eq!(human_pick_size(55, false), [1.0, 1.0]);
    assert_eq!(human_pick_size(55, true), [0.449, 0.449]);
    assert_eq!(split_summon_name(b"Condor^Player\0"), Some(&b"Condor"[..]));
    assert_eq!(split_summon_name(b"PlainMob\0"), None);

    for (skin, helm, mnt, exp) in [
        (0, 0, 0, Some((3, 4))),
        (0, 0, 1, Some((5, 4))),
        (6, 0, 0, Some((3, 4))),
        (7, 0, 0, Some((4, 4))),
        (11, 0, 0, Some((6, 4))),
        (12, 0, 0, Some((2, 4))),
        (20, 0, 0, Some((6, 4))),
        (20, 2, 0, None),
        (34, 0, 0, Some((8, 4))),
        (37, 0, 0, Some((2, 203))),
        (38, 0, 0, Some((5, 4))),
    ] {
        assert_eq!(resolve_human_shade_spec(skin, helm, mnt), exp);
    }

    assert!(is_merchant_entity(3, 0) && is_merchant_entity(0, 55) && !is_merchant_entity(0, 10));
    assert!((compute_char_height_scale(10, false, 800.0, 100) - ((500.0 / 4000.0 + 1.0) * 0.9)).abs() < 1e-6);
    assert!((compute_char_height_scale(2000, false, 400.0, 100) - ((400.0 / 2000.0 + 1.0) * 0.9)).abs() < 1e-6);
    assert!(compute_minimap_pos([100.0, 100.0], [90.0, 105.0], 0.5)[0].is_finite());

    let expired = step_human_frame_move(&HumanFrameStepInput {
        server_time_ms: 25_000,
        dead_time_ms: 10_000,
        will_die: 1,
        ..Default::default()
    });
    assert_eq!(expired.corpse_expired, 1);

    let step = step_human_frame_move(&HumanFrameStepInput {
        server_time_ms: 12_500,
        start_move_time_ms: 12_000,
        move_to_time_ms: 12_400,
        dead_time_ms: 10_000,
        char_id: 1500,
        class_id: 44,
        skin_mesh_type: 24,
        motion: 4,
        max_route_index: 5,
        will_die: 1,
        scene_type: 2,
        max_speed: 4.0,
        scale: 1.0,
        current_angle: 0.0,
        want_angle: 1.0,
        move_to_angle: 0.2,
        turn_delta_angle: 0.8,
        current_height: 0.0,
        ground_curr_h: 3.0,
        ground_next_h: 5.0,
        route_curr: [10.0, 2070.0],
        route_next: [12.0, 2072.0],
        die_flag: 1,
        same_height: 1,
        forced_rotation: 1,
        is_party: 1,
        start_tile: [10, 2070],
        target_tile: [12, 2072],
        ..Default::default()
    });
    assert_eq!((step.is_moving, step.angle_changed), (1, 1));
    assert!(step.die_sink_height < 0.0);
}

proptest! {
    #[test]
    fn prop_auras_and_lifecycle_never_panic_or_exceed_bounds(
        sanc in 0_u8..30,
        leg in 0_u8..=255,
        col_eff in 0_u8..=255,
        chaos in 0_u8..=255,
        skin in -20_i32..140,
        raw_route in -10_i32..80,
        max_route in -10_i32..80,
    ) {
        let aura = resolve_refine_aura(&RefineAuraInput {
            sanc_level: sanc,
            legend_type: leg,
            color_effect: col_eff,
            ..Default::default()
        });
        prop_assert!(aura.effective_sanc <= 15);
        let style = resolve_chaos_name_color(chaos, 42);
        prop_assert_eq!(style.color_argb & 0xFF00_0000, 0xFF00_0000);
        let pick = human_pick_size(skin, skin == 55);
        prop_assert!(pick[0] >= 0.0 && pick[1] >= 0.0);
        let (r0, r1, _) = clamp_route_pair(raw_route, max_route);
        prop_assert!((0..48).contains(&r0) && (0..48).contains(&r1));
    }
}
