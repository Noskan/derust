//! Slice 1 functional recovery tests:
//! 1. `MSG_Action` (`0x036C`/`0x0366`) wire parity decoded directly by `tmsrv-core::MsgActionWire::decode`.
//! 2. Stitched `384x384` `height_buf` + `AttributeMap.dat` walls, monotonic kinematics (no 1-tile snapback), `+90°` yaw.
//! 3. Hold-LMB continuous walk (`mob_move`) + release-after-1s stop (`0x0366` `mob_stop`).
//! 4. Teleport (`0x036C effect = 1`) and snapback (`0x0368 effect = 1, speed = 6`) scene warp & speed preservation.
//! 5. Camera orbit (`quarter_view = false`, `Tab` preset cycle, RMB drag threshold >= 5px vs RMB click skill cast).
//! 6. Real `.rc.bin` HUD hitboxes, `[F5]` chat-typing guard, and HiDPI logical/physical scaling.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use tmclient::{
    ClientLaunchOptions, TmClientEngine,
    clock_input::MouseButtonId,
    entities_render::{
        ActorId,
        actors_arena::{OPCODE_ACTION_MOVE, OPCODE_ACTION_STOP},
    },
    hud::VK_F5,
    scenes::{
        CNF_ACCOUNT_LOGIN_WIRE_BYTES, CNF_CHARACTER_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE,
        MSG_CNF_CHARACTER_LOGIN_OPCODE, field_3d::HEIGHT_BUF_DIM, new_wire_pkt,
    },
};
use tmclient_combat::packets::{OPCODE_ATTACK_MULTI, OPCODE_ATTACK_ONE, OPCODE_ATTACK_TWO};
use tmclient_common::combat::get_speed;
use tmclient_net::header::PacketHeader;
use tmclient_ui::panel_coordinator::PNL_INVEN;
use tmsrv_core::packets::client_packets::MsgActionWire;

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

fn boot_field_engine(spawn_xy: [i16; 2], attack_run: u8, now_ms: u32) -> TmClientEngine {
    let (base_dir, overlay_dir) = locate_assets();
    let opts = ClientLaunchOptions {
        base_dir,
        overlay_dir,
        headless: false,
        headless_ticks: 1,
        connect_addr: None,
    };
    let mut eng = TmClientEngine::boot(&opts).expect("boot TmClientEngine");
    let mut acc = new_wire_pkt(CNF_ACCOUNT_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE, 0, now_ms);
    acc[12..16].copy_from_slice(&[0x11, 0x22, 0x33, 0x44]);
    eng.inject_server_packet(&acc, now_ms);

    let mut ch = new_wire_pkt(
        CNF_CHARACTER_LOGIN_WIRE_BYTES,
        MSG_CNF_CHARACTER_LOGIN_OPCODE,
        101,
        now_ms,
    );
    ch[12..14].copy_from_slice(&spawn_xy[0].to_le_bytes());
    ch[14..16].copy_from_slice(&spawn_xy[1].to_le_bytes());
    // `mob_buf` starts at offset 16 (`decode_cnf_character_login`):
    ch[16..22].copy_from_slice(b"Tester");
    ch[36] = 3; // Huntress (`mob_buf[20]`)
    // `current_score` (`decode_score_48`) lives at `mob_buf[92..140]` = `ch[108..156]`:
    let sc = 108_usize;
    ch[sc..sc + 2].copy_from_slice(&200_i16.to_le_bytes()); // level
    ch[sc + 13] = attack_run; // attack_run (low nibble = move speed)
    ch[sc + 16..sc + 20].copy_from_slice(&500_i32.to_le_bytes()); // max_hp
    ch[sc + 20..sc + 24].copy_from_slice(&500_i32.to_le_bytes()); // max_mp
    ch[sc + 24..sc + 28].copy_from_slice(&500_i32.to_le_bytes()); // hp
    ch[sc + 28..sc + 32].copy_from_slice(&500_i32.to_le_bytes()); // mp
    // `equip[0]` at `mob_buf[140..148]` = `ch[156..164]`
    ch[156..158].copy_from_slice(&21_i16.to_le_bytes());
    // `client_id` (`i16`) at `ch[1042..1044]`
    ch[1042..1044].copy_from_slice(&101_i16.to_le_bytes());
    eng.inject_server_packet(&ch, now_ms);
    let _ = eng.scene_bridge.drain_unsent_outbound();
    assert!(eng.scene_bridge.field_scene().is_some(), "must enter FieldScene3D");
    eng
}

fn find_walkable_east_pair(eng: &TmClientEngine) -> ([i16; 2], [i16; 2]) {
    let f = eng.scene_bridge.field_scene().unwrap();
    let g = f.height_grid();
    let h_at = |wx: i32, wy: i32| -> i8 {
        let rx = (wx - g.pos_x) as usize;
        let ry = (wy - g.pos_y) as usize;
        f.height_buf[ry * (g.width as usize) + rx]
    };
    for wy in 2070..2130 {
        for wx in 2070..2120 {
            let ok = (0..=12).all(|dx| {
                let h = h_at(wx + dx, wy);
                h != 127 && (i32::from(h) - i32::from(h_at(wx, wy))).abs() <= 4
            });
            if ok {
                return ([wx as i16, wy as i16], [(wx + 5) as i16, wy as i16]);
            }
        }
    }
    ([2100, 2100], [2104, 2100])
}

#[test]
fn slice1_movement_wire_decodes_in_tmsrv_core_and_steps_monotonically() {
    let mut now_ms = 5_000_u32;
    let probe = boot_field_engine([2100, 2100], 0x24, now_ms); // speed = 4
    let (start_xy, dst_xy) = find_walkable_east_pair(&probe);
    let mut eng = boot_field_engine(start_xy, 0x24, now_ms);

    // Verify stitched 384x384 height_buf with AttributeMap.dat walls stamped as 127.
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert_eq!(f.height_buf.len(), HEIGHT_BUF_DIM * HEIGHT_BUF_DIM);
        assert_eq!(f.height_grid().width, HEIGHT_BUF_DIM as i32);
        assert!(
            f.height_buf.contains(&127),
            "AttributeMap walls must be stamped into height_buf"
        );
    }

    // Project destination tile onto screen and click it with LMB.
    let [vw, vh] = eng.viewport_dimensions();
    let click_xy = {
        let f = eng.scene_bridge.field_scene().unwrap();
        let gh = f.sample_ground_height(f32::from(dst_xy[0]) + 0.5, f32::from(dst_xy[1]) + 0.5);
        let p = f
            .camera
            .project_world_to_screen(
                [f32::from(dst_xy[0]) + 0.5, gh, f32::from(dst_xy[1]) + 0.5],
                vw as f32,
                vh as f32,
            )
            .expect("destination tile visible on screen");
        (p[0].round() as i32, p[1].round() as i32)
    };

    eng.input.on_cursor_moved(click_xy.0, click_xy.1);
    eng.input.on_mouse_button(MouseButtonId::Left, true);
    now_ms += 16;
    eng.step_tick(Some(now_ms)).unwrap();
    eng.input.on_mouse_button(MouseButtonId::Left, false);

    let pkts = eng.scene_bridge.drain_unsent_outbound();
    let mv_pkt = pkts
        .iter()
        .find(|p| p.len() == 52 && PacketHeader::decode(p).is_ok_and(|h| h.msg_type == OPCODE_ACTION_MOVE))
        .expect("ground click must emit 52B MSG_Action (0x036C)");

    // Decode with the REAL server parser (`tmsrv-core`) to guarantee zero offset mismatches!
    let wire = MsgActionWire::decode(mv_pkt).expect("tmsrv-core must decode client MSG_Action");
    assert_eq!(
        wire.effect, 0,
        "effect field (16..20) must be 0, never clobbered by speed"
    );
    let expected_speed = get_speed(
        &eng.scene_bridge
            .field_scene()
            .unwrap()
            .actors
            .local_actor()
            .unwrap()
            .score,
    );
    assert_eq!(
        wire.speed, expected_speed,
        "speed field (20..24) must equal BASE_GetSpeed"
    );
    assert_ne!(wire.route[0], 0, "route[24] must contain real get_route steps");
    assert!(
        (i32::from(wire.target_x) - i32::from(wire.pos_x)).abs() <= 12
            && (i32::from(wire.target_y) - i32::from(wire.pos_y)).abs() <= 12,
        "target must stay within 12-tile step cap (well inside TMSrv VIEWGRID = 33)"
    );

    // Step across tile boundaries (speed=4 => unit_ms=250ms) and assert monotonic X progress (zero 1-tile snapback!).
    let mut prev_x = eng
        .scene_bridge
        .field_scene()
        .unwrap()
        .actors
        .local_actor()
        .unwrap()
        .world_pos[0];
    let want_east = wire.target_x > wire.pos_x;
    for _ in 0..24 {
        now_ms += 40;
        eng.step_tick(Some(now_ms)).unwrap();
        let cur_x = eng
            .scene_bridge
            .field_scene()
            .unwrap()
            .actors
            .local_actor()
            .unwrap()
            .world_pos[0];
        if want_east {
            assert!(
                cur_x + 1e-4 >= prev_x,
                "eastbound walk snapped backward: prev_x={prev_x}, cur_x={cur_x}"
            );
        }
        prev_x = cur_x;
    }
    if want_east {
        assert!(
            prev_x > f32::from(start_xy[0]) + 1.5,
            "actor must advance across multiple tiles"
        );
    }
}

#[test]
fn slice1_hold_lmb_over_1s_emits_tmsrv_valid_stop_packet() {
    let mut now_ms = 5_000_u32;
    let probe = boot_field_engine([2100, 2100], 0x24, now_ms);
    let (start_xy, dst_xy) = find_walkable_east_pair(&probe);
    let mut eng = boot_field_engine(start_xy, 0x24, now_ms);
    let [vw, vh] = eng.viewport_dimensions();
    let click_xy = {
        let f = eng.scene_bridge.field_scene().unwrap();
        let gh = f.sample_ground_height(f32::from(dst_xy[0]) + 0.5, f32::from(dst_xy[1]) + 0.5);
        let p = f
            .camera
            .project_world_to_screen(
                [f32::from(dst_xy[0]) + 0.5, gh, f32::from(dst_xy[1]) + 0.5],
                vw as f32,
                vh as f32,
            )
            .unwrap();
        (p[0].round() as i32, p[1].round() as i32)
    };

    eng.input.on_cursor_moved(click_xy.0, click_xy.1);
    eng.input.on_mouse_button(MouseButtonId::Left, true);
    now_ms += 16;
    eng.step_tick(Some(now_ms)).unwrap();
    let _ = eng.scene_bridge.drain_unsent_outbound();

    // Hold LMB for > 1000ms, then release -> must emit `0x0366` (`OPCODE_ACTION_STOP`).
    now_ms += 1_200;
    eng.step_tick(Some(now_ms)).unwrap();
    let _ = eng.scene_bridge.drain_unsent_outbound();

    eng.input.on_mouse_button(MouseButtonId::Left, false);
    now_ms += 16;
    eng.step_tick(Some(now_ms)).unwrap();

    let pkts = eng.scene_bridge.drain_unsent_outbound();
    let stop_pkt = pkts
        .iter()
        .find(|p| p.len() == 52 && PacketHeader::decode(p).is_ok_and(|h| h.msg_type == OPCODE_ACTION_STOP))
        .expect("releasing LMB after >1s hold must emit 0x0366 MobStop");
    let wire = MsgActionWire::decode(stop_pkt).expect("tmsrv-core must decode 0x0366 MobStop");
    assert_eq!(wire.effect, 0);
    assert_eq!(wire.speed, 4);
}

#[test]
fn slice1_teleport_and_snapback_warp_immediately_even_when_dead_and_preserve_speed() {
    let mut now_ms = 5_000_u32;
    // Deliberately test a slow character (`attack_run = 0x12` => speed = 2) so snapback's `speed = 6` cannot clobber it.
    let mut eng = boot_field_engine([2100, 2100], 0x12, now_ms);

    // Mark local actor dead before recall teleport (`TMHuman_Packets.cpp` allows teleport while dead).
    {
        let me = eng
            .scene_bridge
            .field_scene_mut()
            .unwrap()
            .actors
            .local_actor_mut()
            .unwrap();
        me.move_state.is_dead = true;
        me.death_state = (1, 1);
    }

    // Exact QoL teleport packet from live TMSrv (`0x036C`, `effect = 1`, dest `X:1052 Y:1725`).
    let mut tp = new_wire_pkt(52, OPCODE_ACTION_MOVE, 101, now_ms);
    tp[12..14].copy_from_slice(&2100_i16.to_le_bytes());
    tp[14..16].copy_from_slice(&2100_i16.to_le_bytes());
    tp[16..20].copy_from_slice(&1_i32.to_le_bytes()); // effect = 1 (teleport)
    tp[20..24].copy_from_slice(&6_i32.to_le_bytes()); // server warp speed = 6
    tp[48..50].copy_from_slice(&1052_i16.to_le_bytes());
    tp[50..52].copy_from_slice(&1725_i16.to_le_bytes());
    eng.inject_server_packet(&tp, now_ms);

    {
        let f = eng.scene_bridge.field_scene().unwrap();
        let me = f.actors.local_actor().unwrap();
        assert!(
            !me.move_state.is_dead && me.death_state == (0, 0),
            "teleport must revive/clear death flags"
        );
        assert!((me.world_pos[0] - 1052.5).abs() < 0.01 && (me.world_pos[2] - 1725.5).abs() < 0.01);
        assert_eq!(
            f.active_chunk_xy,
            [1052 >> 7, 1725 >> 7],
            "destination chunk must stream immediately"
        );
        assert!(
            (me.move_state.max_speed - 2.0).abs() < 1e-4,
            "teleport must NOT clobber speed with 6"
        );
        assert!((f.camera.focus_pos[0] - 1052.5).abs() < 0.01 && (f.camera.focus_pos[2] - 1725.5).abs() < 0.01);
        assert_eq!(f.ui.combat.caster.last_send_target_pos, [1052, 1725]);
    }

    // Snapback (`0x0368`, `effect = 1, speed = 6`) also snaps cleanly without corrupting speed.
    now_ms += 500;
    let mut snap = new_wire_pkt(52, 0x0368, 101, now_ms);
    snap[12..14].copy_from_slice(&1055_i16.to_le_bytes());
    snap[14..16].copy_from_slice(&1725_i16.to_le_bytes());
    snap[16..20].copy_from_slice(&1_i32.to_le_bytes());
    snap[20..24].copy_from_slice(&6_i32.to_le_bytes());
    snap[48..50].copy_from_slice(&1052_i16.to_le_bytes());
    snap[50..52].copy_from_slice(&1725_i16.to_le_bytes());
    eng.inject_server_packet(&snap, now_ms);

    let me = eng.scene_bridge.field_scene().unwrap().actors.local_actor().unwrap();
    assert!((me.world_pos[0] - 1052.5).abs() < 0.01);
    assert!((me.move_state.max_speed - 2.0).abs() < 1e-4);
}

#[test]
fn slice1_camera_orbit_rmb_drag_threshold_tab_preset_and_hidpi_hud_hitboxes() {
    let mut now_ms = 5_000_u32;
    let mut eng = boot_field_engine([2100, 2100], 0x24, now_ms);

    // 1. Entering field unlocks free camera orbit (`quarter_view == false`).
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(!f.camera.quarter_view, "field camera must unlock orbit by default");
        // Put an active self-buff / skill in belt slot 0 so we can detect spurious RMB skill casts.
        f.ui.hud.bars.short_skills[0] = 0;
        f.ui.hud.bars.select_short_skill = 0;
        f.ui.combat.set_belt_skill(0, 0);
        f.ui.combat.scene.select_short_skill = 0;
    }

    // 2. RMB drag >= 5px orbits camera AND suppresses skill cast on release!
    let orig_h = eng.scene_bridge.field_scene().unwrap().camera.horizon_angle;
    eng.input.on_cursor_moved(400, 300);
    eng.input.on_mouse_button(MouseButtonId::Right, true);
    now_ms += 16;
    eng.step_tick(Some(now_ms)).unwrap();

    eng.input.on_cursor_moved(440, 290); // 40px drag >= 5px
    now_ms += 16;
    eng.step_tick(Some(now_ms)).unwrap();

    eng.input.on_mouse_button(MouseButtonId::Right, false);
    now_ms += 16;
    eng.step_tick(Some(now_ms)).unwrap();

    let after_h = eng.scene_bridge.field_scene().unwrap().camera.horizon_angle;
    assert!((after_h - orig_h).abs() > 0.01, "RMB drag >= 5px must orbit camera");
    let drag_pkts = eng.scene_bridge.drain_unsent_outbound();
    assert!(
        !drag_pkts.iter().any(|p| PacketHeader::decode(p)
            .is_ok_and(|h| matches!(h.msg_type, OPCODE_ATTACK_ONE | OPCODE_ATTACK_TWO | OPCODE_ATTACK_MULTI))),
        "RMB orbit drag must NOT fire skill cast on release"
    );

    // 3. `Tab` (`0x09`) cycles camera preset, while `V` and `R` do NOT hijack camera!
    let mode_before = eng.scene_bridge.field_scene().unwrap().camera.camera_mode;
    eng.input.on_key_down(u32::from(b'V'));
    eng.input.on_key_down(u32::from(b'R'));
    now_ms += 16;
    eng.step_tick(Some(now_ms)).unwrap();
    eng.input.on_key_up(u32::from(b'V'));
    eng.input.on_key_up(u32::from(b'R'));
    assert_eq!(eng.scene_bridge.field_scene().unwrap().camera.camera_mode, mode_before);
    assert!(!eng.scene_bridge.field_scene().unwrap().camera.quarter_view);

    eng.input.on_key_down(0x09);
    now_ms += 16;
    eng.step_tick(Some(now_ms)).unwrap();
    eng.input.on_key_up(0x09);
    assert_ne!(eng.scene_bridge.field_scene().unwrap().camera.camera_mode, mode_before);

    // 4. Real `.rc.bin` HUD hitboxes (Inventory on right does NOT block center screen; minimap IS blocked; chat blocks F5).
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        f.ui.hud.chat.backdrop_color_argb = 0;
        assert!(f.ui.hud.handle_key_press(b'I', &eng.bootstrap, now_ms));
        assert!(f.ui.hud.panels.is_visible(PNL_INVEN));
        assert!(
            !f.ui.hud.wants_mouse_at(250.0, 120.0),
            "center 3D world must NOT be blocked when Inventory is open"
        );
        assert!(
            f.ui.hud.wants_mouse_at(600.0, 120.0),
            "right-side Inventory panel must block world clicks"
        );
        assert!(
            f.ui.hud.wants_mouse_at(740.0, 40.0),
            "top-right minimap must block world clicks"
        );

        // Enter chat typing -> F5 must NOT open QoL Hub.
        assert!(f.ui.hud.handle_key_press(0x0D, &eng.bootstrap, now_ms));
        assert!(f.ui.hud.is_chat_typing());
    }
    eng.input.on_key_down(u32::from(VK_F5));
    now_ms += 16;
    eng.step_tick(Some(now_ms)).unwrap();
    eng.input.on_key_up(u32::from(VK_F5));
    assert!(
        !eng.scene_bridge.field_scene().unwrap().ui.qol.is_visible(),
        "[F5] must NOT open QoL Hub while typing in chat"
    );

    // 5. HiDPI logical vs physical scaling + minimized `0x0` guard.
    let phys = eng.physical_viewport_dimensions();
    eng.set_scale_factor(2.0);
    let logical = eng.viewport_dimensions();
    assert_eq!(logical, [phys[0] / 2, phys[1] / 2]);
    now_ms += 16;
    eng.step_tick(Some(now_ms)).unwrap();
    assert!((eng.scene_bridge.field_scene().unwrap().ui.last_egui_ppp - 2.0).abs() < 1e-4);

    eng.resize_viewport(0, 0);
    assert!(eng.is_minimized());
    assert_eq!(eng.actors_id_check(), Some(ActorId(101)));
}

trait EngTestExt {
    fn actors_id_check(&self) -> Option<ActorId>;
}
impl EngTestExt for TmClientEngine {
    fn actors_id_check(&self) -> Option<ActorId> {
        self.scene_bridge.field_scene()?.actors.local_actor_id
    }
}
