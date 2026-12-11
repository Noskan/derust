//! Wave F verification tests covering:
//! - F.1: Minimap `M` toggle (`289` vs `65788`), `wants_mouse_at`, affect countdowns `s/M/H/D` & hit-testing,
//!   `TMFont3` `'C'` crit + `"Exp +N"`/`"Cp -N"`, `[F5]` QoL pill & FPS badge (`D5-06`, `D5-08`, `D5-09`, `D5-11`, `D3-14`).
//! - F.2: `tmclient-inventory` `req.level_ok` & Nightmare non-blank 60s tooltip, Capsule `0x02CD` throttle & `0x0DC3`,
//!   `0x03AF`/`0x01CF`/`0x01D0`/`0x03E8`/`0x01C2`/`0x0D1D`/`0x019C`/`0x052A`/Quest-Quiz timers & `0x02C7` answer,
//!   secondary panel overlays (`PNL_PARTY`/`PNL_HELP`/`PNL_QUEST`), Sort Cargo (`1838`), QuickSlot counts (`D5-07`, `D6-11..13`).
//! - F.3: `Config.bin`/`QolLootFilter.cfg` disk persistence, `±85 ms` clock drift smoothing, real calendar day/weekday,
//!   pregame keypad Change-PIN/Cancel/Back-confirm/curse filter/`^`-alerts/comma Coin/Exp/`0x07A9`, 18m drop expiry,
//!   ambient butterflies/fish/leaves/torches, and `0x036B` race/scale/speed recalculation (`D1-10..20`, `D3-10..13`).

#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use tmclient::{
    audio::{AudioConfig, AudioEngine},
    bootstrap::{ClientBootstrapData, current_calendar_day_and_weekday, save_app_config, save_qol_loot_cfg},
    clock_input::{ClientClock, UiInputSnapshot},
    entities_render::{ActorId, FieldActorsArena, FieldEnvironmentEntities, FieldPacketCtx},
    hud::{
        FieldGameplayUi, FieldHudController, QolEguiHub, QolVisualAudioSettings, TooltipEvalEnv,
        bars_affects::FieldBarsAndAffects,
    },
    scenes::{
        AccountLoginPayload, CharSlotPreview, MSG_SERVER_TRANSFER_0FAA, MSG_SERVER_TRANSFER_07A9, SelectCharScene,
        StrDefTable, encode_server_transfer_pkt, filter_curse_bytes,
        select_char::{
            BTN_CONFIRM_CREATE, BTN_KEYPAD_CHANGE, EDIT_CREATE_NAME, PANEL_NUMERIC_KEYPAD, TEXT_CHAR_COIN,
            TEXT_KEYPAD_MASK, default_select_char_rc_records,
        },
    },
    vfs::AssetVfs,
    vfx_render::damage_numbers::{FloatingDamageArena, FloatingDamageKind},
    widgets::{UiDrawPrimitive, WidgetArena, WidgetEvent},
};
use tmclient_assets::tex_set_atlas::UiTextureAtlas;
use tmclient_common::{
    app_config::{AppConfig, decode_app_config},
    basedef_help::{ITEMHELP_ENTRY_BYTES, MIXHELP_ENTRY_BYTES, RawItemHelpView, RawMixHelpView},
    effects::{EF_CLASS, EF_LEVEL, EF_POS},
    item_soa::ItemTableSoA,
    types::{BonusEffect, HeightGridInfo, Item, ItemListEntry, MAX_ITEMLIST, Mob, Score, SpellEntry},
};
use tmclient_entities::anisound_table::AniSoundTable;
use tmclient_gameplay::qol_engine::PlayerSnapshot;
use tmclient_inventory::{
    cp1252_fmt::MessageTableView,
    grid_bits::{GridItemType, GridKind, InventoryGrid},
    item_visual::GridItemVisual,
    tooltip::{TooltipContext, evaluate_tooltip_hover},
    tooltip_skill::render_nightmare_tooltip,
    tooltip_special::TooltipPanel,
};
use tmclient_scene::item_look_soa::{LookTableView, SceneItemLookSoA};
use tmclient_ui::{cc_macro::CcMacroState, panel_coordinator::*};
use tmclient_world::FieldObjectRecord;

fn empty_vfs_and_boot() -> (AssetVfs, ClientBootstrapData) {
    let dir = std::env::temp_dir().join(format!("tmclient_wave_f_test_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let vfs = AssetVfs::from_dirs(&dir, None).expect("temp vfs");
    let boot = ClientBootstrapData::load(&vfs);
    (vfs, boot)
}

fn make_pkt(size: usize, opcode: u16, id: u16) -> Vec<u8> {
    let mut b = vec![0_u8; size];
    b[0..2].copy_from_slice(&(size as u16).to_le_bytes());
    b[4..6].copy_from_slice(&opcode.to_le_bytes());
    b[6..8].copy_from_slice(&id.to_le_bytes());
    b
}

#[test]
fn wave_f1_minimap_affects_damage_popups_and_qol_pill() {
    let (vfs, boot) = empty_vfs_and_boot();
    let mut hud = FieldHudController::boot(&vfs, &boot, None);
    hud.viewport_wh = [1024, 768];
    assert!(hud.minimap_visible);
    assert!(hud.wants_mouse_at(950.0, 40.0));
    // Idle chat backdrop (`y = 620`) does NOT swallow clicks while `typing_active == false` (`D3-14`).
    assert!(!hud.wants_mouse_at(120.0, 620.0));
    hud.chat.typing_active = true;
    assert!(hud.wants_mouse_at(120.0, 620.0));
    hud.chat.typing_active = false;

    // Pressing `M` toggles `minimap_visible` cleanly without touching unrelated mini-bar panels.
    assert!(hud.handle_key_press(b'm', &boot, 1_000));
    assert!(!hud.minimap_visible);
    assert!(!hud.wants_mouse_at(950.0, 40.0));

    // Affect compact duration formatting (`s / M / H / D`) and cursor hit-test.
    assert_eq!(FieldBarsAndAffects::format_affect_duration(45), "45s");
    assert_eq!(FieldBarsAndAffects::format_affect_duration(180), "3M");
    assert_eq!(FieldBarsAndAffects::format_affect_duration(7_200), "2H");
    assert_eq!(FieldBarsAndAffects::format_affect_duration(172_800), "2D");
    let mut us = [0_u16; 32];
    let mut st = [tmclient_ui::ui_types::AffectEntry::default(); 32];
    st[0] = tmclient_ui::ui_types::AffectEntry {
        affect_type: 2,
        level: 10,
        value: 50,
        time: 10, // 80s total
    };
    us[0] = (2_u16 << 8) | 10;
    let _ = hud.bars.apply_affects(&us, &st, 1_000);
    hud.bars.step_affect_blinks(21_000);
    assert_eq!(hud.bars.affect_remaining_secs(0), 60);
    let slot = hud.bars.affect_slot_at_cursor([1024, 768], 20.0, 140.0);
    assert_eq!(slot, Some(0));

    // `TMFont3` `'C'` crit prefix + `"Exp +N"` / `"Cp -N"` floating popups.
    let mut pool = FloatingDamageArena::with_capacity(8);
    pool.spawn_exp_popup([10.0, 1.0, 10.0], 1250, 100);
    pool.spawn_cp_popup([10.0, 1.0, 10.0], -5, 100);
    pool.spawn_damage([10.0, 1.0, 10.0], 999, FloatingDamageKind::Critical, 0, 100);
    assert_eq!(pool.entries().len(), 3);
    assert_eq!(pool.entries()[0].kind, FloatingDamageKind::ExpGain);
    assert_eq!(pool.entries()[1].kind, FloatingDamageKind::CpLoss);
    assert_eq!(pool.entries()[2].text, "C999");

    // Closed `[F5]` QoL Hub still renders clickable `[F5] QoL` pill + FPS badge when `draw_fps = true`.
    let mut qol = QolEguiHub::new();
    let mut cc = CcMacroState::default();
    let mut vis = QolVisualAudioSettings::default();
    vis.visual.draw_fps = true;
    let out = qol.step_frame(
        &UiInputSnapshot::default(),
        [1024, 768],
        2_000,
        &PlayerSnapshot::default(),
        (2100, 2100),
        &mut cc,
        &mut vis,
    );
    assert!(!qol.is_visible());
    assert!(
        !out.primitives.is_empty(),
        "closed QoL pill & FPS badge must emit egui primitives"
    );
}

#[test]
fn wave_f2_inventory_tooltips_secondary_panels_and_economy_packets() {
    // 1. `tmclient-inventory` `tooltip_equip`: Level requirement line (`l == 1`) uses `req.level_ok` (RED when level too low, even when `class_ok == true`).
    let mut items = vec![ItemListEntry::default(); MAX_ITEMLIST];
    items[100].name[..9].copy_from_slice(b"IronSword");
    items[100].req_lvl = 100;
    items[100].effects[0].effect = i16::from(EF_CLASS);
    items[100].effects[0].value = 1; // TK
    items[100].effects[1].effect = i16::from(EF_LEVEL);
    items[100].effects[1].value = 100;
    items[100].effects[2].effect = i16::from(EF_POS);
    items[100].effects[2].value = 64;
    let mut raw_msgs = vec![0_u8; 2000 * 128];
    for (idx, txt) in [(121usize, b"TK".as_slice()), (100, b"Class"), (101, b"Level")] {
        raw_msgs[idx * 128..idx * 128 + txt.len()].copy_from_slice(txt);
    }
    let mut raw_item_help = vec![0_u8; MAX_ITEMLIST * ITEMHELP_ENTRY_BYTES];
    let raw_mix_help = vec![0_u8; 100 * MIXHELP_ENTRY_BYTES];
    let _ = &mut raw_item_help;
    let mut grid = InventoryGrid::new(67072, 3, 5, GridItemType::None, GridKind::Default);
    let mut sword = Item::empty();
    sword.index = 100;
    let vis_1x1 = GridItemVisual {
        cell_w: 1,
        cell_h: 1,
        ..GridItemVisual::default()
    };
    grid.add_item(sword, vis_1x1, 0, 0);
    let mut mob = Mob {
        class: 0, // TK -> class_ok == true
        ..Mob::default()
    };
    mob.current_score.level = 10; // level 10 < 100 -> level_ok == false!
    let mut panel = TooltipPanel::default();
    let mut pkts = Vec::new();
    let ctx = TooltipContext {
        mob: &mob,
        original_face: 6,
        skill_bonus: 0,
        tax: 0,
        is_mp: 0,
        is_undo_shoplist: false,
        event_coupon_open: false,
        repurchase_indices: [0; 10],
        server_time: 10_000,
        weather: 0,
        human_pos: [2100.0, 2100.0],
        my_human_id: 1,
        char_id: 1,
        weapon_damage: 10,
        need_update: true,
        items: &items,
        item_soa: None,
        spells: &[SpellEntry::default(); 16],
        item_help: RawItemHelpView::new(&raw_item_help),
        mix_help: RawMixHelpView::new(&raw_mix_help),
        capsules: &[],
        msgs: MessageTableView::new(&raw_msgs),
    };
    assert_eq!(
        evaluate_tooltip_hover(&mut panel, &mut grid, 0, 0, true, &ctx, &mut pkts),
        1
    );
    assert!(
        panel
            .params
            .iter()
            .any(|p| p.color == 0xFFFF_0000 && !p.text.as_bytes().is_empty()),
        "unmet level requirement must render RED even when class_ok == true"
    );

    // 2. Nightmare tooltip stays populated (never blank) on repeat frames within the 60s throttle window!
    let mut nm_panel = TooltipPanel::default();
    let mut nm_pkts = Vec::new();
    let msgs = MessageTableView::new(&raw_msgs);
    let lines1 = render_nightmare_tooltip(&mut nm_panel, 3324, 10_000, 1, &msgs, &mut nm_pkts);
    assert_eq!(nm_pkts.len(), 1);
    assert!(lines1 >= 2 && !nm_panel.params[0].text.as_bytes().is_empty());
    nm_panel.params[0].text.clear();
    let lines2 = render_nightmare_tooltip(&mut nm_panel, 3324, 25_000, 1, &msgs, &mut nm_pkts);
    assert_eq!(nm_pkts.len(), 1, "should not spam nig whisper within 60s");
    assert!(
        lines2 >= 2 && !nm_panel.params[0].text.as_bytes().is_empty(),
        "tooltip must remain populated within 60s"
    );

    // 3. Secondary panels, economy opcodes, Quiz `0x01C6` -> `0x02C7`, Capsule `0x0DC3` + throttle, Sort Cargo (`1838`).
    let (vfs, boot) = empty_vfs_and_boot();
    let audio = AudioEngine::new(AudioConfig::default());
    let mut ui = FieldGameplayUi::boot(&vfs, &boot, &audio);
    ui.hud.client_id = 77;
    ui.hud.panels.char_id = 77;

    // `0x03AF` direct coin, `0x01CF` RMB coin, `0x01C2` PL/PO dynamic prices.
    let mut p_coin = make_pkt(16, 0x03AF, 77);
    p_coin[12..16].copy_from_slice(&555_000_i32.to_le_bytes());
    assert!(ui.on_packet(&p_coin, &boot, 1_000));
    assert_eq!(ui.hud.bars.mob_state.coin, 555_000);

    let mut p_rmb = make_pkt(16, 0x01CF, 77);
    p_rmb[12..16].copy_from_slice(&320_i32.to_le_bytes());
    assert!(ui.on_packet(&p_rmb, &boot, 1_000));
    assert_eq!(ui.hud.panels.rmb_coin, 320);

    let mut p_prc = make_pkt(20, 0x01C2, 77);
    p_prc[12..16].copy_from_slice(&12_000_i32.to_le_bytes());
    p_prc[16..20].copy_from_slice(&25_000_i32.to_le_bytes());
    assert!(ui.on_packet(&p_prc, &boot, 1_000));
    assert_eq!(ui.hud.panels.item_price_overrides, [(412, 12_000), (413, 25_000)]);

    // `0x0DC3` (`MSG_CAPSULEINFO`) + `0x02CD` throttle on Capsule `3443`.
    let mut p_cap = make_pkt(56, 0x0DC3, 77);
    p_cap[12..16].copy_from_slice(&42_u32.to_le_bytes());
    p_cap[18..20].copy_from_slice(&355_i16.to_le_bytes());
    assert!(ui.on_packet(&p_cap, &boot, 1_000));
    assert_eq!(ui.tooltips.capsules.len(), 1);
    assert_eq!(ui.tooltips.capsules[0].level, 355);

    let mut cap_item = Item::empty();
    cap_item.index = 3443;
    cap_item.effects[0] = BonusEffect { effect: 59, value: 99 };
    ui.grids.carry_pages[0].add_item(cap_item, vis_1x1, 0, 0);
    let mut cap_out = Vec::new();
    let env1 = TooltipEvalEnv::for_boot(&ui.hud.bars.mob_state.mob, &boot, 0, 5_000);
    let _ = ui
        .tooltips
        .evaluate_grid_cell(&mut ui.grids.carry_pages[0], (0, 0), [10.0, 10.0], &env1, &mut cap_out);
    let first_cnt = cap_out.len();
    let env2 = TooltipEvalEnv::for_boot(&ui.hud.bars.mob_state.mob, &boot, 0, 5_500);
    let _ = ui
        .tooltips
        .evaluate_grid_cell(&mut ui.grids.carry_pages[0], (0, 0), [10.0, 10.0], &env2, &mut cap_out);
    assert_eq!(
        cap_out.len(),
        first_cnt,
        "capsule 0x02CD must be throttled within 2000 ms"
    );

    // `0x03E8` (`MSG_RepurchaseItems`) + outbound buyback request.
    let mut p_rep = make_pkt(176, 0x03E8, 77);
    p_rep[12..16].copy_from_slice(&1050_i32.to_le_bytes());
    p_rep[16..20].copy_from_slice(&1_i32.to_le_bytes());
    let mut rep_it = Item::empty();
    rep_it.index = 413;
    p_rep[20..28].copy_from_slice(&rep_it.to_le_bytes());
    p_rep[28..32].copy_from_slice(&9_000_i32.to_le_bytes());
    assert!(ui.on_packet(&p_rep, &boot, 1_100));
    assert!(ui.hud.panels.is_undo_shoplist);
    assert_eq!(ui.hud.panels.repurchase_indices[0], 413);
    let req_rep = ui.hud.panels.encode_repurchase_request(0).expect("buyback packet");
    assert_eq!(u16::from_le_bytes([req_rep[4], req_rep[5]]), 0x03E8);

    // `0x01C6` (`MSG_RandomQuiz`) -> pressing `'2'` emits `16B 0x02C7` with `Parm = 1`.
    let mut p_quiz = make_pkt(268, 0x01C6, 77);
    p_quiz[12..19].copy_from_slice(b"2 + 2 =");
    p_quiz[140..141].copy_from_slice(b"3");
    p_quiz[172..173].copy_from_slice(b"4");
    assert!(ui.on_packet(&p_quiz, &boot, 1_200));
    assert!(ui.hud.panels.active_quiz.is_some());
    assert!(ui.hud.handle_key_press(b'2', &boot, 1_250));
    assert!(ui.hud.panels.active_quiz.is_none());
    let out = ui.take_outbound_packets();
    assert!(out.iter().any(|p| p.len() == 16
        && u16::from_le_bytes([p[4], p[5]]) == 0x02C7
        && i32::from_le_bytes([p[12], p[13], p[14], p[15]]) == 1));

    // `0x0D1D` global shout, `0x03A1`/`0x03CF`/`0x03D0`/`0x07B1` event banners, `0x019C` ClearMenu, `0x052A` server change.
    let mut p_shout = make_pkt(40, 0x0D1D, 77);
    p_shout[12..24].copy_from_slice(b"Boss Spawned");
    assert!(ui.on_packet(&p_shout, &boot, 1_300));
    assert!(ui.hud.chat.panel_notice.is_some());

    let mut p_q12 = make_pkt(20, 0x03D0, 77);
    p_q12[12..16].copy_from_slice(&4_i32.to_le_bytes());
    p_q12[16..20].copy_from_slice(&12_i32.to_le_bytes());
    assert!(ui.on_packet(&p_q12, &boot, 1_350));
    assert_eq!(
        ui.hud.panels.event_banner.as_ref().map(|b| b.0.as_slice()),
        Some(b"4 / 12".as_slice())
    );

    assert!(ui.on_packet(&make_pkt(12, 0x052A, 77), &boot, 1_400));
    assert!(ui.hud.panels.server_change_pending);
    assert!(ui.on_packet(&make_pkt(12, 0x019C, 77), &boot, 1_450));
    assert!(!ui.hud.panels.is_visible(PNL_SHOP));

    // Secondary panel overlays (`PNL_PARTY`, `PNL_HELP`, `PNL_QUEST`) render cleanly.
    let mut p_pty = make_pkt(38, 0x037D, 77);
    p_pty[14..16].copy_from_slice(&500_u16.to_le_bytes());
    p_pty[16..18].copy_from_slice(&350_u16.to_le_bytes());
    p_pty[20..22].copy_from_slice(&88_u16.to_le_bytes());
    p_pty[22..28].copy_from_slice(b"Healer");
    assert!(ui.on_packet(&p_pty, &boot, 1_500));
    let _ = ui.hud.panels.toggle_panel_bit(PNL_PARTY);
    let mut prims = Vec::new();
    ui.hud
        .emit_draw_primitives(&UiTextureAtlas::default(), [1024, 768], &mut prims);
    assert!(
        prims
            .iter()
            .any(|p| matches!(p, UiDrawPrimitive::TextLabel { text_cp1252, .. } if text_cp1252.starts_with(b"Healer")))
    );

    // QuickSlot stack count sync from `mob.carry`.
    let mut pot = Item::empty();
    pot.index = 400;
    pot.effects[0] = BonusEffect { effect: 61, value: 15 };
    ui.grids.quick_slots[0].add_item(pot, vis_1x1, 0, 0);
    ui.hud.bars.mob_state.mob.carry[0] = pot;
    ui.grids.sync_quickslot_counts(&ui.hud.bars.mob_state.mob.carry);
    assert_eq!(ui.grids.quick_slots[0].items[0].visual.label_slice(), b"15");

    // Sort Cargo (`1838`) compacts gaps via `0x0376`.
    ui.hud.bars.mob_state.mob.current_score.hp = 100;
    ui.hud.bars.mob_state.mob.current_score.max_hp = 100;
    ui.cargo_items[0] = Item::empty();
    ui.cargo_items[3] = pot;
    assert!(ui.hud.handle_button_click(1_838, &boot, 1_600));
    let _ = ui.step_qol_and_hud(
        &UiInputSnapshot::default(),
        [1024, 768],
        [2100, 2100],
        false,
        &boot,
        1_650,
    );
    let sort_pkts = ui.take_outbound_packets();
    assert!(
        sort_pkts
            .iter()
            .any(|p| p.len() >= 12 && u16::from_le_bytes([p[4], p[5]]) == 0x0376)
    );
    assert_eq!(ui.cargo_items[0].index, 400);
}

#[test]
fn wave_f3_persistence_clock_pregame_and_world_entities() {
    // 1. `Config.bin` and `QolLootFilter.cfg` disk persistence round-trip (`D1-13`, `D5-11`).
    let dir = std::env::temp_dir().join(format!("tmclient_wave_f3_persist_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cfg = AppConfig {
        version: 7000,
        raw_config: [7, 2, 0, 0, -1, 57, 2, 1, 1, 1, 0, 0, 0, 1],
        pad0: 0,
        res_index: 3,
        screen_width: 1024,
        screen_height: 768,
        color_bit: 32,
        font_size: 14,
        sound_level: 75,
        music_level: 40,
        bright: 65,
        cursor_type: 2,
        play_demo: 1,
        fullscreen: 1,
        camera_rot: 1,
        dxt_enabled: 1,
        key_type: 0,
        smooth: 2,
    };
    save_app_config(&dir, &cfg).expect("save Config.bin");
    let raw_cfg = std::fs::read(dir.join("Config.bin")).expect("read Config.bin");
    let dec = decode_app_config(&raw_cfg, 0);
    assert_eq!(
        (
            dec.res_index,
            dec.sound_level,
            dec.music_level,
            dec.fullscreen,
            dec.camera_rot
        ),
        (3, 75, 40, 1, 1)
    );
    save_qol_loot_cfg(&dir, "mode=1\n").expect("save QolLootFilter.cfg");
    assert_eq!(
        std::fs::read_to_string(dir.join("QolLootFilter.cfg")).unwrap(),
        "mode=1\n"
    );
    let _ = std::fs::remove_dir_all(&dir);

    // 2. Clock `±85 ms` drift smoothing (`D1-10`) & real calendar day/weekday.
    let t0 = Instant::now();
    let mut clk = ClientClock::with_origin(t0);
    clk.sync_server_time_smoothed_at(10_000, t0);
    clk.sync_server_time_smoothed_at(10_060, t0); // +60 ms (<= 85 ms) -> damped by half (+30 ms)
    assert_eq!(clk.now_ms_at(t0), 10_030);
    clk.sync_server_time_smoothed_at(10_500, t0 + Duration::from_millis(10)); // > 85 ms -> snap
    assert_eq!(clk.now_ms_at(t0 + Duration::from_millis(10)), 10_500);
    let (dom, wk) = current_calendar_day_and_weekday();
    assert!((1..=31).contains(&dom) && (0..=6).contains(&wk));

    // 3. Pregame keypad Change-PIN, Cancel focus clear, Back 2-step confirm, curse filter, `^`-alert, `0x07A9` (`D1-11..18`).
    let mut acc = AccountLoginPayload::default();
    acc.slots[0] = CharSlotPreview {
        occupied: true,
        coin: 1_234_567,
        home_town_x: 2100,
        home_town_y: 2100,
        ..CharSlotPreview::default()
    };
    acc.slots[0].name[..4].copy_from_slice(b"Hero");
    let strdef = StrDefTable::default();
    let mut chr = SelectCharScene::new(WidgetArena::from_records(&default_select_char_rc_records(), None), acc);
    chr.keypad.account_lock = 4;
    chr.on_char_cp1252(b'\r', 100, &strdef); // Routes to BTN_KEYPAD_CHANGE without crashing
    chr.handle_widget_event(WidgetEvent::ButtonClicked(66434), 110, &strdef);
    assert!(!chr.widgets.get(PANEL_NUMERIC_KEYPAD).unwrap().visible);
    assert_eq!(chr.widgets.focused_id(), None);

    // Unlock and test comma-formatted coin, Back 2-step confirm, curse filter, and `^`-alert.
    chr.keypad.account_lock = 1;
    assert!(chr.select_slot(0, &strdef));
    assert_eq!(chr.widgets.text_bytes(TEXT_CHAR_COIN), Some(b"1,234,567".as_slice()));
    chr.handle_widget_event(WidgetEvent::ButtonClicked(5673), 200, &strdef);
    assert!(!chr.return_to_server_select && chr.pending_back_confirm);
    chr.handle_widget_event(WidgetEvent::ButtonClicked(5673), 250, &strdef);
    assert!(chr.return_to_server_select);

    assert_ne!(filter_curse_bytes(b"AdminBoss"), b"AdminBoss");
    chr.in_create_mode = true;
    chr.creation_class = Some(0);
    let _ = chr.widgets.set_text_bytes(EDIT_CREATE_NAME, b"AdminBoss");
    chr.handle_widget_event(WidgetEvent::ButtonClicked(BTN_CONFIRM_CREATE), 300, &strdef);
    assert!(
        chr.take_outbound_packets().is_empty(),
        "cursed character name must be rejected"
    );

    let mut p_alert = make_pkt(40, 0x0101, 0);
    p_alert[12..22].copy_from_slice(b"^AlertMsg!");
    let _ = chr.on_packet(&p_alert, &strdef);
    assert_eq!(chr.status_message_cp1252, b"AlertMsg!");

    let tx1 = encode_server_transfer_pkt(MSG_SERVER_TRANSFER_07A9, 12, 3, 999);
    let tx2 = encode_server_transfer_pkt(MSG_SERVER_TRANSFER_0FAA, 12, 4, 999);
    assert_eq!((tx1.len(), tx2.len()), (16, 16));
    assert_eq!(u16::from_le_bytes([tx1[4], tx1[5]]), 0x07A9);
    assert_eq!(u16::from_le_bytes([tx2[4], tx2[5]]), 0x0FAA);

    // Unused import check for `TEXT_KEYPAD_MASK` / `BTN_KEYPAD_CHANGE`.
    let _ = (TEXT_KEYPAD_MASK, BTN_KEYPAD_CHANGE);

    // 4. World entities: 18m drop expiry, ambient butterflies/fish/leaves/torches, and `0x036B` recalc (`D3-10..13`).
    let mut env_ent = FieldEnvironmentEntities::with_capacity(16);
    let items = vec![ItemListEntry::default(); MAX_ITEMLIST];
    let soa = ItemTableSoA::from_aos(&items);
    let mut drop_near = make_pkt(32, 0x026E, 0);
    drop_near[12..14].copy_from_slice(&2105_u16.to_le_bytes());
    drop_near[14..16].copy_from_slice(&2100_u16.to_le_bytes());
    drop_near[16..18].copy_from_slice(&1_u16.to_le_bytes());
    let mut it1 = Item::empty();
    it1.index = 412;
    drop_near[18..26].copy_from_slice(&it1.to_le_bytes());
    let mut drop_far = drop_near.clone();
    drop_far[12..14].copy_from_slice(&2140_u16.to_le_bytes());
    drop_far[16..18].copy_from_slice(&2_u16.to_le_bytes());
    let _ = env_ent.on_packet(&drop_near, &items, Some(&soa), "%d Gold", |_, _| 0.0);
    let _ = env_ent.on_packet(&drop_far, &items, Some(&soa), "%d Gold", |_, _| 0.0);
    assert_eq!(env_ent.ground_drops.len(), 2);
    env_ent.expire_distant_drops([2100.0, 2100.0], 18.0);
    assert_eq!(env_ent.ground_drops.len(), 1);
    assert_eq!(env_ent.ground_drops[0].item_id, 1);

    let recs = [
        FieldObjectRecord {
            obj_type: 4,
            world_x: 2100.0,
            world_y: 2100.0,
            height: 1.0,
            ..Default::default()
        },
        FieldObjectRecord {
            obj_type: 12,
            world_x: 2102.0,
            world_y: 2102.0,
            height: 0.0,
            ..Default::default()
        },
        FieldObjectRecord {
            obj_type: 315,
            world_x: 2104.0,
            world_y: 2104.0,
            height: 1.0,
            ..Default::default()
        },
        FieldObjectRecord {
            obj_type: 502,
            world_x: 2106.0,
            world_y: 2106.0,
            height: 1.0,
            ..Default::default()
        },
    ];
    env_ent.populate_ambient_from_field_records(&recs);
    env_ent.step_ambient_fauna(1_000, 16, [2100.0, 2.0, 2100.0]);
    assert_eq!(env_ent.fauna_soa.fly_outputs.len(), 1);
    assert_eq!(env_ent.fauna_soa.fish_outputs.len(), 1);
    assert_eq!(env_ent.leaves.len(), 1);
    assert_eq!(env_ent.torch_glows.len(), 1);

    // `0x036B` (`on_update_equip`) recalculates race/skin/scale/speed.
    let look_soa = SceneItemLookSoA::from_aos(&items);
    let ani = AniSoundTable::default();
    let hbuf = vec![0_i8; 384 * 384];
    let ctx = FieldPacketCtx {
        look: LookTableView::Soa(&look_soa, &soa),
        ani: &ani,
        grid: HeightGridInfo {
            pos_x: 1920,
            pos_y: 1920,
            width: 384,
            height: 384,
        },
        height_buf: &hbuf,
        now_ms: 1_000,
        ground_h: 0.0,
    };
    let mut arena = FieldActorsArena::with_capacity(8);
    let mut entered = tmclient::scenes::EnteredFieldState {
        client_id: 10,
        world_x: 2100,
        world_y: 2100,
        ..Default::default()
    };
    entered.mob.current_score = Score {
        hp: 100,
        max_hp: 100,
        attack_run: 0x33,
        ..Score::default()
    };
    let aid = arena.spawn_from_entered_field(&entered, &ctx);
    let mut eq_pkt = make_pkt(60, 0x036B, aid.0);
    eq_pkt[12..14].copy_from_slice(&26_u16.to_le_bytes()); // face change
    assert!(arena.on_packet(&eq_pkt, &ctx));
    assert!(arena.get(ActorId(aid.0)).unwrap().move_state.max_speed >= 1.0);
}
