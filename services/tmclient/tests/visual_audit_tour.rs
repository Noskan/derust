//! Offscreen GPU PNG screenshot & runtime asset/packet/UI diagnostic audit suite.
//!
//! - `png_encoder_and_headless_readback_smoke`: deterministic unit test for [`encode_rgba8_to_png`]
//!   and [`TmClientEngine::capture_offscreen_rgba8`].
//! - `live_visual_and_asset_audit_tour`: live playtest tour against local `DBSrv` + `TMSrv`
//!   (`DERUST_VISUAL_AUDIT_DIR=/path/to/out`, optional `DERUST_VISUAL_AUDIT_BLOCK=pregame|world|hud|vfx|all`),
//!   writing PNG frames and `audit_report.txt`.

#![forbid(unsafe_code)]

use std::{
    env,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use tmclient::{
    ActiveSceneState, ClientLaunchOptions, TmClientEngine,
    clock_input::MouseButtonId,
    gpu::encode_rgba8_to_png,
    hud::{GridContainerId, VK_F5},
    scenes::{
        ScenePhase,
        select_char::{BTN_ENTER_WORLD, BTN_OPEN_CREATE, PANEL_CHAR_INFO, PANEL_CREATE_CHAR},
        select_server::BTN_SERVER_SEL_OK,
    },
    vfx_render::{FloatingDamageKind, SkillCastRequest, VisualSkill24},
    widgets::WidgetArena,
};
use tmclient_assets::tex_policy::TextureCategory;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root")
}

fn center_of(arena: &WidgetArena, id: i32) -> (f32, f32) {
    let r = arena.screen_rect_by_id(id).expect("widget rect");
    (r.x + r.width * 0.5, r.y + r.height * 0.5)
}

fn click_xy(eng: &mut TmClientEngine, (x, y): (f32, f32)) {
    eng.input.on_cursor_moved(x as i32, y as i32);
    for down in [true, false] {
        eng.input.on_mouse_button(MouseButtonId::Left, down);
        thread::sleep(Duration::from_millis(10));
        let _ = eng.step_tick(None).unwrap();
    }
}

fn tap_vk(eng: &mut TmClientEngine, vk: u32) {
    let _ = eng.input.on_key_down(vk);
    let _ = eng.input.on_key_up(vk);
}

fn settle_ticks(eng: &mut TmClientEngine, n: usize, sleep_ms: u64) {
    for _ in 0..n {
        if sleep_ms > 0 {
            thread::sleep(Duration::from_millis(sleep_ms));
        }
        let _ = eng.step_tick(None).unwrap();
    }
}

fn snap_stage(eng: &TmClientEngine, dir: &Path, name: &str, report: &mut String) {
    let png_path = dir.join(format!("{name}.png"));
    let saved = eng.save_offscreen_png(&png_path).expect("save_offscreen_png");
    let vp = eng.viewport_dimensions();
    let stats = eng.last_render_stats_3d();
    let _ = writeln!(
        report,
        "[{name}] saved={saved} vp={}x{} prims2d={} res_tex={} stats3d={stats:?}",
        vp[0],
        vp[1],
        eng.scene_bridge.last_primitives().len(),
        eng.tex_cache.resident_count(),
    );
}

fn dump_widget_summary(label: &str, arena: &WidgetArena, report: &mut String) {
    let _ = writeln!(report, "  --- Widgets ({label}) ---");
    for &id in &[
        1568, 65564, 65565, 65566, 65568, 65645, 65672, 65673, 65674, 66128, 1536, 1537, 1538, 1539, 1540, 1551, 1552,
        65680, 65947, 65948, 65955,
    ] {
        if let Some(node) = arena.get(id)
            && let Some(r) = arena.screen_rect_by_id(id)
        {
            let txt = arena
                .text_bytes(id)
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .unwrap_or_default();
            let _ = writeln!(
                report,
                "    id={id:<6} kind={:?} vis={:<5} en={:<5} tex_set={:<4} rect=({:.0},{:.0} {:.0}x{:.0}) text={:?}",
                node.kind, node.visible, node.enabled, node.texture_set, r.x, r.y, r.width, r.height, txt
            );
        }
    }
}

#[test]
fn png_encoder_and_headless_readback_smoke() {
    let rgba = vec![
        255, 0, 0, 255, 0, 255, 0, 255, //
        0, 0, 255, 255, 255, 255, 255, 128,
    ];
    let png = encode_rgba8_to_png(2, 2, &rgba);
    assert_eq!(&png[0..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&png[12..16], b"IHDR");
    assert!(png.windows(4).any(|w| w == b"IDAT"));
    assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");

    let opts = ClientLaunchOptions {
        base_dir: repo_root().join("data/global"),
        headless: true,
        headless_ticks: 2,
        ..Default::default()
    };
    if !opts.base_dir.is_dir() {
        return;
    }
    let mut eng = TmClientEngine::boot(&opts).expect("headless boot");
    let _ = eng.run_headless_ticks(2).expect("run 2 ticks");
    if eng.has_gpu() {
        let img = eng
            .capture_offscreen_rgba8()
            .expect("readback ok")
            .expect("headless offscreen present");
        assert_eq!((img.width, img.height), (800, 600));
        assert_eq!(img.rgba8.len(), 800 * 600 * 4);
        assert!(
            img.rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[0] != 0 || px[1] != 0 || px[2] != 0),
            "rendered headless frame must contain non-black pixels"
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AuditBlock {
    All,
    Pregame,
    World,
    Hud,
    Vfx,
}

impl AuditBlock {
    fn from_env() -> Self {
        match env::var("DERUST_VISUAL_AUDIT_BLOCK")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "pregame" | "a" => Self::Pregame,
            "world" | "b" => Self::World,
            "hud" | "c" => Self::Hud,
            "vfx" | "d" => Self::Vfx,
            _ => Self::All,
        }
    }

    const fn snap_pregame(self) -> bool {
        matches!(self, Self::All | Self::Pregame)
    }

    const fn snap_world(self) -> bool {
        matches!(self, Self::All | Self::World)
    }

    const fn snap_hud(self) -> bool {
        matches!(self, Self::All | Self::Hud)
    }

    const fn snap_vfx(self) -> bool {
        matches!(self, Self::All | Self::Vfx)
    }
}

fn finish_audit_report(eng: &TmClientEngine, out_dir: &Path, report: &mut String) {
    let _ = writeln!(report, "\n=== Field Inbound Packet Audit ===");
    for (&op, &(tot, hnd, len)) in eng.scene_bridge.field_packet_audit() {
        let status = if hnd == tot {
            "OK"
        } else if hnd == 0 {
            "UNHANDLED"
        } else {
            "PARTIAL"
        };
        let _ = writeln!(
            report,
            "  opcode=0x{op:04X} total={tot:<4} handled={hnd:<4} last_len={len:<5} [{status}]"
        );
    }

    let _ = writeln!(
        report,
        "\n=== Failed Categorized Texture Uploads ({}) ===",
        eng.tex_cache.failed_uploads().len()
    );
    for (&(cat_u8, idx), reason) in eng.tex_cache.failed_uploads() {
        let cat = match cat_u8 {
            0 => TextureCategory::Ui,
            1 => TextureCategory::Effect,
            2 => TextureCategory::Model,
            _ => TextureCategory::Env,
        };
        let raw_name = String::from_utf8_lossy(eng.tex_cache.table(cat).name_bytes(idx as usize))
            .trim_matches('\0')
            .to_owned();
        let _ = writeln!(report, "  cat={cat:?} idx={idx:<4} table_name={raw_name:?} -> {reason}");
    }

    let missed = eng.vfs.missed_paths();
    let _ = writeln!(report, "\n=== AssetVfs Missed Lookups ({}) ===", missed.len());
    for (path, count) in &missed {
        let _ = writeln!(report, "  misses={count:<5} path={path:?}");
    }

    fs::write(out_dir.join("audit_report.txt"), report.as_bytes()).expect("write audit_report.txt");
    println!("{report}");
}

#[test]
fn live_visual_and_asset_audit_tour() {
    let Ok(out_dir_raw) = env::var("DERUST_VISUAL_AUDIT_DIR") else {
        return;
    };
    let block = AuditBlock::from_env();
    let out_dir = PathBuf::from(out_dir_raw);
    fs::create_dir_all(&out_dir).expect("create audit output dir");

    let root = repo_root();
    let opts = ClientLaunchOptions {
        base_dir: root.join("build/derust-cliente/Derust"),
        overlay_dir: Some(root.join("build/local-test/client-overlay")),
        headless: true,
        headless_ticks: 1,
        connect_addr: None,
    };
    let mut eng = TmClientEngine::boot(&opts).expect("boot Derust + local-test overlay");
    eng.enable_audit_diagnostics();
    assert!(eng.has_gpu(), "headless wgpu adapter required for visual audit");

    // Audit at 1024x768 desktop viewport (and also snap 800x600 comparison in field).
    eng.resize_viewport(1024, 768);
    let mut report = String::with_capacity(16_384);
    let _ = writeln!(
        report,
        "=== DeRust Client Automated Visual & Asset Audit (block={block:?}) ===\nindexed_vfs_files={}",
        eng.vfs.file_count()
    );

    // Stage 01: SelectServer initial
    settle_ticks(&mut eng, 3, 10);
    if block.snap_pregame() {
        snap_stage(&eng, &out_dir, "01_select_server_1024x768", &mut report);
        if let ActiveSceneState::SelectServer(s) = eng.scene_bridge.active_state() {
            let _ = writeln!(
                report,
                "  SelectServer: groups={} active_channels={:?} sel_group={:?} sel_chan={:?}",
                s.sn_table.group_names.len(),
                s.active_channels.len(),
                s.selected_group_idx,
                s.confirmed_channel_1based
            );
            dump_widget_summary("SelectServer", &s.widgets, &mut report);
        }
    }

    // Stage 02: Click OK -> Login Modal with credentials typed
    let ok_btn = match eng.scene_bridge.active_state() {
        ActiveSceneState::SelectServer(s) => center_of(&s.widgets, BTN_SERVER_SEL_OK),
        _ => panic!("expected SelectServer"),
    };
    click_xy(&mut eng, ok_btn);
    "TESTE".chars().for_each(|c| _ = eng.input.push_char(c));
    tap_vk(&mut eng, 0x09); // Tab to password field
    settle_ticks(&mut eng, 2, 10);
    "1234".chars().for_each(|c| _ = eng.input.push_char(c));
    settle_ticks(&mut eng, 2, 10);
    if block.snap_pregame() {
        snap_stage(&eng, &out_dir, "02_login_modal_typed", &mut report);
        if let ActiveSceneState::SelectServer(s) = eng.scene_bridge.active_state() {
            dump_widget_summary("SelectServer_LoginOpen", &s.widgets, &mut report);
        }
    }

    // Submit login with Enter
    tap_vk(&mut eng, 0x0D);
    let deadline = Instant::now() + Duration::from_secs(8);
    while eng.scene_bridge.phase() != ScenePhase::SelectChar {
        assert!(Instant::now() < deadline, "timeout waiting for SelectChar");
        settle_ticks(&mut eng, 1, 12);
    }

    // Stage 03: SelectChar with Numeric PIN keypad visible
    settle_ticks(&mut eng, 4, 12);
    if block.snap_pregame() {
        snap_stage(&eng, &out_dir, "03_select_char_pin", &mut report);
        if let ActiveSceneState::SelectChar(c) = eng.scene_bridge.active_state() {
            dump_widget_summary("SelectChar_PinLocked", &c.widgets, &mut report);
            for (i, sl) in c.account.slots.iter().enumerate() {
                let nm = String::from_utf8_lossy(&sl.name).trim_matches('\0').to_owned();
                let _ = writeln!(
                    report,
                    "  CharSlot[{i}]: occ={} name={nm:?} lv={} class={} equip={:?}",
                    sl.occupied,
                    sl.score.level,
                    sl.class_index,
                    &sl.equip[..8]
                );
            }
        }
    }

    // Stage 04: Unlock PIN "1234"
    "1234".chars().for_each(|c| _ = eng.input.push_char(c));
    tap_vk(&mut eng, 0x0D);
    while !matches!(eng.scene_bridge.active_state(), ActiveSceneState::SelectChar(c) if c.is_unlocked()) {
        assert!(Instant::now() < deadline, "timeout waiting for PIN unlock");
        settle_ticks(&mut eng, 1, 12);
    }
    settle_ticks(&mut eng, 4, 12);
    if block.snap_pregame() {
        snap_stage(&eng, &out_dir, "04_select_char_unlocked", &mut report);
        if let ActiveSceneState::SelectChar(c) = eng.scene_bridge.active_state() {
            let _ = writeln!(
                report,
                "  SelectChar unlocked: selected_slot={:?} panel_info_rect={:?}",
                c.selected_slot,
                c.widgets.screen_rect_by_id(PANEL_CHAR_INFO)
            );
            dump_widget_summary("SelectChar_Unlocked", &c.widgets, &mut report);
        }

        // Stage 05 & 06: Create Character 3D classes preview
        let create_btn = match eng.scene_bridge.active_state() {
            ActiveSceneState::SelectChar(c) => center_of(&c.widgets, BTN_OPEN_CREATE),
            _ => unreachable!(),
        };
        click_xy(&mut eng, create_btn);
        settle_ticks(&mut eng, 10, 16);
        snap_stage(&eng, &out_dir, "05_create_char_tk", &mut report);

        let bm_vp = eng.scene_bridge.char_previews_3d()[2].viewport;
        click_xy(&mut eng, (bm_vp.x + bm_vp.width * 0.5, bm_vp.y + bm_vp.height * 0.5));
        "HeroiRust".chars().for_each(|c| _ = eng.input.push_char(c));
        // Let the 700ms class-showcase flourish finish so `06` verifies the settled hero on the pedestal.
        settle_ticks(&mut eng, 50, 16);
        snap_stage(&eng, &out_dir, "06_create_char_bm", &mut report);
        if let ActiveSceneState::SelectChar(c) = eng.scene_bridge.active_state() {
            let _ = writeln!(
                report,
                "  CreateChar: in_create={} class={:?} create_panel_vis={:?}",
                c.in_create_mode,
                c.creation_class,
                c.widgets.get(PANEL_CREATE_CHAR).map(|n| n.visible)
            );
            dump_widget_summary("CreateChar_BM", &c.widgets, &mut report);
        }

        if block == AuditBlock::Pregame {
            finish_audit_report(&eng, &out_dir, &mut report);
            return;
        }

        // Cancel Create before entering world
        let cancel_btn = match eng.scene_bridge.active_state() {
            ActiveSceneState::SelectChar(c) => center_of(&c.widgets, 1552),
            _ => unreachable!(),
        };
        click_xy(&mut eng, cancel_btn);
        settle_ticks(&mut eng, 4, 16);
    }

    // Select slot 0 -> Enter World
    let slot0_vp = eng.scene_bridge.char_previews_3d()[0].viewport;
    click_xy(
        &mut eng,
        (slot0_vp.x + slot0_vp.width * 0.5, slot0_vp.y + slot0_vp.height * 0.5),
    );
    let enter_btn = match eng.scene_bridge.active_state() {
        ActiveSceneState::SelectChar(c) => center_of(&c.widgets, BTN_ENTER_WORLD),
        _ => unreachable!(),
    };
    click_xy(&mut eng, enter_btn);
    let field_deadline = Instant::now() + Duration::from_secs(8);
    while !matches!(eng.scene_bridge.phase(), ScenePhase::EnterField(_)) {
        assert!(Instant::now() < field_deadline, "timeout waiting for EnterField");
        settle_ticks(&mut eng, 1, 12);
    }

    // Stage 07: Settle 25 ticks in FieldScene3D so chunks, NPCs, mobs, drops, and textures stream in
    settle_ticks(&mut eng, 25, 16);
    if block.snap_world() {
        snap_stage(&eng, &out_dir, "07_field_spawn_1024x768", &mut report);

        // Also capture 800x600 comparison at spawn to compare HUD/Grid scaling!
        eng.resize_viewport(800, 600);
        settle_ticks(&mut eng, 3, 10);
        snap_stage(&eng, &out_dir, "07b_field_spawn_800x600", &mut report);
        eng.resize_viewport(1024, 768);
        settle_ticks(&mut eng, 3, 10);

        // Dump FieldScene3D world & actor state
        if let Some(f) = eng.scene_bridge.field_scene() {
            let _ = writeln!(
                report,
                "  FieldScene3D: client_id={} chunk={:?} in_town={} dng={} bgm={:?} actors={} drops={} world_draws={}",
                f.entered.client_id,
                f.active_chunk_xy,
                f.in_town,
                f.dungeon_zone,
                f.current_bgm_track,
                f.actors.len(),
                f.env_entities.ground_drops.len(),
                f.last_world_step.draws.len(),
            );
            for a in f.actors.iter().take(20) {
                let nm = String::from_utf8_lossy(&a.name).trim_matches('\0').to_owned();
                let _ = writeln!(
                    report,
                    "    Actor id={} local={} name={nm:?} pos=({:.1},{:.1},{:.1}) skin={} scale={:.2} merchant={} equip0..8={:?}",
                    a.id.0,
                    a.is_local_player,
                    a.world_pos[0],
                    a.world_pos[1],
                    a.world_pos[2],
                    a.skin_mesh_type,
                    a.scale,
                    a.score.merchant,
                    &a.s_equip[..8]
                );
            }
        }
        if block == AuditBlock::World {
            finish_audit_report(&eng, &out_dir, &mut report);
            return;
        }
    }

    if block.snap_hud() {
        // Stage 08: Open Inventory ('I') & Character Status ('C') + hover over equip/carry slot for Tooltip
        tap_vk(&mut eng, u32::from(b'I'));
        tap_vk(&mut eng, u32::from(b'C'));
        settle_ticks(&mut eng, 4, 12);
        let hover_target = eng.scene_bridge.field_scene().map(|f| {
            for slot in 1..16 {
                let id = GridContainerId::EquipSlot(slot);
                if f.ui.grids.grid(id).is_some_and(|g| g.bitboard.bits != 0) {
                    let r = f.ui.grids.container_rect(id);
                    return (r.x + 16.0, r.y + 16.0);
                }
            }
            let r = f.ui.grids.container_rect(GridContainerId::CarryPage(0));
            (r.x + 18.0, r.y + 18.0)
        });
        if let Some((hx, hy)) = hover_target {
            eng.input.on_cursor_moved(hx as i32, hy as i32);
            settle_ticks(&mut eng, 4, 12);
        }
        snap_stage(&eng, &out_dir, "08_field_inv_char_1024x768", &mut report);

        // Close I & C, open Skills ('S') + send accented chat message
        tap_vk(&mut eng, u32::from(b'I'));
        tap_vk(&mut eng, u32::from(b'C'));
        tap_vk(&mut eng, u32::from(b'S'));
        tap_vk(&mut eng, 0x0D);
        settle_ticks(&mut eng, 2, 10);
        "Auditoria DeRust: ação, coração, nível +15!"
            .chars()
            .for_each(|c| _ = eng.input.push_char(c));
        tap_vk(&mut eng, 0x0D);
        settle_ticks(&mut eng, 6, 16);
        snap_stage(&eng, &out_dir, "09_field_skills_chat", &mut report);

        // Close 'S', open [F5] QoL Hub
        tap_vk(&mut eng, u32::from(b'S'));
        tap_vk(&mut eng, u32::from(VK_F5));
        settle_ticks(&mut eng, 4, 16);
        snap_stage(&eng, &out_dir, "10_field_qol_hub", &mut report);
        tap_vk(&mut eng, u32::from(VK_F5));
        settle_ticks(&mut eng, 2, 12);

        // Stage 11: Move cursor away from EquipSlot, request NPC Shop or open Cargo Vault from nearest merchant
        eng.input.on_cursor_moved(100, 100);
        let merchant = eng.scene_bridge.field_scene().and_then(|f| {
            f.actors
                .iter()
                .find(|a| a.id.0 >= 1000 && (a.score.merchant & 0x0F) != 0)
                .map(|a| (a.id.0, a.score.merchant & 0x0F))
        });
        if let Some((mid, mtype)) = merchant {
            if let Some(f) = eng.scene_bridge.field_scene_mut() {
                if mtype == 2 {
                    let _ = f.ui.hud.panels.set_commerce_panel(
                        tmclient_ui::panel_coordinator::PNL_CARGO,
                        true,
                        &mut f.ui.hud.outbound_packets,
                    );
                } else {
                    f.ui.hud.panels.request_npc_shop(mid, &mut f.ui.hud.outbound_packets);
                }
            }
            settle_ticks(&mut eng, 12, 16);
        }
        snap_stage(&eng, &out_dir, "11_field_npc_shop", &mut report);

        if block == AuditBlock::Hud {
            finish_audit_report(&eng, &out_dir, &mut report);
            return;
        }
        tap_vk(&mut eng, 0x1B);
        settle_ticks(&mut eng, 2, 10);
    }

    if block.snap_vfx() {
        // Stage 12: Trigger VFX billboards + TMFont3 floating damage
        let now_ms = eng.clock.now_ms();
        if let Some(f) = eng.scene_bridge.field_scene_mut() {
            let p = f.actors.local_actor().map_or([2100.0, 0.0, 2100.0], |a| a.world_pos);
            let cid = f.entered.client_id;
            let _ = f.vfx.skills.cast_skill(
                SkillCastRequest {
                    skill: VisualSkill24::FireBall,
                    level: 7,
                    start_pos: [p[0], p[1] + 1.2, p[2]],
                    target_pos: [p[0] + 3.0, p[1] + 1.0, p[2] + 2.0],
                    caster_id: Some(cid),
                    target_id: None,
                    owner_xy: [p[0], p[2]],
                    owner_height: p[1],
                    start_ms: now_ms,
                    fps: 60.0,
                },
                &mut f.vfx.effects,
            );
            f.vfx.damage_numbers.spawn_damage(
                [p[0], p[1] + 2.2, p[2]],
                14_850,
                FloatingDamageKind::DoubleCritical,
                0,
                now_ms,
            );
            f.vfx.damage_numbers.spawn_damage(
                [p[0] + 1.4, p[1] + 1.9, p[2]],
                -2_400,
                FloatingDamageKind::Heal,
                40,
                now_ms,
            );
        }
        settle_ticks(&mut eng, 6, 16);
        snap_stage(&eng, &out_dir, "12_field_vfx_and_damage", &mut report);
    }

    finish_audit_report(&eng, &out_dir, &mut report);
}
