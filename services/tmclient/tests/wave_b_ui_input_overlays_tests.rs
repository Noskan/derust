//! Wave B anti-regression integration tests (`.rc.bin` Visibility, 800x600 Scaling, FIFO Z-order,
//! Input/VK/IME/Clipboard/TTF Clipping, Target HP + Affects, Chat Bubbles/Scroll/90128/Whisper,
//! Nicknames, Guild Marks, and Custom WYD Cursor).

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use tmclient::{
    ClientLaunchOptions, TmClientEngine,
    clock_input::{InputBridge, MouseButtonId},
    entities_render::{ActorId, ActorOverheadHud, FieldActor},
    hud::chat_modals::{ChatTab, chat_layout_rects_sized},
    map_winit_key_event_to_vk, map_winit_key_to_vk, read_clipboard_cp1252,
    scenes::{
        CNF_ACCOUNT_LOGIN_WIRE_BYTES, CNF_CHARACTER_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE,
        MSG_CNF_CHARACTER_LOGIN_OPCODE, copy_cstr_fixed, new_wire_pkt,
    },
    ui_render::{Cp1252FontAtlas, DrawBatcher2D},
    widgets::{
        ScreenRect, TextAlign, UiDrawPrimitive, WidgetArena, WydCursorKind, encode_rc_bin_records, make_edit_record,
        make_rc_record,
    },
    write_clipboard_cp1252,
};
use tmclient_assets::{rc_bin_parser::RcControlKind, tex_set_atlas::UiTextureAtlas};
use tmclient_scene::pkt_wire::OPCODE_CREATE_MOB;
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};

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
    ch[16..22].copy_from_slice(b"WaveBT");
    ch[36] = 0;
    ch[108 + 16..108 + 20].copy_from_slice(&1_000_i32.to_le_bytes());
    ch[108 + 24..108 + 28].copy_from_slice(&1_000_i32.to_le_bytes());
    ch[1042..1044].copy_from_slice(&101_i16.to_le_bytes());
    eng.inject_server_packet(&ch, now_ms);
    let _ = eng.scene_bridge.drain_unsent_outbound();
    eng
}

#[test]
fn wave_b_rc_bin_sprite_tint_800x600_scaling_panel_anchors_and_fifo_z_order() {
    let atlas = UiTextureAtlas::parse_text(
        "[Cursor]\nSetIndex: 0\nItemCount: 4\n0,0,0,32,32,0,0\n0,32,0,32,32,0,0\n0,64,0,32,32,0,0\n0,96,0,32,32,0,0\n\
         [PanelTex]\nSetIndex: 10\nItemCount: 1\n1,0,0,64,32,0,0\n\
         [BtnTex]\nSetIndex: 11\nItemCount: 3\n2,0,0,64,24,0,0\n2,0,24,64,24,0,0\n2,0,48,64,24,0,0\n",
    );

    // 1. D5-01: textured `.rc.bin` sprites with `color = 0x0000_0000` or `0x7777_7777` MUST draw with `0xFFFF_FFFF`!
    let mut invisible_rc = make_rc_record([2, 65_681, 0, 10], [10, 10, 80, 32]);
    invisible_rc.color = 0x0000_0000;
    let mut dimmed_btn = make_rc_record([2, 131_074, 0, 11], [10, 10, 80, 32]);
    dimmed_btn.color = 0x7777_7777_u32 as i32;
    let arena = WidgetArena::from_rc_bin(&encode_rc_bin_records(&[invisible_rc, dimmed_btn]), None).unwrap();
    let mut prims = Vec::new();
    arena.emit_draw_primitives(&atlas, &mut prims);
    assert_eq!(prims.len(), 2);
    for p in &prims {
        match p {
            UiDrawPrimitive::SpriteQuad { color_argb, .. } => {
                assert_eq!(
                    *color_argb, 0xFFFF_FFFF,
                    "textured .rc.bin sprite must use full 0xFFFFFFFF tint"
                );
            }
            other => panic!("expected SpriteQuad, got {other:?}"),
        }
    }

    // 2. D5-02: LIFO z-order matching C++ `TreeNode::AddChild` (`m_pDown` head insertion) —
    //    later sibling (131_074, background, tex=2) draws FIRST underneath, earlier sibling (65_681, tex=1)
    //    draws SECOND on top and wins top-down `hit_test()`!
    assert!(matches!(prims[0], UiDrawPrimitive::SpriteQuad { texture_index: 2, .. }));
    assert!(matches!(prims[1], UiDrawPrimitive::SpriteQuad { texture_index: 1, .. }));
    let hit = arena.hit_test(20.0, 20.0).map(|i| arena.nodes[i].id);
    assert_eq!(
        hit,
        Some(65_681),
        "earlier sibling (inserted before background) must draw on top and win hit_test"
    );

    // 3. D5-02: Real `FieldScene2.bin` 800x600 -> 1280x720 scaling & non-overlapping panel anchors!
    let mut eng = boot_field_engine(1_000);
    let f = eng.scene_bridge.field_scene_mut().unwrap();
    if f.ui.hud.bars.loaded_rc_bin {
        f.ui.hud.bars.layout_for_viewport([1280, 720]);
        let bar_r =
            f.ui.hud
                .bars
                .widgets
                .screen_rect_by_id_and_kind(65_628, RcControlKind::Panel)
                .expect("bottom HUD bar 65628");
        assert!(
            bar_r.width >= 1200.0,
            "bottom HUD 65628 must scale to 1280px viewport width (got {})",
            bar_r.width
        );
        let inv_r =
            f.ui.hud
                .bars
                .widgets
                .screen_rect_by_id_and_kind(589_832, RcControlKind::Panel)
                .expect("PNL_INVEN");
        if let Some(at_r) =
            f.ui.hud
                .bars
                .widgets
                .screen_rect_by_id_and_kind(646, RcControlKind::Panel)
        {
            assert!(
                (at_r.x - inv_r.x).abs() > 200.0,
                "PNL_AUTOTRADE (x={}) must not overlap PNL_INVEN (x={})",
                at_r.x,
                inv_r.x
            );
        }
        for pid in [475_136, 81_921, 86_017] {
            if let Some(pr) =
                f.ui.hud
                    .bars
                    .widgets
                    .screen_rect_by_id_and_kind(pid, RcControlKind::Panel)
            {
                assert!(
                    pr.x > 0.0 || pr.y > 40.0,
                    "panel {pid} must not sit at (0,0) covering HP/MP (got {pr:?})"
                );
            }
        }
    }
}

#[test]
fn wave_b_vk_mapping_repeat_ime_clipboard_caret_and_ttf_font_clipping() {
    // 1. D1-08: VK mapping eliminates `.`/`Delete`, `-`/`Insert`, `% & ' (` arrow, and UTF-8 `0xC3` collisions.
    assert_eq!(map_winit_key_to_vk(&Key::Character(".".into())), Some(0xBE));
    assert_eq!(map_winit_key_to_vk(&Key::Named(NamedKey::Delete)), Some(0x2E));
    assert_eq!(map_winit_key_to_vk(&Key::Character("-".into())), Some(0xBD));
    assert_eq!(map_winit_key_to_vk(&Key::Named(NamedKey::Insert)), Some(0x2D));
    assert_eq!(map_winit_key_to_vk(&Key::Named(NamedKey::PageUp)), Some(0x21));
    assert_eq!(map_winit_key_to_vk(&Key::Named(NamedKey::PageDown)), Some(0x22));
    assert_eq!(map_winit_key_to_vk(&Key::Named(NamedKey::Home)), Some(0x24));
    assert_eq!(map_winit_key_to_vk(&Key::Named(NamedKey::End)), Some(0x23));
    for no_vk in ["%", "&", "(", "ç", "ã", "é"] {
        assert_eq!(
            map_winit_key_to_vk(&Key::Character(no_vk.into())),
            None,
            "{no_vk:?} must NOT collide with Win32 VK codes"
        );
    }
    assert_eq!(
        map_winit_key_event_to_vk(&Key::Character("5".into()), PhysicalKey::Code(KeyCode::Numpad5)),
        Some(0x65)
    );

    // 2. D1-08 / D1-13: OS Backspace key-repeat works AND `reset_all()` preserves `camera_rot_invert`.
    let mut input = InputBridge::new();
    input.set_mouse_capture_flags(true, false);
    assert!(input.on_key_down(0x08));
    assert!(input.on_key_repeat(0x08));
    assert!(input.on_key_repeat(0x08));
    let snap = input.take_frame_snapshot();
    assert_eq!(snap.keys_pressed, vec![0x08, 0x08, 0x08]);
    input.reset_all();
    // Push IME Commit text with PT-BR accents.
    assert_eq!(input.push_text_str("Olá çã!"), 7);
    let snap2 = input.take_frame_snapshot();
    assert_eq!(snap2.typed_cp1252.len(), 7);

    // 3. D1-09: EditableText cursor navigation (Left/Right/Home/End/Delete), blinking caret, & clipboard roundtrip.
    let edit_rec = make_edit_record([10, 0, 32, 0], [20, 20, 160, 20]);
    let mut arena = WidgetArena::from_records(&[edit_rec], None);
    assert!(arena.set_focused_id(Some(10)));
    for &b in b"abcd" {
        arena.on_char_cp1252(b);
    }
    assert!(arena.on_nav_key(0x25)); // Left -> before 'd'
    assert!(arena.on_nav_key(0x25)); // Left -> before 'c'
    arena.on_char_cp1252(b'X');
    assert_eq!(arena.text_bytes(10), Some(b"abXcd".as_slice()));
    assert!(arena.on_nav_key(0x2E)); // Delete 'c'
    assert_eq!(arena.text_bytes(10), Some(b"abXd".as_slice()));
    assert!(arena.on_nav_key(0x24)); // Home
    arena.on_char_cp1252(b'!');
    assert_eq!(arena.text_bytes(10), Some(b"!abXd".as_slice()));

    write_clipboard_cp1252(b"WYD-Clip");
    let pasted = read_clipboard_cp1252();
    assert_eq!(pasted, b"WYD-Clip");

    arena.set_caret_blink(0); // blink ON
    let mut prims = Vec::new();
    arena.emit_draw_primitives(&UiTextureAtlas::default(), &mut prims);
    assert!(
        prims
            .iter()
            .any(|p| matches!(p, UiDrawPrimitive::TextLabel { text_cp1252, .. } if text_cp1252 == b"!abXd")),
        "caret must NOT corrupt EditableText TextLabel bytes"
    );
    assert!(
        prims
            .iter()
            .any(|p| matches!(p, UiDrawPrimitive::SolidRect { dst_rect, .. } if dst_rect.width <= 2.0)),
        "focused EditableText must draw blinking caret SolidRect"
    );

    // 4. D5-10: Engine boots with vector TTF font (proportional glyph widths) and clips overflowing single-line labels.
    let eng = boot_field_engine(2_000);
    let w_i = eng.font_atlas.glyph(b'i').advance_px;
    let w_w = eng.font_atlas.glyph(b'W').advance_px;
    assert!(
        w_w > w_i + 2.0,
        "vector TTF font must have proportional glyph widths ('i'={w_i}, 'W'={w_w})"
    );

    let mut batcher = DrawBatcher2D::new();
    let mut cache = tmclient::gpu::GpuTextureCache::new(false, 8);
    let font = Cp1252FontAtlas::from_ttf_bytes(epaint_default_fonts::UBUNTU_LIGHT, 13.0).unwrap();
    let mut rc = tmclient::BatchRenderCtx {
        font: &font,
        cache: &mut cache,
        vfs: None,
        gpu: None,
        now_ms: 0,
    };
    let narrow_lbl = UiDrawPrimitive::TextLabel {
        dst_rect: ScreenRect::new(0.0, 0.0, 36.0, 16.0),
        text_cp1252: b"VeryLongButtonCaptionThatWouldOverflowWithoutClipping".to_vec(),
        color_argb: 0xFFFF_FFFF,
        shadow: false,
        align: TextAlign::Left,
        check_zero: false,
    };
    tmclient::translate_primitives_to_batcher(&[narrow_lbl], &mut batcher, &mut rc);
    let (verts, _) = batcher.finalize_batches();
    let max_x = verts.iter().map(|v| v.pos[0]).fold(0.0_f32, f32::max);
    assert!(
        max_x <= 40.0,
        "clipped single-line TextLabel must stay within dst_rect.width (max_x={max_x})"
    );
}

#[test]
fn wave_b_target_hp_affects_chat_bubbles_nick_guild_mark_chat_scroll_dropdown_and_cursor() {
    let mut now_ms = 5_000_u32;
    let mut eng = boot_field_engine(now_ms);

    // 1. Spawn mob 1500 (enemy with guild, nick, and affect) & NPC 1600 via `0x0364`!
    let mut mob_pkt = new_wire_pkt(229, OPCODE_CREATE_MOB, 1500, now_ms);
    mob_pkt[12..14].copy_from_slice(&2102_i16.to_le_bytes());
    mob_pkt[14..16].copy_from_slice(&2100_i16.to_le_bytes());
    mob_pkt[16..18].copy_from_slice(&1500_u16.to_le_bytes());
    mob_pkt[18..34].copy_from_slice(&copy_cstr_fixed::<16>(b"BossOrc"));
    mob_pkt[66..68].copy_from_slice(&((19_u16 << 8) | 20).to_le_bytes()); // Affect type 19 (Shield/Buff)
    mob_pkt[130..132].copy_from_slice(&42_u16.to_le_bytes()); // guild = 42
    mob_pkt[132] = 9; // guild_level = 9 (leader)
    mob_pkt[136..138].copy_from_slice(&120_i16.to_le_bytes()); // level = 120
    mob_pkt[136 + 16..136 + 20].copy_from_slice(&500_i32.to_le_bytes()); // max_hp = 500
    mob_pkt[136 + 24..136 + 28].copy_from_slice(&350_i32.to_le_bytes()); // hp = 350
    mob_pkt[202..228].copy_from_slice(&copy_cstr_fixed::<26>(b"WarlordTitle"));
    eng.inject_server_packet(&mob_pkt, now_ms);

    // Send `0x0333` chat from BossOrc -> triggers overhead speech bubble!
    let mut chat_pkt = new_wire_pkt(140, 0x0333, 1500, now_ms);
    chat_pkt[12..25].copy_from_slice(b"For the Horde");
    eng.inject_server_packet(&chat_pkt, now_ms);

    let mut npc_pkt = new_wire_pkt(229, OPCODE_CREATE_MOB, 1600, now_ms);
    npc_pkt[12..14].copy_from_slice(&2098_i16.to_le_bytes());
    npc_pkt[14..16].copy_from_slice(&2100_i16.to_le_bytes());
    npc_pkt[16..18].copy_from_slice(&1600_u16.to_le_bytes());
    npc_pkt[18..34].copy_from_slice(&copy_cstr_fixed::<16>(b"MerchantBob"));
    npc_pkt[136 + 12] = 1; // merchant = 1 (Shop)
    npc_pkt[136 + 16..136 + 20].copy_from_slice(&100_i32.to_le_bytes());
    npc_pkt[136 + 24..136 + 28].copy_from_slice(&100_i32.to_le_bytes());
    eng.inject_server_packet(&npc_pkt, now_ms);

    // Verify `nick`, `chat_bubble`, and `guild_mark_meta` on `FieldActor` & `ActorOverheadHud`!
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        let a: &FieldActor = f.actors.get(ActorId(1500)).expect("BossOrc spawned");
        let hud = ActorOverheadHud::from_actor(a);
        assert_eq!(hud.nick_cp1252, b"WarlordTitle");
        assert_eq!(hud.chat_bubble_cp1252, b"For the Horde");
        assert!(hud.guild_mark_meta.is_some());
        let mut ov = Vec::new();
        hud.emit_2d_primitives([400.0, 300.0], &mut ov);
        assert!(
            ov.iter()
                .any(|p| matches!(p, UiDrawPrimitive::TextLabel { text_cp1252, .. } if text_cp1252 == b"WarlordTitle"))
        );
        assert!(
            ov.iter().any(
                |p| matches!(p, UiDrawPrimitive::TextLabel { text_cp1252, .. } if text_cp1252 == b"For the Horde")
            )
        );
        assert!(
            ov.iter().any(|p| matches!(
                p,
                UiDrawPrimitive::SolidRect { dst_rect, .. } if (dst_rect.width - 16.0).abs() < 0.5 && (dst_rect.height - 12.0).abs() < 0.5
            )),
            "guild mark 16x12 badge must be emitted"
        );
    }

    // 2. Lock target 1500 -> top-center Target HP Bar + Target Name + Target Affect icon emitted!
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        f.ui.combat.locked_target_id = Some(ActorId(1500));
    }
    now_ms += 16;
    eng.step_tick(Some(now_ms)).unwrap();
    let prims = eng.scene_bridge.last_primitives();
    assert!(
        prims.iter().any(|p| matches!(
            p,
            UiDrawPrimitive::TextLabel { text_cp1252, dst_rect, .. }
            if text_cp1252.starts_with(b"BossOrc") && dst_rect.y < 60.0
        )),
        "top-center Target HP nameplate must be emitted for locked target"
    );

    // 3. D5-04: Custom WYD cursor kind switches dynamically (Hand / AttackSword / NpcTalk / Pickup)!
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        f.ui.last_cursor_xy = [400.0, 200.0];
        f.hovered_actor = Some((ActorId(1500), 0xFFFF_0000));
        assert_eq!(f.active_cursor_kind(), WydCursorKind::AttackSword);
        f.hovered_actor = Some((ActorId(1600), 0xFF00_FF00));
        assert_eq!(f.active_cursor_kind(), WydCursorKind::NpcTalk);
        f.hovered_actor = None;
        f.hovered_drop_id = Some(10_001);
        assert_eq!(f.active_cursor_kind(), WydCursorKind::Pickup);
        f.hovered_drop_id = None;
        assert_eq!(f.active_cursor_kind(), WydCursorKind::Hand);
    }

    // 4. D5-05: Chat scrollback (wheel + PgUp/PgDn), resize height, dropdown `90128`, & click-to-whisper!
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        for i in 0..20 {
            let line = format!("[Tester{i}]> hello line {i}");
            f.ui.hud
                .chat
                .append_chat(ChatTab::All, line.as_bytes(), 0xFFFF_FFFF, now_ms + i as u32);
        }
        let bottom_idx = f.ui.hud.chat.tabs[0].start_item_index;
        assert!(bottom_idx > 0, "auto-scroll must pin new chat lines to bottom");

        // Wheel up over chat backdrop scrolls up!
        let lay = chat_layout_rects_sized(
            f.ui.hud.viewport_wh,
            f.ui.hud.bars.loaded_rc_bin,
            f.ui.hud.chat.chat_size_step,
        );
        let h_small = lay.backdrop.height;
        f.ui.hud.handle_button_click(65_686, &eng.bootstrap, now_ms); // cycle_chat_size
        let lay_big = chat_layout_rects_sized(
            f.ui.hud.viewport_wh,
            f.ui.hud.bars.loaded_rc_bin,
            f.ui.hud.chat.chat_size_step,
        );
        assert!(
            lay_big.backdrop.height > h_small + 40.0,
            "chat sizeup must expand backdrop height ({} -> {})",
            h_small,
            lay_big.backdrop.height
        );

        // `90114` toggles dropdown `90128`!
        if f.ui
            .hud
            .bars
            .widgets
            .get_by_kind(90_128, RcControlKind::Panel)
            .is_some()
        {
            assert!(f.ui.hud.handle_button_click(90_114, &eng.bootstrap, now_ms));
            assert!(
                f.ui.hud
                    .bars
                    .widgets
                    .get_by_kind(90_128, RcControlKind::Panel)
                    .unwrap()
                    .visible,
                "90114 must open chat channel dropdown panel 90128"
            );
            assert!(f.ui.hud.handle_button_click(90_131, &eng.bootstrap, now_ms));
            assert!(
                !f.ui
                    .hud
                    .bars
                    .widgets
                    .get_by_kind(90_128, RcControlKind::Panel)
                    .unwrap()
                    .visible
            );
        }
    }

    // Mouse wheel up over chat backdrop scrolls history upward, and clicking row 0 opens `/TesterX `!
    let lay = {
        let f = eng.scene_bridge.field_scene().unwrap();
        chat_layout_rects_sized(
            f.ui.hud.viewport_wh,
            f.ui.hud.bars.loaded_rc_bin,
            f.ui.hud.chat.chat_size_step,
        )
    };
    let before_scroll = eng.scene_bridge.field_scene().unwrap().ui.hud.chat.tabs[0].start_item_index;
    eng.input
        .on_cursor_moved((lay.backdrop.x + 30.0) as i32, (lay.backdrop.y + 8.0) as i32);
    eng.input.on_mouse_wheel(120);
    now_ms += 16;
    eng.step_tick(Some(now_ms)).unwrap();
    let after_scroll = eng.scene_bridge.field_scene().unwrap().ui.hud.chat.tabs[0].start_item_index;
    assert!(
        after_scroll < before_scroll,
        "mouse wheel up over chat backdrop must scroll up ({before_scroll} -> {after_scroll})"
    );

    eng.input.on_mouse_button(MouseButtonId::Left, true);
    now_ms += 16;
    eng.step_tick(Some(now_ms)).unwrap();
    eng.input.on_mouse_button(MouseButtonId::Left, false);
    let f = eng.scene_bridge.field_scene().unwrap();
    assert!(f.ui.hud.chat.typing_active, "clicking chat row must activate typing");
    assert!(
        f.ui.hud.chat.edit_line.starts_with(b"/Tester"),
        "clicking [TesterN]> row must prefill whisper '/TesterN ', got {:?}",
        String::from_utf8_lossy(&f.ui.hud.chat.edit_line)
    );
}

#[test]
fn wave_b_selchar_real_rc_bin_background_draws_under_keypad_and_labels() {
    let (_, overlay_dir) = locate_assets();
    let Some(derust) = overlay_dir else { return };
    let mut eng = TmClientEngine::boot(&ClientLaunchOptions {
        base_dir: derust,
        overlay_dir: None,
        headless: true,
        headless_ticks: 1,
        connect_addr: None,
    })
    .expect("boot headless Derust");
    eng.resize_viewport(1024, 768);
    let mut acc = new_wire_pkt(CNF_ACCOUNT_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE, 0, 1_000);
    acc[12..16].copy_from_slice(&[0x11, 0x22, 0x33, 0x44]);
    // Slot 0 character name at offset 28 + 16 (`STRUCT_SELCHAR.Name[4][16]`), `PosX/PosY` at 28..44, `Name` at 44..108.
    acc[28..30].copy_from_slice(&2100_i16.to_le_bytes());
    acc[36..38].copy_from_slice(&2100_i16.to_le_bytes());
    acc[44..50].copy_from_slice(b"Noskan");
    // Face `Equip[0]` at slot 0 (`44 + 64 + 4*48 = 300`).
    acc[300..302].copy_from_slice(&6_i16.to_le_bytes());
    eng.inject_server_packet(&acc, 1_000);
    let _ = eng.step_tick(Some(1_016)).unwrap();

    // Verify Keypad background sprite (`314x228`) draws BEFORE Keypad digit/title `TextLabel`s!
    let prims = eng.scene_bridge.last_primitives();
    let bg_idx = prims
        .iter()
        .position(|p| matches!(p, UiDrawPrimitive::SpriteQuad { dst_rect, .. } if dst_rect.width >= 300.0 && dst_rect.height >= 220.0))
        .expect("keypad background panel 66436 must be emitted");
    let text_after_bg = prims[bg_idx + 1..]
        .iter()
        .filter(|p| matches!(p, UiDrawPrimitive::TextLabel { text_cp1252, .. } if !text_cp1252.is_empty()))
        .count();
    assert!(
        text_after_bg >= 10,
        "Keypad digit/title TextLabels must draw AFTER background panel 66436 (got {text_after_bg} after bg_idx={bg_idx})"
    );

    if let Ok(diag_dir) = std::env::var("DERUST_SELCHAR_DIAG_DIR") {
        let dir = PathBuf::from(diag_dir);
        let _ = std::fs::create_dir_all(&dir);
        let _ = eng.save_offscreen_png(&dir.join("01_selchar_keypad.png"));
        // Unlock keypad and select slot 0 to inspect CharInfo labels too!
        let unlock = new_wire_pkt(12, 0x0FDE, 0, 1_050);
        eng.inject_server_packet(&unlock, 1_050);
        let _ = eng.step_tick(Some(1_066)).unwrap();
        let _ = eng.save_offscreen_png(&dir.join("02_selchar_charinfo.png"));
    }
}
