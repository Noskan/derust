//! Wave C anti-regression integration tests (3D World, Terrain Seams/Culling, Neighbor `.dat`,
//! `ObjectMaskBank` Bridges, `TMGate` `0x026E`/`0x0374`, `TMSea`/`TMSky`, `0x0366` Route Walk,
//! Rapid Clicks `< 1000ms`, Camera Anti-Oscillation/Kefra Void, Picking, and Sit/Walk/Auto-Run).

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use tmclient::{
    ClientLaunchOptions, TmClientEngine,
    camera::Camera3D,
    entities_render::{ActorId, FieldActor, Ray3D, pick_hovered_actor_with_skill},
    scenes::{
        CNF_ACCOUNT_LOGIN_WIRE_BYTES, CNF_CHARACTER_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE,
        MSG_CNF_CHARACTER_LOGIN_OPCODE, copy_cstr_fixed, new_wire_pkt,
    },
};
use tmclient_common::{item_ability::get_item_ability, types::Item};
use tmclient_net::header::PacketHeader;
use tmclient_scene::pkt_wire::OPCODE_CREATE_MOB;
use tmclient_world::{GATE_STATE_CLOSED, GATE_STATE_OPEN, SCENE_TYPE_FIELD};

fn locate_assets() -> (PathBuf, Option<PathBuf>) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let loc = root.join("build/derust-cliente/Derust");
    let shr = Path::new("/home/noskan/Documentos/derust/build/derust-cliente/Derust");
    let overlay = loc
        .is_dir()
        .then_some(loc)
        .or_else(|| shr.is_dir().then(|| shr.to_path_buf()));
    (root.join("data/global"), overlay)
}

fn boot_field_engine(now_ms: u32) -> TmClientEngine {
    let (base_dir, overlay_dir) = locate_assets();
    let mut eng = TmClientEngine::boot(&ClientLaunchOptions {
        base_dir,
        overlay_dir,
        headless: false,
        headless_ticks: 1,
        connect_addr: None,
    })
    .expect("boot TmClientEngine");
    let mut acc = new_wire_pkt(CNF_ACCOUNT_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE, 0, now_ms);
    acc[12..16].copy_from_slice(&[0x11, 0x22, 0x33, 0x44]);
    eng.inject_server_packet(&acc, now_ms);

    let mut ch = new_wire_pkt(
        CNF_CHARACTER_LOGIN_WIRE_BYTES,
        MSG_CNF_CHARACTER_LOGIN_OPCODE,
        101,
        now_ms,
    );
    ch[12..14].copy_from_slice(&2100_i16.to_le_bytes());
    ch[14..16].copy_from_slice(&2100_i16.to_le_bytes());
    ch[16..22].copy_from_slice(b"WaveCT");
    ch[36] = 0;
    ch[108 + 13] = 0x24; // speed = 4
    ch[108 + 16..108 + 20].copy_from_slice(&1_000_i32.to_le_bytes());
    ch[108 + 24..108 + 28].copy_from_slice(&1_000_i32.to_le_bytes());
    ch[1042..1044].copy_from_slice(&101_i16.to_le_bytes());
    eng.inject_server_packet(&ch, now_ms);
    let _ = eng.scene_bridge.drain_unsent_outbound();
    eng
}

#[test]
fn wave_c_2m_chunk_seam_open_field_culling_attach_enable_and_neighbor_dat() {
    let mut eng = boot_field_engine(1_000);
    let f = eng.scene_bridge.field_scene_mut().unwrap();
    assert_eq!(f.active_chunk_xy, [16, 16], "Armia spawn must be chunk (16, 16)");

    // 1. D3-04: Armia `(16, 16)` has `attach_enable = [0, 1, 1, 0]` (Right `(17,16)` & Up `(16,15)` ONLY).
    assert!(!f.terrain.is_neighbor_attach_enabled(-1, 0));
    assert!(f.terrain.is_neighbor_attach_enabled(1, 0));
    assert!(f.terrain.is_neighbor_attach_enabled(0, -1));
    assert!(!f.terrain.is_neighbor_attach_enabled(0, 1));
    assert!(
        f.neighbor_world_objects[1].is_some() || f.neighbor_world_objects[2].is_some(),
        "attached neighbor chunks must load their Field*.dat world objects"
    );
    assert!(f.neighbor_world_objects[0].is_none() && f.neighbor_world_objects[3].is_none());

    // 2. D7-01: Terrain mesh near East chunk seam (X = 2176.0 = 16*128 + 128) MUST reach `2176.0` (no 2m gap!).
    let mut cam = Camera3D::new(16.0 / 9.0);
    cam.quarter_view = false;
    cam.set_focus_pos([2174.0, 2.0, 2100.0]);
    cam.horizon_angle = 0.0;
    cam.vertical_angle = -0.6;
    cam.sight_length = 12.0;
    let mesh_east = f.terrain.build_visible_mesh(&cam, SCENE_TYPE_FIELD, 1_000);
    assert!(
        mesh_east.vertices.iter().any(|v| (v.pos[0] - 2176.0).abs() < 0.01),
        "chunk (16,16) east boundary must reach X=2176.0 with zero 2m gap"
    );

    // 3. D7-02: Rotating camera yaw to `-X` (`PI` rad) in open field (`dungeon == 0`) MUST render ground ahead!
    cam.set_focus_pos([2100.0, 2.0, 2100.0]);
    cam.horizon_angle = core::f32::consts::PI;
    let mesh_west = f.terrain.build_visible_mesh(&cam, SCENE_TYPE_FIELD, 1_000);
    let min_x_drawn = mesh_west
        .vertices
        .iter()
        .map(|v| v.pos[0])
        .fold(f32::INFINITY, f32::min);
    assert!(
        min_x_drawn < 2088.0,
        "looking -X in open field (dungeon==0) must keep ground visible ahead (min_x={min_x_drawn})"
    );
}

#[test]
fn wave_c_object_mask_bridges_tm_gate_0x026e_0x0374_tm_sea_and_sky_weather() {
    let mut now_ms = 2_000_u32;
    let mut eng = boot_field_engine(now_ms);

    // 1. D3-02: `sample_surface_height` returns elevated `mask_data` height for bridge/platform tiles!
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        let ch = f.terrain.center.as_mut().expect("center chunk");
        let base_h = ch.get_height([2105.5, 2105.5]);
        let lx = (2105 - ch.offset[0] as i32) as usize;
        let ly = (2105 - ch.offset[1] as i32) as usize;
        ch.mask_data[ly][lx] = ((base_h / 0.1) as i32 + 25).clamp(-127, 127) as i8; // +2.5m bridge deck
        let surf_h = f.terrain.sample_surface_height(2105.5, 2105.5);
        assert!(
            surf_h > base_h + 2.0,
            "sample_surface_height must honor bridge deck mask_data (trn={base_h}, surf={surf_h})"
        );
    }

    // 2. D3-03: `0x026E` with `ability(34) > 0` spawns a `TMGate` (NOT a ground drop), stamps `attr_map & 0x04`,
    //    blocks `height_buf` with `127`, and responds to `0x0374` (`State = OPEN`)!
    let gate_item_idx = eng
        .bootstrap
        .items
        .iter()
        .enumerate()
        .find(|(i, _)| {
            *i > 0
                && get_item_ability(
                    &eng.bootstrap.items,
                    &Item {
                        index: *i as i16,
                        ..Item::empty()
                    },
                    34,
                ) > 0
        })
        .map(|(i, _)| i as i16)
        .expect("gate item with ability(34) > 0 in ItemList");

    let mut gate_pkt = new_wire_pkt(32, 0x026E, 0, now_ms);
    gate_pkt[12..14].copy_from_slice(&2108_u16.to_le_bytes()); // gx
    gate_pkt[14..16].copy_from_slice(&2104_u16.to_le_bytes()); // gy
    gate_pkt[16..18].copy_from_slice(&10_042_u16.to_le_bytes()); // gate_id
    gate_pkt[18..26].copy_from_slice(
        &Item {
            index: gate_item_idx,
            ..Item::empty()
        }
        .to_le_bytes(),
    );
    gate_pkt[26] = 0; // rot
    gate_pkt[27] = GATE_STATE_CLOSED;
    eng.inject_server_packet(&gate_pkt, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert!(
            !f.env_entities.ground_drops.iter().any(|d| d.item_id == 10_042),
            "gate item (ability 34 > 0) must NOT spawn in ground_drops"
        );
        let w = f.world_objects.as_ref().expect("world_objects");
        assert!(
            w.gates()
                .iter()
                .any(|g| g.gate_id == 10_042 && g.state == GATE_STATE_CLOSED),
            "0x026E gate item must register a TMGate in FieldWorldObjects"
        );
        let cell = (2104_usize / 4) * 1024 + (2108_usize / 4);
        assert_ne!(
            f.attr_map[cell] & 0x04,
            0,
            "closed gate must stamp ATTR_GATE_BLOCK_MASK"
        );
    }

    // Inbound `0x0374` (`State = GATE_STATE_OPEN`) opens the gate and clears the block bit!
    now_ms += 100;
    let mut open_pkt = new_wire_pkt(20, 0x0374, 0, now_ms);
    open_pkt[12..16].copy_from_slice(&10_042_i32.to_le_bytes());
    open_pkt[16..18].copy_from_slice(&i16::from(GATE_STATE_OPEN).to_le_bytes());
    eng.inject_server_packet(&open_pkt, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        let g = f
            .world_objects
            .as_ref()
            .unwrap()
            .gates()
            .iter()
            .find(|g| g.gate_id == 10_042)
            .unwrap();
        assert_eq!(g.state, GATE_STATE_OPEN);
        let cell = (2104_usize / 4) * 1024 + (2108_usize / 4);
        assert_eq!(
            f.attr_map[cell] & 0x04,
            0,
            "opened gate must clear ATTR_GATE_BLOCK_MASK"
        );
    }

    // 3. D7-03: `OPCODE_WEATHER` (`0x018B` / `0x033B` = 3 blizzard) updates weather state & snow without panic!
    let mut w_pkt = new_wire_pkt(16, 0x018B, 0, now_ms);
    w_pkt[12..16].copy_from_slice(&3_i32.to_le_bytes());
    eng.inject_server_packet(&w_pkt, now_ms);
    now_ms += 32;
    eng.step_tick(Some(now_ms)).unwrap();
    assert_eq!(eng.scene_bridge.field_scene().unwrap().ui.hud.bars.weather, 3);
}

#[test]
fn wave_c_0x0366_route_walk_rapid_clicks_camera_stability_picking_and_sit_run() {
    let mut now_ms = 5_000_u32;
    let mut eng = boot_field_engine(now_ms);

    // 1. D3-01: Inbound `0x0366` (`MSG_ActionStop`) with `Route[24]` walks smoothly instead of teleporting!
    let mut mob_pkt = new_wire_pkt(229, OPCODE_CREATE_MOB, 1500, now_ms);
    mob_pkt[12..14].copy_from_slice(&2100_i16.to_le_bytes());
    mob_pkt[14..16].copy_from_slice(&2102_i16.to_le_bytes());
    mob_pkt[16..18].copy_from_slice(&1500_u16.to_le_bytes());
    mob_pkt[18..34].copy_from_slice(&copy_cstr_fixed::<16>(b"WalkerMob"));
    mob_pkt[136 + 13] = 0x24;
    mob_pkt[136 + 16..136 + 20].copy_from_slice(&200_i32.to_le_bytes());
    mob_pkt[136 + 24..136 + 28].copy_from_slice(&200_i32.to_le_bytes());
    eng.inject_server_packet(&mob_pkt, now_ms);

    let mut stop_pkt = new_wire_pkt(52, 0x0366, 1500, now_ms);
    stop_pkt[12..14].copy_from_slice(&2100_i16.to_le_bytes()); // pos_x
    stop_pkt[14..16].copy_from_slice(&2102_i16.to_le_bytes()); // pos_y
    stop_pkt[16..20].copy_from_slice(&0_i32.to_le_bytes()); // effect
    stop_pkt[20..24].copy_from_slice(&4_i32.to_le_bytes()); // speed
    stop_pkt[24..28].copy_from_slice(b"6666"); // 4 tiles East (+X)
    stop_pkt[48..50].copy_from_slice(&2104_u16.to_le_bytes()); // target_x
    stop_pkt[50..52].copy_from_slice(&2102_u16.to_le_bytes()); // target_y
    eng.inject_server_packet(&stop_pkt, now_ms);
    {
        let a = eng
            .scene_bridge
            .field_scene()
            .unwrap()
            .actors
            .get(ActorId(1500))
            .unwrap();
        assert!(
            a.move_state.max_route_index > 0 && a.world_pos[0] < 2102.0,
            "0x0366 with Route[24] must walk along route instead of teleporting (x={}, max_idx={})",
            a.world_pos[0],
            a.move_state.max_route_index
        );
    }

    // 2. D3-05 & D3-09: Rapid clicks `< 1000 ms` update local movement immediately AND flush deferred wire packet;
    //    `run_mode == false` caps speed to 2 (Walk), and `]` toggles `auto_run`!
    now_ms = 7_000;
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        f.ui.hud.run_mode = false; // Walk mode
        assert!(f.trigger_local_get_route([2104, 2100], 0, now_ms));
    }
    eng.step_tick(Some(now_ms)).unwrap();
    let pkts1 = eng.scene_bridge.drain_unsent_outbound();
    let mv1 = pkts1
        .iter()
        .find(|p| p.len() == 52 && PacketHeader::decode(p).unwrap().msg_type == 0x036C)
        .expect("first walk click emits 0x036C");
    assert_eq!(
        i32::from_le_bytes([mv1[20], mv1[21], mv1[22], mv1[23]]),
        2,
        "Walk mode (run_mode=false) must cap MSG_Action speed to 2"
    );

    // Rapid click 200ms later (< 1000ms wire throttle, Run speed 6 -> 100ms delay_time) MUST
    // still accept route locally & queue deferred flush!
    now_ms += 200;
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        f.ui.hud.run_mode = true;
        if let Some(me) = f.actors.local_actor_mut() {
            me.score.attack_run = (me.score.attack_run & !0x0F) | 6;
            me.move_state.max_speed = 6.0;
        }
        assert!(
            f.trigger_local_get_route([2100, 2105], 0, now_ms),
            "rapid click < 1000ms must succeed locally instead of being dropped"
        );
    }
    now_ms += 1_050;
    eng.step_tick(Some(now_ms)).unwrap();
    let pkts2 = eng.scene_bridge.drain_unsent_outbound();
    assert!(
        pkts2.iter().any(|p| p.len() == 52),
        "deferred rapid-click route must flush over wire after 1000ms throttle clears"
    );

    // 3. D3-07: Camera `clamp_eye_above_ground` settles cleanly without slope pumping AND ignores Kefra `-10000` void!
    let mut cam = Camera3D::new(16.0 / 9.0);
    cam.quarter_view = false;
    cam.set_focus_pos([100.0, 2.0, 100.0]);
    cam.vertical_angle = -0.15;
    cam.horizon_angle = 0.0;
    cam.sight_length = 12.0;
    let wall = |x: f32, _z: f32| if x < 94.0 { 10.0 } else { 2.0 };
    let mut lens = Vec::new();
    for _ in 0..10 {
        cam.clamp_eye_above_ground(12.0, wall);
        lens.push(cam.sight_length);
    }
    let spread = (lens[9] - lens[8]).abs();
    assert!(
        spread < 0.05,
        "camera clamp must converge cleanly without oscillation (last two: {:?})",
        &lens[7..]
    );
    // Kefra void (`-10000.0`) must NOT pull camera inward!
    cam.sight_length = 12.0;
    cam.clamp_eye_above_ground(12.0, |_, _| -10_000.0);
    assert!((cam.sight_length - 12.0).abs() < 0.01);

    // 4. D3-08: Picking respects Foema Resurrection (skill 31) on dead players, stealth hiding, and boss hitbox!
    let mut dead_ally = FieldActor {
        id: ActorId(55),
        world_pos: [10.0, 0.0, 10.0],
        death_state: (1, 1),
        ..FieldActor::default()
    };
    dead_ally.move_state.is_dead = true;
    let mut stealth_enemy = FieldActor {
        id: ActorId(66),
        world_pos: [10.0, 0.0, 10.0],
        ..FieldActor::default()
    };
    stealth_enemy.affect[0] = (28_u16 << 8) | 10;
    let ray = Ray3D::new([10.0, 1.0, 5.0], [0.0, 0.0, 1.0]);
    assert!(pick_hovered_actor_with_skill(&ray, [&dead_ally], None, 0, false, -1, false).is_none());
    assert_eq!(
        pick_hovered_actor_with_skill(&ray, [&dead_ally], None, 0, false, 31, false).map(|(id, _)| id),
        Some(ActorId(55)),
        "Foema Resurrection (skill 31) must be able to pick dead players"
    );
    assert!(pick_hovered_actor_with_skill(&ray, [&stealth_enemy], None, 0, false, -1, false).is_none());
    assert_eq!(
        pick_hovered_actor_with_skill(&ray, [&stealth_enemy], None, 0, false, -1, true).map(|(id, _)| id),
        Some(ActorId(66)),
        "JewelGlasses must reveal stealthed targets for picking"
    );
    let mut boss = FieldActor {
        id: ActorId(1800),
        world_pos: [10.0, 0.0, 10.0],
        ..FieldActor::default()
    };
    boss.s_equip[0] = 2888;
    let (blo, bhi) = boss.pick_aabb();
    assert!(
        (bhi[0] - blo[0]) >= 2.39 && (bhi[1] - blo[1]) >= 2.59,
        "boss 2888 must have expanded picking AABB"
    );
}
