//! Wave 8 Frente A (`sky_cycle`, `weather_soa`, `sea_soa`, and `workload`) unit, latent-bug
//! regression, and `proptest` A/B equivalence suite.

#![forbid(unsafe_code)]

use proptest::prelude::*;
use tmclient_world::workload::{WorldWorkloadCorpus, WorldWorkspaceArena, run_seed};
use tmclient_world::{
    ATTR_MAP_BYTES, ATTR_ROOF_MASK, MOON_BASE_OFFSET, RAIN_PARTICLE_COUNT, RainSoA, RainSplashSpawn, RainStepParams,
    SCENE_TYPE_DEMO, SCENE_TYPE_FIELD, SCENE_TYPE_SELCHAR, SCENE_TYPE_SELECT_SERVER, SEA_OUTSIDE_HEIGHT, SKY_FOG_LIST,
    SNOW_PARTICLE_COUNT, STAR_COLOR_PALETTE, SeaRect, SeaVertexAoS, SkyFrameInput, SnowSoA, SnowStepParams,
    compute_rain_splash_y, compute_snow_diffuse, compute_star_dome_y, compute_sun_direction, compute_sun_flare_quad,
    evaluate_sky_frame, init_sea_grid_indices, init_sea_grid_vertices, is_fog_sea_zone, is_roof_blocked,
    resolve_weather_transition, sea_wave_height_at, sky_slot_from_state, sky_slot_from_texture,
    step_sea_vertices_scalar, step_sea_vertices_soa,
};

#[test]
fn sky_cycle_oob_texture_bug_fix_dungeons_transitions_and_water() {
    // Regression: legacy TMSky::m_nTextureIndex starts at 0; (0 - 67) = -67 OOB read on m_dwR/m_LightVal
    assert_eq!(sky_slot_from_texture(0), 0);
    assert_eq!(sky_slot_from_texture(-999), 0);
    assert_eq!(sky_slot_from_texture(70), 3);
    assert_eq!(sky_slot_from_texture(500), 3);
    assert_eq!(sky_slot_from_state(-13), 3);
    assert_eq!(sky_slot_from_state(19), 3);

    let out_oob = evaluate_sky_frame(&SkyFrameInput {
        state: 11,
        tex_index: 0,
        mesh_tex0: -5,
        change_time: 2000,
        server_time: 500,
        ..SkyFrameInput::default()
    });
    assert_ne!(out_oob.vertex_diffuse, 0);

    // Dungeon 1 sub-zones (including fixed cy in 27..=28 branch)
    for (d1_pos, expected_fog_idx) in [
        ([18.0 * 128.0 + 4.0, 30.0 * 128.0 + 4.0], 1usize),
        ([19.0 * 128.0 + 4.0, 30.0 * 128.0 + 4.0], 0usize),
        ([31.0 * 128.0 + 4.0, 31.0 * 128.0 + 4.0], 2usize),
        ([29.0 * 128.0 + 4.0, 27.0 * 128.0 + 4.0], 3usize),
        ([0.0, 0.0], 4usize),
    ] {
        let out = evaluate_sky_frame(&SkyFrameInput {
            dungeon: 1,
            dungeon1_pos: d1_pos,
            ..SkyFrameInput::default()
        });
        assert_eq!([out.fog_start, out.fog_end], SKY_FOG_LIST[expected_fog_idx]);
        assert_eq!(out.sun_hide, 1);
    }

    // Dungeon 2 & Dungeon 5
    let d2_a = evaluate_sky_frame(&SkyFrameInput {
        dungeon: 2,
        focus_pos: [13.0 * 128.0 + 8.0, 28.0 * 128.0 + 8.0],
        ..SkyFrameInput::default()
    });
    assert_eq!([d2_a.fog_start, d2_a.fog_end], SKY_FOG_LIST[6]);
    let d2_b = evaluate_sky_frame(&SkyFrameInput {
        dungeon: 2,
        ..SkyFrameInput::default()
    });
    assert_eq!([d2_b.fog_start, d2_b.fog_end], SKY_FOG_LIST[5]);
    let d5 = evaluate_sky_frame(&SkyFrameInput {
        dungeon: 5,
        ..SkyFrameInput::default()
    });
    assert_eq!([d5.fog_start, d5.fog_end], SKY_FOG_LIST[4]);

    // Overworld scene modes (DEMO, SELCHAR, SELECT_SERVER, Kefra ice zone, pitch <= -0.5)
    let demo = evaluate_sky_frame(&SkyFrameInput {
        scene_type: SCENE_TYPE_DEMO,
        ..SkyFrameInput::default()
    });
    assert_eq!(demo.fog_start, SKY_FOG_LIST[10][0] + 5.0);
    let sel = evaluate_sky_frame(&SkyFrameInput {
        scene_type: SCENE_TYPE_SELCHAR,
        cur_fog_enabled: 1,
        ..SkyFrameInput::default()
    });
    assert_eq!(sel.fog_enabled, 0);
    let _srv = evaluate_sky_frame(&SkyFrameInput {
        scene_type: SCENE_TYPE_SELECT_SERVER,
        ..SkyFrameInput::default()
    });
    let kefra = evaluate_sky_frame(&SkyFrameInput {
        scene_type: SCENE_TYPE_FIELD,
        focus_pos: [29.0 * 128.0 + 10.0, 22.0 * 128.0 + 10.0],
        ..SkyFrameInput::default()
    });
    assert_eq!(kefra.clip_far, 90.0);
    assert_eq!(kefra.sun_hide, 1);

    // Dawn (10 -> 67), overcast fade (11 -> 68), night (13 -> 70), completion, water, voodoo, sight
    let dawn = evaluate_sky_frame(&SkyFrameInput {
        state: 10,
        tex_index: 67,
        mesh_tex0: 70,
        mesh_tex1: 1,
        change_time: 2000,
        server_time: 500,
        cam_vertical_angle: -0.7,
        cam_sight_length: 18.0,
        voodoo: true,
        ..SkyFrameInput::default()
    });
    assert!(dawn.moon0_color.is_some());
    assert_eq!(dawn.vertex_diffuse, 0xFFFF_FFFF);
    assert!(dawn.step_night_billboards);

    let dusk_fade = evaluate_sky_frame(&SkyFrameInput {
        state: 12,
        tex_index: 69,
        mesh_tex0: 67,
        change_time: 2000,
        server_time: 1000,
        ..SkyFrameInput::default()
    });
    assert!(!dusk_fade.point_lights_enabled);
    assert!((dusk_fade.sun_def_size - 0.5).abs() < 1e-5);

    for st in 0..=3 {
        let uw = evaluate_sky_frame(&SkyFrameInput {
            state: st,
            cam_in_water: true,
            change_time: 2000,
            server_time: 5000,
            ..SkyFrameInput::default()
        });
        assert_eq!((uw.fog_start, uw.fog_end), (1.0, 10.0));
    }

    let tr0 = resolve_weather_transition(3, 70, 70, 0, 2, 1234);
    assert_eq!((tr0.state, tr0.mesh_tex0), (2, 69));
    let tr1 = resolve_weather_transition(2, 69, 69, 0, 13, 2000);
    assert_eq!((tr1.mesh_tex0, tr1.tex_index), (69, 70));

    // Star dome, moon offset, and sun flare quads
    assert!((compute_star_dome_y(0.0, 0.0) - 0.5).abs() < 1e-6);
    assert_eq!(MOON_BASE_OFFSET, [-15.0, 7.5, 4.5]);
    assert_eq!(STAR_COLOR_PALETTE.len(), 5);
    assert_eq!(compute_sun_direction(0.5)[0], -1.0);
    for idx in 0..13 {
        let q = compute_sun_flare_quad(idx, 1.0, [800, 600], [200.0, 150.0], 0.8);
        assert!(q.half_extent > 0.0);
    }
}

#[test]
fn sea_rain_and_snow_soa_kernels_and_latent_bug_regressions() {
    // Sea bounds guards & mesh generation
    let mut verts = vec![SeaVertexAoS::default(); 25];
    assert_eq!(init_sea_grid_vertices(-1, 4, &mut verts), 0);
    assert_eq!(init_sea_grid_vertices(10, 10, &mut verts), 0);
    assert_eq!(init_sea_grid_vertices(4, 4, &mut verts), 25);

    let mut indices = vec![0u16; 96];
    assert_eq!(init_sea_grid_indices(0, 4, &mut indices), 0);
    assert_eq!(init_sea_grid_indices(4, 4, &mut indices[..10]), 0);
    assert_eq!(init_sea_grid_indices(300, 300, &mut indices), 0); // u16 overflow guard
    assert_eq!(init_sea_grid_indices(4, 4, &mut indices), 96);

    let rect = SeaRect {
        left: 10,
        top: 20,
        right: 50,
        bottom: 60,
        height: 4.0,
        wave_delta: 0.0,
    };
    assert!(sea_wave_height_at(rect, 25.0, 30.0, 1500) > -1.0);
    assert_eq!(sea_wave_height_at(rect, 50.0, 30.0, 1500), SEA_OUTSIDE_HEIGHT);
    assert!(is_fog_sea_zone(29.0 * 128.0 + 1.0, 23.0 * 128.0 + 1.0));

    // Oversized sea grid (>128 cols) gracefully falls back to scalar without panic
    let mut wide_a = vec![SeaVertexAoS::default(); 132 * 3];
    let mut wide_b = wide_a.clone();
    assert_eq!(step_sea_vertices_soa(131, 2, [0.0, 0.0], 1, 900, &mut wide_a), 396);
    assert_eq!(step_sea_vertices_scalar(131, 2, [0.0, 0.0], 1, 900, &mut wide_b), 396);
    assert_eq!(wide_a, wide_b);

    // Rain OOB g_pAttribute regression near negative/4096 borders + splash height
    let mut attr = vec![0u8; ATTR_MAP_BYTES];
    attr[0] = ATTR_ROOF_MASK; // fallback cell (0, 0) is roofed
    attr[10 * 1024 + 10] = 0; // cell (10, 10) -> world (40..44) is open sky
    assert!(is_roof_blocked(&attr, -20.0, -20.0));
    assert!(is_roof_blocked(&attr, 9000.0, 9000.0));
    assert!(!is_roof_blocked(&[0u8; 16], 10.0, 10.0));

    assert!((compute_rain_splash_y(127, None) - 0.25).abs() < 1e-6);
    assert!((compute_rain_splash_y(20, Some(10.0)) - 1.275).abs() < 1e-5);

    let mut rain = RainSoA::default();
    let rands: Vec<u32> = (0..300_u32).map(|k| k * 5).collect(); // % 5 == 0 triggers splash
    rain.init_from_rands(&rands[..200]);
    let mut splashes = [RainSplashSpawn::default(); RAIN_PARTICLE_COUNT];
    let (sc, consumed) = rain.step_batch(
        &RainStepParams {
            server_time: 1000,
            old_server_time: 0,
            cam_x: 42.0,
            cam_y: 42.0,
            cam_height: 20.0,
            has_focused_obj: true,
        },
        Some(&attr),
        &rands,
        &mut splashes,
    );
    assert!(sc > 0 && consumed == RAIN_PARTICLE_COUNT * 3);
    let mut rvis = [0u8; RAIN_PARTICLE_COUNT];
    rain.eval_visibility([-500.0, -500.0], Some(&attr), &mut rvis);
    assert!(rvis.iter().all(|&v| v == 0));

    // Snow signed-char overflow regression & SoA render preparation
    assert_eq!(compute_snow_diffuse(8.0, 2.0), 0x9090_9090);
    assert_eq!(compute_snow_diffuse(15.0, 2.0), 0xAAAA_AAAA);
    assert_eq!(compute_snow_diffuse(1.0, 2.0), 0x0000_0000);

    let mut snow = SnowSoA::default();
    let srands: Vec<u32> = (0..900_u32).map(|k| k.wrapping_mul(17)).collect();
    snow.init_from_rands(&srands[..800]);
    let used = snow.step_batch(
        &SnowStepParams {
            server_time: 500,
            old_server_time: 0,
            cam_x: 42.0,
            cam_y: 42.0,
            cam_height: 15.0,
            can_respawn: true,
        },
        &srands,
    );
    assert_eq!(used, SNOW_PARTICLE_COUNT * 3);
    let mut svis = [0u8; SNOW_PARTICLE_COUNT];
    let mut sdiff = [0u32; SNOW_PARTICLE_COUNT];
    snow.prepare_render(15.0, Some(&attr), &mut svis, &mut sdiff);
    assert!(svis.contains(&1));
}

#[test]
fn cli_binary_and_real_corpus_loader_execute_cleanly() {
    let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let glob = manifest
        .parent()
        .and_then(|p| p.parent())
        .map(|r| r.join("data").join("global"));
    let corpus = WorldWorkloadCorpus::load_or_synthetic(glob.as_deref());
    let mut arena = WorldWorkspaceArena::default();
    let (d0, _) = run_seed(0, &corpus, &mut arena, false);
    assert_ne!(d0, 0);

    let bin = env!("CARGO_BIN_EXE_tmclient-world-cli");
    let out_p = std::process::Command::new(bin)
        .args(["--parity", "--mode", "soa", "--seeds", "2", "--synthetic"])
        .output()
        .expect("run tmclient-world-cli --parity");
    assert!(out_p.status.success());
    assert!(String::from_utf8_lossy(&out_p.stdout).contains("master="));

    let out_b = std::process::Command::new(bin)
        .args(["--bench", "--scalar", "--seeds", "2", "--iters", "1"])
        .output()
        .expect("run tmclient-world-cli --bench");
    assert!(out_b.status.success());
    assert!(String::from_utf8_lossy(&out_b.stdout).contains("wall_ms="));
}

proptest! {
    #[test]
    fn sea_soa_matches_scalar_2d_loop_bit_for_bit(
        gx in 1i32..36,
        gy in 1i32..36,
        fog_zone in any::<bool>(),
        dungeon in 0i32..6,
        server_time in 0u32..250_000,
    ) {
        let n = ((gx + 1) * (gy + 1)) as usize;
        let mut v_soa = vec![SeaVertexAoS::default(); n];
        let mut v_scl = vec![SeaVertexAoS::default(); n];
        init_sea_grid_vertices(gx, gy, &mut v_soa);
        init_sea_grid_vertices(gx, gy, &mut v_scl);
        let pos = if fog_zone { [28.0 * 128.0 + 16.0, 22.0 * 128.0 + 16.0] } else { [2100.0, 2100.0] };
        step_sea_vertices_soa(gx, gy, pos, dungeon, server_time, &mut v_soa);
        step_sea_vertices_scalar(gx, gy, pos, dungeon, server_time, &mut v_scl);
        prop_assert_eq!(v_soa, v_scl);
    }

    #[test]
    fn workload_seed_parity_holds(seed in 0u32..50) {
        let corpus = WorldWorkloadCorpus::build_synthetic();
        let mut arena_a = WorldWorkspaceArena::default();
        let mut arena_b = WorldWorkspaceArena::default();
        let (d_scl, f_scl) = run_seed(seed, &corpus, &mut arena_a, true);
        let (d_soa, f_soa) = run_seed(seed, &corpus, &mut arena_b, false);
        prop_assert_eq!(d_scl, d_soa);
        prop_assert!((f_scl - f_soa).abs() < 1e-2);
    }
}
