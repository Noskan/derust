//! Unit, regression, and `proptest` property tests for all 22 Wave 13 melee, shield,
//! projectile, AoE, portal, and buff skill kernels (`skills_melee_magic` & `skills_aoe_buffs`).

use proptest::prelude::*;
use tmclient_vfx::skills_aoe_buffs::{
    Wave13SkillBatchSoA, resolve_cure_counts, resolve_explosion2_fire_spec, resolve_fps_particle_count,
    resolve_haste_config, resolve_holy_touch_config, resolve_poison_billboard_scale, resolve_skill_fire_init,
    resolve_speed_up_config, resolve_town_portal_color, step_explosion2_ring, step_skill_fire, step_sp_change,
    step_town_portal,
};
use tmclient_vfx::skills_melee_magic::{
    DoubleSwingStepInput, MagicShieldStepInput, QUAD_PILLAR_XZ, resolve_double_swing_config,
    resolve_magic_shield_spawn_pos, resolve_thunder_bolt_colors, step_double_swing, step_freeze_blade, step_ice_spear,
    step_judgement_expired, step_luster_furnish, step_magic_shield, step_skill_bash, step_skill_snow_noop,
    step_slow_slash,
};
use tmclient_vfx::workload::{VfxWorkspaceArena, run_seed, run_wave13_seed};

#[test]
fn regression_magic_shield_spawn_z_uses_owner_y_not_self_zero() {
    let pos = resolve_magic_shield_spawn_pos(1, [212.5, 409.75], 3.25);
    assert_eq!(pos, [212.5, 3.25, 409.75]);
    assert_eq!(
        resolve_magic_shield_spawn_pos(0, [212.5, 409.75], 3.25),
        [0.0, 0.0, 0.0]
    );

    for nt in 0..=4 {
        let out = step_magic_shield(&MagicShieldStepInput {
            server_time: 1500,
            start_time: 1000,
            visible_time: 1000,
            n_type: nt,
            has_owner: 1,
            owner_pos: [10.0, 2.0, 30.0],
            rgba: [200, 150, 100, 50],
            ..MagicShieldStepInput::default()
        });
        assert_eq!(out.hide_now, 0);
        if nt == 4 {
            assert_eq!(out.mesh_idx1, 501);
            assert!(((out.diffuse >> 24) & 0xFF) > 0);
        } else {
            assert_eq!(out.mesh_idx1, 704);
        }
    }
    let hidden = step_magic_shield(&MagicShieldStepInput {
        server_time: 2500,
        start_time: 1000,
        visible_time: 1000,
        ..MagicShieldStepInput::default()
    });
    assert_eq!(hidden.hide_now, 1);
}

#[test]
fn regression_double_swing_and_explosion2_guard_out_of_range_levels() {
    for lv in -3..=8 {
        let cfg = resolve_double_swing_config([0.0, 1.0, 0.0], [10.0, 1.0, 0.0], lv);
        assert_eq!(cfg.has_lightmap, u8::from((0..=4).contains(&lv)));
    }
    let ds = step_double_swing(&DoubleSwingStepInput {
        server_time: 1300,
        start_time: 1000,
        life_time: 1000,
        old_time: 1000,
        level: 2,
        has_owner: 1,
        start_pos: [0.0, 1.0, 0.0],
        target_pos: [5.0, 1.0, 5.0],
        owner_xhy: [6.0, 1.0, 8.0],
    });
    assert_eq!(ds.expired, 0);
    assert_eq!(ds.spawn_trail, 1);

    // Level 4 phoenix terminates cleanly at progress > 0.5
    let ds_lv4 = step_double_swing(&DoubleSwingStepInput {
        server_time: 1600,
        start_time: 1000,
        life_time: 1000,
        level: 4,
        ..DoubleSwingStepInput::default()
    });
    assert_eq!(ds_lv4.expired, 1);

    for nt in -2..=6 {
        let spec = resolve_explosion2_fire_spec(nt, 0x1234_5678);
        assert_eq!(spec.valid, u8::from((0..=2).contains(&nt)));
    }
    let ring = step_explosion2_ring(1400, 1000, 800, 1000, 180, 4.0, [10.0, 20.0]);
    assert_eq!(ring.emit_ring, 1);
    assert!((ring.ring_xz[0][0] - 12.0).abs() < 1e-5);
    assert_eq!(
        step_explosion2_ring(2000, 1000, 800, 1000, 180, 4.0, [0.0; 2]).expired,
        1
    );
}

#[test]
fn remaining_melee_projectile_and_aoe_buff_skills_cover_all_modes() {
    assert_eq!(QUAD_PILLAR_XZ.len(), 4);
    assert_eq!(step_judgement_expired(1400, 1000, 300), 0);
    assert_eq!(step_judgement_expired(1700, 1000, 300), 1);

    assert_eq!(step_freeze_blade(900, 1000, 2000, 0, 0, 10).waiting_delay, 1);
    assert_eq!(step_freeze_blade(3100, 1000, 2000, 0, 0, 10).expired, 1);
    let fb_early = step_freeze_blade(1050, 1000, 2000, 3, 0, 12);
    let fb_late = step_freeze_blade(2850, 1000, 2000, 3, 0, 12);
    assert_eq!(fb_early.update_scale_v, 1);
    assert_eq!(fb_late.update_scale_v, 1);

    let sp = step_ice_spear(1300, 1000, 1000, 1, [0.0; 3], [5.0; 3], [10.0, 2.0, 10.0]);
    assert_eq!(sp.expired, 0);
    assert_eq!(
        step_ice_spear(2100, 1000, 1000, 0, [0.0; 3], [5.0; 3], [0.0; 3]).expired,
        1
    );

    for nt in 0..=2 {
        let sl = step_slow_slash(1600, 1000, 2000, 1000, nt, 0, [0.0; 3], [0.0; 3], [10.0; 3], [0.0; 3]);
        assert_eq!(sl.emit_now, 1);
    }
    assert_eq!(
        step_slow_slash(
            1200,
            1000,
            2000,
            1000,
            0,
            1,
            [0.0; 3],
            [0.0; 3],
            [10.0; 3],
            [1.0, 2.0, 3.0]
        )
        .emit_now,
        0
    );
    assert_eq!(
        step_slow_slash(3500, 1000, 2000, 1000, 0, 0, [0.0; 3], [0.0; 3], [10.0; 3], [0.0; 3]).expired,
        1
    );

    assert_eq!(resolve_thunder_bolt_colors(-5)[0], 0xFF77_AAAA);
    assert_eq!(resolve_thunder_bolt_colors(99)[0], 0xFF00_FF77);

    let (_, b_emit, b_exp) = step_skill_bash(1300, 1000, 700, 1000, [5.0, 1.0, 8.0], 2, 1);
    assert_eq!((b_emit, b_exp), (1, 0));
    assert_eq!(step_skill_bash(1800, 1000, 700, 1000, [0.0; 3], 0, 0).2, 1);

    let (lp, lexp) = step_luster_furnish(2000, 1000, 2000, [0.0, 0.0, 0.0], [10.0, 4.0, 6.0]);
    assert_eq!(lexp, 0);
    assert!((lp[0] - 5.0).abs() < 1e-5);
    assert_eq!(step_luster_furnish(3500, 1000, 2000, [0.0; 3], [1.0; 3]).1, 1);
    assert_eq!(step_skill_snow_noop(1234), 0);

    for nt in 0..=9 {
        let (lt, _, _) = resolve_skill_fire_init(nt);
        assert!(lt >= 100);
        let sf = step_skill_fire(100_000 + lt / 2, 100_000, lt, 0, nt, 8.0 + (nt as f32) * 4.0);
        if nt <= 8 {
            assert_eq!(sf.emit_now, 1);
        }
    }
    assert_eq!(step_skill_fire(1001, 1000, 2400, 0, 0, 60.0).early_wait, 1);
    assert_eq!(step_skill_fire(4000, 1000, 2400, 0, 0, 60.0).expired, 1);

    let sp0 = step_sp_change(2200, 1000, 2000, 0, 0.5, 0);
    assert_eq!(sp0.spawn_burst_type0, 1);
    let sp1 = step_sp_change(1200, 1000, 1500, 1, 0.0, 0);
    assert_eq!(sp1.spawn_stream_type1, 1);
    assert_eq!(step_sp_change(3500, 1000, 2000, 0, 0.0, 1).expired, 1);

    for nt in 0..=3 {
        assert_ne!(resolve_town_portal_color(nt), 0);
        let tp = step_town_portal(1500, 1000, 1000, 1000, nt, [255, 128, 64]);
        assert_eq!(tp.spawn_ring, 1);
    }
    assert_eq!(step_town_portal(2500, 1000, 1000, 1000, 0, [255; 3]).expired, 1);

    for nt in -1..=6 {
        let _ = resolve_holy_touch_config(nt);
        let (hc, htex, _) = resolve_haste_config(nt);
        assert!(hc != 0 && htex > 0);
        let (_, _, snd) = resolve_speed_up_config(nt);
        assert!(snd == 154 || snd == 166);
    }
    for fps in [5.0, 15.0, 24.0, 28.0, 60.0] {
        let (pc, bc) = resolve_cure_counts(fps);
        assert!(pc >= 2 && bc >= 2);
        assert!(resolve_fps_particle_count(fps, 12, 8, 5, 2) >= 2);
    }
    assert!(resolve_poison_billboard_scale(0, 3) < resolve_poison_billboard_scale(1, 3));

    let mut sb = Wave13SkillBatchSoA::default();
    sb.push(1, 4, 1000, 1000, [0.0; 3], [5.0; 3], 0xFFFF_FFFF);
    sb.step_batch(1700);
    assert_eq!(sb.out_alive[0], 0);
}

#[test]
fn wave13_hundred_seed_scalar_vs_soa_parity_is_bit_exact() {
    let mut arena = VfxWorkspaceArena::new();
    for s in 0..100_u32 {
        let (ds, fs) = run_wave13_seed(s, &mut arena, true);
        let (dv, fv) = run_wave13_seed(s, &mut arena, false);
        assert_eq!(ds, dv, "Wave 13 digest mismatch at seed {s}");
        assert!((fs - fv).abs() < 1e-9, "Wave 13 fsum mismatch at seed {s}");
    }
    let (cs, cfs) = run_seed(13, &mut arena, true);
    let (cv, cfv) = run_seed(13, &mut arena, false);
    assert_eq!(cs, cv);
    assert!((cfs - cfv).abs() < 1e-9);
}

proptest! {
    #[test]
    fn prop_wave13_skills_never_panic_on_extreme_levels_or_timestamps(
        now in 0_u32..100_000,
        start in 0_u32..100_000,
        life in 0_u32..20_000,
        level in -20_i32..20,
    ) {
        let ds_cfg = resolve_double_swing_config([0.0; 3], [4.0, 1.0, 3.0], level);
        prop_assert_eq!(ds_cfg.has_lightmap, u8::from((0..=4).contains(&level)));
        let ex_spec = resolve_explosion2_fire_spec(level, 0xFF00_FF00);
        prop_assert_eq!(ex_spec.valid, u8::from((0..=2).contains(&level)));
        let _ = step_town_portal(now, start, life, start, level, [255, 200, 100]);
        let _ = step_sp_change(now, start, life, level, 0.5, level & 1);
    }
}
