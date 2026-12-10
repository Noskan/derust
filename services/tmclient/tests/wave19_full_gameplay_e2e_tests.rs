//! End-to-end Wave 19 Full Gameplay & `wgpu` Render Integration Test against real
//! `build/derust-cliente/Derust/` + `data/global/` at Armia `(2100, 2100)` with Huntress `"Tester"`:
//! verifies `.rc.bin` HUD bars/64-bit EXP/blinking affects, `/whisper` (`0x0334`), `ItemIcon01.wyt`
//! grids + drag-drop (`0x0376`) + Page-2 split (`0x02E5`) + colored `TooltipPanel`, `MixSession`
//! combine (`84B`), `[F5]` `QolEguiHub` search/teleport + 1:1 `C.C` `AutoSkill` -> combat/VFX/wgpu!

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
#[rustfmt::skip]
use tmclient::{
    ClientLaunchOptions, TmClientEngine, bootstrap::{ClientBootstrapData, cp1252_to_string},
    clock_input::MouseButtonId, entities_render::actors_arena::OPCODE_ACTION_MOVE, gpu::TextureHandle,
    hud::{
        FieldHudController, GridContainerId, HoverHighlight, QolTab, VK_F5,
        bars_affects::{ID_EXP_BAR_BASE, ID_HP_BAR, ID_MOUNT_FEED_BAR, ID_MOUNT_HP_BAR, ID_MP_BAR},
        drag_trade::{OPCODE_SPLIT_ITEM, OPCODE_SWAP_ITEM}, grids_view::{GOLD_BAG_ITEM_ID, ensure_item_icon_sheet},
        hud_state::{OPCODE_UPDATE_AFFECT, OPCODE_WHISPER},
    },
    map_winit_key_to_vk,
    scenes::{
        CNF_ACCOUNT_LOGIN_WIRE_BYTES, CNF_CHARACTER_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE,
        MSG_CNF_CHARACTER_LOGIN_OPCODE, ScenePhase, copy_cstr_fixed, new_wire_pkt,
    },
    widgets::{ControlPayload, ScreenRect, UiDrawPrimitive},
};
use tmclient_combat::packets::{AttackPacket, DamEntry, OPCODE_ATTACK_MULTI, OPCODE_ATTACK_ONE, OPCODE_ATTACK_TWO};
#[rustfmt::skip]
use tmclient_common::{
    effects::{EF_AMOUNT, EF_DAMAGE, EF_MOUNTFEED, EF_MOUNTHP, EF_SANC, EF_WTYPE},
    types::{BonusEffect, Item, ItemListEntry, MAX_EQUIP, SpellEntry},
};
#[rustfmt::skip]
use tmclient_gameplay::{
    mix_types::{COLOR_TEXT_READY, MSG_COMBINE_ITEM_BYTES}, qol_catalog::MSG_QOL_TELEPORT_OPCODE, qol_engine::PlayerSnapshot,
};
use tmclient_net::header::PacketHeader;
use tmclient_scene::pkt_wire::OPCODE_CREATE_MOB;
use tmclient_ui::panel_coordinator::{PNL_INVEN, PNL_MRMIX};
use winit::keyboard::{Key, NamedKey};

#[rustfmt::skip]
fn locate_assets() -> (PathBuf, Option<PathBuf>) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
    let (loc, shr) = (root.join("build/derust-cliente/Derust"), Path::new("/home/noskan/Documentos/derust/build/derust-cliente/Derust"));
    (root.join("data/global"), loc.is_dir().then_some(loc).or_else(|| shr.is_dir().then(|| shr.to_path_buf())))
}
#[rustfmt::skip]
fn put_i16(buf: &mut [u8], off: usize, v: i16) { buf[off..off + 2].copy_from_slice(&v.to_le_bytes()); }
#[rustfmt::skip]
fn put_i32(buf: &mut [u8], off: usize, v: i32) { buf[off..off + 4].copy_from_slice(&v.to_le_bytes()); }
#[rustfmt::skip]
fn put_i64(buf: &mut [u8], off: usize, v: i64) { buf[off..off + 8].copy_from_slice(&v.to_le_bytes()); }
#[rustfmt::skip]
fn pkt_op(pkt: &[u8]) -> u16 { PacketHeader::decode(pkt).expect("valid 12B packet header").msg_type }
#[rustfmt::skip]
fn center_of(r: ScreenRect) -> (i32, i32) { ((r.x + r.width * 0.5) as i32, (r.y + r.height * 0.5) as i32) }
#[rustfmt::skip]
fn mk_item(index: i16, e0: (u8, u8), e1: (u8, u8)) -> Item {
    Item { index, effects: [BonusEffect { effect: e0.0, value: e0.1 }, BonusEffect { effect: e1.0, value: e1.1 }, BonusEffect::default()] }
}

#[rustfmt::skip]
fn pick_huntress_gear_and_skill(items: &[ItemListEntry], spells: &[SpellEntry]) -> (i16, i16, u8) {
    let find_it = |skip, f: &dyn Fn(&ItemListEntry) -> bool, fb| items.iter().enumerate().skip(skip).find(|(_, e)| e.name[0] != 0 && f(e)).map_or(fb, |(i, _)| i as i16);
    let bow = find_it(100, &|e| e.grade >= 5 && e.index_mesh >= 13 && e.effects.iter().any(|ef| ef.effect == i16::from(EF_WTYPE) && ef.value == 101), 811);
    let coat = find_it(100, &|e| e.pos == 4 && e.index_mesh > 0, 151);
    let local_sk = (0..24_usize).find(|&k| {
        let sp = &spells[72 + k];
        sp.aggressive == 1 && sp.passive == 0 && sp.range >= 2 && sp.target_type == 1 && (72 + k) != 79
    }).unwrap_or(0) as u8;
    (bow, coat, local_sk)
}

#[rustfmt::skip]
fn find_real_mix_case(hud: &FieldHudController, boot: &ClientBootstrapData) -> (usize, (u32, i32, i32), Vec<Item>, u16) {
    let soa = &hud.panels.mix_soa;
    let (r_idx, npc) = (1..soa.npc_head.len()).find_map(|r| {
        let (h, nx, ny) = (soa.npc_head[r], soa.npc_x[r], soa.npc_y[r]);
        if h == 0 || matches!(h, 54..=56 | 67) || soa.msg_opcode[r] == 0 || !soa.recipes_for_npc(h, nx, ny).iter().take(24).any(|&ri| ri as usize == r) { return None; }
        let ok = soa.need_list[r].iter().all(|nr| match nr.access {
            0 if nr.d_index <= 0 => true,
            0 => (nr.d_index as usize) < boot.items.len() && boot.items[nr.d_index as usize].name[0] != 0 && soa.need_at(nr.d_index).volume <= 1,
            1 if nr.d_index > 0 => {
                let m = &soa.need_meta[nr.d_index as usize];
                let stk = m.grid_item.effects[0].effect != EF_AMOUNT as u8 || m.grid_item.effects[0].value == 1 || matches!(m.grid_item.index, 412 | 413);
                let tx = m.text_num >= 0 && (m.text_num as usize) < hud.mix_msgs.len() && hud.mix_msgs[m.text_num as usize][0] != 0;
                m.no_class_or_pos_filter && m.grid_item.index > 0 && (1..=4).contains(&m.volume) && stk && tx
            }
            _ => false,
        }) && soa.need_list[r].iter().any(|nr| nr.d_index > 0);
        ok.then_some((r, (h, nx, ny)))
    }).expect("real Mixlist.bin recipe");
    let (mut carry, mut cur) = (vec![Item::empty(); 60], 0_usize);
    for nr in soa.need_list[r_idx] {
        if nr.d_index <= 0 { continue; }
        if nr.access == 0 { carry[cur].index = nr.d_index as i16; cur += 1; }
        else if nr.access == 1 {
            let m = &soa.need_meta[nr.d_index as usize];
            for dst in &mut carry[cur..cur + m.volume as usize] { *dst = m.grid_item; }
            cur += m.volume as usize;
        }
    }
    (r_idx, npc, carry, soa.msg_opcode[r_idx])
}

fn tap_vk(eng: &mut TmClientEngine, vk: u32, now_ms: &mut u32) {
    let _ = eng.input.on_key_down(vk);
    *now_ms += 16;
    let _ = eng.step_tick(Some(*now_ms)).unwrap();
    let _ = eng.input.on_key_up(vk);
}

#[rustfmt::skip]
fn mouse_left(eng: &mut TmClientEngine, xy: Option<(i32, i32)>, down: bool, tick: bool, now_ms: &mut u32) {
    if let Some((x, y)) = xy { eng.input.on_cursor_moved(x, y); }
    eng.input.on_mouse_button(MouseButtonId::Left, down);
    if tick { *now_ms += 16; let _ = eng.step_tick(Some(*now_ms)).unwrap(); }
}

#[rustfmt::skip]
fn encode_monster_pkt(id: u16, [x, y]: [i16; 2], name: &[u8], head: u16, hp: i32, tick: u32) -> Vec<u8> {
    let mut pkt = new_wire_pkt(232, OPCODE_CREATE_MOB, id, tick);
    for (off, val) in [(12, x), (14, y), (16, id as i16), (34, head as i16), (136, 120)] { put_i16(&mut pkt, off, val); }
    pkt[18..34].copy_from_slice(&copy_cstr_fixed::<16>(name)); pkt[149] = 4; put_i32(&mut pkt, 152, hp); put_i32(&mut pkt, 160, hp);
    pkt
}

#[test]
#[rustfmt::skip]
fn wave19_full_armia_huntress_hud_grids_tooltips_mix_qol_cc_combat_vfx_and_wgpu_e2e() {
    for (k, want) in [(NamedKey::F1, 0x70), (NamedKey::F5, u32::from(VK_F5)), (NamedKey::F12, 0x7B), (NamedKey::ArrowLeft, 0x25), (NamedKey::ArrowDown, 0x28), (NamedKey::Delete, 0x2E)] {
        assert_eq!(map_winit_key_to_vk(&Key::Named(k)), Some(want));
    }
    let (global_dir, derust_opt) = locate_assets();
    assert!(global_dir.is_dir(), "expected data/global");
    let has_derust = derust_opt.is_some();
    let mut eng = TmClientEngine::boot(&ClientLaunchOptions { base_dir: global_dir, overlay_dir: derust_opt, headless: true, headless_ticks: 1, connect_addr: None }).expect("boot TmClientEngine");

    let (bow_id, coat_id, local_sk) = pick_huntress_gear_and_skill(&eng.bootstrap.items, &eng.bootstrap.spells);
    let (bow_15, coat_15, cape_15) = (mk_item(bow_id, (EF_SANC as u8, 250), (EF_DAMAGE as u8, 60)), mk_item(coat_id, (EF_SANC as u8, 250), (EF_DAMAGE as u8, 45)), mk_item(543, (EF_SANC as u8, 250), (0, 0)));
    let mount = mk_item(2360, (EF_MOUNTHP as u8, 18), (EF_MOUNTFEED as u8, 85));

    // 1. Login & enter Armia (2100, 2100) as Huntress "Tester" (+15 Anct Bow & gear, carry items, skill belt).
    let mut now_ms = 60_000_u32;
    let mut cnf_acc = new_wire_pkt(CNF_ACCOUNT_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE, 1, now_ms);
    cnf_acc[12..28].copy_from_slice(b"WAVE19_SECRET_OK"); cnf_acc[1900..1916].copy_from_slice(&copy_cstr_fixed::<16>(b"noskan")); put_i32(&mut cnf_acc, 1896, 123_456_789);
    eng.inject_server_packet(&cnf_acc, now_ms);

    let mut cnf_chr = new_wire_pkt(CNF_CHARACTER_LOGIN_WIRE_BYTES, MSG_CNF_CHARACTER_LOGIN_OPCODE, 101, now_ms);
    for (off, val) in [(12, 2100), (14, 2100), (108, 355), (148, 200), (150, 200), (152, 200), (154, 200), (1042, 101), (1044, 0)] { put_i16(&mut cnf_chr, off, val); }
    cnf_chr[16..32].copy_from_slice(&copy_cstr_fixed::<16>(b"Tester")); (cnf_chr[36], cnf_chr[121]) = (3, 0x36);
    put_i32(&mut cnf_chr, 40, 987_654_321); put_i64(&mut cnf_chr, 48, 4_250_000_000);
    for (off, val) in [(124, 20_000), (128, 12_000), (132, 18_500), (136, 11_000), (796, 0x00FF_FFFF), (800, 0x00FF_FFFF)] { put_i32(&mut cnf_chr, off, val); }
    let mut eq = [Item::empty(); MAX_EQUIP];
    (eq[0].index, eq[2], eq[6], eq[14], eq[15]) = (31, coat_15, bow_15, mount, cape_15);
    for (i, it) in eq.iter().enumerate() { cnf_chr[156 + i * 8..156 + (i + 1) * 8].copy_from_slice(&it.to_le_bytes()); }
    cnf_chr[284..292].copy_from_slice(&mk_item(413, (EF_AMOUNT as u8, 10), (0, 0)).to_le_bytes());
    cnf_chr[292..300].copy_from_slice(&mk_item(400, (0, 0), (0, 0)).to_le_bytes());
    cnf_chr[812..816].fill(local_sk); cnf_chr[1046..1052].fill(local_sk); cnf_chr[1052..1062].fill(255);
    eng.inject_server_packet(&cnf_chr, now_ms);
    now_ms += 16;
    assert!(eng.step_tick(Some(now_ms)).unwrap() > 0 && matches!(eng.scene_bridge.phase(), ScenePhase::EnterField(_)));

    // 2. Verify HUD bars, 64-bit EXP sub-segments, comma-formatted gold, and blinking HudAffectSoA.
    let mut aff_pkt = new_wire_pkt(268, OPCODE_UPDATE_AFFECT, 101, now_ms);
    for (slot, tp, lv, val, tm) in [(0, 4_u8, 10_u8, 200_u16, 120_u32), (1, 8, 5, 1, 1)] {
        let o = 12 + slot * 8;
        (aff_pkt[o], aff_pkt[o + 1]) = (tp, lv); put_i16(&mut aff_pkt, o + 2, val as i16); put_i32(&mut aff_pkt, o + 4, tm as i32);
    }
    let ((), t_aff) = (eng.inject_server_packet(&aff_pkt, now_ms), now_ms);
    let _ = eng.step_tick(Some(t_aff + 50)).unwrap();
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert!(f.active_chunk_xy == [16, 16] && f.ui.hud.bars.gold_text.text().ends_with(b"987,654,321") && f.ui.hud.bars.cargo_gold_text.text().ends_with(b"123,456,789"));
        for id in [ID_HP_BAR, ID_MP_BAR, ID_MOUNT_HP_BAR, ID_MOUNT_FEED_BAR, ID_EXP_BAR_BASE] {
            if let Some(ControlPayload::ProgressBar(pb)) = f.ui.hud.bars.widgets.get(id).map(|n| &n.payload) { assert!(pb.max_val > 0); }
        }
        assert!(f.ui.hud.bars.affect_visible[1]);
    }
    let _ = eng.step_tick(Some(t_aff + 350)).unwrap();
    assert!(!eng.scene_bridge.field_scene().unwrap().ui.hud.bars.affect_visible[1]);
    now_ms = t_aff + 700;
    let _ = eng.step_tick(Some(now_ms)).unwrap();
    assert!(eng.scene_bridge.field_scene().unwrap().ui.hud.bars.affect_visible[1]);

    // 3. Verify Chat `/whisper` packet (`160B` `0x0334`) routed through `InputBridge` -> `FieldHudController`.
    tap_vk(&mut eng, 0x0D, &mut now_ms);
    "/Rival ola armia".chars().for_each(|ch| assert!(eng.input.push_char(ch)));
    tap_vk(&mut eng, 0x0D, &mut now_ms);
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert_eq!(&f.ui.hud.chat.router.whisper_list[0][..5], b"Rival");
        now_ms += 1_500;
        let _ = f.ui.hud.submit_chat_line(b"/Rival confirm", &eng.bootstrap, now_ms);
        assert!(f.take_outbound_packets().iter().any(|p| p.len() == 160 && pkt_op(p) == OPCODE_WHISPER));
    }
    if eng.scene_bridge.field_scene().unwrap().ui.hud.is_chat_typing() { tap_vk(&mut eng, 0x1B, &mut now_ms); }

    // 4. Open Inventory (`'I'`), verify real `UI/ItemIcon01.wyt` batching, colored `+15` Anct Bow Tooltip, & Drag-Drop.
    tap_vk(&mut eng, u32::from(b'I'), &mut now_ms);
    let (bow_pt, carry_src_pt, carry_dst_pt) = {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(f.ui.hud.panels.is_visible(PNL_INVEN));
        if has_derust { assert_eq!(ensure_item_icon_sheet(&mut eng.tex_cache, Some(&eng.vfs), None, 1), Some((TextureHandle::item_icon_sheet(1), 1000, 1000))); }
        let (eq_r, cr) = (f.ui.grids.container_rect(GridContainerId::EquipSlot(6)), f.ui.grids.container_rect(GridContainerId::CarryPage(0)));
        (center_of(eq_r), ((cr.x + 12.0) as i32, (cr.y + 12.0) as i32), ((cr.x + 156.0) as i32, (cr.y + 84.0) as i32))
    };
    eng.input.on_cursor_moved(bow_pt.0, bow_pt.1); now_ms += 16;
    let _ = eng.step_tick(Some(now_ms)).unwrap();
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        let hdr = cp1252_to_string(f.ui.tooltips.panel.name.text.as_bytes());
        assert!(f.ui.tooltips.active && (hdr.contains("+15") || hdr.contains("+ 15")) && f.ui.tooltips.populated_body_lines().len() >= 3);
        assert!(eng.batcher.finalize_batches().1.iter().any(|c| c.primary_tex.item_icon_sheet_num().is_some()));
    }
    mouse_left(&mut eng, Some(carry_src_pt), true, true, &mut now_ms);
    mouse_left(&mut eng, None, false, false, &mut now_ms);
    eng.input.on_cursor_moved(carry_dst_pt.0, carry_dst_pt.1); now_ms += 16;
    let _ = eng.step_tick(Some(now_ms)).unwrap();
    assert_eq!(eng.scene_bridge.field_scene().unwrap().ui.drag_trade.hover.map(|h| h.3), Some(HoverHighlight::ValidGreen));
    mouse_left(&mut eng, None, true, false, &mut now_ms);
    now_ms += 16;
    {
        let (snap, vp) = (eng.input.take_frame_snapshot(), eng.viewport_dimensions());
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        f.step_frame(&snap, vp, &eng.vfs, &eng.bootstrap, &mut eng.tex_cache, None, now_ms, &mut eng.audio);
        assert!(f.take_outbound_packets().iter().any(|p| pkt_op(p) == OPCODE_SWAP_ITEM));
        (f.ui.grids.gold_bags[0].index, f.ui.hud.panels.inv_page) = (GOLD_BAG_ITEM_ID, 2);
        f.ui.sync_panels_and_belt(&eng.bootstrap, false);
        let mh = f.ui.tooltips.help.mix_help();
        assert!(f.ui.grids.place_resolved_item(GridContainerId::CarryPage(2), mk_item(413, (EF_AMOUNT as u8, 10), (0, 0)), (1, 0), &eng.bootstrap.items, mh));
    }
    mouse_left(&mut eng, None, false, false, &mut now_ms);
    eng.input.set_modifiers(false, false, true);
    mouse_left(&mut eng, Some((carry_src_pt.0 + 36, carry_src_pt.1)), true, true, &mut now_ms);
    mouse_left(&mut eng, None, false, false, &mut now_ms);
    eng.input.set_modifiers(false, false, false);
    assert!(eng.scene_bridge.field_scene().unwrap().ui.hud.chat.input_coin.visible && eng.input.push_char('3'));
    let (_, ()) = (eng.input.on_key_down(0x0D), now_ms += 16);
    {
        let (snap, vp) = (eng.input.take_frame_snapshot(), eng.viewport_dimensions());
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        f.step_frame(&snap, vp, &eng.vfs, &eng.bootstrap, &mut eng.tex_cache, None, now_ms, &mut eng.audio);
        assert!(f.take_outbound_packets().iter().any(|p| p.len() == 24 && pkt_op(p) == OPCODE_SPLIT_ITEM && i32::from_le_bytes([p[12], p[13], p[14], p[15]]) == 31));
        assert_eq!(f.ui.grids.carry_pages[2].get_item(1, 0).unwrap().dw_color, 0xFFFF_FFFF);
    }
    let _ = eng.input.on_key_up(0x0D);

    // 5. Verify real `Mixlist.bin` `MixSession` crafting combine (`84B` `MSG_CombineItem`).
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        let (r_idx, npc_tuple, mix_carry, want_op) = find_real_mix_case(&f.ui.hud, &eng.bootstrap);
        f.ui.hud.panels.sync_carry_and_cargo(&mix_carry, &[], 101);
        assert!(f.ui.hud.panels.open_mix_npc(npc_tuple, true, &mut f.ui.hud.outbound_packets) > 0);
        let slot = f.ui.hud.panels.mix_session.result_slot_recipe.iter().position(|&ri| ri as usize == r_idx).unwrap();
        f.ui.hud.panels.select_and_scan_mix_recipe(slot, true, &eng.bootstrap, &f.ui.hud.mix_msgs);
        assert!(f.ui.hud.panels.is_visible(PNL_MRMIX) && f.ui.hud.panels.mix_session.rows.iter().any(|r| r.name_len > 0 && r.name_color == COLOR_TEXT_READY));
        let wire = f.ui.hud.panels.execute_mix_combine(i32::MAX, &eng.bootstrap, &f.ui.hud.mix_msgs, &mut f.ui.hud.outbound_packets).expect("84B MSG_CombineItem");
        assert_eq!((pkt_op(&wire), wire.len()), (want_op, MSG_COMBINE_ITEM_BYTES));
        let _ = f.take_outbound_packets();
    }
    tap_vk(&mut eng, 0x1B, &mut now_ms);

    // 6. `[F5]` (`0x74`) `QolEguiHub` open + pointer capture + bloom search + `16B` `0x02F0` teleport packet.
    eng.input.on_cursor_moved(320, 220);
    tap_vk(&mut eng, u32::from(VK_F5), &mut now_ms);
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(f.ui.qol.is_visible() && f.ui.qol.wants_pointer_input() && !f.ui.last_egui_primitives.is_empty());
        let mut rows = [(0_u16, 0_u8); 28];
        f.ui.qol.engine.set_search("armia");
        assert!(f.ui.qol.engine.filter_and_select_into(None, Some(&f.ui.qol.catalog_soa), &mut rows) >= 1 && rows[0].0 == 1);
        f.ui.qol.engine.set_search("kefra");
        assert!(f.ui.qol.engine.filter_and_select_into(None, Some(&f.ui.qol.catalog_soa), &mut rows) >= 1);
        let pl = PlayerSnapshot { char_id: 101, hp: 18_500, raw_level: 355, equip0_index: 31 };
        let tp = f.ui.qol.engine.try_teleport_id(1, &pl, now_ms + 20_000, Some(&f.ui.qol.catalog_soa)).expect("16B QoL teleport");
        assert_eq!((tp.len(), pkt_op(&tp)), (16, MSG_QOL_TELEPORT_OPCODE));
    }

    // 7. Move to a walkable non-town hunting spot in Armia chunk `[16, 16]`,
    //    re-open `[F5]` Tab 3 + Inventory `'I'`, activate 1:1 `C.C` `AutoSkill` (`game_auto = 2`),
    //    spawn hostile `"OrcScout"` `1501` -> `FieldCombatController` attack -> `VfxSceneManager` + `TMFont3` -> headless `wgpu`!
    let [hx, hy] = {
        let f = eng.scene_bridge.field_scene().unwrap();
        let mut spot = [2066_i16, 2049_i16];
        let g = f.height_grid();
        let h_at = |wx: usize, wy: usize| -> i8 {
            let rx = wx.wrapping_sub(g.pos_x as usize);
            let ry = wy.wrapping_sub(g.pos_y as usize);
            f.height_buf[ry * (g.width as usize) + rx]
        };
        'scan: for ly in 2..124_usize {
            for lx in 2..122_usize {
                let (wx, wy) = (2048 + lx, 2048 + ly);
                let a0 = f.attr_map.get((wy / 4) * 1024 + (wx / 4)).copied().unwrap_or(0);
                let a1 = f.attr_map.get((wy / 4) * 1024 + ((wx + 2) / 4)).copied().unwrap_or(0);
                let ok_h = (0..=2_usize).all(|d| {
                    let h = h_at(wx + d, wy);
                    h != 127 && (i32::from(h) - i32::from(h_at(wx, wy))).abs() <= 4
                });
                if (a0 & 5) == 0 && (a1 & 5) == 0 && ok_h { spot = [wx as i16, wy as i16]; break 'scan; }
            }
        }
        spot
    };
    let mut mv_out = new_wire_pkt(52, OPCODE_ACTION_MOVE, 101, now_ms);
    for (off, val) in [(12, hx), (14, hy), (48, hx), (50, hy)] { put_i16(&mut mv_out, off, val); }
    put_i32(&mut mv_out, 16, 1);
    put_i32(&mut mv_out, 20, 6);
    eng.inject_server_packet(&mv_out, now_ms);
    eng.inject_server_packet(&encode_monster_pkt(1501, [hx + 1, hy], b"OrcScout", 250, 6_000, now_ms), now_ms);

    tap_vk(&mut eng, u32::from(b'I'), &mut now_ms); tap_vk(&mut eng, u32::from(VK_F5), &mut now_ms); now_ms += 2_000;
    {
        let (vp, f) = (eng.viewport_dimensions(), eng.scene_bridge.field_scene_mut().unwrap());
        f.ui.qol.active_tab = QolTab::CombatControl;
        let sync = f.ui.cc_macro_mut().set_game_auto(2, Some((i32::from(hx), i32::from(hy))), false);
        assert_eq!((f.ui.cc_macro().game_auto, f.ui.cc_macro().main_button_visual().0, sync.main_btn_tex), (2, 456, 456));
        let snap = eng.input.take_frame_snapshot();
        f.step_frame(&snap, vp, &eng.vfs, &eng.bootstrap, &mut eng.tex_cache, None, now_ms, &mut eng.audio);
        let combat_pkts = f.take_outbound_packets();
        assert_eq!(f.ui.combat.auto_target_id, 1501);
        assert!(combat_pkts.iter().any(|p| matches!(pkt_op(p), OPCODE_ATTACK_MULTI | OPCODE_ATTACK_ONE | OPCODE_ATTACK_TWO)));
        assert!(f.vfx.effects.active_count() > 0 || f.vfx.skills.active_count() > 0);
    }

    let mut srv_atk = AttackPacket::new(OPCODE_ATTACK_MULTI, 101, i32::from(hx), i32::from(hy), 72 + i16::from(local_sk));
    (srv_atk.double_critical, srv_atk.dam[0]) = (2, DamEntry { target_id: 1501, damage: 2_450 });
    eng.inject_server_packet(&srv_atk.to_wire_bytes(168), now_ms);
    now_ms += 260;
    assert!(eng.step_tick(Some(now_ms)).unwrap() > 20);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert!(f.ui.qol.is_visible() && !f.vfx.damage_numbers.is_empty() && !f.last_vfx_frame.ui_primitives.is_empty());
        assert!(f.last_vfx_frame.ui_primitives.iter().any(|p| matches!(p, UiDrawPrimitive::SpriteQuad { .. } | UiDrawPrimitive::TextLabel { .. })));
        let (v2d, c2d) = eng.batcher.finalize_batches();
        assert!(!f.last_terrain_mesh.batches.is_empty() && !f.last_vfx_frame.batches.is_empty() && !c2d.is_empty() && !f.ui.last_egui_primitives.is_empty());
        if has_derust { assert!(!f.last_world_step.draws.is_empty() && f.actors.len() >= 2); }
        println!("wave19_e2e_telemetry: terrain_batches={} world_msa={} actors={} vfx_batches={} vfx_verts={} ui_2d_cmds={} ui_2d_verts={} egui_prims={}",
            f.last_terrain_mesh.batches.len(), f.last_world_step.draws.len(), f.actors.len(), f.last_vfx_frame.batches.len(),
            f.last_vfx_frame.vertices.len(), c2d.len(), v2d.len(), f.ui.last_egui_primitives.len());
    }

    if eng.has_gpu() {
        let st = eng.last_render_stats_3d().expect("headless wgpu 3D+VFX+2D+egui stats");
        println!("wave19_render_stats_3d: {st:?}");
        assert!(st.terrain_batches > 0 && st.vfx_batches > 0 && st.vfx_vertices > 0 && st.ui_2d_commands > 0 && st.egui_primitives > 0, "{st:?}");
        if has_derust { assert!(st.msa_draws > 0 && st.skin_part_draws > 0, "{st:?}"); }
    }
}
