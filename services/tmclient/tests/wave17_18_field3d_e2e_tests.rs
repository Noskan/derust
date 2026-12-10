//! End-to-end Waves 17 & 18 3D integration test against real `build/derust-cliente/Derust` + `data/global`:
//! drives `SelectServer` -> `SelectChar` (`CharSelectPreview3D` 3D `.msh` turntable & `SetMatrixForUI`) ->
//! `EnterField` at Armia `(2100, 2100)` (`Field1616.trn` + `Field1616.dat` + `cdata.bin` + `3x3` minimap +
//! Huntress `"Tester"` `.msh`/`.bon`/`.ani` + `+15` Anct gear + mob/trade/drop/weather packets + `TMShade` +
//! 3D ray-picking + headless `wgpu` 3D+2D frame render asserting non-zero terrain, `.msa`, `.msh`, and 2D draws).

#![forbid(unsafe_code)]

use std::path::Path;
use tmclient::{
    ActiveSceneState, ClientLaunchOptions, TmClientEngine,
    camera::mat4_mul_vec4,
    clock_input::MouseButtonId,
    entities_render::{
        ActorId, Ray3D,
        actors_arena::{OPCODE_ACTION_MOVE, OPCODE_REMOVE_MOB},
        shadows_drops_fauna::{OPCODE_CREATE_ITEM, OPCODE_DECAY_ITEM},
    },
    gpu::TextureHandle,
    scenes::{
        CNF_ACCOUNT_LOGIN_WIRE_BYTES, CNF_CHARACTER_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE,
        MSG_CNF_CHARACTER_LOGIN_OPCODE, MSG_NUMERIC_TOKEN_OPCODE, ScenePhase, copy_cstr_fixed,
        field_3d::{OPCODE_WEATHER, resolve_field_bgm_track},
        new_wire_pkt,
        select_char::{BTN_CHAR_SLOT_BASE, BTN_KEYPAD_CONFIRM, BTN_KEYPAD_DIGIT_BASE},
    },
    widgets::{UiDrawPrimitive, trim_nul_bytes},
    world_render::{build_msa_model_matrix, resolve_clip_index, resolve_weapon_anim_index},
};
use tmclient_assets::tex_policy::TextureCategory;
use tmclient_common::{
    effects::{EF_DAMAGE, EF_SANC, EF_WTYPE},
    item_sanc::get_item_sanc,
    types::{BonusEffect, Item, ItemListEntry, MAX_EQUIP},
};
use tmclient_scene::pkt_wire::{OPCODE_CREATE_MOB, OPCODE_CREATE_MOB_TRADE};
use tmclient_world::GATE_STATE_LOCKED;

#[rustfmt::skip]
fn put_i16(buf: &mut [u8], off: usize, v: i16) { buf[off..off + 2].copy_from_slice(&v.to_le_bytes()); }
#[rustfmt::skip]
fn put_i32(buf: &mut [u8], off: usize, v: i32) { buf[off..off + 4].copy_from_slice(&v.to_le_bytes()); }

#[rustfmt::skip]
fn mk_plus15_anct(index: i16) -> Item {
    let mut it = Item::empty();
    (it.index, it.effects[0], it.effects[1]) = (index, BonusEffect { effect: EF_SANC as u8, value: 250 }, BonusEffect { effect: EF_DAMAGE as u8, value: 45 });
    it
}

#[rustfmt::skip]
fn pick_huntress_gear(items: &[ItemListEntry]) -> (i16, i16, i16, i16) {
    let find_id = |skip, f: &dyn Fn(&ItemListEntry) -> bool, fb| items.iter().enumerate().skip(skip).find(|(_, e)| f(e)).map_or(fb, |(i, _)| i as i16);
    let bow = find_id(100, &|e| e.index_mesh >= 13 && e.effects.iter().any(|ef| ef.effect == i16::from(EF_WTYPE) && ef.value == 101), 13);
    (31, find_id(100, &|e| e.pos == 4 && e.index_mesh > 0, 151), bow, find_id(400, &|e| e.index_mesh > 0 && e.name[0] != 0, 412))
}

fn click_engine(eng: &mut TmClientEngine, (x, y): (f32, f32), now_ms: &mut u32) {
    eng.input.on_cursor_moved(x as i32, y as i32);
    for down in [true, false] {
        eng.input.on_mouse_button(MouseButtonId::Left, down);
        *now_ms += 16;
        let _ = eng.step_tick(Some(*now_ms)).unwrap();
    }
}

fn encode_mob_packet(op: u16, id: u16, [x, y]: [i16; 2], name: &[u8], head: u16, hp: i32, trade: &[u8]) -> Vec<u8> {
    let is_tr = op == OPCODE_CREATE_MOB_TRADE;
    let mut pkt = new_wire_pkt(if is_tr { 256 } else { 232 }, op, id, 5_000);
    for (off, val) in [(12, x), (14, y), (16, id as i16), (34, head as i16), (136, 120)] {
        put_i16(&mut pkt, off, val);
    }
    pkt[18..34].copy_from_slice(&copy_cstr_fixed::<16>(name));
    pkt[149] = 4;
    put_i32(&mut pkt, 152, hp);
    put_i32(&mut pkt, 160, hp);
    if is_tr {
        pkt[228..252].copy_from_slice(&copy_cstr_fixed::<24>(trade));
    }
    pkt
}

#[test]
fn wave17_18_real_assets_e2e_login_preview3d_to_armia_field3d_and_headless_wgpu() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let (global_dir, derust_dir) = (root.join("data/global"), root.join("build/derust-cliente/Derust"));
    assert!(global_dir.is_dir(), "expected data/global directory");
    let has_derust = derust_dir.is_dir();

    let mut eng = TmClientEngine::boot(&ClientLaunchOptions {
        base_dir: global_dir,
        overlay_dir: has_derust.then_some(derust_dir),
        headless: true,
        headless_ticks: 1,
        connect_addr: None,
    })
    .expect("boot TmClientEngine on real assets");
    if has_derust {
        assert_eq!(eng.audio.bgm().current_track(), Some(0));
    }

    let (face_id, coat_id, bow_id, drop_item_id) = pick_huntress_gear(&eng.bootstrap.items);
    let (bow_15, coat_15, cape_15) = (mk_plus15_anct(bow_id), mk_plus15_anct(coat_id), mk_plus15_anct(543));
    assert_eq!(get_item_sanc(&bow_15), 15);
    let m_sv = mat4_mul_vec4(
        build_msa_model_matrix([0.0; 3], [0.0; 3], [2.0, 5.0]),
        [1.0, 1.0, 1.0, 1.0],
    );
    assert!((m_sv[0] - 2.0).abs() < 1e-4 && (m_sv[1] - 5.0).abs() < 1e-4 && (m_sv[2] + 2.0).abs() < 1e-4);

    let mut now_ms = 1_000_u32;
    assert!(eng.step_tick(Some(now_ms)).unwrap() > 0);

    // 1. Login -> SelectChar with Huntress "Tester" (+15 Anct bow/coat/cape) -> 3D Preview3D turntable.
    let mut cnf_acc = new_wire_pkt(CNF_ACCOUNT_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE, 1, 2_000);
    cnf_acc[12..28].copy_from_slice(b"WAVE18_SECRET_OK");
    cnf_acc[1900..1916].copy_from_slice(&copy_cstr_fixed::<16>(b"noskan"));
    for (off, val) in [(32, 2100), (40, 2100), (112, 399)] {
        put_i16(&mut cnf_acc, off, val);
    }
    cnf_acc[48..64].copy_from_slice(&copy_cstr_fixed::<16>(b"Tester"));
    let mut slot_eq = [Item::empty(); MAX_EQUIP];
    (slot_eq[0].index, slot_eq[2], slot_eq[7], slot_eq[15]) = (face_id, coat_15, bow_15, cape_15);
    for (i, it) in slot_eq.iter().enumerate() {
        cnf_acc[304 + i * 8..304 + (i + 1) * 8].copy_from_slice(&it.to_le_bytes());
    }
    eng.inject_server_packet(&cnf_acc, now_ms);
    now_ms += 16;
    let _ = eng.step_tick(Some(now_ms)).unwrap();
    assert_eq!(eng.scene_bridge.phase(), ScenePhase::SelectChar);

    let (digits, confirm_pt, slot0_pt) = match eng.scene_bridge.active_state() {
        ActiveSceneState::SelectChar(c) => {
            let ctr = |r: tmclient::widgets::ScreenRect| (r.x + r.width * 0.5, r.y + r.height * 0.5);
            let by_id = |id| ctr(c.widgets.screen_rect_by_id(id).unwrap());
            let vp0 = eng.scene_bridge.char_previews_3d()[0].viewport;
            let s0 = c.widgets.screen_rect_by_id(BTN_CHAR_SLOT_BASE).map_or(ctr(vp0), ctr);
            (
                [0, 1, 2, 3].map(|d| by_id(BTN_KEYPAD_DIGIT_BASE + d)),
                by_id(BTN_KEYPAD_CONFIRM),
                s0,
            )
        }
        _ => panic!("expected SelectChar"),
    };
    for pt in digits {
        click_engine(&mut eng, pt, &mut now_ms);
    }
    click_engine(&mut eng, confirm_pt, &mut now_ms);
    eng.inject_server_packet(&new_wire_pkt(32, MSG_NUMERIC_TOKEN_OPCODE, 1, now_ms), now_ms);
    now_ms += 16;
    let _ = eng.step_tick(Some(now_ms)).unwrap();
    click_engine(&mut eng, slot0_pt, &mut now_ms);

    assert!(
        eng.scene_bridge
            .last_primitives()
            .iter()
            .any(|p| matches!(p, UiDrawPrimitive::Preview3D { obj_index: 0, .. }))
    );
    let prev0 = eng.scene_bridge.char_previews_3d()[0].clone();
    assert!(prev0.occupied && prev0.selected && prev0.bone_ani_index == 1);
    assert_eq!(prev0.right_weapon_sheen.effective_sanc, 15);
    let clip = mat4_mul_vec4(prev0.view_proj, [0.0, prev0.focus_height_y, 0.0, 1.0]);
    let ndc_z = clip[2] / clip[3];
    assert!(clip[3] > 0.0 && (0.0..=1.0).contains(&ndc_z));
    if eng.has_gpu() && has_derust {
        let st_char = eng.last_render_stats_3d().unwrap();
        assert!(st_char.preview_3d_draws > 0 && st_char.ui_2d_commands > 0);
    }

    // 2. EnterField at Armia (2100, 2100) -> chunk (16, 16) Field1616.trn + Field1616.dat + town01 BGM.
    let mut cnf_chr = new_wire_pkt(
        CNF_CHARACTER_LOGIN_WIRE_BYTES,
        MSG_CNF_CHARACTER_LOGIN_OPCODE,
        101,
        4_000,
    );
    for (off, val) in [(12, 2100), (14, 2100), (108, 399), (1042, 101), (1044, 1)] {
        put_i16(&mut cnf_chr, off, val);
    }
    cnf_chr[16..32].copy_from_slice(&copy_cstr_fixed::<16>(b"Tester"));
    (cnf_chr[36], cnf_chr[121]) = (3, 6);
    for off in [124, 132] {
        put_i32(&mut cnf_chr, off, 18_000);
    }
    for (i, it) in slot_eq.iter().enumerate() {
        cnf_chr[156 + i * 8..156 + (i + 1) * 8].copy_from_slice(&it.to_le_bytes());
    }
    eng.inject_server_packet(&cnf_chr, now_ms);
    now_ms += 32;
    let _ = eng.step_tick(Some(now_ms)).unwrap();

    let ScenePhase::EnterField(ef) = eng.scene_bridge.phase() else {
        panic!("expected EnterField")
    };
    assert_eq!(
        (ef.client_id, ef.world_x, ef.world_y, trim_nul_bytes(&ef.mob_name)),
        (101, 2100, 2100, &b"Tester"[..])
    );
    assert_eq!(resolve_field_bgm_track(2100, 2100, 0, false), (1, true));
    assert_eq!(
        eng.tex_cache.dimensions(TextureHandle::DYNAMIC_MINIMAP),
        Some((512, 512))
    );
    if has_derust {
        assert_eq!(eng.audio.bgm().current_track(), Some(1));
    }

    // 3. Inject mob (0x0364), shop mannequin (0x0363), move (0x036C), +15 ground drop (0x026E), weather (0x018B).
    let p_mob = encode_mob_packet(OPCODE_CREATE_MOB, 1500, [2104, 2103], b"OrcScout", 250, 4_500, b"");
    let p_trd = encode_mob_packet(
        OPCODE_CREATE_MOB_TRADE,
        205,
        [2097, 2102],
        b"Vendor",
        1,
        9_000,
        b"Loja +15",
    );
    for pkt in [p_mob, p_trd] {
        eng.inject_server_packet(&pkt, now_ms);
    }

    let mut act_pkt = new_wire_pkt(52, OPCODE_ACTION_MOVE, 1500, now_ms);
    for (off, val) in [(12, 2104), (14, 2103), (48, 2102), (50, 2101)] {
        put_i16(&mut act_pkt, off, val);
    }
    put_i32(&mut act_pkt, 20, 4);
    eng.inject_server_packet(&act_pkt, now_ms);

    let mut drop_pkt = new_wire_pkt(32, OPCODE_CREATE_ITEM, 0, now_ms);
    for (off, val) in [(12, 2102), (14, 2103), (16, 10_077)] {
        put_i16(&mut drop_pkt, off, val);
    }
    drop_pkt[18..26].copy_from_slice(&mk_plus15_anct(drop_item_id).to_le_bytes());
    drop_pkt[29] = 1;
    eng.inject_server_packet(&drop_pkt, now_ms);

    let mut w_pkt = new_wire_pkt(16, OPCODE_WEATHER, 0, now_ms);
    put_i32(&mut w_pkt, 12, 2);
    eng.inject_server_packet(&w_pkt, now_ms);

    // 4. Register interactive locked gate, aim cursor at mob 1500 for hover highlight + ray-picking, step frame.
    let [vw, vh] = eng.viewport_dimensions().map(|d| d as f32);
    let (mob_screen, drop_screen, gate_idx) = {
        let f = eng.scene_bridge.field_scene_mut().expect("active FieldScene3D");
        assert_eq!(
            (f.active_chunk_xy, f.actors.len(), f.env_entities.ground_drops.len()),
            ([16, 16], 3, 1)
        );
        assert_eq!(f.world_objects.as_ref().unwrap().records().len(), 1_398);
        assert!(!f.last_actor_report.aura_attachments.is_empty() && f.env_entities.shadow_quads.len() >= 2);
        let gh = f.sample_ground_height(2103.0, 2099.0);
        let wo = f.world_objects.as_mut().unwrap();
        let g_idx = wo
            .add_gate(400, 141, [2103.0, gh, 2099.0], 0.0, GATE_STATE_LOCKED, now_ms)
            .unwrap();
        let (lo, hi) = f.actors.get(ActorId(1500)).unwrap().pick_aabb();
        let mob_c = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5];
        let ms = f.camera.project_world_to_screen(mob_c, vw, vh).unwrap();
        let dp = f.env_entities.ground_drops[0].world_pos;
        let ds = f
            .camera
            .project_world_to_screen([dp[0], dp[1] + 0.15, dp[2]], vw, vh)
            .unwrap();
        (ms, ds, g_idx)
    };

    eng.input
        .on_cursor_moved(mob_screen[0].round() as i32, mob_screen[1].round() as i32);
    now_ms += 48;
    assert!(eng.step_tick(Some(now_ms)).unwrap() >= 6);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert_eq!(f.hovered_actor.map(|(id, _)| id), Some(ActorId(1500)));
        assert!(f.last_ground_pick.1);
        let wo = f.world_objects.as_ref().unwrap();
        if has_derust {
            let me = f.actors.local_actor().unwrap();
            let wi = resolve_weapon_anim_index(1, me.class_id, false, me.weapon_types, (false, 0));
            let bow_ci = resolve_clip_index(&f.skel_cache, &f.ani_sound, 1, prev0.skin_ani_slot, wi, (31, false));
            assert!(wi == 6 && f.skel_cache.skeleton(1).unwrap().clips[bow_ci].valid_id >= 699);
            let mt = f.last_world_step.draws.iter().find_map(|d| {
                let i = f
                    .msa_cache
                    .get(d.mesh_id)?
                    .texture_indices
                    .iter()
                    .copied()
                    .flatten()
                    .next()?;
                Some((i as i32 + d.texture_offset).max(0) as usize)
            });
            let (mh, eh) = (
                TextureHandle::from_category(TextureCategory::Model, mt.unwrap() as u32),
                TextureHandle::from_category(TextureCategory::Env, f.last_terrain_mesh.batches[0].tex0_env_idx),
            );
            assert!(eng.tex_cache.dimensions(mh).is_some() && eng.tex_cache.dimensions(eh).is_some());
        }
        let (ro, rd) = f.camera.unproject_pick_ray(drop_screen[0], drop_screen[1], vw, vh);
        assert_eq!(f.env_entities.pick_ground_drop(&Ray3D::new(ro, rd)), Some(10_077));
        let gp = wo.gates()[gate_idx].world_pos;
        let gs = f
            .camera
            .project_world_to_screen([gp[0], gp[1] + 1.2, gp[2]], vw, vh)
            .unwrap();
        let (gro, grd) = f.camera.unproject_pick_ray(gs[0], gs[1], vw, vh);
        assert_eq!(wo.ray_pick_locked_gate(gro, grd), Some(gate_idx));
    }

    // 5. Assert headless wgpu rendered non-zero Terrain, StaticMsa, SkinnedMsh (+highlight), TMShade, & 2D HUD!
    if eng.has_gpu() {
        let st = eng.last_render_stats_3d().expect("3D frame render stats");
        assert!(
            st.terrain_batches > 0 && st.terrain_indices > 0 && st.shadow_draws >= 2 && st.ui_2d_commands > 0,
            "{st:?}"
        );
        if has_derust {
            assert!(
                st.msa_draws > 0 && st.skin_part_draws > 0 && st.skin_highlight_draws > 0,
                "{st:?}"
            );
        }
    }

    // 6. Ground click movement + decay item (0x016F) + remove mob (0x0165).
    click_engine(&mut eng, (vw * 0.25, vh * 0.75), &mut now_ms);
    let mut dec_pkt = new_wire_pkt(16, OPCODE_DECAY_ITEM, 0, now_ms);
    dec_pkt[12..16].copy_from_slice(&10_077_i32.to_le_bytes());
    eng.inject_server_packet(&dec_pkt, now_ms);
    eng.inject_server_packet(&new_wire_pkt(16, OPCODE_REMOVE_MOB, 1500, now_ms), now_ms);
    now_ms += 32;
    let _ = eng.step_tick(Some(now_ms)).unwrap();
    let field = eng.scene_bridge.field_scene().unwrap();
    assert!(field.env_entities.ground_drops.is_empty() && field.actors.get(ActorId(1500)).is_none());
}
