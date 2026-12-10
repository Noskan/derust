//! Wave 19 Part B integration tests against real `build/derust-cliente/Derust/` + `data/global/`
//! (`ItemList.bin`, `SkillData.bin`, `strdef.bin`, `ItemHelp.dat`, `MixHelp.dat`, `itemicon.bin`,
//! `UI/ItemIcon01.wyt`), verifying `GridBitboard64` occupancy, `ItemIcon` UV projection, drag-drop
//! `MSG_SwapItem` + volatile `MSG_UseItem` highlights, `Ctrl+Right-Click` page-3 equip/unequip,
//! and viewport-clamped colored multi-line `TooltipPanel` rendering (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

use std::{
    fs,
    path::{Path, PathBuf},
};
#[rustfmt::skip]
use tmclient::{
    bootstrap::{ClientBootstrapData, cp1252_to_string}, bridge_2d::BatchRenderCtx,
    gpu::{GpuTextureCache, TextureHandle},
    hud::{
        drag_trade::{
            DragTradeController, DragTradeEnv, HIGHLIGHT_BLOCKED_RED, HIGHLIGHT_VALID_GREEN, HIGHLIGHT_VOLATILE_YELLOW,
            HoverHighlight, OPCODE_BUY, OPCODE_DROP_ITEM, OPCODE_SELL, OPCODE_SET_SHORT_SKILL, OPCODE_SPLIT_ITEM,
            OPCODE_SWAP_ITEM, OPCODE_USE_ITEM,
        },
        grids_view::{
            FieldGridsManager, GOLD_BAG_ITEM_ID, GridContainerId, OPCODE_SEND_CARGO, OPCODE_SEND_ITEM,
            OPCODE_SHOP_LIST, OPEN_CARGO, ensure_item_icon_sheet, resolve_item_icon_quad,
        },
        tooltips_view::{FieldTooltipRenderer, TooltipEvalEnv},
    },
    scenes::{EnteredFieldState, copy_cstr_fixed, new_wire_pkt},
    ui_render::{Cp1252FontAtlas, DrawBatcher2D}, vfs::AssetVfs, widgets::{ScreenRect, UiDrawPrimitive},
};
use tmclient_common::{
    basedef_help::RawMixHelpView,
    effects::{EF_AMOUNT, EF_DAMAGE, EF_GRID, EF_POS, EF_SANC, EF_VOLATILE},
    item_ability::get_item_ability,
    item_equip::can_equip,
    types::{BonusEffect, Item, ItemListEntry, Mob, Score},
};
use tmclient_inventory::item_visual::resolve_grid_item_visual;

fn workspace_repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn locate_derust_dir(root: &Path) -> Option<PathBuf> {
    let direct = root.join("build/derust-cliente/Derust");
    if direct.is_dir() {
        return Some(direct);
    }
    let dot_git = fs::read_to_string(root.join(".git")).ok()?;
    let gitdir = Path::new(dot_git.strip_prefix("gitdir:")?.trim());
    let shared = gitdir.parent()?.parent()?.parent()?.join("build/derust-cliente/Derust");
    shared.is_dir().then_some(shared)
}

#[rustfmt::skip]
fn load_real_fixture() -> (AssetVfs, ClientBootstrapData, FieldTooltipRenderer, FieldGridsManager, bool) {
    let root = workspace_repo_root();
    let derust_dir = locate_derust_dir(&root);
    let vfs = AssetVfs::from_dirs(&root.join("data/global"), derust_dir.as_deref()).expect("index real data/global + Derust VFS");
    (vfs.clone(), ClientBootstrapData::load(&vfs), FieldTooltipRenderer::new(&vfs), FieldGridsManager::new(Some(&vfs)), derust_dir.is_some())
}

#[rustfmt::skip]
fn mk_item(index: i16, e0: (u8, u8), e1: (u8, u8), e2: (u8, u8)) -> Item {
    Item { index, effects: [BonusEffect { effect: e0.0, value: e0.1 }, BonusEffect { effect: e1.0, value: e1.1 }, BonusEffect { effect: e2.0, value: e2.1 }] }
}

#[rustfmt::skip]
fn mk_env<'a>(mob: &'a Mob, shop_target: u16, now_ms: u32, items: &'a [ItemListEntry], mix_help: RawMixHelpView<'a>) -> DragTradeEnv<'a> {
    DragTradeEnv { mob, original_face: i32::from(mob.equip[0].index), char_id: 10, my_human_id: 10, cargo_id: 99, shop_target, is_undo_shoplist: false, world_xy: [2105, 2099], now_ms, items, mix_help }
}

#[rustfmt::skip]
fn high_level_mob(items: &[ItemListEntry]) -> Mob {
    let face = items.iter().enumerate().skip(1).take(39).find(|(_, e)| e.name[0] != 0).map_or(1, |(i, _)| i as i16);
    let current_score = Score { level: 399, ac: 2500, damage: 1800, max_hp: 25_000, max_mp: 15_000, hp: 25_000, mp: 15_000, str_stat: 2000, int_stat: 2000, dex_stat: 2000, con_stat: 2000, special: [255; 4], ..Score::default() };
    let mut mob = Mob { class: 0, learned_skill: [0xFFFF_FFFF; 2], current_score, ..Mob::default() };
    mob.equip[0].index = face;
    mob
}

fn find_item_id(items: &[ItemListEntry], pred: impl Fn(usize, &ItemListEntry) -> bool) -> i16 {
    items
        .iter()
        .enumerate()
        .skip(41)
        .find(|&(i, e)| e.name[0] != 0 && pred(i, e))
        .map(|(i, _)| i as i16)
        .expect("matching item must exist in real ItemList.bin")
}

#[test]
#[rustfmt::skip]
fn real_vfs_tables_and_itemicon01_wyt_uv_batching() {
    let (vfs, boot, tooltip, mut grids, has_derust) = load_real_fixture();
    assert!(boot.has_item_list && boot.has_skill_data);
    assert!(tooltip.help.item_help_blocks > 50 && tooltip.help.mix_help_blocks >= 3 && tooltip.help.has_strdef);
    if !has_derust { return; }

    assert!(grids.item_icons.iter().filter(|&&v| v > 0).count() > 500);
    let mut cache = GpuTextureCache::new(false, 0);
    let (h1, w, h) = ensure_item_icon_sheet(&mut cache, Some(&vfs), None, 1).expect("real UI/ItemIcon01.wyt");
    assert_eq!((h1, w, h), (TextureHandle::item_icon_sheet(1), 1000, 1000));

    // Virtual MixHelp 10000 uses icon 72 (0-based 71 -> sheet 1, col 1, row 7 -> [100, 700, 100, 100]).
    let mix_item = mk_item(10000, (0, 0), (0, 0), (0, 0));
    let vis = resolve_grid_item_visual(&mix_item, &boot.items, &grids.item_icons, tooltip.help.mix_help());
    let iq = resolve_item_icon_quad(&vis, ScreenRect::new(10.0, 20.0, 35.0, 35.0), (0xFFFF_FFFF, false), &mut cache, Some(&vfs), None).expect("MixHelp sheet 1 quad");
    assert_eq!((iq.sheet, iq.src_px, iq.uv_rect), (1, [100, 700, 100, 100], [0.1, 0.7, 0.2, 0.8]));

    let coat = find_item_id(&boot.items, |i, _| get_item_ability(&boot.items, &mk_item(i as i16, (0, 0), (0, 0), (0, 0)), EF_POS) == 4);
    let plus15 = mk_item(coat, (EF_SANC as u8, 250), (EF_DAMAGE as u8, 45), (0, 0));
    assert!(grids.place_resolved_item(GridContainerId::CarryPage(0), plus15, (0, 0), &boot.items, tooltip.help.mix_help()));

    let font = Cp1252FontAtlas::new_bitmap_fallback();
    let mut batcher = DrawBatcher2D::new();
    let mut rc = BatchRenderCtx { font: &font, cache: &mut cache, vfs: Some(&vfs), gpu: None, now_ms: 1_000 };
    let (n_prims, n_icons) = grids.emit_to_batcher(&mut batcher, &mut rc, None);
    let (_, cmds) = batcher.finalize_batches();
    assert!(n_prims >= 15 && n_icons >= 1 && cmds.iter().any(|c| c.primary_tex.item_icon_sheet_num().is_some()));
}

#[test]
#[rustfmt::skip]
fn grid_bitboard64_carry_equip_cargo_shop_sync_and_inbound_packets() {
    let (_vfs, boot, tooltip, mut grids, _) = load_real_fixture();
    let (mh, mut mob) = (tooltip.help.mix_help(), high_level_mob(&boot.items));
    let coat_id = find_item_id(&boot.items, |i, _| get_item_ability(&boot.items, &mk_item(i as i16, (0, 0), (0, 0), (0, 0)), EF_POS) == 4);
    mob.equip[2] = mk_item(coat_id, (EF_SANC as u8, 9), (0, 0), (0, 0));
    mob.carry[0] = mk_item(coat_id, (EF_GRID as u8, 5), (0, 0), (0, 0));
    let mut cargo = vec![Item::empty(); 128];
    cargo[40] = mk_item(coat_id, (0, 0), (0, 0), (0, 0));
    let mut short_skill = [255_u8; 20];
    short_skill[0] = 2;

    let entered = EnteredFieldState {
        account_name: copy_cstr_fixed(b"ACC"), secret_code: [0; 16], client_id: 10, slot: 0, world_x: 2100, world_y: 2100, weather: 0,
        short_skill, mob_name: copy_cstr_fixed(b"Hero"), coin: 90_000, exp: 5_000_000, guild: 0, mob, cargo: cargo.clone(), cargo_coin: 12_345,
        ..EnteredFieldState::default()
    };
    grids.sync_from_entered_field(&entered, &boot.items, mh);
    assert_eq!(grids.bitboard(GridContainerId::CarryPage(0)).unwrap().bits, 0x63);
    assert_eq!(grids.bitboard(GridContainerId::EquipSlot(2)).unwrap().bits, 1);
    assert_ne!(grids.bitboard(GridContainerId::CargoPage(1)).unwrap().bits, 0);
    assert_eq!(grids.bitboard(GridContainerId::SkillBelt(0)).unwrap().bits, 1);
    assert!(!grids.is_carry_page_unlocked(2) && !grids.is_carry_page_unlocked(3));

    for slot in [60_i16, 61_i16] {
        let mut send = new_wire_pkt(24, OPCODE_SEND_ITEM, 10, 100);
        send[12..14].copy_from_slice(&1_i16.to_le_bytes());
        send[14..16].copy_from_slice(&slot.to_le_bytes());
        send[16..24].copy_from_slice(&mk_item(GOLD_BAG_ITEM_ID, (0, 0), (0, 0), (0, 0)).to_le_bytes());
        assert!(grids.on_inbound_packet(&send, &mut mob, &mut cargo, &boot.items, mh));
    }
    assert!(grids.is_carry_page_unlocked(2) && grids.is_carry_page_unlocked(3));

    let mut shop_pkt = new_wire_pkt(236, OPCODE_SHOP_LIST, 305, 200);
    shop_pkt[12..16].copy_from_slice(&1_i32.to_le_bytes());
    shop_pkt[16..24].copy_from_slice(&mk_item(400, (0, 0), (0, 0), (0, 0)).to_le_bytes());
    shop_pkt[24..32].copy_from_slice(&mk_item(coat_id, (0, 0), (0, 0), (0, 0)).to_le_bytes());
    shop_pkt[232..236].copy_from_slice(&12_i32.to_le_bytes());
    assert!(grids.on_inbound_packet(&shop_pkt, &mut mob, &mut cargo, &boot.items, mh));
    assert!(grids.shop_tax == 12 && grids.shop_grid.get_item(0, 0).is_some() && grids.shop_grid.get_item(4, 7).is_some());

    let mut cargo_pkt = new_wire_pkt(16, OPCODE_SEND_CARGO, 10, 220);
    cargo_pkt[12..16].copy_from_slice(&77_777_i32.to_le_bytes());
    assert!(grids.on_inbound_packet(&cargo_pkt, &mut mob, &mut cargo, &boot.items, mh) && grids.cargo_coin == 77_777);
}

#[test]
#[rustfmt::skip]
fn drag_drop_swap_volatile_highlights_buy_sell_split_and_drop_packets() {
    let (_vfs, boot, tooltip, mut grids, _) = load_real_fixture();
    let (mh, mob) = (tooltip.help.mix_help(), high_level_mob(&boot.items));
    let coat_id = find_item_id(&boot.items, |i, _| get_item_ability(&boot.items, &mk_item(i as i16, (0, 0), (0, 0), (0, 0)), EF_POS) == 4);
    let dust_id = find_item_id(&boot.items, |i, _| matches!(get_item_ability(&boot.items, &mk_item(i as i16, (0, 0), (0, 0), (0, 0)), EF_VOLATILE), 4 | 5));
    grids.place_resolved_item(GridContainerId::EquipSlot(2), mk_item(coat_id, (EF_SANC as u8, 6), (0, 0), (0, 0)), (0, 0), &boot.items, mh);
    grids.place_resolved_item(GridContainerId::CarryPage(0), mk_item(412, (EF_AMOUNT as u8, 10), (0, 0), (0, 0)), (0, 0), &boot.items, mh);
    grids.place_resolved_item(GridContainerId::CarryPage(0), mk_item(dust_id, (0, 0), (0, 0), (0, 0)), (1, 0), &boot.items, mh);
    grids.place_resolved_item(GridContainerId::CarryPage(0), mk_item(5002, (0, 0), (0, 0), (0, 0)), (2, 0), &boot.items, mh);
    grids.place_resolved_item(GridContainerId::Shop, mk_item(400, (0, 0), (0, 0), (0, 0)), (0, 0), &boot.items, mh);
    grids.shop_grid.merchant_id = 444;

    let (mut dt, env) = (DragTradeController::new(), mk_env(&mob, 444, 1_000, &boot.items, mh));
    assert!(dt.begin_drag(&grids, GridContainerId::CarryPage(0), (1, 0)));
    assert_eq!(dt.update_hover(&mut grids, Some((GridContainerId::CarryPage(0), 4, 0)), &env).color_argb(), HIGHLIGHT_VALID_GREEN);
    assert_eq!(dt.update_hover(&mut grids, Some((GridContainerId::SkillBelt(0), 0, 0)), &env).color_argb(), HIGHLIGHT_BLOCKED_RED);
    assert_eq!(dt.update_hover(&mut grids, Some((GridContainerId::EquipSlot(2), 0, 0)), &env).color_argb(), HIGHLIGHT_VOLATILE_YELLOW);
    assert!(dt.drop_on_grid(&mut grids, GridContainerId::EquipSlot(2), (0, 0), false, &env));

    assert!(dt.begin_drag(&grids, GridContainerId::CarryPage(0), (0, 0)));
    assert_eq!(dt.update_hover(&mut grids, Some((GridContainerId::CarryPage(0), 3, 0)), &env), HoverHighlight::ValidGreen);
    assert!(dt.drop_on_grid(&mut grids, GridContainerId::CarryPage(0), (3, 0), false, &env));
    assert!(dt.begin_drag(&grids, GridContainerId::CarryPage(0), (2, 0)) && dt.drop_on_grid(&mut grids, GridContainerId::SkillBelt(0), (4, 0), false, &env));

    let _ = dt.buy_from_shop(&grids, (0, 0), &env);
    assert!(dt.begin_drag(&grids, GridContainerId::CarryPage(0), (0, 0)) && dt.drop_on_grid(&mut grids, GridContainerId::Shop, (0, 0), true, &env));
    assert!(dt.begin_drag(&grids, GridContainerId::CarryPage(0), (0, 0)) && dt.drop_to_ground(&grids, [2110, 2102], 1, &env));
    assert!(dt.on_shift_left_click_split(&mut grids, GridContainerId::CarryPage(0), (0, 0)).is_some() && dt.confirm_split(&mut grids, 4, 10));

    let ops: Vec<u16> = dt.take_outbound_packets().iter().map(|p| u16::from_le_bytes([p[4], p[5]])).collect();
    assert_eq!(ops, vec![OPCODE_USE_ITEM, OPCODE_SWAP_ITEM, OPCODE_SET_SHORT_SKILL, OPCODE_BUY, OPCODE_SELL, OPCODE_DROP_ITEM, OPCODE_SPLIT_ITEM]);
}

#[test]
#[rustfmt::skip]
fn ctrl_right_click_equip_and_page3_unequip_bugfix() {
    let (_vfs, boot, tooltip, mut grids, _) = load_real_fixture();
    let (mh, mut mob) = (tooltip.help.mix_help(), high_level_mob(&boot.items));
    let face = i32::from(mob.equip[0].index);
    let helm_id = find_item_id(&boot.items, |i, _| {
        let it = mk_item(i as i16, (0, 0), (0, 0), (0, 0));
        get_item_ability(&boot.items, &it, EF_POS) == 2 && can_equip(&boot.items, &it, &mob.current_score, -1, face, &mob.equip, face, true) != 0
    });
    mob.equip[1] = mk_item(helm_id, (EF_SANC as u8, 7), (0, 0), (0, 0));
    (mob.carry[60].index, mob.carry[61].index) = (GOLD_BAG_ITEM_ID, GOLD_BAG_ITEM_ID);
    grids.gold_bags = [mob.carry[60], mob.carry[61]];
    grids.set_open(OPEN_CARGO, true);
    grids.place_resolved_item(GridContainerId::EquipSlot(1), mob.equip[1], (0, 0), &boot.items, mh);

    for p in 0..3 {
        for slot in 0..15 {
            grids.place_resolved_item(GridContainerId::CarryPage(p), mk_item(400, (0, 0), (0, 0), (0, 0)), (slot % 5, slot / 5), &boot.items, mh);
        }
        assert_eq!(grids.bitboard(GridContainerId::CarryPage(p)).unwrap().bits, 0x7FFF);
    }

    let mut dt = DragTradeController::new();
    assert!(dt.on_right_click(&grids, GridContainerId::EquipSlot(1), (0, 0), true, &mk_env(&mob, 0, 500, &boot.items, mh)));
    let pkts = dt.take_outbound_packets();
    assert_eq!((pkts.len(), u16::from_le_bytes([pkts[0][4], pkts[0][5]])), (1, OPCODE_SWAP_ITEM));
    assert_eq!((pkts[0][12] as i8, pkts[0][13] as i8, pkts[0][14] as i8, pkts[0][15] as i8), (1, 45, 0, 1));

    mob.equip[1] = Item::empty();
    grids.equip_slots[1].empty();
    grids.place_resolved_item(GridContainerId::CarryPage(3), mk_item(helm_id, (EF_SANC as u8, 7), (0, 0), (0, 0)), (2, 1), &boot.items, mh);
    assert!(dt.on_right_click(&grids, GridContainerId::CarryPage(3), (2, 1), true, &mk_env(&mob, 0, 600, &boot.items, mh)));
    let pkts2 = dt.take_outbound_packets();
    assert_eq!((pkts2[0][12] as i8, pkts2[0][13] as i8, pkts2[0][14] as i8, pkts2[0][15] as i8), (0, 1, 1, 52));
}

#[test]
#[rustfmt::skip]
fn colored_multiline_tooltips_anct15_mount_skill_shop_and_viewport_clamping() {
    let (_vfs, boot, mut tooltip, mut grids, _) = load_real_fixture();
    let mob = high_level_mob(&boot.items);
    let (env, mut out_pkts) = (TooltipEvalEnv::for_boot(&mob, &boot, 10, 5_000), Vec::new());

    let wep_id = find_item_id(&boot.items, |i, e| e.grade >= 5 && get_item_ability(&boot.items, &mk_item(i as i16, (0, 0), (0, 0), (0, 0)), EF_POS) >= 64);
    grids.place_resolved_item(GridContainerId::EquipSlot(6), mk_item(wep_id, (EF_SANC as u8, 250), (EF_DAMAGE as u8, 60), (0, 0)), (0, 0), &boot.items, tooltip.help.mix_help());
    assert!(tooltip.evaluate_grid_cell(&mut grids.equip_slots[6], (0, 0), [792.0, 590.0], &env, &mut out_pkts));
    let anct_hdr = cp1252_to_string(tooltip.panel.name.text.as_bytes());
    assert!(anct_hdr.contains("+15") || anct_hdr.contains("+ 15"), "header={anct_hdr}");
    assert!(tooltip.populated_body_lines().len() >= 3);

    let (mut prims, font) = (Vec::new(), Cp1252FontAtlas::new_bitmap_fallback());
    let box_r = tooltip.emit_draw_primitives([800.0, 600.0], Some(&font), &mut prims).expect("clamped tooltip box");
    assert!(box_r.x >= 0.0 && box_r.y >= 0.0 && box_r.x + box_r.width <= 800.0 && box_r.y + box_r.height <= 600.0);
    assert!(prims.iter().filter(|p| matches!(p, UiDrawPrimitive::TextLabel { .. })).count() >= 4);

    let mount_id = find_item_id(&boot.items, |i, _| (2360..2389).contains(&i));
    grids.place_resolved_item(GridContainerId::EquipSlot(14), mk_item(mount_id, (100, 20), (12, 80), (50, 0)), (0, 0), &boot.items, tooltip.help.mix_help());
    assert!(tooltip.evaluate_grid_cell(&mut grids.equip_slots[14], (0, 0), [300.0, 200.0], &env, &mut out_pkts) && !tooltip.populated_body_lines().is_empty());

    let skill_id = find_item_id(&boot.items, |i, _| (5000..5096).contains(&i));
    grids.place_resolved_item(GridContainerId::SkillBelt(0), mk_item(skill_id, (0, 0), (0, 0), (0, 0)), (0, 0), &boot.items, tooltip.help.mix_help());
    assert!(tooltip.evaluate_grid_cell(&mut grids.skill_belts[0], (0, 0), [240.0, 560.0], &env, &mut out_pkts) && !tooltip.populated_body_lines().is_empty());

    let priced_id = find_item_id(&boot.items, |_, e| e.price > 100);
    grids.place_resolved_item(GridContainerId::Shop, mk_item(priced_id, (0, 0), (0, 0), (0, 0)), (0, 0), &boot.items, tooltip.help.mix_help());
    assert!(tooltip.evaluate_grid_cell(&mut grids.shop_grid, (0, 0), [100.0, 150.0], &env, &mut out_pkts));
    let price_footer = cp1252_to_string(tooltip.panel.params[13].text.as_bytes());
    assert!(price_footer.contains("10%"), "shop price footer={price_footer}");
}
