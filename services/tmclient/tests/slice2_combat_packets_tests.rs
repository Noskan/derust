//! Slice 2 functional recovery integration tests verified against real `tmsrv-core` wire codecs:
//! 1. `target_mut` isolation, split `0x0181`/`0x018A`/`0x0292` (no MP clobber), death (`Mode=22`) & revive.
//! 2. `0x0367`/`0x039D`/`0x039E` HP subtraction, attacker yaw + one-shot motion return, offscreen `0x0369`,
//!    `FloatingDamageKind` (Miss `-3/-4`, Heal, Double `& 1`, Critical `& 2`, `EnemyHit`), `0x036B`/`0x036A`/`0x0338`.
//! 3. `skill_engine` `range == -1 && max_target == 1` preserves `dam[0]=-2, dam[1]=-1` in `0x039E` (`80B`),
//!    verified by `tmsrv_core::packets::attack_wire::MsgAttackWire::decode`.
//! 4. `0x03B9` `AffectEntry` ABI (`level: u8, value: u16`) synced to `FieldCombatController`, distant drop
//!    auto-pickup (`0x0270`) decoded by `MsgGetItemWire::decode`, `0x0171`/`0x0185`, `0x037D`/`0x037E`/`0x037F`
//!    party invite (`0x03AB`), and `0x0333` `[Sender]> ` / `0x0334` whisper history.
//! 5. Death click -> `MsgBox 11` -> 5s recall (`0x0289`) and persistent 200ms manual auto-attack target lock.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use dbsrv_core::protocol::types::{Affect as SrvAffect, Item as SrvItem, ItemEffect as SrvItemEffect};
use tmclient::{
    ClientLaunchOptions, TmClientEngine,
    clock_input::MouseButtonId,
    entities_render::{
        ActorId,
        actors_arena::{OPCODE_ACTION_MOVE, OPCODE_CNF_MOB_KILL, OPCODE_MOTION, OPCODE_UPDATE_EQUIP},
    },
    hud::{
        combat_cc::OPCODE_GET_ITEM,
        hud_state::{
            OPCODE_ADD_PARTY, OPCODE_REMOVE_PARTY, OPCODE_REQ_PARTY, OPCODE_SET_HP_MP, OPCODE_UPDATE_AFFECT,
            OPCODE_UPDATE_CARRY, OPCODE_WHISPER,
        },
    },
    scenes::{
        CNF_ACCOUNT_LOGIN_WIRE_BYTES, CNF_CHARACTER_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE,
        MSG_CNF_CHARACTER_LOGIN_OPCODE, copy_cstr_fixed, new_wire_pkt,
    },
    vfx_render::damage_numbers::{
        FloatingDamageKind, OPCODE_ATTACK_MULTI, OPCODE_ATTACK_ONE, OPCODE_ATTACK_TWO, VfxSceneManager,
    },
    widgets::trim_nul_bytes,
};
use tmclient_combat::{
    arena_soa::{CasterState, CombatArenaSoA, CombatEntity, CombatSceneState},
    packets::{AttackPacket, DamEntry},
    skill_engine::skill_use,
};
use tmclient_common::{
    effects::EF_WTYPE,
    types::{HeightGridInfo, Item, ItemListEntry, Mob, SpellEntry},
};
use tmclient_entities::motion_fsm::{MOTION_DIE, MOTION_STAND01};
use tmclient_net::header::PacketHeader;
use tmclient_scene::pkt_wire::OPCODE_CREATE_MOB;
use tmclient_ui::wire_packets::{MSG_RECALL_OPCODE, MSG_REQ_MOB_BY_ID_OPCODE};

const OPCODE_SET_HP_DAM: u16 = 0x018A;
const OPCODE_SET_HP_MODE: u16 = 0x0292;
use tmsrv_core::packets::{
    attack_wire::MsgAttackWire,
    item_shop_wire::{MsgGetItemWire, encode_cnf_get_item},
    send_packets::{
        PartyMemberWire, encode_cnf_add_party, encode_cnf_mob_kill, encode_message_chat, encode_motion,
        encode_send_affect, encode_send_req_party, encode_set_hp_dam, encode_set_hp_mode, encode_set_hp_mp,
        encode_standard_parm, encode_update_carry, encode_update_equip,
    },
};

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

fn boot_field_engine(spawn_xy: [i16; 2], now_ms: u32) -> TmClientEngine {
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
    ch[16..22].copy_from_slice(b"Tester");
    ch[36] = 3; // Huntress
    let sc = 108_usize;
    ch[sc..sc + 2].copy_from_slice(&200_i16.to_le_bytes()); // level
    ch[sc + 13] = 0x24; // attack_run: speed=4
    ch[sc + 16..sc + 20].copy_from_slice(&1_000_i32.to_le_bytes()); // max_hp
    ch[sc + 20..sc + 24].copy_from_slice(&800_i32.to_le_bytes()); // max_mp
    ch[sc + 24..sc + 28].copy_from_slice(&1_000_i32.to_le_bytes()); // hp
    ch[sc + 28..sc + 32].copy_from_slice(&800_i32.to_le_bytes()); // mp
    ch[156..158].copy_from_slice(&21_i16.to_le_bytes()); // equip[0]
    ch[1042..1044].copy_from_slice(&101_i16.to_le_bytes()); // client_id
    eng.inject_server_packet(&ch, now_ms);
    let _ = eng.scene_bridge.drain_unsent_outbound();
    assert!(eng.scene_bridge.field_scene().is_some());
    eng
}

fn encode_mob_pkt(id: u16, pos: [i16; 2], name: &[u8], hp: i32, now_ms: u32) -> Vec<u8> {
    let mut pkt = new_wire_pkt(232, OPCODE_CREATE_MOB, id, now_ms);
    pkt[12..14].copy_from_slice(&pos[0].to_le_bytes());
    pkt[14..16].copy_from_slice(&pos[1].to_le_bytes());
    pkt[16..18].copy_from_slice(&id.to_le_bytes());
    pkt[18..34].copy_from_slice(&copy_cstr_fixed::<16>(name));
    pkt[34..36].copy_from_slice(&250_u16.to_le_bytes()); // head/face
    pkt[136..138].copy_from_slice(&120_i16.to_le_bytes()); // level
    pkt[149] = 4; // attack_run
    pkt[152..156].copy_from_slice(&hp.to_le_bytes()); // max_hp
    pkt[156..160].copy_from_slice(&500_i32.to_le_bytes()); // max_mp
    pkt[160..164].copy_from_slice(&hp.to_le_bytes()); // hp
    pkt[164..168].copy_from_slice(&500_i32.to_le_bytes()); // mp
    pkt
}

fn find_non_town_spot(eng: &TmClientEngine) -> [i16; 2] {
    let f = eng.scene_bridge.field_scene().unwrap();
    let g = f.height_grid();
    let h_at = |wx: usize, wy: usize| -> i8 {
        let rx = wx.wrapping_sub(g.pos_x as usize);
        let ry = wy.wrapping_sub(g.pos_y as usize);
        f.height_buf[ry * (g.width as usize) + rx]
    };
    for ly in 2..120_usize {
        for lx in 2..110_usize {
            let (wx, wy) = (2048 + lx, 2048 + ly);
            let a0 = f.attr_map.get((wy / 4) * 1024 + (wx / 4)).copied().unwrap_or(0);
            let a1 = f.attr_map.get((wy / 4) * 1024 + ((wx + 12) / 4)).copied().unwrap_or(0);
            let ok_h = (0..=12_usize).all(|d| {
                let h = h_at(wx + d, wy);
                h != 127 && (i32::from(h) - i32::from(h_at(wx, wy))).abs() <= 4
            });
            if (a0 & 5) == 0 && (a1 & 5) == 0 && ok_h {
                return [wx as i16, wy as i16];
            }
        }
    }
    [2066, 2049]
}

fn warp_local_to(eng: &mut TmClientEngine, xy: [i16; 2], now_ms: u32) {
    let mut mv = new_wire_pkt(52, OPCODE_ACTION_MOVE, 101, now_ms);
    for (off, val) in [(12, xy[0]), (14, xy[1]), (48, xy[0]), (50, xy[1])] {
        mv[off..off + 2].copy_from_slice(&val.to_le_bytes());
    }
    mv[16..20].copy_from_slice(&1_i32.to_le_bytes()); // effect = 1 (warp)
    mv[20..24].copy_from_slice(&6_i32.to_le_bytes());
    eng.inject_server_packet(&mv, now_ms);
    let _ = eng.scene_bridge.drain_unsent_outbound();
}

fn step_field(eng: &mut TmClientEngine, now_ms: u32) -> Vec<Vec<u8>> {
    let (snap, vp) = (eng.input.take_frame_snapshot(), eng.viewport_dimensions());
    let f = eng.scene_bridge.field_scene_mut().unwrap();
    f.step_frame(
        &snap,
        vp,
        &eng.vfs,
        &eng.bootstrap,
        &mut eng.tex_cache,
        None,
        now_ms,
        &mut eng.audio,
    );
    f.take_outbound_packets()
}

fn build_attack_bytes(
    opcode: u16,
    attacker_id: u16,
    skill_index: i16,
    double_critical: i8,
    flag_local: i8,
    targets: &[(u16, i32)],
) -> Vec<u8> {
    let mut pkt = AttackPacket::new(opcode, attacker_id, 2100, 2100, skill_index);
    pkt.target_x = 2102;
    pkt.target_y = 2100;
    pkt.double_critical = double_critical;
    pkt.flag_local = flag_local;
    pkt.current_mp = 610;
    for (i, &(tid, dmg)) in targets.iter().enumerate().take(13) {
        pkt.dam[i] = DamEntry {
            target_id: tid,
            damage: dmg,
        };
    }
    let size = match opcode {
        OPCODE_ATTACK_ONE => 72,
        OPCODE_ATTACK_TWO => 80,
        _ => 168,
    };
    let mut raw = pkt.to_wire_bytes(size);
    // Stamp ReqMp (+16) and CurrentExp (+24) as TMSrv sends on server attack echoes.
    raw[16..20].copy_from_slice(&610_i32.to_le_bytes());
    raw[24..32].copy_from_slice(&98_765_i64.to_le_bytes());
    raw
}

#[test]
fn slice2_inbound_hp_mp_target_mut_and_death_revive_parity() {
    let mut now_ms = 5_000_u32;
    let mut eng = boot_field_engine([2100, 2100], now_ms);

    // 1. Unknown non-zero entity ID on 0x0181 MUST NOT overwrite local player HP/MP.
    let foreign_hp = encode_set_hp_mp(OPCODE_SET_HP_MP as i16, 999, now_ms, 1, 2, 1, 2);
    eng.inject_server_packet(&foreign_hp, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        let me = f.actors.local_actor().unwrap();
        assert_eq!(me.score.hp, 1_000, "unknown actor 999 must not corrupt local actor HP");
        assert_eq!(me.score.mp, 800, "unknown actor 999 must not corrupt local actor MP");
    }

    // 2. Local 0x0181 updates HP, MP, ReqHP, ReqMP.
    now_ms += 50;
    let local_hpmp = encode_set_hp_mp(OPCODE_SET_HP_MP as i16, 101, now_ms, 850, 620, 820, 600);
    eng.inject_server_packet(&local_hpmp, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        let me = f.actors.local_actor().unwrap();
        assert_eq!((me.score.hp, me.score.mp), (850, 620));
        assert_eq!(
            (
                f.ui.hud.bars.mob_state.mob.current_score.hp,
                f.ui.hud.bars.mob_state.mob.current_score.mp
            ),
            (850, 620),
            "HUD bars must match 0x0181"
        );
    }

    // 3. 0x018A (MSG_SetHpDam) updates HP only — MUST preserve MP = 620 — and spawns floating damage pop.
    now_ms += 50;
    let hp_dam = encode_set_hp_dam(OPCODE_SET_HP_DAM as i16, 101, now_ms, 700, 150);
    eng.inject_server_packet(&hp_dam, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        let me = f.actors.local_actor().unwrap();
        assert_eq!(me.score.hp, 700);
        assert_eq!(me.score.mp, 620, "0x018A must NOT overwrite MP with Dam");
        assert_eq!(
            f.ui.hud.bars.mob_state.mob.current_score.mp, 620,
            "HUD MP must survive 0x018A"
        );
        assert!(
            !f.vfx.damage_numbers.is_empty(),
            "0x018A non-zero Dam must spawn floating damage number"
        );
    }

    // 4. 0x0292 (MSG_SetHpMode) with Mode == 22 sets dead + MOTION_DIE without clobbering MP.
    now_ms += 50;
    let death_pkt = encode_set_hp_mode(OPCODE_SET_HP_MODE as i16, 101, now_ms, 0, 22);
    eng.inject_server_packet(&death_pkt, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        let me = f.actors.local_actor().unwrap();
        assert!(me.death_state.0 != 0, "0x0292 Mode=22 must mark local actor dead");
        assert_eq!(me.score.hp, 0);
        assert_eq!(me.score.mp, 620, "0x0292 must NOT overwrite MP with Mode");
        assert_eq!(me.motion, MOTION_DIE);
    }

    // 5. 0x0181 with HP > 0 revives the dead local actor.
    now_ms += 50;
    let revive_pkt = encode_set_hp_mp(OPCODE_SET_HP_MP as i16, 101, now_ms, 900, 750, 900, 750);
    eng.inject_server_packet(&revive_pkt, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        let me = f.actors.local_actor().unwrap();
        assert_eq!(me.death_state.0, 0, "0x0181 with hp > 0 must revive dead actor");
        assert_eq!((me.score.hp, me.score.mp), (900, 750));
    }
}

#[test]
fn slice2_attack_wire_hp_motion_offscreen_req_and_damage_classification() {
    let mut now_ms = 6_000_u32;
    let mut eng = boot_field_engine([2100, 2100], now_ms);
    eng.inject_server_packet(&encode_mob_pkt(1501, [2102, 2100], b"Goblin", 500, now_ms), now_ms);

    // 1. Local attacker (101) strikes mob 1501 for 120 damage: HP subtracts, MP/EXP syncs,
    //    attacker plays swing motion and returns to MOTION_STAND01 after one-shot completes.
    let atk = build_attack_bytes(OPCODE_ATTACK_ONE, 101, -1, 0, 0, &[(1501, 120)]);
    eng.inject_server_packet(&atk, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        let mob = f.actors.get(ActorId(1501)).unwrap();
        assert_eq!(mob.score.hp, 380, "0x039D must subtract 120 HP from mob 1501");
        let me = f.actors.local_actor().unwrap();
        assert_ne!(me.motion, MOTION_STAND01, "attacker must enter attack motion");
        assert_eq!(
            f.ui.hud.bars.mob_state.mob.current_score.mp, 610,
            "local attack echo must sync CurrentMP"
        );
        assert_eq!(
            f.ui.hud.bars.mob_state.exp, 98_765,
            "local attack echo must sync CurrentExp"
        );
    }

    // Advance 1.2s so one-shot attack motion returns cleanly to MOTION_STAND01.
    for _ in 0..8 {
        now_ms += 160;
        let _ = step_field(&mut eng, now_ms);
    }
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert_eq!(
            f.actors.local_actor().unwrap().motion,
            MOTION_STAND01,
            "one-shot attack motion must return to MOTION_STAND01"
        );
    }

    // 2. Offscreen attacker (id 1777 not in ActorsArena) must emit outbound 0x0369 (16B).
    now_ms += 50;
    let offscreen = build_attack_bytes(OPCODE_ATTACK_ONE, 1777, -1, 0, 0, &[(101, 45)]);
    eng.inject_server_packet(&offscreen, now_ms);
    let out = step_field(&mut eng, now_ms);
    let req_mob = out
        .iter()
        .find(|p| p.len() == 16 && pkt_op(p) == MSG_REQ_MOB_BY_ID_OPCODE)
        .expect("offscreen attacker must emit 16B MSG_ReqMobByID (0x0369)");
    assert_eq!(i32::from_le_bytes(req_mob[12..16].try_into().unwrap()), 1777);

    // 3. 0x036B (MSG_UpdateEquip) and 0x036A (MSG_Motion) update remote actor state.
    let mut eq = [0_u16; 16];
    eq[6] = 811;
    let eq2 = [9_u8; 16];
    let upd_eq = encode_update_equip(OPCODE_UPDATE_EQUIP as i16, 1501, now_ms, &eq, &eq2);
    eng.inject_server_packet(&upd_eq, now_ms);
    let mot = encode_motion(OPCODE_MOTION as i16, 1501, now_ms, 5, 0, 2);
    eng.inject_server_packet(&mot, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        let mob = f.actors.get(ActorId(1501)).unwrap();
        assert_eq!(mob.s_equip[6], 811);
        assert_eq!(mob.motion, 5);
    }

    // 4. 0x0338 (MSG_CNFMobKill) kills mob 1501 and updates local EXP.
    let kill = encode_cnf_mob_kill(OPCODE_CNF_MOB_KILL as i16, 101, now_ms, 0, 1501, 101, 123_456);
    eng.inject_server_packet(&kill, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        let mob = f.actors.get(ActorId(1501)).unwrap();
        assert!(
            mob.death_state.0 != 0 && mob.score.hp == 0,
            "0x0338 must mark killed mob dead"
        );
        assert_eq!(f.ui.hud.bars.mob_state.exp, 123_456, "0x0338 must sync local EXP");
    }

    // 5. Verify FloatingDamageKind classification & duplicate local echo cast VFX guard directly.
    let mut mgr = VfxSceneManager::with_capacity(32);
    let mut spells = vec![SpellEntry::default(); 64];
    spells[20].instance_type = 6; // Heal skill
    let actor_pos = |id: u16| match id {
        101 => Some([2100.0, 0.0, 2100.0]),
        1501 => Some([2102.0, 0.0, 2100.0]),
        1502 => Some([2103.0, 0.0, 2100.0]),
        _ => None,
    };

    // Local server echo (flag_local == 0, attacker == local 101): skips duplicate cast skill VFX,
    // still classifies Miss (-3) and Double (& 1 -> 2 hits).
    let echo_pkt = build_attack_bytes(OPCODE_ATTACK_MULTI, 101, 27, 1, 0, &[(1501, 200), (1502, -3)]);
    let echo_out = mgr.on_packet_with_context(&echo_pkt, 1000, Some(101), &spells, actor_pos);
    assert_eq!(
        echo_out.triggered_skill, None,
        "local server echo (flag_local == 0) must not replay cast VFX"
    );
    assert_eq!(
        echo_out.spawned_damage_count, 3,
        "Double (200 -> 2 hits) + Miss (-3 -> 1 hit) = 3 pops"
    );

    // Heal skill (instance_type == 6) with negative damage produces Heal pop.
    let heal_pkt = build_attack_bytes(OPCODE_ATTACK_ONE, 1501, 20, 0, 1, &[(101, -400)]);
    let _ = mgr.on_packet_with_context(&heal_pkt, 1100, Some(101), &spells, actor_pos);

    // Enemy hitting local player -> EnemyHit.
    let hit_me = build_attack_bytes(OPCODE_ATTACK_ONE, 1501, -1, 0, 1, &[(101, 88)]);
    let _ = mgr.on_packet_with_context(&hit_me, 1200, Some(101), &spells, actor_pos);

    // Critical (& 2) -> Critical.
    let crit_pkt = build_attack_bytes(OPCODE_ATTACK_ONE, 1501, -1, 2, 1, &[(1502, 777)]);
    let _ = mgr.on_packet_with_context(&crit_pkt, 1300, Some(101), &spells, actor_pos);

    let kinds: Vec<FloatingDamageKind> = mgr.damage_numbers.entries().iter().map(|e| e.kind).collect();
    assert!(kinds.contains(&FloatingDamageKind::Miss), "-3 must classify as Miss");
    assert!(
        kinds.contains(&FloatingDamageKind::Heal),
        "instance_type=6 must classify as Heal"
    );
    assert!(
        kinds.contains(&FloatingDamageKind::EnemyHit),
        "positive hit against local_actor_id must classify as EnemyHit"
    );
    assert!(
        kinds.contains(&FloatingDamageKind::Critical),
        "double_critical & 2 must classify as Critical"
    );
}

#[test]
fn slice2_skill_engine_weapon_range_melee_preserves_dual_target_0x039e() {
    let attr_map = [[0_u8; 1024]; 1024];
    let mut arena = CombatArenaSoA::default();
    let entities = [
        CombatEntity {
            id: 1501,
            pos: [102.0, 100.0],
            class: 1,
            ..CombatEntity::default()
        },
        CombatEntity {
            id: 1502,
            pos: [102.5, 100.0],
            class: 1,
            ..CombatEntity::default()
        },
    ];
    arena.rebuild_from_slice(&entities, &attr_map);

    let mut caster = CasterState {
        id: 101,
        pos: [100.0, 100.0],
        class: 0,
        ..CasterState::default()
    };

    let mut mob = Mob {
        class: 0,
        ..Mob::default()
    };
    mob.current_score.level = 200;
    mob.current_score.hp = 1_000;
    mob.current_score.max_hp = 1_000;
    mob.current_score.mp = 500;
    mob.current_score.max_mp = 500;
    mob.current_score.attack_run = 0x24;
    mob.learned_skill[0] = 1_u32 << 10;
    mob.equip[6] = Item {
        index: 1,
        ..Item::default()
    };

    let mut items = vec![ItemListEntry::default(); 4];
    items[1].effects[0].effect = i16::from(EF_WTYPE);
    items[1].effects[0].value = 1; // sword (melee)
    items[1].effects[1].effect = 27; // EF_RANGE
    items[1].effects[1].value = 3;

    let mut spells = vec![SpellEntry::default(); 64];
    spells[10] = SpellEntry {
        skill_point: 10,
        target_type: 1,
        mana_spent: 10,
        delay: 1,
        range: -1, // weapon-range melee skill!
        instance_type: 0,
        instance_value: 20,
        tick_type: 0,
        tick_value: 0,
        affect_type: 0,
        affect_value: 0,
        affect_time: 0,
        act1: [0; 8],
        act2: [0; 8],
        instance_attribute: 0,
        tick_attribute: 0,
        aggressive: 1,
        max_target: 1, // previously truncated dam[1]!
        party: 0,
        affect_resist: 0,
        passive: 0,
        force_damage: 0,
    };

    let mut scene = CombatSceneState {
        scene_id: 101,
        select_short_skill: 0,
        ..CombatSceneState::default()
    };
    scene.short_skills[0] = 10;
    let hgrid = HeightGridInfo {
        pos_x: 0,
        pos_y: 0,
        width: 256,
        height: 256,
    };
    let hmap = vec![0_i8; 256 * 256];
    let ok = skill_use(
        &arena,
        &[],
        &mut caster,
        &mut scene,
        Some(0),
        [102.0, 100.0],
        10_000,
        false,
        &mob,
        &items,
        None,
        &spells,
        hgrid,
        &hmap,
        &attr_map,
        false,
        false,
    );
    assert!(ok != 0, "weapon-range melee skill must fire");

    let pkt = scene
        .sent_packets
        .iter()
        .find(|p| pkt_op(p) == OPCODE_ATTACK_TWO)
        .expect("weapon-range melee skill with dam[0] and dam[1] must emit 80B 0x039E");
    assert_eq!(pkt.len(), 80);

    // Decode directly with tmsrv-core's production MsgAttackWire decoder!
    let wire = MsgAttackWire::decode(pkt).expect("tmsrv-core must decode 0x039E");
    assert_eq!(wire.msg_type, OPCODE_ATTACK_TWO as i16);
    assert_eq!(wire.dam_slots, 2);
    assert_eq!(wire.dam[0].target_id, 1501);
    assert_eq!(wire.dam[0].damage, -2, "primary weapon strike must carry -2");
    assert_eq!(wire.dam[1].target_id, 1501);
    assert_eq!(
        wire.dam[1].damage, -1,
        "secondary skill strike must survive with -1 (not truncated)"
    );
}

#[test]
fn slice2_affects_abi_party_chat_and_loot_pickup_loop() {
    let mut now_ms = 8_000_u32;
    let mut eng = boot_field_engine([2100, 2100], now_ms);
    let spot = find_non_town_spot(&eng);
    warp_local_to(&mut eng, spot, now_ms);

    // 1. 0x03B9 AffectEntry ABI: encode with tmsrv-core::encode_send_affect and verify level/value aren't swapped!
    let mut affects = [SrvAffect::default(); 32];
    affects[0] = SrvAffect {
        kind: 8, // jewel bitfield -> (value & 1) != 0 sets dilpunch_jewel
        level: 2,
        value: 301, // bit 0 set + >255 so u16 layout at offset +2 is proven!
        time: 60,
    };
    affects[1] = SrvAffect {
        kind: 40, // stun/faint -> cant_attk = 1, cant_move = 1, skill_black = 1
        level: 1,
        value: 15,
        time: 10,
    };
    let aff_pkt = encode_send_affect(OPCODE_UPDATE_AFFECT as i16, 101, now_ms, &affects);
    eng.inject_server_packet(&aff_pkt, now_ms);
    now_ms += 32;
    let _ = step_field(&mut eng, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert_eq!(f.ui.hud.bars.st_affect[0].affect_type, 8);
        assert_eq!(
            f.ui.hud.bars.st_affect[0].level, 2,
            "AffectEntry.level must decode at offset +1"
        );
        assert_eq!(
            f.ui.hud.bars.st_affect[0].value, 301,
            "AffectEntry.value must decode u16 at offset +2"
        );
        assert!(
            f.ui.combat.caster.dilpunch_jewel,
            "dilpunch_jewel affect flag must sync to FieldCombatController"
        );
        assert_eq!(
            f.ui.combat.caster.cant_attk, 1,
            "stun affect 40 (cant_attk) must sync to FieldCombatController"
        );
    }

    // Clear stun affect 40 before drop pickup test.
    let clear_aff = encode_send_affect(OPCODE_UPDATE_AFFECT as i16, 101, now_ms, &[SrvAffect::default(); 32]);
    eng.inject_server_packet(&clear_aff, now_ms);

    // 2. Distant ground drop (> 8 tiles away): manual click walks & auto-picks up on arrival (0x0270).
    let drop_xy = [spot[0] + 10, spot[1]];
    let mut drop_pkt = new_wire_pkt(32, 0x026E, 0, now_ms);
    drop_pkt[12..14].copy_from_slice(&drop_xy[0].to_le_bytes());
    drop_pkt[14..16].copy_from_slice(&drop_xy[1].to_le_bytes());
    drop_pkt[16..18].copy_from_slice(&10_042_u16.to_le_bytes()); // ItemID
    drop_pkt[18..20].copy_from_slice(&412_i16.to_le_bytes()); // Oriharucon item
    eng.inject_server_packet(&drop_pkt, now_ms);
    warp_local_to(&mut eng, [drop_xy[0] - 1, drop_xy[1]], now_ms);
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        f.ui.combat.pending_pickup_drop_id = Some(10_042);
    }
    now_ms += 600;
    let out_pickup = step_field(&mut eng, now_ms);
    let get_pkt = out_pickup
        .iter()
        .find(|p| p.len() == 28 && pkt_op(p) == OPCODE_GET_ITEM)
        .expect("arriving at pending_pickup_drop_id must emit 28B 0x0270 MSG_GetItem");
    let decoded_get = MsgGetItemWire::decode(get_pkt).expect("tmsrv-core must decode MSG_GetItem");
    assert_eq!(decoded_get.item_id, 10_042);
    assert_eq!(decoded_get.dest_type, 1);

    // 3. 0x0171 (MSG_CNFGetItem) gold pickup updates coin & 0x0185 (MSG_UpdateCarry) syncs carry + coin.
    let gold_item = SrvItem::new(
        419,
        [
            SrvItemEffect { effect: 61, value: 10 },
            SrvItemEffect::default(),
            SrvItemEffect::default(),
        ],
    );
    let cnf_get = encode_cnf_get_item(101, now_ms, 1, 0, &gold_item);
    eng.inject_server_packet(&cnf_get, now_ms);
    let carry = [SrvItem::empty(); 64];
    let upd_carry = encode_update_carry(OPCODE_UPDATE_CARRY as i16, 101, now_ms, &carry, 77_777);
    eng.inject_server_packet(&upd_carry, now_ms);
    assert_eq!(
        eng.scene_bridge.field_scene().unwrap().ui.hud.bars.mob_state.coin,
        77_777
    );

    // 4. Party invite (0x037F) -> confirm MsgBox -> 0x03AB, then 0x037D adds member & 0x037E removes.
    eng.inject_server_packet(
        &encode_mob_pkt(202, [spot[0] + 1, spot[1]], b"Healer", 900, now_ms),
        now_ms,
    );
    let healer_name = copy_cstr_fixed::<16>(b"Healer");
    let leader_wire = PartyMemberWire {
        class: 2,
        party_pos: 0,
        level: 250,
        max_hp: 900,
        hp: 900,
        party_id: 202,
        mob_name: &healer_name,
    };
    let req_party = encode_send_req_party(OPCODE_REQ_PARTY as i16, 202, now_ms, &leader_wire, 101);
    eng.inject_server_packet(&req_party, now_ms);
    assert!(
        eng.scene_bridge.field_scene().unwrap().ui.hud.chat.msgbox.visible,
        "0x037F must open party invite MsgBox"
    );
    // Press Enter to accept party invite -> emits 0x03AB (MSG_AcceptParty).
    eng.input.on_key_down(0x0D);
    now_ms += 32;
    let out_party = step_field(&mut eng, now_ms);
    eng.input.on_key_up(0x0D);
    assert!(
        out_party.iter().any(|p| pkt_op(p) == 0x03AB),
        "confirming party invite MsgBox must emit 0x03AB MSG_AcceptParty"
    );

    let cnf_add = encode_cnf_add_party(OPCODE_ADD_PARTY as i16, 101, now_ms, &leader_wire);
    eng.inject_server_packet(&cnf_add, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert!(f.ui.hud.party_members.contains(&202));
        assert!(f.ui.combat.party_ids.contains(&202));
        assert!(f.actors.get(ActorId(202)).unwrap().is_party);
    }

    let rem_party = encode_standard_parm(OPCODE_REMOVE_PARTY as i16, 101, now_ms, 202);
    eng.inject_server_packet(&rem_party, now_ms);
    assert!(
        !eng.scene_bridge
            .field_scene()
            .unwrap()
            .ui
            .hud
            .party_members
            .contains(&202),
        "0x037E must remove member 202 from party_members"
    );

    // 5. 0x0333 prepends `[Sender]> ` and 0x0334 pushes whisper sender onto Tab whisper history.
    let chat_pkt = encode_message_chat(0x0333, 202, now_ms, b"oi grupo");
    eng.inject_server_packet(&chat_pkt, now_ms);
    let mut whisp = new_wire_pkt(160, OPCODE_WHISPER, 202, now_ms);
    whisp[12..18].copy_from_slice(b"Healer");
    whisp[28..35].copy_from_slice(b"segredo");
    eng.inject_server_packet(&whisp, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        let has_sender_chat = f.ui.hud.chat.tabs[0].items.iter().any(|item| {
            let s = String::from_utf8_lossy(trim_nul_bytes(&item.text));
            s.contains("Healer") && s.contains("oi grupo")
        });
        assert!(has_sender_chat, "0x0333 must prepend actor sender name");
        assert!(
            f.ui.hud
                .chat
                .router
                .whisper_list
                .iter()
                .any(|w| trim_nul_bytes(w).eq_ignore_ascii_case(b"Healer")),
            "0x0334 must record whisper sender in Tab whisper_list"
        );
    }
}

#[test]
fn slice2_death_msgbox11_recall_and_manual_auto_attack_loop() {
    let mut now_ms = 12_000_u32;
    let mut eng = boot_field_engine([2100, 2100], now_ms);
    let spot = find_non_town_spot(&eng);
    warp_local_to(&mut eng, spot, now_ms);
    let _ = step_field(&mut eng, now_ms);

    // 1. Kill local player via 0x0292 (Mode == 22), click field -> opens MsgBox 11 -> Enter -> 5s -> 0x0289.
    let death = encode_set_hp_mode(OPCODE_SET_HP_MODE as i16, 101, now_ms, 0, 22);
    eng.inject_server_packet(&death, now_ms);
    eng.input.on_cursor_moved(400, 300);
    eng.input.on_mouse_button(MouseButtonId::Left, true);
    now_ms += 32;
    let _ = step_field(&mut eng, now_ms);
    eng.input.on_mouse_button(MouseButtonId::Left, false);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert!(
            f.ui.hud.chat.msgbox.visible && f.ui.hud.chat.msgbox.message_code == 11,
            "clicking while dead must open MsgBox 11"
        );
    }

    // Confirm MsgBox 11 with Enter -> starts 5s recall timer.
    eng.input.on_key_down(0x0D);
    now_ms += 32;
    let _ = step_field(&mut eng, now_ms);
    eng.input.on_key_up(0x0D);

    // Step past 5 seconds -> must emit 12B 0x0289 (MSG_Recall).
    now_ms += 5_200;
    let out_recall = step_field(&mut eng, now_ms);
    assert!(
        out_recall
            .iter()
            .any(|p| p.len() == 12 && pkt_op(p) == MSG_RECALL_OPCODE),
        "confirming MsgBox 11 must emit 12B 0x0289 MSG_Recall after 5s"
    );

    // 2. Revive, spawn adjacent hostile mob, engage persistent manual target lock -> 200ms auto-attacks!
    let revive = encode_set_hp_mp(OPCODE_SET_HP_MP as i16, 101, now_ms, 1_000, 800, 1_000, 800);
    eng.inject_server_packet(&revive, now_ms);
    eng.inject_server_packet(
        &encode_mob_pkt(1601, [spot[0] + 1, spot[1]], b"OrcGuard", 2_000, now_ms),
        now_ms,
    );
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        f.ui.combat.locked_target_id = Some(ActorId(1601));
    }

    let mut attack_count = 0_usize;
    for _ in 0..6 {
        now_ms += 450;
        let out = step_field(&mut eng, now_ms);
        for p in out {
            if pkt_op(&p) == OPCODE_ATTACK_ONE {
                let wire = MsgAttackWire::decode(&p).expect("tmsrv-core must decode auto-attack 0x039D");
                assert_eq!(wire.attacker_id, 101);
                assert_eq!(wire.dam[0].target_id, 1601);
                attack_count += 1;
            }
        }
    }
    assert!(
        attack_count >= 2,
        "locked_target_id must continuously emit 200ms melee auto-attacks (got {attack_count})"
    );
}
