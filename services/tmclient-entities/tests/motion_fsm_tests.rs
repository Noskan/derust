//! Unit, latent-bug regression, and `proptest` property tests for `motion_fsm`
//! and `motion_post`.

use proptest::prelude::*;
use tmclient_entities::motion_fsm::{
    MOTION_ATTACK01, MOTION_ATTACK02, MOTION_ATTACK03, MOTION_ATTACK04, MOTION_ATTACK05, MOTION_ATTACK06,
    MOTION_HOLYTOUCH, MOTION_LEVELUP, MOTION_NONE, MOTION_RELAX, MOTION_RUN, MOTION_STAND01, MOTION_STAND02,
    MOTION_WALK, MotionPostInput, MotionRemapInput, compute_dynamic_walk_fps, compute_race_scale,
    resolve_head_ext_class, resolve_mantua_stand_anim, resolve_motion_remap, resolve_post_motion,
};

#[test]
fn latent_bug_skin31_attack_remap_does_not_dereference_enum_as_pointer() {
    // Regression for TMHuman_Animation.cpp:107-108:
    // `if (m_nSkinMeshType == 31 && (int)eMotion >= 4 && (int)eMotion <= 6) *(int*)eMotion += 3;`
    for (req, expected) in [
        (MOTION_ATTACK01, MOTION_ATTACK04),
        (MOTION_ATTACK02, MOTION_ATTACK05),
        (MOTION_ATTACK03, MOTION_ATTACK06),
        (MOTION_ATTACK04, MOTION_ATTACK04),
    ] {
        let out = resolve_motion_remap(&MotionRemapInput {
            requested_motion: req,
            requested_loop: 1,
            skin_mesh_type: 31,
            scale: 1.0,
            ..MotionRemapInput::default()
        })
        .expect("valid motion");
        assert_eq!(out.resolved_motion, expected);
        assert_eq!(out.is_human_branch, 0);
    }
}

#[test]
fn town_stand_downgrade_skin_remaps_and_mantua_foot_vs_mount() {
    let foot_town = resolve_motion_remap(&MotionRemapInput {
        requested_motion: MOTION_STAND02,
        is_in_town: 1,
        weapon_type_index: 0,
        mantua: 2,
        mount: 0,
        scale: 1.0,
        ..MotionRemapInput::default()
    })
    .unwrap();
    assert_eq!(foot_town.resolved_motion, MOTION_STAND01);
    assert_eq!(foot_town.clear_sliding, 1);
    assert_eq!(foot_town.pre_mantua_anim, 0);

    let mount_town_armed = resolve_motion_remap(&MotionRemapInput {
        requested_motion: MOTION_STAND02,
        is_in_town: 1,
        weapon_type_index: 3,
        mantua: 1,
        mount: 1,
        scale: 1.0,
        ..MotionRemapInput::default()
    })
    .unwrap();
    assert_eq!(mount_town_armed.resolved_motion, MOTION_STAND02);
    assert_eq!(mount_town_armed.pre_mantua_anim, 3);
    assert_eq!(mount_town_armed.skin_ani_slot, MOTION_STAND02 + 28);
    assert_eq!(resolve_mantua_stand_anim(0, 1), None);

    for skin in [3, 7, 25, 28] {
        for mot in [MOTION_HOLYTOUCH, MOTION_RELAX] {
            let r = resolve_motion_remap(&MotionRemapInput {
                requested_motion: mot,
                skin_mesh_type: skin,
                scale: 1.0,
                ..MotionRemapInput::default()
            })
            .unwrap();
            assert_eq!(r.resolved_motion, MOTION_LEVELUP);
        }
    }

    let s8 = resolve_motion_remap(&MotionRemapInput {
        requested_motion: MOTION_HOLYTOUCH,
        requested_loop: 1,
        skin_mesh_type: 8,
        scale: 1.0,
        ..MotionRemapInput::default()
    })
    .unwrap();
    assert_eq!((s8.resolved_motion, s8.resolved_loop), (MOTION_ATTACK01, 0));

    let c34 = resolve_motion_remap(&MotionRemapInput {
        requested_motion: MOTION_LEVELUP,
        class_id: 34,
        scale: 1.0,
        ..MotionRemapInput::default()
    })
    .unwrap();
    assert_eq!(c34.resolved_motion, MOTION_STAND02);

    let s21 = resolve_motion_remap(&MotionRemapInput {
        requested_motion: MOTION_WALK,
        skin_mesh_type: 21,
        face_mesh: 2,
        scale: 1.0,
        ..MotionRemapInput::default()
    })
    .unwrap();
    assert_eq!(s21.resolved_motion, MOTION_RUN);

    let s24 = resolve_motion_remap(&MotionRemapInput {
        requested_motion: MOTION_WALK,
        skin_mesh_type: 24,
        is_party: 1,
        scale: 1.0,
        ..MotionRemapInput::default()
    })
    .unwrap();
    assert_eq!(s24.resolved_motion, MOTION_RUN);

    let s20 = resolve_motion_remap(&MotionRemapInput {
        requested_motion: MOTION_RUN,
        skin_mesh_type: 20,
        face_mesh: 4,
        helm_mesh: 1,
        max_speed: 6.0,
        scale: 1.0,
        ..MotionRemapInput::default()
    })
    .unwrap();
    assert_eq!(s20.resolved_motion, MOTION_WALK);
    assert_eq!(s20.has_pre_fps, 1);

    assert_eq!(
        resolve_motion_remap(&MotionRemapInput {
            requested_motion: MOTION_NONE,
            ..MotionRemapInput::default()
        }),
        None
    );
}

#[test]
fn race_scale_walk_fps_underflow_and_post_motion_rules() {
    assert!((compute_race_scale(25, 2.0, 100) - 2.6).abs() < 1e-5);
    assert!((compute_race_scale(12, 2.0, 100) - 2.0).abs() < 1e-5);
    assert_eq!(compute_race_scale(25, f32::NAN, 100), 0.0);

    assert_eq!(compute_dynamic_walk_fps(10.0, 1.5), 18);
    assert_eq!(compute_dynamic_walk_fps(34.0, 1.0), 1);
    assert_eq!(compute_dynamic_walk_fps(99.0, 2.0), 1);
    assert_eq!(compute_dynamic_walk_fps(5.0, -1.0), 1);
    assert_eq!(compute_dynamic_walk_fps(f32::NAN, 1.0), 1);

    assert_eq!(resolve_head_ext_class(21, 0), Some(2));
    assert_eq!(resolve_head_ext_class(8, 1), Some(2));
    assert_eq!(resolve_head_ext_class(-9, 0), None);
    assert_eq!(resolve_head_ext_class(21, 3), None);

    let atk = resolve_post_motion(&MotionPostInput {
        resolved_motion: MOTION_ATTACK01,
        skin_mesh_type: 0,
        weapon_type_l: 101,
        base_table_speed: 40,
        mount: 1,
        freeze: 1,
        double_attack: 1,
        is_human_branch: 1,
        ..MotionPostInput::default()
    });
    assert_eq!(
        (atk.skin_fps, atk.update_sword_swing, atk.reset_motion_count),
        (23, 1, 0)
    );
    assert!((atk.sword_effect_len_mult - 1.2).abs() < 1e-6);

    let lvl = resolve_post_motion(&MotionPostInput {
        resolved_motion: MOTION_LEVELUP,
        skin_mesh_type: 2,
        weapon_type_index: 4,
        mount_skin_mesh_type: 31,
        base_table_speed: 20,
        table_sound_14: 177,
        face_mesh: 6,
        mount: 1,
        is_focused: 1,
        is_human_branch: 1,
        ..MotionPostInput::default()
    });
    assert_eq!(
        (lvl.skin_fps, lvl.primary_sound_id, lvl.secondary_sound_id),
        (32, 279, 225)
    );
}

proptest! {
    #[test]
    fn prop_motion_fsm_and_walk_fps_never_underflow_or_oob(
        req_motion in -10_i32..40,
        skin in -5_i32..70,
        class_id in 0_i32..70,
        max_speed in -50.0_f32..150.0,
        scale in -2.0_f32..5.0,
        head in -20_i16..60,
        face in -2_i16..20,
        mount in -1_i8..3,
        mantua in -1_i8..5,
    ) {
        let fps = compute_dynamic_walk_fps(max_speed, scale);
        prop_assert!(fps >= 1);

        let rscale = compute_race_scale(25, scale, head);
        prop_assert!(rscale >= 0.0 && rscale.is_finite());

        let inp = MotionRemapInput {
            requested_motion: req_motion,
            requested_loop: 1,
            class_id,
            skin_mesh_type: skin,
            weapon_type_index: 0,
            mount_skin_mesh_type: 31,
            max_speed,
            scale,
            head_index: head,
            face_mesh: face,
            helm_mesh: 1,
            mount_mesh0: 7,
            is_in_town: 1,
            is_party: 1,
            mantua,
            mount,
        };
        if let Some(rm) = resolve_motion_remap(&inp) {
            prop_assert!((0..28).contains(&rm.resolved_motion));
            prop_assert!((0..56).contains(&rm.skin_ani_slot));
            if rm.ext_class >= 0 {
                prop_assert!((0..4).contains(&rm.ext_class));
                prop_assert!((0..2).contains(&skin));
            }
            let post = resolve_post_motion(&MotionPostInput {
                resolved_motion: rm.resolved_motion,
                class_id,
                skin_mesh_type: skin,
                max_speed,
                scale,
                mount_scale: 1.0,
                base_table_speed: 25,
                mount_table_speed: 25,
                face_mesh: face,
                mantua,
                mount,
                is_human_branch: rm.is_human_branch,
                ..MotionPostInput::default()
            });
            prop_assert!(post.skin_fps >= 1);
        }
    }
}
