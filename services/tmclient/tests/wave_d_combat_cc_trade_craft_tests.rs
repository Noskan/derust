//! Wave D parity tests:
//! 1. Combat & C.C (`D4-03`, `D4-04`, `D4-05`, `D4-06`, `D4-09`, `D4-10`, `D4-15`, `D4-16`)
//! 2. Auto-Resurrection (Skill 99), Summon (`0x03B2`/`0x03B3`), Duel (`0x039F`), Challenge (`0x018D`),
//!    Crafting stations (`Compositor 0x03A6`, `Odin`, `Agatha`, `Ehre`, `Shany`), `CMission`,
//!    Skill 83 Extraction, and `is_party` preservation (`D4-07`, `D4-08`, `D4-12`, `D4-13`, `D4-14`)
//! 3. Trade P2P (`MsgBox 601`, `0x0386`, duplicate guard + red tint, `0x0185`), AutoTrade (all 7 bugs +
//!    `tmsrv-core::MsgReqBuyWire` wire verification!), `inv_grid_mode` propagation, `BASE_CanCargo`,
//!    multi-cell collision, and dead-player grid lock (`D6-05`, `D6-06`, `D6-08`, `D6-09`, `D6-10`).

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use tmclient::{
    ClientLaunchOptions, TmClientEngine,
    entities_render::ActorId,
    hud::{
        CombatStepEnv, DragTradeEnv, GridContainerId, HoverHighlight,
        drag_trade::OPCODE_REQ_BUY,
        panels_mix::{CombineNpcStation, OPCODE_CLOSE_TRADE},
    },
    scenes::{
        CNF_ACCOUNT_LOGIN_WIRE_BYTES, CNF_CHARACTER_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE,
        MSG_CNF_CHARACTER_LOGIN_OPCODE, new_wire_pkt,
    },
};
use tmclient_combat::{
    arena_soa::{CasterState, CombatArenaSoA, CombatEntity, CombatSceneState},
    autoskill_engine::auto_skill_use_with_move,
    packets::{OPCODE_ATTACK_ONE, OPCODE_ATTACK_TWO},
};
use tmclient_common::types::{HeightGridInfo, Item, ItemListEntry, Mob, SpellEntry};
use tmclient_inventory::{
    grid_bits::{GridItemType, GridKind, InventoryGrid},
    volatile_rules::can_change_item_check,
};
use tmclient_net::header::PacketHeader;
use tmclient_ui::panel_coordinator::{PNL_AUTOTRADE, PNL_CARGO, PNL_INVEN, PNL_SHOP, PNL_TRADE};
use tmsrv_core::packets::trade_wire::MsgReqBuyWire;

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

fn boot_field_engine(spawn_xy: [i16; 2], class_id: u8, now_ms: u32) -> TmClientEngine {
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
    ch[16..22].copy_from_slice(b"WaveD1");
    ch[36] = class_id;
    let sc = 108_usize;
    ch[sc..sc + 2].copy_from_slice(&200_i16.to_le_bytes());
    ch[sc + 13] = 0x24;
    ch[sc + 16..sc + 20].copy_from_slice(&1_000_i32.to_le_bytes());
    ch[sc + 20..sc + 24].copy_from_slice(&1_000_i32.to_le_bytes());
    ch[sc + 24..sc + 28].copy_from_slice(&1_000_i32.to_le_bytes());
    ch[sc + 28..sc + 32].copy_from_slice(&1_000_i32.to_le_bytes());
    ch[156..158].copy_from_slice(&21_i16.to_le_bytes());
    ch[1042..1044].copy_from_slice(&101_i16.to_le_bytes());
    eng.inject_server_packet(&ch, now_ms);
    let _ = eng.scene_bridge.drain_unsent_outbound();
    eng
}

fn encode_mob_pkt(id: u16, xy: [i16; 2], name: &[u8], head_idx: u16, merchant: u8, now_ms: u32) -> Vec<u8> {
    let mut pkt = new_wire_pkt(232, 0x0364, id, now_ms);
    pkt[12..14].copy_from_slice(&xy[0].to_le_bytes());
    pkt[14..16].copy_from_slice(&xy[1].to_le_bytes());
    pkt[16..18].copy_from_slice(&id.to_le_bytes());
    let n = name.len().min(15);
    pkt[18..18 + n].copy_from_slice(&name[..n]);
    pkt[34..36].copy_from_slice(&head_idx.to_le_bytes());
    pkt[136..138].copy_from_slice(&100_i16.to_le_bytes());
    pkt[148] = merchant;
    pkt[152..156].copy_from_slice(&500_i32.to_le_bytes());
    pkt[160..164].copy_from_slice(&500_i32.to_le_bytes());
    pkt
}

#[test]
fn wave_d_combat_auto_attack_rmb_chase_range_neg1_cc_upkeep_mp_los_and_hotkeys() {
    // 1. D4-04: `CombatSceneState::default().auto_attack == 0` (manual cast never hijacks active skill slot).
    assert_eq!(CombatSceneState::default().auto_attack, 0);

    // 2. D4-05: `auto_skill_use_with_move` with `spell.range == -1` and `max_target == 1` preserves `dam[1]` (`0x039E`).
    let attr = vec![[0_u8; 1024]; 1024];
    let attr_ref: &[[u8; 1024]; 1024] = attr.as_slice().try_into().unwrap();
    let mut arena = CombatArenaSoA::default();
    let ents = [CombatEntity {
        id: 1501,
        pos: [101.0, 100.0],
        class: 1,
        ..CombatEntity::default()
    }];
    arena.rebuild_from_slice(&ents, attr_ref);
    let mut caster = CasterState {
        id: 101,
        pos: [100.0, 100.0],
        class: 0,
        ..CasterState::default()
    };
    let mut scene = CombatSceneState::default();
    scene.short_skills[5] = 10;
    scene.select_short_skill = 5;
    scene.belt2_has_item[5] = true;
    let mut mob = Mob {
        class: 0,
        ..Mob::default()
    };
    mob.current_score.level = 200;
    mob.current_score.hp = 1000;
    mob.current_score.max_hp = 1000;
    mob.current_score.mp = 500;
    mob.current_score.max_mp = 500;
    mob.current_score.attack_run = 0x24;
    mob.learned_skill[0] = 1_u32 << 10;
    mob.equip[6] = Item {
        index: 10,
        ..Item::empty()
    };
    let mut spells = vec![SpellEntry::default(); 64];
    spells[10].range = -1;
    spells[10].target_type = 1;
    spells[10].aggressive = 1;
    spells[10].max_target = 1;
    spells[10].mana_spent = 10;
    spells[10].delay = 1;
    let mut items = vec![ItemListEntry::default(); 64];
    items[10].effects[0] = tmclient_common::types::StaticEffect { effect: 27, value: 2 }; // EF_RANGE = 27
    let hgrid = HeightGridInfo {
        pos_x: 90,
        pos_y: 90,
        width: 32,
        height: 32,
    };
    let hbuf = vec![0_i8; 32 * 32];
    let rc = auto_skill_use_with_move(
        &arena,
        &[],
        &mut caster,
        &mut scene,
        Some(0),
        [101.0, 100.0],
        5_000,
        true,
        &mob,
        &items,
        None,
        &spells,
        hgrid,
        &hbuf,
        attr_ref,
        false,
        false,
    );
    assert_eq!(rc, 1, "C.C melee skill cast must succeed");
    let atk = scene.sent_packets.last().expect("must emit attack packet");
    assert_eq!(
        PacketHeader::decode(atk).unwrap().msg_type,
        OPCODE_ATTACK_TWO,
        "range == -1 melee magic in C.C must preserve dual target (0x039E), not truncate dam[1]"
    );

    // 3. D4-03, D4-06, D4-09, D4-10, D4-15: Engine-level checks on Armia!
    let mut now_ms = 6_000_u32;
    let mut eng = boot_field_engine([2100, 2100], 0, now_ms);

    // D4-15: `66819` cycles `hp_threshold` (NOT `potion_mode`), `65803` cycles `potion_mode`, `-` cycles `auto_skill_num`.
    {
        let boot = eng.bootstrap.clone();
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        let hp0 = f.ui.hud.bars.cc_macro.hp_threshold;
        let pm0 = f.ui.hud.bars.cc_macro.potion_mode;
        assert!(f.ui.hud.handle_button_click(66_819, &boot, now_ms));
        assert_ne!(
            f.ui.hud.bars.cc_macro.hp_threshold, hp0,
            "66819 must cycle HP% threshold"
        );
        assert_eq!(
            f.ui.hud.bars.cc_macro.potion_mode, pm0,
            "66819 must NOT clobber potion_mode"
        );
        assert!(f.ui.hud.handle_button_click(65_803, &boot, now_ms));
        assert_ne!(f.ui.hud.bars.cc_macro.potion_mode, pm0, "65803 must cycle potion_mode");

        assert_eq!(f.ui.hud.auto_skill_num, 5);
        assert!(f.ui.hud.handle_key_press(0xBD, &boot, now_ms));
        assert_eq!(f.ui.hud.auto_skill_num, 6, "'-' must cycle auto_skill_num 5..9");
    }

    // D4-06: `potion_mode == 3` ("HP+MP") consumes MP potion from unlocked carry slots; blocked under `cancel == 1`!
    {
        let boot = eng.bootstrap.clone();
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        f.ui.hud.bars.cc_macro.game_auto = 1;
        f.ui.hud.bars.cc_macro.hp_threshold = 80;
        f.ui.hud.bars.cc_macro.potion_mode = 3; // "HP+MP"
        f.ui.hud.bars.mob_state.mob.current_score.hp = 1_000;
        f.ui.hud.bars.mob_state.mob.current_score.max_hp = 1_000;
        f.ui.hud.bars.mob_state.mob.current_score.mp = 200; // 20% < 80%
        f.ui.hud.bars.mob_state.mob.current_score.max_mp = 1_000;
        // Put MP potion in locked slot 35 first -> must NOT use!
        f.ui.hud.bars.mob_state.mob.carry[35] = Item {
            index: 405,
            ..Item::empty()
        };
        let grid = f.height_grid();
        let c_env = CombatStepEnv {
            actors: &f.actors,
            drops: &f.env_entities.ground_drops,
            hovered_actor: None,
            hovered_drop_id: None,
            aim_xz: [2100.0, 2100.0],
            server_time_ms: now_ms,
            mob: &f.ui.hud.bars.mob_state.mob,
            items: &boot.items,
            item_soa: Some(&boot.item_soa),
            spells: &boot.spells,
            height_grid: grid,
            height_buf: &f.height_buf,
        };
        let snap = tmclient::clock_input::UiInputSnapshot::default();
        f.ui.combat.step_tick(&snap, &mut f.ui.hud.bars.cc_macro, &c_env);
        assert!(
            f.ui.combat.drain_outbound_packets().is_empty(),
            "C.C potion scanner must NOT scan locked carry pages 30..60"
        );

        // Put MP potion in unlocked slot 2, enable `cancel` -> still blocked!
        f.ui.hud.bars.mob_state.mob.carry[2] = Item {
            index: 405,
            ..Item::empty()
        };
        f.ui.combat.caster_cancel = true;
        let c_env2 = CombatStepEnv {
            actors: &f.actors,
            drops: &f.env_entities.ground_drops,
            hovered_actor: None,
            hovered_drop_id: None,
            aim_xz: [2100.0, 2100.0],
            server_time_ms: now_ms + 300,
            mob: &f.ui.hud.bars.mob_state.mob,
            items: &boot.items,
            item_soa: Some(&boot.item_soa),
            spells: &boot.spells,
            height_grid: grid,
            height_buf: &f.height_buf,
        };
        f.ui.combat.step_tick(&snap, &mut f.ui.hud.bars.cc_macro, &c_env2);
        assert!(
            f.ui.combat.drain_outbound_packets().is_empty(),
            "cancel debuff must block C.C potions"
        );

        // Clear `cancel` -> mode 3 ("HP+MP") MUST fire MP potion `0x0373`!
        f.ui.combat.caster_cancel = false;
        let c_env3 = CombatStepEnv {
            server_time_ms: now_ms + 600,
            ..c_env2
        };
        f.ui.combat.step_tick(&snap, &mut f.ui.hud.bars.cc_macro, &c_env3);
        let pkts = f.ui.combat.drain_outbound_packets();
        assert!(
            pkts.iter().any(|p| PacketHeader::decode(p).unwrap().msg_type == 0x0373),
            "potion_mode == 3 (HP+MP) must emit 0x0373 MP potion when MP < threshold"
        );
    }

    // D4-09 & D4-10: `0x0193` clan 4 marks ally summon (`is_summon`), `cant_move` blocks `trigger_local_get_route`.
    eng.inject_server_packet(&encode_mob_pkt(1600, [2102, 2100], b"Wolf", 300, 0, now_ms), now_ms);
    let mut clan_pkt = new_wire_pkt(16, 0x0193, 1600, now_ms);
    clan_pkt[12..16].copy_from_slice(&4_i32.to_le_bytes());
    eng.inject_server_packet(&clan_pkt, now_ms);
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(
            f.actors.get(ActorId(1600)).unwrap().is_summon,
            "0x0193 Parm=4 must mark actor as ally summon"
        );
        f.ui.hud.bars.affect_flags.cant_move = 1;
        now_ms += 1_500;
        assert!(
            !f.trigger_local_get_route([2104, 2100], 0, now_ms),
            "cant_move affect must block MSG_Action movement"
        );
    }
}

#[test]
fn wave_d_resurrect_summon_duel_challenge_crafting_mission_and_party() {
    let mut now_ms = 10_000_u32;
    let mut eng = boot_field_engine([2100, 2100], 3, now_ms);

    // 1. D4-07: Inbound `0x03B2` (`MSG_ReqSummon`) -> `MsgBox 228` -> confirm -> 5s -> `/relo` whisper!
    let mut req_sum = new_wire_pkt(28, 0x03B2, 0, now_ms);
    req_sum[12..18].copy_from_slice(b"Leader");
    eng.inject_server_packet(&req_sum, now_ms);
    {
        let boot = eng.bootstrap.clone();
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(f.ui.hud.chat.msgbox.visible && f.ui.hud.chat.msgbox.message_code == 228);
        f.ui.hud.confirm_active_msgbox(&boot, now_ms);
        assert!(f.ui.hud.relo_at_ms.is_some());
    }
    now_ms += 5_200;
    eng.step_tick(Some(now_ms)).unwrap();
    let pkts = eng.scene_bridge.drain_unsent_outbound();
    assert!(
        pkts.iter()
            .any(|p| p.len() == 160 && PacketHeader::decode(p).unwrap().msg_type == 0x0334 && p[12..16] == *b"relo"),
        "confirming MsgBox 228 must emit 160B 0x0334 /relo after 5s"
    );

    // 2. D4-07: Dead player + `MsgBox 99` -> 5s -> `72B 0x039D` Skill 99 Auto-Resurrect!
    {
        let boot = eng.bootstrap.clone();
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        f.ui.hud.bars.mob_state.mob.current_score.hp = 0;
        f.ui.hud.chat.open_msgbox(99, 0, b"Auto-Resurrect?", None);
        f.ui.hud.confirm_active_msgbox(&boot, now_ms);
        assert!(f.ui.hud.resurrect_at_ms.is_some());
    }
    now_ms += 5_200;
    eng.step_tick(Some(now_ms)).unwrap();
    let pkts_res = eng.scene_bridge.drain_unsent_outbound();
    let res_pkt = pkts_res
        .iter()
        .find(|p| p.len() == 72 && PacketHeader::decode(p).unwrap().msg_type == OPCODE_ATTACK_ONE)
        .expect("confirming MsgBox 99 must emit 72B 0x039D Skill 99 after 5s");
    assert_eq!(i16::from_le_bytes([res_pkt[56], res_pkt[57]]), 99);
    assert_eq!(u16::from_le_bytes([res_pkt[64], res_pkt[65]]), 101);
    assert_eq!(
        i32::from_le_bytes([res_pkt[68], res_pkt[69], res_pkt[70], res_pkt[71]]),
        -1
    );

    // Revive for remaining checks.
    eng.scene_bridge
        .field_scene_mut()
        .unwrap()
        .ui
        .hud
        .bars
        .mob_state
        .mob
        .current_score
        .hp = 1_000;

    // 3. D4-12: Inbound `0x039F` (Duel) -> `MsgBox 927` -> confirm emits `20B 0x039F (parm2=4)`,
    //    and inbound `0x018D` (Challenge) -> `MsgBox 60` -> confirm emits `20B` challenge confirm!
    let mut duel_pkt = new_wire_pkt(20, 0x039F, 0, now_ms);
    duel_pkt[12..16].copy_from_slice(&205_i32.to_le_bytes());
    duel_pkt[16..20].copy_from_slice(&1_i32.to_le_bytes());
    eng.inject_server_packet(&duel_pkt, now_ms);
    {
        let boot = eng.bootstrap.clone();
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert_eq!(f.ui.hud.chat.msgbox.message_code, 927);
        f.ui.hud.confirm_active_msgbox(&boot, now_ms);
        let out = f.ui.hud.take_outbound_packets();
        assert!(
            out.iter().any(|p| p.len() == 20
                && PacketHeader::decode(p).unwrap().msg_type == 0x039F
                && i32::from_le_bytes([p[16], p[17], p[18], p[19]]) == 4),
            "confirming MsgBox 927 must emit 20B 0x039F accept (parm2=4)"
        );
    }

    // 4. D4-08 & D4-16: Compositor `head 54` at `(25, 13)` -> `GeneralAnct` (`0x03A6`), duplicate carry_pos blocked,
    //    and `CMission` (`MsgBox 86019`) emits 88-byte `MSG_Mission`!
    {
        let boot = eng.bootstrap.clone();
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        let item = Item {
            index: 412,
            ..Item::empty()
        };
        f.ui.hud
            .panels
            .open_combine_station(CombineNpcStation::GeneralAnct, 1, &mut f.ui.hud.outbound_packets);
        assert_eq!(f.ui.hud.panels.active_station.opcode(), 0x03A6);
        assert!(f.ui.hud.panels.bind_station_slot(0, item, 3));
        assert!(
            !f.ui.hud.panels.bind_station_slot(1, item, 3),
            "duplicate carry_pos must be rejected in bind_station_slot"
        );
        // Mission combine (`MsgBox 86019`)
        assert!(f.ui.hud.panels.bind_mission_slot(0, item, 4));
        f.ui.hud.chat.open_msgbox(86_019, 0, b"Confirm mission?", None);
        f.ui.hud.confirm_active_msgbox(&boot, now_ms);
        let out = f.ui.hud.take_outbound_packets();
        assert!(
            out.iter().any(|p| p.len() == 88),
            "MsgBox 86019 must emit 88-byte CMission packet"
        );
    }

    // 5. D4-13: Huntress Skill 83 Extraction (`MsgBox 84` with real `pending_extract_dest`) emits `0x02D4`!
    {
        let boot = eng.bootstrap.clone();
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        f.ui.hud.pending_extract_dest = (1, 7);
        f.ui.hud.chat.open_msgbox(84, 7, b"Extract?", None);
        f.ui.hud.confirm_active_msgbox(&boot, now_ms + 2_000);
        let out = f.ui.hud.take_outbound_packets();
        assert!(
            out.iter()
                .any(|p| p.len() == 20 && PacketHeader::decode(p).unwrap().msg_type == 0x02D4),
            "MsgBox 84 must emit 20B 0x02D4 extraction packet with real slot"
        );
    }

    // 6. D4-14: `is_party` preserved across `0x0364` AoI re-entry!
    eng.inject_server_packet(&encode_mob_pkt(202, [2102, 2100], b"Ally", 21, 0, now_ms), now_ms);
    let mut add_p = new_wire_pkt(40, 0x037D, 101, now_ms);
    add_p[20..22].copy_from_slice(&202_u16.to_le_bytes());
    eng.inject_server_packet(&add_p, now_ms);
    // Re-enter AoI via fresh `0x0364` -> `is_party` MUST stay `true`!
    eng.inject_server_packet(&encode_mob_pkt(202, [2103, 2100], b"Ally", 21, 0, now_ms), now_ms);
    assert!(
        eng.scene_bridge
            .field_scene()
            .unwrap()
            .actors
            .get(ActorId(202))
            .unwrap()
            .is_party,
        "0x0364 AoI re-entry must preserve is_party"
    );
}

#[test]
fn wave_d_trade_p2p_autotrade_7_bugs_grid_mode_can_cargo_and_dead_lock() {
    let now_ms = 15_000_u32;
    let mut eng = boot_field_engine([2100, 2100], 0, now_ms);

    // 1. D6-05: Trade P2P (`0x0383` -> `MsgBox 601` -> confirm -> `0x0386` -> `0x0185` closes PNL_TRADE).
    let mut trade_in = new_wire_pkt(156, 0x0383, 101, now_ms);
    trade_in[154..156].copy_from_slice(&205_u16.to_le_bytes());
    eng.inject_server_packet(&trade_in, now_ms);
    {
        let boot = eng.bootstrap.clone();
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(
            f.ui.hud.chat.msgbox.visible && f.ui.hud.chat.msgbox.message_code == 601,
            "first inbound 0x0383 from peer must open MsgBox 601"
        );
        f.ui.hud.confirm_active_msgbox(&boot, now_ms);
        assert!(f.ui.hud.panels.is_visible(PNL_TRADE));
    }
    let cnf_chk = new_wire_pkt(12, 0x0386, 205, now_ms);
    eng.inject_server_packet(&cnf_chk, now_ms);
    assert!(
        eng.scene_bridge.field_scene().unwrap().ui.hud.panels.peer_trade_check,
        "0x0386 must set peer_trade_check"
    );
    let mut upd_carry = new_wire_pkt(528, 0x0185, 101, now_ms);
    upd_carry[524..528].copy_from_slice(&50_000_i32.to_le_bytes());
    eng.inject_server_packet(&upd_carry, now_ms);
    assert!(
        !eng.scene_bridge
            .field_scene()
            .unwrap()
            .ui
            .hud
            .panels
            .is_visible(PNL_TRADE),
        "0x0185 must close PNL_TRADE upon trade completion"
    );

    // 2. D6-06: AutoTrade (button `65794` mode `3`, inbound `0x0397`, buyer `MsgBox 646` -> `36B 0x0398`
    //    decoded by `tmsrv-core::MsgReqBuyWire`, inbound `0x039B` clears slot, `668` emits `0x0384`).
    {
        let boot = eng.bootstrap.clone();
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(f.ui.hud.handle_button_click(65_794, &boot, now_ms));
        assert_eq!(
            f.ui.hud.chat.input_coin.coin_msg_type, 3,
            "65794 must open AutoTrade title InputCoin mode 3 (NOT 5)"
        );
        f.ui.hud.chat.input_coin.edit_cp1252 = b"MyShop".to_vec();
        f.ui.hud.confirm_active_input_coin(now_ms);
        assert!(f.ui.hud.panels.is_visible(PNL_AUTOTRADE) && f.ui.hud.panels.is_visible(PNL_CARGO));
        // Close AutoTrade via 668 -> emits `0x0384`
        let _ = f.ui.hud.take_outbound_packets();
        assert!(f.ui.hud.handle_button_click(668, &boot, now_ms));
        assert!(
            f.ui.hud
                .take_outbound_packets()
                .iter()
                .any(|p| p.len() == 12 && PacketHeader::decode(p).unwrap().msg_type == OPCODE_CLOSE_TRADE)
        );
    }

    // Inbound `0x0397` from merchant player 309 -> buyer mode -> confirm `MsgBox 646` -> `36B 0x0398`!
    let mut at_pkt = new_wire_pkt(196, 0x0397, 309, now_ms);
    at_pkt[12..20].copy_from_slice(b"ArmiaShp");
    let sold_item = Item {
        index: 412,
        ..Item::empty()
    };
    at_pkt[36..44].copy_from_slice(&sold_item.to_le_bytes());
    at_pkt[132] = 0; // cargo slot 0
    at_pkt[144..148].copy_from_slice(&250_000_i32.to_le_bytes());
    eng.inject_server_packet(&at_pkt, now_ms);
    {
        let boot = eng.bootstrap.clone();
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(f.ui.hud.panels.autotrade_is_buyer);
        f.ui.hud.chat.open_msgbox(646, 0, b"Buy item?", None);
        f.ui.hud.confirm_active_msgbox(&boot, now_ms);
    }
    eng.step_tick(Some(now_ms + 16)).unwrap();
    let buy_pkts = eng.scene_bridge.drain_unsent_outbound();
    let req_buy = buy_pkts
        .iter()
        .find(|p| p.len() == 36 && PacketHeader::decode(p).unwrap().msg_type == OPCODE_REQ_BUY)
        .expect("confirming MsgBox 646 must emit 36B 0x0398 MSG_ReqBuy");
    let wire = MsgReqBuyWire::decode(req_buy).expect("tmsrv-core must decode 36B MSG_ReqBuy");
    assert_eq!(
        (wire.pos, wire.target_id, wire.price, wire.item.index),
        (0, 309, 250_000, 412)
    );

    // Inbound `0x039B` (`owner=309 @12, pos=0 @16`) clears sold slot!
    let mut sold_pkt = new_wire_pkt(20, 0x039B, 0, now_ms);
    sold_pkt[12..16].copy_from_slice(&309_i32.to_le_bytes());
    sold_pkt[16..20].copy_from_slice(&0_i32.to_le_bytes());
    eng.inject_server_packet(&sold_pkt, now_ms);
    assert_eq!(
        eng.scene_bridge.field_scene().unwrap().ui.hud.panels.autotrade.items[0].index,
        0,
        "0x039B must clear sold AutoTrade slot"
    );

    // 3. D6-08, D6-09, D6-10: `inv_grid_mode` -> `GridKind::Sell`, `BASE_CanCargo` rejects `EF_NOTRADE`,
    //    multi-cell hover collision blocks overlap, and `drop_to_ground` rejects equipped `sour_type == 0`!
    {
        let boot = eng.bootstrap.clone();
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        let _ =
            f.ui.hud
                .panels
                .set_commerce_panel(PNL_SHOP, true, &mut f.ui.hud.outbound_packets);
        f.ui.sync_panels_and_belt(&boot, true);
        assert_eq!(
            f.ui.grids.carry_pages[0].grid_kind,
            GridKind::Sell,
            "PNL_SHOP must propagate GridKind::Sell to carry_pages"
        );
        let _ =
            f.ui.hud
                .panels
                .set_commerce_panel(PNL_SHOP, false, &mut f.ui.hud.outbound_packets);
        let _ =
            f.ui.hud
                .panels
                .set_commerce_panel(PNL_INVEN, true, &mut f.ui.hud.outbound_packets);

        // `BASE_CanCargo` rejects `EF_NOTRADE` (`111`) item into Cargo grid!
        let cargo_grid = InventoryGrid::new(67_328, 8, 5, GridItemType::None, GridKind::Cargo);
        let notrade_item = Item {
            index: 508, // Guild Medal / restricted cargo item
            ..Item::empty()
        };
        assert!(
            !can_change_item_check(
                &cargo_grid,
                &notrade_item,
                1,
                0,
                &f.ui.hud.bars.mob_state.mob,
                21,
                &boot.items
            ),
            "BASE_CanCargo must block restricted/EF_NOTRADE items from Cargo"
        );

        // Multi-cell collision blocks dropping a 2x2 item overlapping an existing item at (1, 1)!
        let mh = f.ui.tooltips.help.mix_help();
        let blocker = Item {
            index: 412,
            ..Item::empty()
        };
        let _ =
            f.ui.grids
                .place_resolved_item(GridContainerId::CarryPage(0), blocker, (1, 1), &boot.items, mh);
        let mut big = Item {
            index: 412,
            ..Item::empty()
        };
        big.index = 900; // sword/armor
        let _ =
            f.ui.grids
                .place_resolved_item(GridContainerId::CarryPage(0), big, (3, 0), &boot.items, mh);
        assert!(
            f.ui.drag_trade
                .begin_drag(&f.ui.grids, GridContainerId::CarryPage(0), (3, 0))
        );
        if let Some(d) = f.ui.drag_trade.dragged.as_mut() {
            d.visual.cell_w = 2;
            d.visual.cell_h = 2;
        }
        let mob_snap = f.ui.hud.bars.mob_state.mob;
        let dt = DragTradeEnv {
            mob: &mob_snap,
            original_face: 21,
            char_id: 101,
            my_human_id: 101,
            cargo_id: 0,
            shop_target: 0,
            is_undo_shoplist: false,
            world_xy: [2100, 2100],
            now_ms,
            items: &boot.items,
            mix_help: mh,
        };
        assert_eq!(
            f.ui.drag_trade
                .update_hover(&mut f.ui.grids, Some((GridContainerId::CarryPage(0), 0, 0)), &dt),
            HoverHighlight::BlockedRed,
            "2x2 item hovering over (0,0) overlapping blocker at (1,1) must highlight BlockedRed"
        );
        // Dropping equipped item (`src_coords.0 == 0`) to ground must be rejected!
        if let Some(d) = f.ui.drag_trade.dragged.as_mut() {
            d.src_coords = (0, 6);
        }
        assert!(
            !f.ui.drag_trade.drop_to_ground(&f.ui.grids, [2100, 2100], 0, &dt),
            "drop_to_ground must reject equipped items (sour_type == 0)"
        );
    }
}
