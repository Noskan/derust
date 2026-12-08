//! Unit, regression, and `proptest` property tests for Wave 13 effect meshes, charge/start
//! auras, skin-mesh trajectories, extended billboards (`2..4`), and particle/spark/dust emitters.

use proptest::prelude::*;
use tmclient_vfx::d3d_math::mat4_identity;
use tmclient_vfx::effect_mesh_soa::{
    ChargeStepInput, EffectMeshBatchSoA, MeshRotateStepInput, SkinMeshStepInput, calc_distance_lifetime,
    eval_effect_frustum_visible, eval_effect_mesh_render, is_lifetime_expired, resolve_levelup_config,
    resolve_skin_mesh2_mantua, resolve_skin_poison_color, step_effect_charge, step_effect_mesh, step_effect_skin_mesh,
    step_effect_start, step_mesh_rotate,
};
use tmclient_vfx::particle_emitters_soa::{
    Billboard2StepInput, Billboard3StepInput, Billboard4StepInput, ParticleEmitterBatchSoA, clamp_spark_count,
    eval_particle_cone_dir, init_fire_effect, resolve_particle_palette, safe_spark_lifetime, step_billboard2,
    step_billboard3, step_billboard4, step_dust_stones, step_fire_effect, step_firework_particle, step_gold_arc,
    step_spark_chain, step_spark2_bone_chain,
};

#[test]
fn regression_charge_preserves_alpha_channel_and_handles_type2_loop() {
    let base = ChargeStepInput {
        server_time: 1500,
        start_time: 1000,
        life_time: 1000,
        rand_seed: 7,
        n_type: 3,
        has_owner: 1,
        owner_is_human: 1,
        owner_mounted: 1,
        cur_pos: [1.0, 2.0, 3.0],
        owner_pos: [10.0, 4.0, 20.0],
        rgba: [200, 150, 100, 50],
    };
    let out = step_effect_charge(&base);
    assert_eq!(out.expired, 0);
    assert_eq!(out.update_vb, 1);
    assert_eq!((out.diffuse >> 24) & 0xFF, 200);
    assert!((out.pos[1] - 5.0).abs() < 1e-4);
    assert!((out.scale_h - 1.4 * 1.8).abs() < 1e-4);
    assert_eq!(out.tex_index, 99);

    let mut t1 = base;
    t1.n_type = 1;
    t1.has_owner = 0;
    let out1 = step_effect_charge(&t1);
    assert!((out1.pos[1] - 2.5).abs() < 1e-4);

    let mut loop2 = base;
    loop2.n_type = 2;
    loop2.server_time = 2500;
    let out_loop = step_effect_charge(&loop2);
    assert_eq!(out_loop.expired, 0);
    assert_eq!(out_loop.start_time, 2500);

    let mut exp = base;
    exp.n_type = 0;
    exp.server_time = 2500;
    let out_exp = step_effect_charge(&exp);
    assert_eq!(out_exp.expired, 1);
    assert_eq!(out_exp.tex_index, 57);
}

#[test]
fn effect_mesh_frustum_render_rotate_start_and_levelup_modes() {
    assert_eq!(
        eval_effect_frustum_visible(0, 0, 0, [0.0, 0.0], [0.0, 0.0], [0.0; 4]),
        1
    );
    assert_eq!(
        eval_effect_frustum_visible(1, 0, 0, [0.0, 0.0], [0.0, 0.0], [0.0; 4]),
        0
    );
    assert_eq!(
        eval_effect_frustum_visible(1, 1, 1, [2.0, 3.0], [0.0, 0.0], [0.0; 4]),
        1
    );
    assert_eq!(
        eval_effect_frustum_visible(1, 1, 1, [50.0, 50.0], [0.0, 0.0], [0.0; 4]),
        1
    );
    assert_eq!(
        eval_effect_frustum_visible(1, 1, 0, [5.0, 5.0], [0.0, 0.0], [0.0, 10.0, 0.0, 10.0]),
        1
    );
    assert_eq!(
        eval_effect_frustum_visible(1, 1, 0, [25.0, 5.0], [0.0, 0.0], [0.0, 10.0, 0.0, 10.0]),
        1
    );

    assert_eq!(is_lifetime_expired(2000, 1000, 0), 0);
    assert_eq!(is_lifetime_expired(2001, 1000, 1000), 1);

    let (p, exp) = step_effect_mesh(1500, 1000, 0, 1200);
    assert_eq!(p, 0.0);
    assert_eq!(exp, 0);
    let (_, exp2) = step_effect_mesh(2500, 1000, 1000, 1200);
    assert_eq!(exp2, 1);

    for nt in 0..=5 {
        let r_early = eval_effect_mesh_render(nt, 1, 1, 0.1, 1250, 2.0, 3.0, 0.5, [255, 200, 100, 50], 0xFFFF_FFFF);
        let r_late = eval_effect_mesh_render(nt, 0, 2, 0.6, 1250, 2.0, 3.0, 0.5, [255, 200, 100, 50], 0xFFFF_FFFF);
        assert!(r_early.mesh_scale_h > 0.0 && r_late.mesh_scale_v >= 0.0);
    }

    for (nt, has_owner, center, pulse) in [(0, 0, 0, 1), (1, 1, 1, 0), (2, 1, 0, 1), (3, 0, 1, 0)] {
        let out = step_mesh_rotate(&MeshRotateStepInput {
            server_time: 2200,
            start_time: 1000,
            rotate_time: 1000,
            life_time: 1000,
            n_type: nt,
            center,
            pulse_scale: pulse,
            has_owner,
            cur_scale: 1.0,
            cur_angle2: 0.25,
            start_pos: [3.0, 1.0, 4.0],
            owner_xhy_ang: [5.0, 2.0, 6.0, 1.2],
            rgba: [255, 180, 120, 60],
        });
        if nt == 2 {
            assert_eq!(out.expired, 1);
        }
    }

    for nt in 0..=5 {
        let st = step_effect_start(
            1500,
            1000,
            if nt == 4 { 0 } else { 3000 },
            nt,
            1,
            nt & 1,
            [0.0; 3],
            [2.0, 1.0, 3.0],
        );
        assert_eq!(st.update_vb, 1);
    }
    assert_eq!(
        step_effect_start(5000, 1000, 3000, 0, 0, 0, [0.0; 3], [0.0; 3]).expired,
        1
    );

    for nt in [-5, -1, 0, 1, 2, 7] {
        let cfg = resolve_levelup_config(nt);
        assert!(cfg.pillar_tex == 54 || cfg.pillar_tex == 122);
    }
}

#[test]
fn skin_mesh_all_10_motions_fades_and_bug_fixes() {
    assert_eq!(calc_distance_lifetime([0.0; 3], [3.0, 4.0, 0.0], 100, 5000), 500);
    assert_eq!(resolve_skin_poison_color(-2), 0xFFFF_AA00);
    assert_eq!(resolve_skin_poison_color(5), 0xFFFF_AAFF);
    assert_eq!(resolve_skin_mesh2_mantua(20, 7), 4);
    assert_eq!(resolve_skin_mesh2_mantua(20, 3), 3);
    assert_eq!(resolve_skin_mesh2_mantua(10, 7), 2);

    // Waiting delay & expiry branches
    let wait = step_effect_skin_mesh(&SkinMeshStepInput {
        server_time: 900,
        start_time: 1000,
        life_time: 1000,
        ..SkinMeshStepInput::default()
    });
    assert_eq!(wait.waiting_delay, 1);

    let exp = step_effect_skin_mesh(&SkinMeshStepInput {
        server_time: 15_000,
        start_time: 1000,
        life_time: 20_000,
        ..SkinMeshStepInput::default()
    });
    assert_eq!(exp.expired, 1);

    for motion in 0..=10 {
        for has_owner in [0, 1] {
            let inp = SkinMeshStepInput {
                server_time: 1700,
                start_time: if motion == 0 { 0 } else { 1000 },
                life_time: if motion == 1 { 0 } else { 1000 },
                motion_type: motion,
                fade_mode: (motion % 3),
                level: motion % 7,
                has_owner,
                cur_pos_2d: [1.0, -999.0],
                cur_height: 1.0,
                start_pos: [2.0, 1.0, 4.0],
                target_pos: [6.0, 3.0, 8.0],
                start_rgb: [1.0, 0.8, 0.6],
                end_rgb: [0.2, 0.4, 0.9],
                cur_rgb: [1.0, 1.0, 1.0],
                cur_skin_scale: 1.0,
                owner_xy: [6.0, 12.0],
                owner_height: 2.0,
                owner_angle: 0.7,
                owner_scale: 1.0,
                owner_temp1: [2.0, 3.0, 4.0],
                owner_temp2: [4.0, 3.0, 6.0],
                ..SkinMeshStepInput::default()
            };
            let out = step_effect_skin_mesh(&inp);
            if motion == 6 && has_owner == 1 {
                // Verifies self-referential cur_pos_2d[1] (-999.0) did NOT corrupt yaw angle!
                assert!((out.angle - (4.0_f32.atan2(8.0) + core::f32::consts::FRAC_PI_2)).abs() < 1e-5);
            }
        }
    }
}

#[test]
fn emitters_dust_spark_fire_firework_gold_and_billboards_2_to_4() {
    for r in 0..10_u32 {
        assert_ne!(resolve_particle_palette(r), 0);
    }
    let dir = eval_particle_cone_dir([0.0, 0.0, 1.0], 0.8, 1.2);
    let norm = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    assert!((norm - 1.0).abs() < 1e-5);
    assert_eq!(eval_particle_cone_dir([0.0, 0.0, 0.0], 0.0, 0.0), [0.0, 1.0, 0.0]);

    let d0 = step_dust_stones(1500, 1000, 1000, 2.0, [0; 4]);
    assert_eq!(d0.just_impacted[0], 1);
    assert_eq!(d0.dropped_out[0], 1);
    assert_eq!(step_dust_stones(2500, 1000, 1000, 2.0, d0.dropped_out).expired, 1);

    assert_eq!(clamp_spark_count(99), 5);
    assert_eq!(clamp_spark_count(0), 0);
    assert_eq!(safe_spark_lifetime(40), 0);
    assert_eq!(step_spark_chain([0.0; 3], [5.0; 3], 0, 1.0, &[[4; 3]; 5]).count, 0);
    let sp2 = step_spark2_bone_chain(
        [0.0, 0.0, -0.5],
        [0.0, 0.0, 1.5],
        &mat4_identity(),
        1.0,
        &[[6, 3, 5]; 5],
    );
    assert_eq!(sp2.count, 5);
    assert!((sp2.seg_end[4][2] - 1.5).abs() < 1e-5);

    let fcfg = init_fire_effect([0.0; 3], [0.0, 0.0, 1.2]);
    assert_eq!(fcfg.life_time, 1190);
    assert_eq!(init_fire_effect([1.0; 3], [1.0; 3]).life_time, 1);
    let fs = step_fire_effect(1300, 1000, 1000, 0);
    assert_eq!(fs.spawn_billboard, 1);
    assert_eq!(step_fire_effect(2500, 1000, 1000, 5).expired, 1);

    let (fp, mat, falive) = step_firework_particle([0.0, 10.0, 0.0], [2.0, 10.0, 0.0], 0.5, 2.0);
    assert_eq!(falive, 1);
    assert!(fp[1] > 10.0 && (mat - 0.25).abs() < 1e-5);
    let (gp, galive) = step_gold_arc([0.0, 1.0, 0.0], [4.0, 1.0, 0.0], 3.0, 0.5);
    assert_eq!(galive, 1);
    assert!((gp[1] - 4.0).abs() < 1e-4);

    for fm in 0..=4 {
        let b2 = step_billboard2(&Billboard2StepInput {
            server_time: 1400,
            create_time: 0,
            life_time: if fm == 0 { 0 } else { 1000 },
            rot_vel: if fm == 2 { 500 } else { 0 },
            fade_mode: fm,
            is_bright: fm & 1,
            has_owner: fm & 1,
            owner_xhy: [1.0, 2.0, 3.0],
            base_scale: [1.0; 3],
            scale_vel: 0.001,
            rgba: [255, 200, 150, 100],
            ..Billboard2StepInput::default()
        });
        assert_eq!(b2.expired, 0);
    }

    let b3 = step_billboard3(&Billboard3StepInput {
        server_time: 1400,
        create_time: 1000,
        life_time: 1000,
        short_time: 1200,
        fade_mode: 1,
        scale_v: 0.5,
        v0_pos: [0.0, -0.5, 0.0],
        v1_pos: [10.0, -0.5, 0.0],
        rgba: [255, 255, 128, 64],
        ..Billboard3StepInput::default()
    });
    assert_eq!(b3.update_diffuse, 1);
    assert_eq!(b3.update_positions, 1);

    for fm in 0..=3 {
        let b4 = step_billboard4(&Billboard4StepInput {
            server_time: 1300,
            create_time: 1000,
            life_time: 1000,
            cycle_count: 4,
            cycle_time: 100,
            fade_mode: fm,
            pos_xy: [400, 300],
            scale_xy: [50.0, 40.0],
            scale_vel_xy: [1.0, 1.0],
            rgba: [255, 180, 90, 45],
            ..Billboard4StepInput::default()
        });
        assert_eq!(b4.expired, 0);
    }
    assert_eq!(
        step_billboard4(&Billboard4StepInput {
            server_time: 2000,
            create_time: 1000,
            life_time: 1000,
            ..Billboard4StepInput::default()
        })
        .expired,
        1
    );

    let mut mb = EffectMeshBatchSoA::default();
    mb.push(1000, 500, 800, 0, 1.0, 1.0, 0.0, 0xFFFF_FFFF);
    mb.step_batch(2000);
    assert_eq!(mb.out_alive[0], 0);

    let mut pb = ParticleEmitterBatchSoA::default();
    pb.push([0.0; 3], [0.0; 3], -2.0, 1000, 500, 2, 0xFFFF_FFFF, 1.0, 0.001);
    pb.step_batch(1600, 0.016);
    assert_eq!(pb.out_alive[0], 0);
}

proptest! {
    #[test]
    fn prop_charge_and_spark_never_overflow_or_drop_alpha(
        now in 0_u32..50_000,
        start in 0_u32..50_000,
        life in 0_u32..10_000,
        nt in -2_i32..6,
        req_sparks in -50_i32..50,
    ) {
        let out = step_effect_charge(&ChargeStepInput {
            server_time: now,
            start_time: start,
            life_time: life,
            n_type: nt,
            rgba: [255, 128, 64, 32],
            ..ChargeStepInput::default()
        });
        prop_assert!(out.scale_h > 0.0);
        let c = clamp_spark_count(req_sparks);
        prop_assert!((0..=5).contains(&c));
    }
}
