//! Slice 4 functional recovery & performance anti-regression test suite:
//! 1. Frame pacing (`ControlFlow::WaitUntil` 60 Hz active vs ~15 Hz minimized/occluded)
//!    and `dt_ms == 0` zero-skew invariant (no `dt_ms.max(1)` artificial advancement).
//! 2. Pooled GPU buffers & generation-guarded texture bind-group caches across Terrain,
//!    `.msa`, Skinned `.msh`, Shadows/Weather, SkyDome, and VFX (`0` GPU buffers & `0`
//!    bind groups created per frame in steady state), plus single `finalize_batches()`
//!    execution per frame (collapsed from 4×).
//! 3. End-to-end `tmclient` -> `tmsrv-core` full wire decoder contract matrix covering
//!    movement (`0x036C`/`0x0366`), snapback (`0x0368`), combat (`0x039D`), loot pickup
//!    (`0x0270`), NPC Shop (`0x027B`), NPC Quest (`0x028B`), stat bonus (`0x0277`),
//!    potion use (`0x0373`), inventory swap (`0x0376`), death revive (`0x0289`), and
//!    whisper/command (`0x0334`).

#![forbid(unsafe_code)]

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use tmclient::{
    ClientLaunchOptions, TmClientEngine,
    app_winit::{ACTIVE_FRAME_INTERVAL, IDLE_FRAME_INTERVAL, WinitClientApp, frame_pacing_interval},
    clock_input::MouseButtonId,
    entities_render::ActorId,
    hud::GridContainerId,
    scenes::{
        CNF_ACCOUNT_LOGIN_WIRE_BYTES, CNF_CHARACTER_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE,
        MSG_CNF_CHARACTER_LOGIN_OPCODE, copy_cstr_fixed, new_wire_pkt,
    },
    ui_render::DrawBatcher2D,
    vfx_render::FloatingDamageKind,
};
use tmclient_common::{effects::EF_VOLATILE, item_ability::get_item_ability, types::Item};
use tmclient_net::header::PacketHeader;
use tmclient_scene::pkt_wire::OPCODE_CREATE_MOB;
use tmclient_ui::wire_packets::{MSG_APPLY_BONUS_OPCODE, MSG_MESSAGE_WHISPER_OPCODE, MSG_QUEST_OPCODE};
use tmsrv_core::packets::{
    attack_wire::MsgAttackWire,
    client_packets::MsgActionWire,
    item_shop_wire::MsgGetItemWire,
    social_wire::MsgStandardParm2Wire,
    trade_wire::{MsgReqShopListWire, MsgTradingItemWire},
    use_item_wire::MsgUseItemWire,
    whisper_wire::MsgMessageWhisperWire,
};

const OPCODE_CREATE_ITEM: u16 = 0x026E;
const OPCODE_GET_ITEM: u16 = 0x0270;
const OPCODE_REQ_SHOP_LIST: u16 = 0x027B;
const OPCODE_RECALL: u16 = 0x0289;
const OPCODE_SET_HP_MODE: u16 = 0x0292;
const OPCODE_ACTION_STOP: u16 = 0x0366;
const OPCODE_SNAPBACK: u16 = 0x0368;
const OPCODE_ACTION_MOVE: u16 = 0x036C;
const OPCODE_USE_ITEM: u16 = 0x0373;
const OPCODE_TRADING_ITEM: u16 = 0x0376;
const OPCODE_ATTACK_ONE: u16 = 0x039D;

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

fn pkt_op(pkt: &[u8]) -> u16 {
    PacketHeader::decode(pkt).expect("valid 12B packet header").msg_type
}

fn boot_engine(headless: bool) -> TmClientEngine {
    let (base_dir, overlay_dir) = locate_assets();
    let opts = ClientLaunchOptions {
        base_dir,
        overlay_dir,
        headless,
        headless_ticks: 1,
        connect_addr: None,
    };
    TmClientEngine::boot(&opts).expect("boot TmClientEngine")
}

fn enter_armia_field(eng: &mut TmClientEngine, start_xy: [i16; 2], now_ms: u32) {
    let mut acc = new_wire_pkt(CNF_ACCOUNT_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE, 0, now_ms);
    acc[12..16].copy_from_slice(&[0x11, 0x22, 0x33, 0x44]);
    eng.inject_server_packet(&acc, now_ms);

    let mut ch = new_wire_pkt(
        CNF_CHARACTER_LOGIN_WIRE_BYTES,
        MSG_CNF_CHARACTER_LOGIN_OPCODE,
        101,
        now_ms,
    );
    ch[12..14].copy_from_slice(&start_xy[0].to_le_bytes());
    ch[14..16].copy_from_slice(&start_xy[1].to_le_bytes());
    ch[16..22].copy_from_slice(b"Slice4");
    ch[36] = 3; // Huntress
    ch[40..44].copy_from_slice(&50_000_i32.to_le_bytes());
    let sc = 108_usize;
    ch[sc..sc + 2].copy_from_slice(&200_i16.to_le_bytes());
    ch[sc + 13] = 0x24; // speed = 4
    ch[sc + 16..sc + 20].copy_from_slice(&1_000_i32.to_le_bytes());
    ch[sc + 20..sc + 24].copy_from_slice(&800_i32.to_le_bytes());
    ch[sc + 24..sc + 28].copy_from_slice(&1_000_i32.to_le_bytes());
    ch[sc + 28..sc + 32].copy_from_slice(&800_i32.to_le_bytes());
    ch[156..158].copy_from_slice(&31_i16.to_le_bytes()); // equip[0]
    ch[796..800].copy_from_slice(&0x0000_0007_u32.to_le_bytes());
    ch[812..816].copy_from_slice(&[72, 73, 255, 255]);
    ch[1046..1062].fill(255);
    ch[1042..1044].copy_from_slice(&101_i16.to_le_bytes());
    eng.inject_server_packet(&ch, now_ms);
    let _ = eng.scene_bridge.drain_unsent_outbound();
    assert!(eng.scene_bridge.field_scene().is_some(), "must be in EnterField");
}

fn find_walkable_non_town_pair(eng: &TmClientEngine) -> ([i16; 2], [i16; 2]) {
    let f = eng.scene_bridge.field_scene().unwrap();
    let hg = f.height_grid();
    let h_at = |wx: i16, wy: i16| -> i8 {
        let lx = i32::from(wx) - hg.pos_x;
        let ly = i32::from(wy) - hg.pos_y;
        if lx < 0 || ly < 0 || lx >= hg.width || ly >= hg.height {
            return 127;
        }
        f.height_buf[(ly * hg.width + lx) as usize]
    };
    for ly in 2..120_i16 {
        for lx in 2..110_i16 {
            let (sx, sy) = (2048 + lx, 2048 + ly);
            let a0 = f
                .attr_map
                .get(((sy as usize) / 4) * 1024 + ((sx as usize) / 4))
                .copied()
                .unwrap_or(0);
            let a1 = f
                .attr_map
                .get(((sy as usize) / 4) * 1024 + (((sx + 6) as usize) / 4))
                .copied()
                .unwrap_or(0);
            if (a0 & 0x01) != 0 || (a1 & 0x01) != 0 {
                continue;
            }
            let h0 = h_at(sx, sy);
            let ok = (0..=6_i16).all(|step| {
                let h = h_at(sx + step, sy);
                h != 127 && h != -127 && (i32::from(h) - i32::from(h0)).abs() <= 4
            });
            if ok {
                return ([sx, sy], [sx + 5, sy]);
            }
        }
    }
    ([2100, 2100], [2104, 2100])
}

fn encode_mob_pkt(id: u16, pos: [i16; 2], name: &[u8], head: u16, merchant: u8, now_ms: u32) -> Vec<u8> {
    let mut pkt = new_wire_pkt(232, OPCODE_CREATE_MOB, id, now_ms);
    pkt[12..14].copy_from_slice(&pos[0].to_le_bytes());
    pkt[14..16].copy_from_slice(&pos[1].to_le_bytes());
    pkt[16..18].copy_from_slice(&id.to_le_bytes());
    pkt[18..34].copy_from_slice(&copy_cstr_fixed::<16>(name));
    pkt[34..36].copy_from_slice(&head.to_le_bytes());
    let sc = 136_usize;
    pkt[sc..sc + 2].copy_from_slice(&50_i16.to_le_bytes());
    pkt[sc + 12] = merchant;
    pkt[sc + 13] = 0x23;
    pkt[sc + 16..sc + 20].copy_from_slice(&500_i32.to_le_bytes());
    pkt[sc + 20..sc + 24].copy_from_slice(&200_i32.to_le_bytes());
    pkt[sc + 24..sc + 28].copy_from_slice(&500_i32.to_le_bytes());
    pkt[sc + 28..sc + 32].copy_from_slice(&200_i32.to_le_bytes());
    pkt
}

fn encode_drop_pkt(drop_id: u16, pos: [u16; 2], item_id: u16, now_ms: u32) -> Vec<u8> {
    let mut pkt = new_wire_pkt(32, OPCODE_CREATE_ITEM, 0, now_ms);
    pkt[12..14].copy_from_slice(&pos[0].to_le_bytes());
    pkt[14..16].copy_from_slice(&pos[1].to_le_bytes());
    pkt[16..18].copy_from_slice(&drop_id.to_le_bytes());
    pkt[18..20].copy_from_slice(&item_id.to_le_bytes());
    pkt
}

#[test]
fn slice4_frame_pacing_minimized_occluded_and_zero_dt_invariants() {
    // 1. Active foreground runs at ~60 Hz (16_667 us); minimized or occluded drops to ~15 Hz (66 ms).
    assert_eq!(ACTIVE_FRAME_INTERVAL, Duration::from_micros(16_667));
    assert_eq!(IDLE_FRAME_INTERVAL, Duration::from_millis(66));
    assert_eq!(frame_pacing_interval(false, false), ACTIVE_FRAME_INTERVAL);
    assert_eq!(frame_pacing_interval(true, false), IDLE_FRAME_INTERVAL);
    assert_eq!(frame_pacing_interval(false, true), IDLE_FRAME_INTERVAL);
    assert_eq!(frame_pacing_interval(true, true), IDLE_FRAME_INTERVAL);

    // 2. Spawn moving VFX particles and verify dt_ms == 0 ticks advance ZERO artificial time.
    let mut eng = boot_engine(false);
    enter_armia_field(&mut eng, [2100, 2100], 5_000);
    eng.step_tick(Some(5_000)).unwrap();

    {
        let field = eng.scene_bridge.field_scene_mut().unwrap();
        let pos = field.actors.local_actor().unwrap().world_pos;
        field
            .vfx
            .effects
            .spawn_particle_burst(pos, 8, 6.0, [5_000, 3_000], Some(2), None);
    }
    eng.step_tick(Some(5_016)).unwrap();
    let pos_after_16ms = {
        let p = &eng.scene_bridge.field_scene().unwrap().vfx.effects.particle_soa;
        assert!(!p.pos_y.is_empty(), "spawned particle burst must be active");
        [p.pos_x[0], p.pos_y[0], p.pos_z[0]]
    };

    // Step 10 times at the exact same timestamp (dt_ms == 0): particle must NOT move (no dt_ms.max(1)).
    for _ in 0..10 {
        eng.step_tick(Some(5_016)).unwrap();
    }
    let pos_after_zero_dt = {
        let p = &eng.scene_bridge.field_scene().unwrap().vfx.effects.particle_soa;
        [p.pos_x[0], p.pos_y[0], p.pos_z[0]]
    };
    for axis in 0..3 {
        assert!(
            (pos_after_zero_dt[axis] - pos_after_16ms[axis]).abs() < 1e-6,
            "dt_ms == 0 must advance zero artificial time on axis {axis}: before={pos_after_16ms:?}, after={pos_after_zero_dt:?}"
        );
    }

    let _app = WinitClientApp::new(eng);
}

#[test]
fn slice4_gpu_pool_steady_state_zero_churn_and_single_finalize_batches() {
    // Verify DrawBatcher2D::finalize_batches() is strictly idempotent when unmodified.
    {
        let mut b = DrawBatcher2D::new();
        b.push_solid_rect(0.0, 0.0, 10.0, 10.0, 0xFFFF_FFFF, tmclient::gpu::BlendMode2D::Alpha);
        assert_eq!(b.finalize_sort_count(), 0);
        let _ = b.finalize_batches();
        assert_eq!(b.finalize_sort_count(), 1);
        let _ = b.finalize_batches();
        let _ = b.finalize_batches();
        assert_eq!(
            b.finalize_sort_count(),
            1,
            "redundant finalize_batches() without new geometry must be a zero-cost no-op"
        );
    }

    let mut eng = boot_engine(true);
    let has_gpu = eng.has_gpu();

    // 1. Pre-game 3D stage (SelectServer): warm up 2 frames, then assert zero GPU churn & 1x finalize/frame.
    eng.step_tick(Some(1_000)).unwrap();
    eng.step_tick(Some(1_016)).unwrap();
    let sorts_before_pregame = eng.batcher.finalize_sort_count();
    eng.step_tick(Some(1_032)).unwrap();
    let sorts_after_pregame = eng.batcher.finalize_sort_count();
    if has_gpu {
        let st = eng.last_render_stats_3d().expect("GPU stats present");
        assert_eq!(
            st.gpu_buffers_created, 0,
            "pregame steady-state frame must create 0 GPU buffers, stats={st:?}"
        );
        assert_eq!(
            st.gpu_bind_groups_created, 0,
            "pregame steady-state frame must create 0 GPU bind groups, stats={st:?}"
        );
        assert_eq!(
            sorts_after_pregame - sorts_before_pregame,
            1,
            "pregame frame must sort DrawBatcher2D exactly once"
        );
    }

    // 2. EnterField (Armia 2100, 2100) with Hero + Mob + NPC + Ground Drop + active VFX + HUD Inventory.
    enter_armia_field(&mut eng, [2100, 2100], 5_000);
    let mob_pkt = encode_mob_pkt(1005, [2103, 2100], b"Goblin", 200, 0, 5_000);
    let npc_pkt = encode_mob_pkt(1006, [2098, 2100], b"Aki", 24, 1, 5_000);
    let drop_pkt = encode_drop_pkt(10_050, [2101, 2100], 413, 5_000);
    eng.inject_server_packet(&mob_pkt, 5_000);
    eng.inject_server_packet(&npc_pkt, 5_000);
    eng.inject_server_packet(&drop_pkt, 5_000);

    {
        let field = eng.scene_bridge.field_scene_mut().unwrap();
        let _ = field.ui.hud.panels.toggle_inventory(&mut field.ui.hud.outbound_packets);
        let pos = field.actors.local_actor().unwrap().world_pos;
        field
            .vfx
            .damage_numbers
            .spawn_damage(pos, 1234, FloatingDamageKind::Critical, 0, 5_000);
        field
            .vfx
            .effects
            .spawn_particle_burst(pos, 8, 2.0, [5_000, 4_000], Some(2), None);
    }

    // Warm-up frames (allocate initial growing VBs/IBs, uniform slots, texture bind groups).
    eng.step_tick(Some(5_000)).unwrap();
    eng.step_tick(Some(5_016)).unwrap();
    eng.step_tick(Some(5_032)).unwrap();

    // Steady-state measurement across 3 consecutive live 3D+VFX+HUD frames.
    for frame_i in 0..3_u32 {
        let now = 5_048 + frame_i * 16;
        let sorts_before = eng.batcher.finalize_sort_count();
        eng.step_tick(Some(now)).unwrap();
        let sorts_after = eng.batcher.finalize_sort_count();
        if has_gpu {
            let st = eng.last_render_stats_3d().expect("GPU stats present");
            assert!(
                st.terrain_batches > 0 || st.msa_draws > 0 || st.skin_part_draws > 0,
                "field frame {frame_i} must render real 3D geometry, stats={st:?}"
            );
            assert!(
                st.ui_2d_commands > 0,
                "field frame {frame_i} must render 2D HUD commands, stats={st:?}"
            );
            assert_eq!(
                st.gpu_buffers_created, 0,
                "field steady-state frame {frame_i} must create 0 GPU buffers, stats={st:?}"
            );
            assert_eq!(
                st.gpu_bind_groups_created, 0,
                "field steady-state frame {frame_i} must create 0 GPU bind groups, stats={st:?}"
            );
            assert_eq!(
                sorts_after - sorts_before,
                1,
                "field frame {frame_i} must run DrawBatcher2D::finalize_batches() exactly once (was 4x)"
            );
        }
    }
}

#[test]
fn slice4_e2e_tmclient_to_tmsrv_core_full_wire_matrix() {
    let mut now_ms = 10_000_u32;
    let mut probe = boot_engine(false);
    enter_armia_field(&mut probe, [2100, 2100], now_ms);
    let (start_xy, dst_xy) = find_walkable_non_town_pair(&probe);
    drop(probe);

    let mut eng = boot_engine(false);
    enter_armia_field(&mut eng, start_xy, now_ms);

    // Spawn enemy mob (1005) adjacent at +1 tile, Shop NPC (1006, merchant=1), Quest NPC (1007, merchant=4), ground drop (10050).
    let mob = encode_mob_pkt(1005, [start_xy[0] + 1, start_xy[1]], b"Goblin", 200, 0, now_ms);
    let shop = encode_mob_pkt(1006, [start_xy[0] - 1, start_xy[1]], b"ShopNpc", 24, 1, now_ms);
    let quest = encode_mob_pkt(1007, [start_xy[0] - 1, start_xy[1] + 1], b"QuestNpc", 25, 4, now_ms);
    let drop_pkt = encode_drop_pkt(10_050, [(start_xy[0] + 1) as u16, start_xy[1] as u16], 413, now_ms);
    for pkt in [&mob, &shop, &quest, &drop_pkt] {
        eng.inject_server_packet(pkt, now_ms);
    }

    // Seed inventory: slot 0 = real HP potion (EF_VOLATILE == 1), slot 1 = Oriharucon (413) for swap.
    let hp_pot_idx = eng
        .bootstrap
        .items
        .iter()
        .enumerate()
        .find(|(i, e)| {
            *i > 0
                && !e.name.is_empty()
                && get_item_ability(
                    &eng.bootstrap.items,
                    &Item {
                        index: *i as i16,
                        ..Item::empty()
                    },
                    EF_VOLATILE,
                ) == 1
        })
        .map(|(i, _)| i as i16)
        .expect("ItemList.bin must contain an HP potion");
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        f.ui.hud.bars.mob_state.score_bonus = 10;
        let pot = Item {
            index: hp_pot_idx,
            ..Item::empty()
        };
        let ore = Item {
            index: 413,
            ..Item::empty()
        };
        f.ui.hud.bars.mob_state.mob.carry[0] = pot;
        f.ui.hud.bars.mob_state.mob.carry[1] = ore;
        let mh = f.ui.tooltips.help.mix_help();
        assert!(
            f.ui.grids
                .place_resolved_item(GridContainerId::CarryPage(0), pot, (0, 0), &eng.bootstrap.items, mh)
        );
        assert!(
            f.ui.grids
                .place_resolved_item(GridContainerId::CarryPage(0), ore, (1, 0), &eng.bootstrap.items, mh)
        );
        f.ui.sync_panels_and_belt(&eng.bootstrap, true);
    }
    eng.step_tick(Some(now_ms)).unwrap();
    let _ = eng.scene_bridge.drain_unsent_outbound();

    // 1. Movement walk (0x036C) + hold-LMB stop (0x0366) -> decoded by tmsrv-core MsgActionWire::decode.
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
            .expect("walkable destination tile must project on screen");
        (p[0].round() as i32, p[1].round() as i32)
    };
    eng.input.on_cursor_moved(click_xy.0, click_xy.1);
    eng.input.on_mouse_button(MouseButtonId::Left, true);
    now_ms += 16;
    eng.step_tick(Some(now_ms)).unwrap();
    let pkts = eng.scene_bridge.drain_unsent_outbound();
    let mv = pkts
        .iter()
        .find(|p| p.len() == 52 && pkt_op(p) == OPCODE_ACTION_MOVE)
        .expect("ground click must emit 52B 0x036C MSG_Action");
    let mv_wire = MsgActionWire::decode(mv).expect("tmsrv-core MsgActionWire must decode 0x036C");
    assert_eq!(mv_wire.msg_type, OPCODE_ACTION_MOVE as i16);
    assert_eq!(mv_wire.effect, 0);
    assert_eq!((mv_wire.pos_x, mv_wire.pos_y), (start_xy[0], start_xy[1]));
    assert_ne!(mv_wire.route[0], 0);

    // Hold >1s then release -> emits 52B 0x0366 MobStop.
    now_ms += 1_200;
    eng.step_tick(Some(now_ms)).unwrap();
    let _ = eng.scene_bridge.drain_unsent_outbound();
    eng.input.on_mouse_button(MouseButtonId::Left, false);
    now_ms += 16;
    eng.step_tick(Some(now_ms)).unwrap();
    let pkts = eng.scene_bridge.drain_unsent_outbound();
    let stop = pkts
        .iter()
        .find(|p| p.len() == 52 && pkt_op(p) == OPCODE_ACTION_STOP)
        .expect("releasing held LMB must emit 52B 0x0366 MobStop");
    let stop_wire = MsgActionWire::decode(stop).expect("tmsrv-core MsgActionWire must decode 0x0366");
    assert_eq!(stop_wire.msg_type, OPCODE_ACTION_STOP as i16);

    // 2. Inbound Snapback (0x0368, effect = 1, speed = 6) snaps hero back cleanly.
    now_ms += 50;
    let mut snap = new_wire_pkt(52, OPCODE_SNAPBACK, 101, now_ms);
    snap[12..14].copy_from_slice(&start_xy[0].to_le_bytes());
    snap[14..16].copy_from_slice(&start_xy[1].to_le_bytes());
    snap[16..20].copy_from_slice(&1_i32.to_le_bytes());
    snap[20..24].copy_from_slice(&6_i32.to_le_bytes());
    snap[48..50].copy_from_slice(&start_xy[0].to_le_bytes());
    snap[50..52].copy_from_slice(&start_xy[1].to_le_bytes());
    eng.inject_server_packet(&snap, now_ms);
    {
        let me = eng.scene_bridge.field_scene().unwrap().actors.local_actor().unwrap();
        assert_eq!(
            (me.world_pos[0].floor() as i16, me.world_pos[2].floor() as i16),
            (start_xy[0], start_xy[1])
        );
    }

    // 3. Combat attack (0x039D) -> decoded by tmsrv-core MsgAttackWire::decode.
    now_ms += 100;
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        f.ui.combat.locked_target_id = Some(ActorId(1005));
    }
    let mut atk_pkt = None;
    for _ in 0..3 {
        now_ms += 450;
        eng.step_tick(Some(now_ms)).unwrap();
        let pkts = eng.scene_bridge.drain_unsent_outbound();
        if let Some(p) = pkts.into_iter().find(|p| pkt_op(p) == OPCODE_ATTACK_ONE) {
            atk_pkt = Some(p);
            break;
        }
    }
    let atk = atk_pkt.expect("locked enemy in range must emit 0x039D MSG_AttackOne");
    let atk_wire = MsgAttackWire::decode(&atk).expect("tmsrv-core MsgAttackWire must decode 0x039D");
    assert_eq!(atk_wire.attacker_id, 101);
    assert_eq!(atk_wire.dam[0].target_id, 1005);
    eng.scene_bridge.field_scene_mut().unwrap().ui.combat.locked_target_id = None;

    // 4. Ground drop auto-pickup on arrival (0x0270) -> decoded by tmsrv-core MsgGetItemWire::decode.
    now_ms += 100;
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        f.ui.combat.pending_pickup_drop_id = Some(10_050);
    }
    now_ms += 600;
    eng.step_tick(Some(now_ms)).unwrap();
    let pkts = eng.scene_bridge.drain_unsent_outbound();
    let get_pkt = pkts
        .iter()
        .find(|p| p.len() == 28 && pkt_op(p) == OPCODE_GET_ITEM)
        .expect("nearby pending_pickup_drop_id must emit 28B 0x0270 MSG_GetItem");
    let get_wire = MsgGetItemWire::decode(get_pkt).expect("tmsrv-core MsgGetItemWire must decode 0x0270");
    assert_eq!(get_wire.item_id, 10_050);
    assert_eq!(get_wire.dest_type, 1);

    // 5. NPC Shop (0x027B), NPC Quest (0x028B), and Stat +STR (0x0277) -> decoded by tmsrv-core!
    now_ms += 1_500;
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(f.dispatch_npc_click(ActorId(1006), &eng.bootstrap, now_ms));
    }
    now_ms += 1_500;
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(f.dispatch_npc_click(ActorId(1007), &eng.bootstrap, now_ms));
        assert!(f.ui.hud.handle_button_click(65_716, &eng.bootstrap, now_ms));
    }
    now_ms += 16;
    eng.step_tick(Some(now_ms)).unwrap();
    let pkts = eng.scene_bridge.drain_unsent_outbound();
    let shop_pkt = pkts
        .iter()
        .find(|p| pkt_op(p) == OPCODE_REQ_SHOP_LIST)
        .expect("0x027B shop request emitted");
    let shop_wire = MsgReqShopListWire::decode(shop_pkt).expect("tmsrv-core MsgReqShopListWire must decode 0x027B");
    assert_eq!(shop_wire.target_id, 1006);

    let quest_pkt = pkts
        .iter()
        .find(|p| pkt_op(p) == MSG_QUEST_OPCODE)
        .expect("0x028B quest request emitted");
    let quest_wire =
        MsgStandardParm2Wire::decode(quest_pkt).expect("tmsrv-core MsgStandardParm2Wire must decode 0x028B");
    assert_eq!(quest_wire.parm1, 1007);

    let bonus_pkt = pkts
        .iter()
        .find(|p| p.len() == 20 && pkt_op(p) == MSG_APPLY_BONUS_OPCODE)
        .expect("0x0277 +STR bonus emitted");
    let bonus_wire =
        MsgStandardParm2Wire::decode(bonus_pkt).expect("tmsrv-core MsgStandardParm2Wire must decode 0x0277");
    assert_eq!((bonus_wire.parm1, bonus_wire.parm2), (0, 0));

    // 6. Right-click HP potion in Carry(0,0) -> 36B 0x0373 decoded by MsgUseItemWire::decode.
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        let _ = f.ui.hud.panels.toggle_inventory(&mut f.ui.hud.outbound_packets);
    }
    now_ms += 300;
    eng.step_tick(Some(now_ms)).unwrap();
    let _ = eng.scene_bridge.drain_unsent_outbound();
    let carry_r = eng
        .scene_bridge
        .field_scene()
        .unwrap()
        .ui
        .grids
        .container_rect(GridContainerId::CarryPage(0));
    let cell_w = carry_r.width / 5.0;
    let cell_h = carry_r.height / 3.0;
    eng.input
        .on_cursor_moved((carry_r.x + cell_w * 0.5) as i32, (carry_r.y + cell_h * 0.5) as i32);
    eng.input.on_mouse_button(MouseButtonId::Right, true);
    now_ms += 300;
    eng.step_tick(Some(now_ms)).unwrap();
    eng.input.on_mouse_button(MouseButtonId::Right, false);
    let pkts = eng.scene_bridge.drain_unsent_outbound();
    let use_pkt = pkts
        .iter()
        .find(|p| p.len() == 36 && pkt_op(p) == OPCODE_USE_ITEM)
        .expect("right-clicking HP potion must emit 36B 0x0373 MSG_UseItem");
    let use_wire = MsgUseItemWire::decode(use_pkt).expect("tmsrv-core MsgUseItemWire must decode 0x0373");
    assert_eq!((use_wire.sour_type, use_wire.sour_pos), (1, 0));
    assert_eq!((use_wire.dest_type, use_wire.dest_pos), (0, 0));

    // 7. Drag Carry(1,0) -> drop on Carry(2,0) -> 0x0376 decoded by MsgTradingItemWire::decode.
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(
            f.ui.drag_trade
                .begin_drag(&f.ui.grids, GridContainerId::CarryPage(0), (1, 0))
        );
    }
    eng.input
        .on_cursor_moved((carry_r.x + cell_w * 2.5) as i32, (carry_r.y + cell_h * 0.5) as i32);
    eng.input.on_mouse_button(MouseButtonId::Left, true);
    now_ms += 32;
    eng.step_tick(Some(now_ms)).unwrap();
    eng.input.on_mouse_button(MouseButtonId::Left, false);
    let pkts = eng.scene_bridge.drain_unsent_outbound();
    let swap_pkt = pkts
        .iter()
        .find(|p| pkt_op(p) == OPCODE_TRADING_ITEM)
        .expect("dragging Carry(1,0) to Carry(2,0) must emit 0x0376 MSG_TradingItem");
    let swap_wire = MsgTradingItemWire::decode(swap_pkt).expect("tmsrv-core MsgTradingItemWire must decode 0x0376");
    assert_eq!((swap_wire.src_place, swap_wire.src_slot), (1, 1));
    assert_eq!((swap_wire.dest_place, swap_wire.dest_slot), (1, 2));

    // Close inventory before chat & death checks.
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        let _ = f.ui.hud.panels.toggle_inventory(&mut f.ui.hud.outbound_packets);
    }

    // 8. Chat `/king` 5s timer -> 160B 0x0334 decoded by MsgMessageWhisperWire::decode.
    now_ms += 100;
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        let _ = f.ui.hud.submit_chat_line(b"/king", &eng.bootstrap, now_ms);
    }
    now_ms += 5_200;
    eng.step_tick(Some(now_ms)).unwrap();
    let pkts = eng.scene_bridge.drain_unsent_outbound();
    let wh_pkt = pkts
        .iter()
        .find(|p| p.len() == 160 && pkt_op(p) == MSG_MESSAGE_WHISPER_OPCODE)
        .expect("0x0334 whisper emitted after 5s /king timer");
    let wh_wire = MsgMessageWhisperWire::decode(wh_pkt).expect("tmsrv-core MsgMessageWhisperWire must decode 0x0334");
    assert!(
        wh_wire.mob_name.starts_with(b"king\0"),
        "expected /king command name in MsgMessageWhisperWire"
    );

    // 9. Death -> click field -> MsgBox 11 -> confirm -> 5s recall -> 12B 0x0289 MSG_Recall.
    now_ms += 100;
    let mut die_pkt = new_wire_pkt(20, OPCODE_SET_HP_MODE, 101, now_ms);
    die_pkt[12..16].copy_from_slice(&0_i32.to_le_bytes());
    die_pkt[16..20].copy_from_slice(&22_i32.to_le_bytes());
    eng.inject_server_packet(&die_pkt, now_ms);
    eng.input.on_cursor_moved(512, 384);
    eng.input.on_mouse_button(MouseButtonId::Left, true);
    eng.step_tick(Some(now_ms + 16)).unwrap();
    eng.input.on_mouse_button(MouseButtonId::Left, false);
    eng.step_tick(Some(now_ms + 32)).unwrap();
    eng.input.on_key_down(0x0D);
    eng.step_tick(Some(now_ms + 48)).unwrap();
    eng.input.on_key_up(0x0D);
    eng.step_tick(Some(now_ms + 5_200)).unwrap();
    let pkts = eng.scene_bridge.drain_unsent_outbound();
    let recall = pkts
        .iter()
        .find(|p| pkt_op(p) == OPCODE_RECALL)
        .expect("confirming MsgBox 11 must emit 12B 0x0289 MSG_Recall after 5s");
    assert_eq!(recall.len(), 12);
    let recall_hdr = PacketHeader::decode(recall).unwrap();
    assert_eq!(recall_hdr.size, 12);
    assert_eq!(recall_hdr.id, 101);
}
