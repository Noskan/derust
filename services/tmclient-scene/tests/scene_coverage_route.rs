//! Branch-completeness tests for `workload`, `human_get_route`, and `human_move`.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

use tmclient_combat::packets::MoveStopState;
use tmclient_common::types::HeightGridInfo;
use tmclient_scene::human_get_route::{GetRouteState, plan_get_route};
use tmclient_scene::human_move::{ActionMovePacket, HumanMoveState, apply_packet_move};
use tmclient_scene::human_route::{IVec2, Vec2f};
use tmclient_scene::workload::{Wave5Assets, Wave5Rig, run_seed};

fn ensure_wave5_client_layer(repo_root: &Path) -> PathBuf {
    let local_layer = repo_root.join("build/migration-wave5/client-layer");
    if std::env::var_os("DERUST_FORCE_CI_ASSETS").is_none() && local_layer.join("ItemList.bin").exists() {
        return local_layer;
    }
    let tmp_layer = std::env::temp_dir().join("derust_wave5_ci_layer");
    if !tmp_layer.join("ItemList.bin").exists() {
        let status = Command::new("python3")
            .current_dir(repo_root)
            .env("PYTHONUTF8", "1")
            .args([
                "tools/global_client_data.py",
                "build",
                "data/global",
                tmp_layer.to_str().expect("utf8 tmp_layer"),
                "--status-url",
                "http://127.0.0.1/serv00.htm",
                "--ip",
                "127.0.0.1",
            ])
            .status()
            .expect("spawn python3 tools/global_client_data.py");
        assert!(status.success(), "global_client_data.py build failed");
    }
    tmp_layer
}

#[test]
fn workload_scalar_and_soa_match_across_seeds_and_modes() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root");
    let assets_dir_buf = ensure_wave5_client_layer(repo_root);
    let assets_dir = assets_dir_buf.as_path();
    let hm_a = assets_dir.join("Env/HeightMap.dat");
    let hm_b = repo_root.join("data/global/HeightMap.dat");
    let hm_path = if hm_a.exists() { hm_a.as_path() } else { hm_b.as_path() };
    assert!(assets_dir.join("ItemList.bin").exists() && hm_path.exists());
    let mut assets = Wave5Assets::load(assets_dir, hm_path).expect("load real Wave5Assets");
    for compat in [false, true] {
        let mut rig_sc = Wave5Rig::default();
        let mut rig_soa = Wave5Rig::default();
        for seed in 0..24u32 {
            let (d_sc, f_sc) = run_seed(seed, &mut rig_sc, &mut assets, true, compat);
            let (d_soa, f_soa) = run_seed(seed, &mut rig_soa, &mut assets, false, compat);
            assert_eq!(d_sc, d_soa, "scalar vs SoA digest mismatch on seed={seed}");
            assert!((f_sc - f_soa).abs() <= 1e-9);
        }
    }
}

#[test]
fn get_route_and_packet_move_cover_stationary_cliffs_cooldowns_and_remote_splice() {
    let grid = HeightGridInfo {
        pos_x: 2000,
        pos_y: 2000,
        width: 128,
        height: 128,
    };
    let mut hmap = vec![0i8; 128 * 128];
    for dy in 78..83 {
        for dx in 78..86 {
            hmap[dy * 128 + dx] = if (dx + dy) % 2 == 0 { 60 } else { -60 };
        }
    }

    let mut mst = HumanMoveState {
        is_dead: true,
        ..HumanMoveState::default()
    };
    let mut ms = MoveStopState::default();
    let pkt0 = ActionMovePacket {
        pos_x: 2010,
        pos_y: 2010,
        effect: 0,
        speed: 0,
        route: [0u8; 24],
        target_x: 2010,
        target_y: 2010,
    };
    assert!(apply_packet_move(&mut mst, &pkt0, grid, &hmap, &mut ms, false).is_none());

    mst.is_dead = false;
    mst.is_my_human = true;
    mst.progress_rate = 0.8;
    mst.route_table.fill(Vec2f { x: 2010.5, y: 2010.5 });
    let mut r_step = [0u8; 24];
    r_step[..2].copy_from_slice(b"66");
    let pkt_direct = ActionMovePacket {
        pos_x: 2010,
        pos_y: 2010,
        effect: 2,
        speed: 0,
        route: r_step,
        target_x: 2012,
        target_y: 2010,
    };
    assert!(apply_packet_move(&mut mst, &pkt_direct, grid, &hmap, &mut ms, false).is_some());

    let pkt_blocked = ActionMovePacket {
        pos_x: 2080,
        pos_y: 2080,
        effect: 0,
        speed: 4,
        route: r_step,
        target_x: 2085,
        target_y: 2080,
    };
    assert!(apply_packet_move(&mut mst, &pkt_blocked, grid, &hmap, &mut ms, false).is_none());

    hmap[20 * 128 + 23] = 50;
    mst.is_my_human = false;
    mst.only_move = 0;
    mst.route_table.fill(Vec2f { x: 2020.5, y: 2020.5 });
    let pkt_remote = ActionMovePacket {
        pos_x: 2024,
        pos_y: 2020,
        effect: 0,
        speed: 5,
        route: r_step,
        target_x: 2026,
        target_y: 2020,
    };
    let _ = apply_packet_move(&mut mst, &pkt_remote, grid, &hmap, &mut ms, false);

    let (mut rb, mut rt) = ([0u8; 48], [Vec2f { x: 2010.5, y: 2010.5 }; 48]);
    let (mut last_send, mut lms, mut old_t, mut my_next, mut stop_op) =
        (IVec2::default(), 0i8, 4950u32, IVec2::default(), 0u16);
    let mut gr = GetRouteState {
        entity_id: 100,
        is_my_human: true,
        scene_type: 3,
        pos: Vec2f { x: 2010.5, y: 2010.5 },
        max_speed: 4.0,
        my_human_speed: 4,
        progress_rate: 0.7,
        last_route_index: 0,
        route_bytes: &mut rb,
        route_table: &mut rt,
        cur_target_pos: IVec2::default(),
        last_send_target_pos: &mut last_send,
        last_move_stop: &mut lms,
        old_move_packet_time: &mut old_t,
        vec_my_next: &mut my_next,
        move_stop: &mut ms,
        last_stop_opcode: &mut stop_op,
    };
    assert!(
        plan_get_route(
            &mut gr,
            IVec2 { x: 2012, y: 2010 },
            0,
            5000,
            true,
            grid,
            &hmap,
            &[],
            |_, _| 0,
            false
        )
        .wire_packet
        .is_none()
    );
    assert!(
        plan_get_route(
            &mut gr,
            IVec2 { x: 2012, y: 2010 },
            0,
            5000,
            false,
            grid,
            &hmap,
            &[],
            |_, _| 0,
            false
        )
        .wire_packet
        .is_none()
    );
    let stop_out = plan_get_route(
        &mut gr,
        IVec2 { x: 2010, y: 2010 },
        1,
        7000,
        false,
        grid,
        &hmap,
        &[],
        |_, _| 0,
        false,
    );
    assert!(stop_out.scene_action_event.is_some() && stop_out.wire_packet.is_some());

    *gr.last_send_target_pos = IVec2::default();
    let _ = plan_get_route(
        &mut gr,
        IVec2 { x: 2018, y: 2010 },
        1,
        9000,
        false,
        grid,
        &hmap,
        &[],
        |gx, _| if gx > 2010 { 80 } else { 0 },
        false,
    );
    *gr.last_send_target_pos = IVec2 { x: 2005, y: 2005 };
    let _ = plan_get_route(
        &mut gr,
        IVec2 { x: 2015, y: 2010 },
        1,
        11_000,
        false,
        grid,
        &hmap,
        &[],
        |gx, _| if gx == 2005 { 0 } else { 100 },
        false,
    );
    // Moving stop (`b_stop = 1`) + duplicate `b_stop = 1` throttle + non-player entity branch:
    *gr.last_send_target_pos = IVec2::default();
    *gr.last_move_stop = 0;
    let mv_stop = plan_get_route(
        &mut gr,
        IVec2 { x: 2016, y: 2012 },
        1,
        15_000,
        false,
        grid,
        &hmap,
        &[],
        |_, _| 0,
        false,
    );
    assert!(mv_stop.wire_packet.is_some() && mv_stop.self_action_event.is_some());
    let dup_stop = plan_get_route(
        &mut gr,
        IVec2 { x: 2017, y: 2012 },
        1,
        16_500,
        false,
        grid,
        &hmap,
        &[],
        |_, _| 0,
        false,
    );
    assert!(dup_stop.wire_packet.is_none());
    gr.is_my_human = false;
    gr.scene_type = 4;
    let _ = plan_get_route(
        &mut gr,
        IVec2 { x: 2018, y: 2014 },
        0,
        19_000,
        false,
        grid,
        &hmap,
        &[],
        |_, _| 0,
        false,
    );
}
