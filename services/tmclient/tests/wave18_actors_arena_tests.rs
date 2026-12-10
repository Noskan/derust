//! End-to-end pure-Rust integration tests for Wave 18 Part B (`FieldActorsArena`,
//! `+9..+15`/Anct bone auras, `TMShade` terrain-conformed `24 B` shadow vertices,
//! dropped ground items, `FaunaBatchSoA`, 3D ray picking, and `CharSelectPreview3D`).

#![forbid(unsafe_code)]

use core::mem::size_of;
use tmclient::entities_render::{actors_arena::*, preview_3d::*, shadows_drops_fauna::*, *};
use tmclient::scenes::{
    AccountLoginPayload, EnteredFieldState, SelectCharScene, StrDefTable, copy_cstr_fixed, new_wire_pkt,
};
use tmclient::widgets::{ScreenRect, UiDrawPrimitive, WidgetArena};
use tmclient_common::effects::{EF_CLASS, EF_SANC, EF_WTYPE};
use tmclient_common::{item_sanc::get_item_sanc, item_soa::ItemTableSoA, types::*};
use tmclient_entities::anisound_table::{AniSoundTable, MAX_ANI_MOTION};
use tmclient_entities::{fauna_soa::*, motion_fsm::*};
use tmclient_scene::item_look_soa::{LookTableView, SceneItemLookSoA};
use tmclient_scene::pkt_wire::{OPCODE_CREATE_MOB, OPCODE_CREATE_MOB_TRADE};

fn mk_item(index: i16, effect: u8, value: u8) -> Item {
    let mut it = Item::empty();
    (it.index, it.effects[0]) = (index, BonusEffect { effect, value });
    it
}

fn mk_ctx<'a>(look: LookTableView<'a>, ani: &'a AniSoundTable, height_buf: &'a [i8]) -> FieldPacketCtx<'a> {
    let sz = if height_buf.is_empty() { 0 } else { 128 };
    let grid = HeightGridInfo {
        pos_x: 2050,
        pos_y: 2050,
        width: sz,
        height: sz,
    };
    FieldPacketCtx {
        look,
        ani,
        grid,
        height_buf,
        now_ms: 1_000,
        ground_h: 2.0,
    }
}

fn build_item_fixture() -> (Vec<ItemListEntry>, SceneItemLookSoA, ItemTableSoA) {
    let mut items = vec![ItemListEntry::default(); MAX_ITEMLIST];
    let set_eff = |e: &mut ItemListEntry, effect: i16, value: i16| e.effects[0] = StaticEffect { effect, value };
    for (idx, cls) in [(1, 1), (31, 8), (336, 43), (450, 43), (460, 39)] {
        set_eff(&mut items[idx], i16::from(EF_CLASS), cls);
    }
    (items[31].index_mesh, items[31].index_texture) = (1, 2);
    (items[336].index_mesh, items[336].index_texture, items[450].index_mesh) = (8, 1, 3);
    (items[747].name, items[747].index_mesh, items[747].grade) = (copy_cstr_fixed(b"Coroa Real"), 45, 6);
    (items[990].name, items[990].index_mesh) = (copy_cstr_fixed(b"Moeda"), 27);
    set_eff(&mut items[990], 38, 2);
    items[1050].name = copy_cstr_fixed(b"Arco Celestial");
    (items[1050].index_mesh, items[1050].index_texture, items[1050].grade) = (210, 3, 6);
    set_eff(&mut items[1050], i16::from(EF_WTYPE), 101);
    (items[1200].index_mesh, items[1200].index_texture) = (12, 1);
    let (look_soa, item_soa) = (SceneItemLookSoA::from_aos(&items), ItemTableSoA::from_aos(&items));
    (items, look_soa, item_soa)
}

fn build_ani_sound_fixture() -> AniSoundTable {
    let mut txt = String::new();
    for obj in [0, 1] {
        txt.push_str(&format!("Human{obj} {obj}\n"));
        (0..MAX_ANI_MOTION).for_each(|m| txt.push_str(&format!("M{m} 10 24 11 24 12 24 13 24 {}\n", 100 + m)));
    }
    txt.push_str("Steed 31\n");
    (0..MAX_ANI_MOTION).for_each(|m| txt.push_str(&format!("M{m} {} 25 {}\n", m + 1, 200 + m)));
    let (tbl, _) = AniSoundTable::parse_bytes(txt.as_bytes()).expect("valid AniSound4 fixture");
    tbl
}

fn encode_score_48(sc: &Score, dst: &mut [u8]) {
    dst[0..2].copy_from_slice(&sc.level.to_le_bytes());
    (dst[12], dst[13], dst[14], dst[15]) = (sc.merchant, sc.attack_run, sc.direction, sc.chaos_rate);
    dst[16..20].copy_from_slice(&sc.max_hp.to_le_bytes());
    dst[24..28].copy_from_slice(&sc.hp.to_le_bytes());
    dst[38..40].copy_from_slice(&sc.con_stat.to_le_bytes());
}

fn mob_pkt(op: u16, id: u16, [x, y]: [i16; 2], nm: &[u8], [hd, g]: [u16; 2], sc: &Score, tr: &[u8]) -> Vec<u8> {
    let is_tr = op == OPCODE_CREATE_MOB_TRADE;
    let mut pkt = new_wire_pkt(if is_tr { 256 } else { 232 }, op, id, 1_000);
    pkt[12..14].copy_from_slice(&x.to_le_bytes());
    pkt[14..16].copy_from_slice(&y.to_le_bytes());
    pkt[16..18].copy_from_slice(&id.to_le_bytes());
    pkt[18..34].copy_from_slice(&copy_cstr_fixed::<16>(nm));
    if id < 1000 {
        pkt[30] = sc.chaos_rate;
    }
    pkt[34..36].copy_from_slice(&hd.to_le_bytes());
    pkt[130..132].copy_from_slice(&g.to_le_bytes());
    encode_score_48(sc, &mut pkt[136..184]);
    if is_tr {
        pkt[228..252].copy_from_slice(&copy_cstr_fixed::<24>(tr));
    }
    pkt
}

fn entered_huntress(id: u16, [wx, wy]: [i16; 2], equip: [Item; MAX_EQUIP], score: Score) -> EnteredFieldState {
    let mut mob = Mob::default();
    (mob.class, mob.current_score, mob.equip) = (3, score, equip);
    EnteredFieldState {
        account_name: copy_cstr_fixed(b"ACC1"),
        secret_code: [0; 16],
        client_id: id,
        slot: 0,
        world_x: wx,
        world_y: wy,
        weather: 0,
        short_skill: [0; 20],
        mob_name: copy_cstr_fixed(b"Tester"),
        coin: 50_000,
        exp: 1_200_000,
        guild: 77,
        mob,
        cargo: Vec::new(),
        cargo_coin: 0,
        ..EnteredFieldState::default()
    }
}

#[test]
fn huntress_plus15_anct_mount_movement_skin31_remap_anisound_and_ray_picking() {
    let (_items, look_soa, item_soa) = build_item_fixture();
    let (look, ani) = (LookTableView::Soa(&look_soa, &item_soa), build_ani_sound_fixture());
    let hbuf = vec![0_i8; 128 * 128];
    let terrain_h = |x: f32, z: f32| -> f32 { (x - 2100.0) * 0.15 + (z - 2100.0) * 0.05 + 2.0 };
    let ctx = mk_ctx(look, &ani, &hbuf);

    let bow_15 = mk_item(1050, EF_SANC as u8, 250);
    assert_eq!(get_item_sanc(&bow_15), 15);
    let mut steed = mk_item(2381, 0, 0);
    steed.effects[0] = BonusEffect::from_svalue(12_000);
    steed.effects[1] = mk_item(0, 120, 100).effects[0];
    let mut equip = [Item::empty(); MAX_EQUIP];
    (equip[0].index, equip[2], equip[7], equip[14]) = (31, mk_item(1200, EF_SANC as u8, 250), bow_15, steed);
    let mut my_sc = Score::default();
    (my_sc.level, my_sc.attack_run, my_sc.chaos_rate) = (399, 6, 145);
    (my_sc.max_hp, my_sc.hp, my_sc.con_stat) = (8000, 7200, 400);

    let mut arena = FieldActorsArena::with_capacity(16);
    let me_id = arena.spawn_from_entered_field(&entered_huntress(12, [2100, 2100], equip, my_sc), &ctx);
    let me = arena.local_actor().expect("local Huntress");
    let mnt = &me.resolved_equip.mount;
    let got = (me_id, me.skin_mesh_type, mnt.mounted, mnt.skin_mesh_type);
    assert_eq!(got, (ActorId(12), 1, 1, 31));

    let (mut mob_sc, mut ally_sc) = (Score::default(), Score::default());
    (mob_sc.level, mob_sc.attack_run, mob_sc.con_stat) = (120, 4, 200);
    (mob_sc.max_hp, mob_sc.hp) = (5000, 4000);
    (ally_sc.level, ally_sc.attack_run, ally_sc.chaos_rate) = (250, 5, 75);
    (ally_sc.max_hp, ally_sc.hp) = (4000, 4000);
    let (cm, ct) = (OPCODE_CREATE_MOB, OPCODE_CREATE_MOB_TRADE);
    for pkt in [
        mob_pkt(cm, 1500, [2104, 2100], b"Night^Own", [450, 0], &mob_sc, b""),
        mob_pkt(cm, 1501, [2108, 2100], b"Balrog", [460, 0], &mob_sc, b""),
        mob_pkt(cm, 45, [2100, 2106], b"AllyBob", [1, 77], &ally_sc, b""),
        mob_pkt(ct, 88, [2100, 2110], b"Vendor", [1, 0], &ally_sc, b"Anct +15"),
    ] {
        assert!(arena.on_packet(&pkt, &ctx));
    }
    let m_res = arena.set_actor_motion(
        ActorId(1500),
        [MOTION_ATTACK01, 0],
        false,
        &FieldPacketCtx { now_ms: 1_050, ..ctx },
    );
    assert_eq!((arena.len(), m_res), (5, Some(MOTION_ATTACK04)));

    let mut act_pkt = new_wire_pkt(52, OPCODE_ACTION_MOVE, 12, 1_100);
    for (off, val) in [(12, 2100_i16), (14, 2100), (48, 2104), (50, 2100)] {
        act_pkt[off..off + 2].copy_from_slice(&val.to_le_bytes());
    }
    act_pkt[20..24].copy_from_slice(&6_i32.to_le_bytes());
    act_pkt[24..28].copy_from_slice(b"6666");
    assert!(arena.on_packet(&act_pkt, &FieldPacketCtx { now_ms: 1_100, ..ctx }));
    assert_eq!(arena.local_actor().unwrap().motion, MOTION_RUN);

    let r1 = arena.step_frame(&FieldPacketCtx { now_ms: 1_120, ..ctx }, 8, [false, false], terrain_h);
    let rep = arena.step_frame(&FieldPacketCtx { now_ms: 1_260, ..ctx }, 8, [false, false], terrain_h);
    assert!(arena.local_actor().unwrap().world_pos[0] > 2100.6 && r1.sfx_to_play.contains(&198));
    let has_aura = |f: &dyn Fn(&BoneAuraAttachment) -> bool| assert!(rep.aura_attachments.iter().any(f));
    has_aura(&|a| {
        a.actor_id == me_id && a.effective_sanc == 15 && a.effective_legend == 9 && a.effect_tex_index == 165
    });
    has_aura(&|a| {
        a.actor_id == me_id && a.effective_sanc == 15 && a.effective_legend == 6 && a.effect_tex_index == 178
    });
    has_aura(&|a| a.actor_id == ActorId(1501) && a.is_bone_billboard && a.glow_argb == 0xFFFF_5500);

    let m31_hud = rep.overhead_huds.iter().find(|h| h.actor_id == ActorId(1500)).unwrap();
    assert_eq!(m31_hud.display_name_cp1252, b"Night");
    let mut hud_prims = Vec::new();
    m31_hud.emit_2d_primitives([400.0, 260.0], &mut hud_prims);
    assert!(hud_prims.len() >= 2);

    for (orig, dir, exp_id, exp_col) in [
        ([2099.0, 2.8, 2100.5], [1.0, 0.0, 0.0], 1500, EDGE_COLOR_HOSTILE),
        ([2100.5, 2.8, 2101.0], [0.0, 0.0, 1.0], 45, EDGE_COLOR_GUILD_ALLY),
        ([2100.5, 2.8, 2108.0], [0.0, 0.0, 1.0], 88, EDGE_COLOR_MERCHANT_OR_TRADE),
    ] {
        let hit = arena.pick_hovered_actor(&Ray3D::new(orig, dir), 0, false);
        assert_eq!(hit, Some((ActorId(exp_id), exp_col)));
    }

    let mut sc_pkt = new_wire_pkt(152, OPCODE_UPDATE_SCORE, 12, 1_300);
    my_sc.chaos_rate = 5;
    encode_score_48(&my_sc, &mut sc_pkt[12..60]);
    sc_pkt[126..128].copy_from_slice(&77_u16.to_le_bytes());
    sc_pkt[136..140].copy_from_slice(&6400_i32.to_le_bytes());
    assert!(arena.on_packet(&sc_pkt, &ctx));
    let my_chaos = arena.local_actor().unwrap().chaos_level;
    assert_eq!((arena.local_req_hp, my_chaos), (6400, 5));

    let mut etc_pkt = new_wire_pkt(48, OPCODE_UPDATE_ETC, 12, 1_310);
    etc_pkt[16..24].copy_from_slice(&2_500_000_i64.to_le_bytes());
    etc_pkt[40..44].copy_from_slice(&99_999_i32.to_le_bytes());
    assert!(arena.on_packet(&etc_pkt, &ctx));
    assert_eq!((arena.local_coin, arena.local_exp), (99_999, 2_500_000));

    let mut die_pkt = new_wire_pkt(16, OPCODE_REMOVE_MOB, 1500, 1_400);
    die_pkt[12..16].copy_from_slice(&1_i32.to_le_bytes());
    assert!(arena.on_packet(&die_pkt, &FieldPacketCtx { now_ms: 1_400, ..ctx }));
    assert_eq!(arena.get(ActorId(1500)).unwrap().motion, MOTION_DIE);
    assert!(arena.on_packet(&new_wire_pkt(16, OPCODE_REMOVE_MOB, 1501, 1_410), &ctx));
    assert!(arena.get(ActorId(1501)).is_none());
}

#[test]
fn tmshade_terrain_shadows_ground_drops_fauna_and_char_select_preview_3d() {
    assert_eq!(size_of::<ShadeVertexFvf322>(), 24);
    let (items, look_soa, item_soa) = build_item_fixture();
    let (look, ani) = (LookTableView::Soa(&look_soa, &item_soa), build_ani_sound_fixture());
    let terrain_h = |x: f32, z: f32| -> f32 { x * 0.01 + z * 0.02 };
    let ctx = mk_ctx(look, &ani, &[]);

    let mut equip = [Item::empty(); MAX_EQUIP];
    (equip[0].index, equip[2]) = (31, mk_item(1200, EF_SANC as u8, 250));
    let mut sc = Score::default();
    (sc.max_hp, sc.hp) = (1000, 1000);
    let mut arena = FieldActorsArena::default();
    arena.spawn_from_entered_field(&entered_huntress(7, [100, 200], equip, sc), &ctx);

    let mut env = FieldEnvironmentEntities::with_capacity(8);
    env.rebuild_actor_shadows_and_auras(arena.iter(), 750, 0, terrain_h);
    assert_eq!(env.shadow_quads.len(), 2);
    assert!(!env.shadow_quads[0].additive_bright && env.shadow_quads[1].additive_bright);
    for v in &env.shade_vertices[..env.shadow_quads[0].vertex_count] {
        assert!((v.pos[1] - (terrain_h(v.pos[0], v.pos[2]) + 0.05)).abs() < 1e-4);
    }

    let mk_drop = |id: u16, gx: u16, it: Item| {
        let mut p = new_wire_pkt(32, OPCODE_CREATE_ITEM, 0, 800);
        p[12..14].copy_from_slice(&gx.to_le_bytes());
        p[14..16].copy_from_slice(&200_u16.to_le_bytes());
        p[16..18].copy_from_slice(&id.to_le_bytes());
        p[18..26].copy_from_slice(&it.to_le_bytes());
        p[29] = 1;
        p
    };
    let on_drop =
        |e: &mut FieldEnvironmentEntities, p: &[u8]| e.on_packet(p, &items, Some(&item_soa), "%d Gold", terrain_h);
    assert_eq!(on_drop(&mut env, &mk_drop(10_001, 102, mk_item(747, 0, 0))), Some(306));
    let mut coins = mk_item(990, 36, 4);
    coins.effects[1] = mk_item(0, 37, 226).effects[0];
    let s1 = on_drop(&mut env, &mk_drop(10_002, 105, coins));
    assert_eq!((s1, env.ground_drops[1].label_text.as_str()), (Some(44), "1250 Gold"));

    let yaw0 = env.ground_drops[0].spin_yaw_rad;
    env.step_ground_drops(1_000, 0.25, Some(10_001), [0.6; 3]);
    assert!(env.ground_drops[0].spin_yaw_rad > yaw0 && env.ground_drops[0].render.emissive_rgb == [1.0; 3]);
    let picked = env.pick_ground_drop(&Ray3D::new([102.5, 10.0, 200.5], [0.0, -1.0, 0.0]));
    assert_eq!(picked, Some(10_001));

    let mut decay = new_wire_pkt(16, OPCODE_DECAY_ITEM, 0, 1_100);
    decay[12..16].copy_from_slice(&10_001_i32.to_le_bytes());
    let _ = on_drop(&mut env, &decay);
    assert_eq!(env.ground_drops.len(), 1);

    let (mut fly, mut fish) = (ButterflyStepInput::default(), FishStepInput::default());
    (fly.motion_type, fly.circle_speed, fly.particle_h, fly.particle_v) = (1, 2.0, 4.0, 0.6);
    (fly.anchor_xyz, fly.has_owner) = ([100.0, 3.0, 200.0], 1);
    (fish.phase_seed, fish.circle_speed, fish.particle_h, fish.scale) = (17, 1.5, 3.0, 1.0);
    fish.start_xyz = [95.0, 0.5, 195.0];
    env.push_butterfly(&fly);
    env.push_fish(&fish);
    let mut leaf = AmbientLeaf::default();
    (leaf.pos_xyz, leaf.vel_xyz, leaf.floor_y, leaf.reset_top_y) = ([100.0, 6.0, 200.0], [0.2, -1.0, 0.1], 2.0, 8.0);
    let mut mote = AmbientDustMote::default();
    (mote.origin_xz, mote.dust_type) = ([100.0, 200.0], 2);
    let mut bank = AmbientWaterDropBank::default();
    (bank.origin_xyz, bank.ceiling_height, bank.speeds) = ([100.0, 2.0, 200.0], 5.0, [1.0; 10]);
    env.leaves.push(leaf);
    env.dust_motes.push(mote);
    env.water_drop_banks.push(bank);
    env.step_ambient_fauna(3_000, 100, [100.0, 4.0, 200.0]);
    let splash = env.water_drop_banks[0].last_splash_mask;
    assert_eq!(
        (
            env.fauna_soa.fly_outputs.len(),
            env.fauna_soa.fish_outputs.len(),
            splash
        ),
        (1, 1, 0x03FF)
    );

    let (mut tk_eq, mut ht_eq) = ([Item::empty(); MAX_EQUIP], [Item::empty(); MAX_EQUIP]);
    tk_eq[0].index = 1;
    (ht_eq[0].index, ht_eq[7]) = (31, mk_item(1050, EF_SANC as u8, 250));
    let mut acct = AccountLoginPayload::default();
    (acct.slots[0].occupied, acct.slots[3].occupied) = (true, true);
    (acct.slots[0].name, acct.slots[0].equip, acct.slots[0].class_index) = (copy_cstr_fixed(b"Knight"), tk_eq, 0);
    (acct.slots[3].name, acct.slots[3].equip, acct.slots[3].class_index) = (copy_cstr_fixed(b"Tester"), ht_eq, 3);
    let mut sel_scene = SelectCharScene::new(WidgetArena::default(), acct);
    sel_scene.keypad.account_lock = 1;
    assert!(sel_scene.select_slot(3, &StrDefTable::default()));

    let vp3 = ScreenRect::new(560.0, 120.0, 180.0, 310.0);
    let mut preview = CharSelectPreview3D::new();
    let p_ui = [UiDrawPrimitive::Preview3D {
        dst_rect: vp3,
        obj_index: 3,
    }];
    let d0 = preview.sync_and_step(&sel_scene, &p_ui, look, &ani, 2_000, 0.5);
    let s0 = (d0[0].bone_ani_index, d0[0].motion, d0[1].occupied);
    let s3 = (d0[3].bone_ani_index, d0[3].viewport, d0[3].motion);
    // `TMSelectCharScene.cpp:1273-1287`: existing characters stay in `MOTION_STAND02` when selected.
    assert_eq!((s0, s3), ((0, MOTION_STAND01, false), (1, vp3, MOTION_STAND02)));
    assert!(d0[3].turntable_yaw_rad != DEFAULT_REST_YAW_RAD && d0[3].right_weapon_sheen.effective_sanc == 15);
    let d1 = preview.sync_and_step(&sel_scene, &[], look, &ani, 3_500, 0.5);
    assert!(d1[3].motion == MOTION_STAND02 && d1[3].turntable_yaw_rad != d0[3].turntable_yaw_rad);

    // Create-character sample heroes trigger `CLASS_SHOWCASE_MOTIONS` anchored at `motion_start_ms`, then settle.
    sel_scene.sample_slots[3] = sel_scene.account.slots[3];
    sel_scene.in_create_mode = true;
    sel_scene.creation_class = Some(3);
    let dc0 = preview.sync_and_step(&sel_scene, &p_ui, look, &ani, 4_000, 0.1);
    assert_eq!(
        (dc0[3].motion, dc0[3].motion_start_ms),
        (CLASS_SHOWCASE_MOTIONS[3], 4_000)
    );
    let dc1 = preview.sync_and_step(&sel_scene, &p_ui, look, &ani, 5_500, 0.1);
    assert_eq!(dc1[3].motion, MOTION_STAND02);
}
