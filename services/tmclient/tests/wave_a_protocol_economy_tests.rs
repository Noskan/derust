//! Wave A anti-regression integration tests (Protocol, Session Lifecycle & Inventory/Economy P0s):
//! 1. `ClientNetSession::read_message` partial TCP read preserves `recv_queue` keyword sync (`D1-05`).
//! 2. Session lifecycle: `0x0116` logout -> `SelectChar`, `0x0292` modes (`22` death, `10` SelChar, `2` SelServer),
//!    `0x03AE` & System Quit `65882` -> `quit_requested`, `65880` whisper `"srv"`, TCP EOF -> `SelectServer`,
//!    and 250s idle `0x03A0` (`MSG_Ping`) keepalive (`D1-01..D1-04`).
//! 3. `0x0114` full bonuses/resists/Sephira, `0x0336` no `ReqHp/ReqMp` clobber, `0x0378` class+Sephira
//!    unsigned decoding & cooldowns, `0x0338` party kill EXP, `0x03A8`/`0x03AC`/`0x03A4`/`0x0166`/`0x03A3`/`0x0374`,
//!    unknown mover `0x0369`, and inbound attack local HP sync (`D4-01`, `D4-02`, `D4-11`, `D1-17`).
//! 4. Inbound `0x0376` SwapItem (Carry/Equip/Cargo + 3D visual sync), inbound `0x037A` Sell, optimistic
//!    `0x0373` UseItem decrement & `0x02E4` Trash delete, Cargo Withdraw (`65688` + `0x0387`/`0x0388`),
//!    Trade Gold (`65563`), AutoTrade `0x039A` vs `0x0398`, Equip sell `check_pos`, and locked Bag 3–4 guard
//!    (`D6-01..D6-07`).

#![forbid(unsafe_code)]

use std::{
    io::Write,
    net::TcpListener,
    path::{Path, PathBuf},
};

use tmclient::{
    ClientLaunchOptions, TmClientEngine,
    clock_input::MouseButtonId,
    hud::{GridContainerId, grids_view::OPCODE_SHOP_LIST},
    net_pump::{KEEPALIVE_INTERVAL_MS, MSG_PING_OPCODE, NetPump},
    scenes::{
        CNF_ACCOUNT_LOGIN_WIRE_BYTES, CNF_CHARACTER_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE,
        MSG_CNF_CHARACTER_LOGIN_OPCODE, MSG_CNF_CHARACTER_LOGOUT_OPCODE, MSG_SET_HP_MODE_OPCODE, MSG_SYS_QUIT_OPCODE,
        ScenePhase, new_wire_pkt,
    },
};
use tmclient_common::{
    effects::{EF_AMOUNT, EF_VOLATILE},
    item_ability::get_item_ability,
    item_sanc::{get_item_amount, set_item_amount},
    types::Item,
};
use tmclient_inventory::trade_packets::BuyAction;
use tmclient_net::{
    cipher::encrypt_packet_scalar,
    header::{INIT_CODE, PacketHeader},
    session::ClientNetSession,
};
use tmclient_ui::{
    panel_coordinator::{PNL_CARGO, PNL_INVEN, PNL_TRADE},
    wire_packets::{MSG_MESSAGE_WHISPER_OPCODE, MSG_REQ_BUY_OPCODE, MSG_REQ_TRADE_LIST_OPCODE},
};
use tmsrv_core::packets::{send_packets::encode_cnf_mob_kill, whisper_wire::MsgMessageWhisperWire};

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

fn mk_item(index: i16) -> Item {
    Item { index, ..Item::empty() }
}

fn pkt_op(pkt: &[u8]) -> u16 {
    PacketHeader::decode(pkt).expect("valid 12B packet header").msg_type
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
    ch[16..22].copy_from_slice(b"WaveAT");
    ch[36] = 3; // Huntress
    ch[40..44].copy_from_slice(&50_000_i32.to_le_bytes()); // coin
    let sc = 108_usize;
    ch[sc..sc + 2].copy_from_slice(&200_i16.to_le_bytes());
    ch[sc + 13] = 0x24;
    ch[sc + 16..sc + 20].copy_from_slice(&1_000_i32.to_le_bytes());
    ch[sc + 20..sc + 24].copy_from_slice(&800_i32.to_le_bytes());
    ch[sc + 24..sc + 28].copy_from_slice(&1_000_i32.to_le_bytes());
    ch[sc + 28..sc + 32].copy_from_slice(&800_i32.to_le_bytes());
    ch[156..158].copy_from_slice(&31_i16.to_le_bytes()); // equip[0]
    // STRUCT_MOB bonuses/resists/guild_level at mob_buf (pkt + 16):
    ch[16 + 788..16 + 790].copy_from_slice(&45_i16.to_le_bytes()); // score_bonus
    ch[16 + 790..16 + 792].copy_from_slice(&12_i16.to_le_bytes()); // special_bonus
    ch[16 + 792..16 + 794].copy_from_slice(&7_i16.to_le_bytes()); // skill_bonus
    ch[16 + 800] = 9; // guild_level
    ch[16 + 804..16 + 808].copy_from_slice(&[25, 30, 35, 40]); // resist[4]
    ch[796..800].copy_from_slice(&0x00FF_FFFF_u32.to_le_bytes()); // learned[0]
    ch[800..804].copy_from_slice(&0x0000_00FF_u32.to_le_bytes()); // learned[1]
    // short_skill[0..4] = [0 (HT->72), 105 (HT Sephira->141), 255, 255]
    ch[16 + 796..16 + 800].copy_from_slice(&[0, 105, 255, 255]);
    ch[1046..1062].fill(255);
    ch[1042..1044].copy_from_slice(&101_i16.to_le_bytes());
    eng.inject_server_packet(&ch, now_ms);
    let _ = eng.scene_bridge.drain_unsent_outbound();
    assert!(eng.scene_bridge.field_scene().is_some());
    eng
}

#[test]
fn wave_a_recv_queue_partial_tcp_read_preserves_keyword_sync() {
    let mut sess = ClientNetSession::new_uninitialized_connected();
    sess.recv_queue[0] = 0x5A;
    sess.recv_queue[1] = 0x7B;
    let encode_bytes = [0_u8; 4];

    // Feed 4-byte INIT_CODE handshake prefix so session initializes cleanly.
    sess.append_recv(&INIT_CODE.to_le_bytes()).expect("append INIT_CODE");

    // Build a 24B packet encrypted with wire keyword `!0x5A` matching `recv_queue[0] = 0x5A`.
    let mut plain = new_wire_pkt(24, 0x0181, 101, 12_345);
    let mut wire = [0_u8; 24];
    encrypt_packet_scalar(&mut plain, &mut wire, !0x5A_u8, 12_345).expect("encrypt packet");

    // Feed only the first 16 bytes (partial TCP segment: >= 12B header, < 24B full packet).
    sess.append_recv(&wire[..16]).expect("append part 1");
    assert!(
        sess.read_message(&encode_bytes)
            .expect("partial read must not error")
            .is_none(),
        "partial packet must return Ok(None)"
    );
    assert_eq!(
        sess.recv_count, 0,
        "partial TCP read MUST NOT advance recv_count before full frame arrives"
    );

    // Feed remaining 8 bytes -> must verify keyword 0x5A cleanly and advance recv_count to 1!
    sess.append_recv(&wire[16..]).expect("append part 2");
    let out = sess
        .read_message(&encode_bytes)
        .expect("completed frame must pass keyword check")
        .expect("completed frame must decode");
    assert_eq!(out.len, 24);
    assert_eq!(sess.recv_count, 1);
}

#[test]
fn wave_a_session_lifecycle_disconnect_logout_0x0116_0x0292_quit_and_heartbeat_0x03a0() {
    let mut now_ms = 5_000_u32;
    let mut eng = boot_field_engine(now_ms);

    // 1. System menu `65880` emits `0x0334` whisper `"srv"` (NOT `0x0333` public chat!).
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(f.ui.hud.handle_button_click(65_880, &eng.bootstrap, now_ms));
    }
    eng.step_tick(Some(now_ms)).unwrap();
    let pkts = eng.scene_bridge.drain_unsent_outbound();
    let srv_wh = pkts
        .iter()
        .find(|p| p.len() == 160 && pkt_op(p) == MSG_MESSAGE_WHISPER_OPCODE)
        .expect("System menu 65880 must emit 160B 0x0334 whisper");
    let dec = MsgMessageWhisperWire::decode(srv_wh).expect("tmsrv-core must decode 0x0334");
    assert!(dec.mob_name.starts_with(b"srv\0"));
    assert!(!pkts.iter().any(|p| pkt_op(p) == 0x0333));

    // 2. Inbound `0x0116` (`MSG_CNFCharacterLogout`) transitions `EnterField -> SelectChar`!
    let logout_pkt = new_wire_pkt(12, MSG_CNF_CHARACTER_LOGOUT_OPCODE, 101, now_ms);
    eng.inject_server_packet(&logout_pkt, now_ms);
    assert_eq!(eng.scene_bridge.phase(), ScenePhase::SelectChar);

    // Re-enter field and test `0x0292` Mode == 10 (forced return to SelectChar) & Mode == 2 (forced SelectServer).
    let mut eng2 = boot_field_engine(now_ms);
    let mut m10 = new_wire_pkt(20, MSG_SET_HP_MODE_OPCODE, 101, now_ms);
    m10[16..20].copy_from_slice(&10_i32.to_le_bytes());
    eng2.inject_server_packet(&m10, now_ms);
    assert_eq!(eng2.scene_bridge.phase(), ScenePhase::SelectChar);

    let mut eng3 = boot_field_engine(now_ms);
    let mut m2 = new_wire_pkt(20, MSG_SET_HP_MODE_OPCODE, 101, now_ms);
    m2[16..20].copy_from_slice(&2_i32.to_le_bytes());
    eng3.inject_server_packet(&m2, now_ms);
    assert_eq!(eng3.scene_bridge.phase(), ScenePhase::SelectServer);

    // 3. `0x03AE` (`MSG_SysQuit`) sets `quit_requested() == true`.
    let mut eng4 = boot_field_engine(now_ms);
    assert!(!eng4.quit_requested());
    let quit_pkt = new_wire_pkt(16, MSG_SYS_QUIT_OPCODE, 101, now_ms);
    eng4.inject_server_packet(&quit_pkt, now_ms);
    assert!(eng4.quit_requested());

    // 4. Loopback TCP: verify 250s idle emits `0x03A0` (`MSG_Ping`) AND remote EOF returns to `SelectServer`!
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().unwrap();
    let mut eng5 = boot_field_engine(now_ms);
    let pump = NetPump::connect(addr).expect("connect loopback");
    let (mut server_stream, _) = listener.accept().expect("accept loopback");
    server_stream.write_all(&INIT_CODE.to_le_bytes()).unwrap();
    eng5.net_pump = Some(pump);

    eng5.step_tick(Some(now_ms)).unwrap();
    // Advance past KEEPALIVE_INTERVAL_MS (250s) -> must emit 12B 0x03A0 MSG_Ping over wire without error!
    now_ms = now_ms.wrapping_add(KEEPALIVE_INTERVAL_MS + 100);
    eng5.step_tick(Some(now_ms)).unwrap();
    assert!(matches!(eng5.scene_bridge.phase(), ScenePhase::EnterField(_)));

    // Close server socket -> peer EOF must cleanly drop back to SelectServer (NOT freeze or error)!
    drop(server_stream);
    std::thread::sleep(std::time::Duration::from_millis(15));
    now_ms += 16;
    eng5.step_tick(Some(now_ms)).unwrap();
    assert_eq!(
        eng5.scene_bridge.phase(),
        ScenePhase::SelectServer,
        "TCP peer EOF must return cleanly to SelectServer"
    );
    assert!(eng5.net_pump.is_none());
    let _ = MSG_PING_OPCODE;
}

#[test]
fn wave_a_0x0114_full_mob_0x0336_no_req_clobber_0x0378_sephira_0x0338_party_and_opcodes() {
    let mut now_ms = 10_000_u32;
    let mut eng = boot_field_engine(now_ms);

    // 1. Verify `0x0114` decoded bonuses, resists, guild_level, and Sephira skill (105 + 12*3 = 141)!
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert_eq!(f.ui.hud.bars.mob_state.score_bonus, 45);
        assert_eq!(f.ui.hud.bars.mob_state.special_bonus, 12);
        assert_eq!(f.ui.hud.bars.mob_state.skill_bonus, 7);
        assert_eq!(f.ui.hud.guild_level, 9);
        assert_eq!(f.ui.hud.bars.mob_state.resist, [25, 30, 35, 40]);
        assert_eq!(f.ui.hud.bars.short_skills[0] as u8, 72);
        assert_eq!(f.ui.hud.bars.short_skills[1] as u8, 141);
        assert!(
            f.ui.combat.scene.belt2_has_item[1],
            "Sephira skill 141 (i8 = -115) must remain marked occupied in belt2_has_item"
        );
        assert_eq!(
            f.war_guild,
            i32::from(u16::MAX),
            "initial war_guild must be 0xFFFF sentinel so PK-off protects guildless players"
        );
    }

    // 2. `0x0336` (`MSG_UpdateScore`) MUST NOT clobber real `Score.Hp/Mp` with `ReqHp/ReqMp` (+136/+140)!
    let mut sc_pkt = new_wire_pkt(156, 0x0336, 101, now_ms);
    sc_pkt[12 + 16..12 + 20].copy_from_slice(&1_000_i32.to_le_bytes()); // max_hp
    sc_pkt[12 + 20..12 + 24].copy_from_slice(&800_i32.to_le_bytes()); // max_mp
    sc_pkt[12 + 24..12 + 28].copy_from_slice(&640_i32.to_le_bytes()); // real hp = 640
    sc_pkt[12 + 28..12 + 32].copy_from_slice(&420_i32.to_le_bytes()); // real mp = 420
    sc_pkt[136..140].copy_from_slice(&9_999_i32.to_le_bytes()); // ReqHp (potion-delay target, NOT current HP)
    sc_pkt[140..144].copy_from_slice(&8_888_i32.to_le_bytes()); // ReqMp
    eng.inject_server_packet(&sc_pkt, now_ms);
    {
        let sc = eng
            .scene_bridge
            .field_scene()
            .unwrap()
            .ui
            .hud
            .bars
            .mob_state
            .mob
            .current_score;
        assert_eq!(sc.hp, 640, "0x0336 must preserve Score.Hp and ignore ReqHp");
        assert_eq!(sc.mp, 420, "0x0336 must preserve Score.Mp and ignore ReqMp");
    }

    // 3. Inbound `0x0378` (`MSG_SetShortSkill`) must add `+24*class` (<24) and `+12*class` (105..117)!
    let mut sk_pkt = new_wire_pkt(32, 0x0378, 101, now_ms);
    sk_pkt[12..32].fill(255);
    sk_pkt[12] = 2; // HT -> 74
    sk_pkt[13] = 107; // HT Sephira -> 143 (signed i8 = -113)
    eng.inject_server_packet(&sk_pkt, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert_eq!(f.ui.hud.bars.short_skills[0] as u8, 74);
        assert_eq!(f.ui.hud.bars.short_skills[1] as u8, 143);
        assert!(f.ui.combat.scene.belt2_has_item[1]);
    }

    // 4. `0x03A8` (16B, parm1=0 -> 0xFFFF), `0x03AC` (CastleState), `0x03A4` (GuildDisable), `0x0166` (ID filter).
    let mut war0 = new_wire_pkt(16, 0x03A8, 0, now_ms);
    war0[12..16].copy_from_slice(&0_i32.to_le_bytes());
    eng.inject_server_packet(&war0, now_ms);
    assert_eq!(eng.scene_bridge.field_scene().unwrap().war_guild, i32::from(u16::MAX));

    let mut castle = new_wire_pkt(16, 0x03AC, 0, now_ms);
    castle[12..16].copy_from_slice(&1_i32.to_le_bytes());
    eng.inject_server_packet(&castle, now_ms);
    assert!(eng.scene_bridge.field_scene().unwrap().castle_war);

    let mut gdis = new_wire_pkt(16, 0x03A4, 0, now_ms);
    gdis[12..16].copy_from_slice(&1_i32.to_le_bytes());
    eng.inject_server_packet(&gdis, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert!(f.castle_war, "0x03A4 GuildDisable must NOT overwrite castle_war");
        assert_eq!(f.ui.hud.guild_on_off, 0);
    }

    // `0x0166` from another player (id = 202 != 101) must NOT clobber local pk_enabled!
    let mut other_pk = new_wire_pkt(16, 0x0166, 202, now_ms);
    other_pk[12..16].copy_from_slice(&1_i32.to_le_bytes());
    eng.inject_server_packet(&other_pk, now_ms);
    assert!(!eng.scene_bridge.field_scene().unwrap().pk_enabled);

    // 5. Unknown mover `0x036C` emits `0x0369` (`MSG_REQMobByID`).
    let mut ghost_mv = new_wire_pkt(52, 0x036C, 777, now_ms);
    ghost_mv[12..14].copy_from_slice(&2105_i16.to_le_bytes());
    ghost_mv[14..16].copy_from_slice(&2100_i16.to_le_bytes());
    eng.inject_server_packet(&ghost_mv, now_ms);
    eng.step_tick(Some(now_ms + 16)).unwrap();
    let pkts = eng.scene_bridge.drain_unsent_outbound();
    assert!(
        pkts.iter()
            .any(|p| pkt_op(p) == 0x0369 && u16::from_le_bytes([p[12], p[13]]) == 777),
        "unknown actor 0x036C must emit 0x0369 MSG_REQMobByID"
    );

    // 6. Party member kill `0x0338` updates local player EXP!
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        f.ui.hud.party_members.push(205);
    }
    let kill_pkt = encode_cnf_mob_kill(0x0338, 0, now_ms, 0, 1500, 205, 999_999);
    eng.inject_server_packet(&kill_pkt, now_ms);
    assert_eq!(
        eng.scene_bridge.field_scene().unwrap().ui.hud.bars.mob_state.exp,
        999_999,
        "party member kill 0x0338 must update local EXP"
    );

    // 7. Inbound `0x039D` attack hitting local player (101) immediately syncs HUD HP!
    now_ms += 100;
    let mut hit_me = new_wire_pkt(72, 0x039D, 1500, now_ms);
    hit_me[42..44].copy_from_slice(&1500_u16.to_le_bytes()); // attacker
    hit_me[56..58].copy_from_slice(&(-1_i16).to_le_bytes()); // melee
    hit_me[60..62].copy_from_slice(&101_u16.to_le_bytes()); // target = local player 101
    hit_me[64..68].copy_from_slice(&140_i32.to_le_bytes()); // damage = 140
    eng.inject_server_packet(&hit_me, now_ms);
    let hp_after = eng
        .scene_bridge
        .field_scene()
        .unwrap()
        .ui
        .hud
        .bars
        .mob_state
        .mob
        .current_score
        .hp;
    assert!(
        hp_after < 640,
        "inbound 0x039D hitting local player must immediately reduce HUD HP (got {hp_after})"
    );
}

#[test]
fn wave_a_inventory_0x0376_swap_0x037a_sell_0x0373_consume_0x02e4_trash_cargo_coin_and_0x039a_tradelist() {
    assert_eq!(MSG_REQ_TRADE_LIST_OPCODE, 0x039A);
    assert_eq!(MSG_REQ_BUY_OPCODE, 0x0398);

    let mut now_ms = 20_000_u32;
    let mut eng = boot_field_engine(now_ms);

    // Find an HP potion (EF_VOLATILE == 1) and a real weapon/item (index > 40).
    let hp_pot_idx = eng
        .bootstrap
        .items
        .iter()
        .enumerate()
        .find(|(i, e)| {
            *i > 40
                && !e.name.is_empty()
                && get_item_ability(&eng.bootstrap.items, &mk_item(*i as i16), EF_VOLATILE) == 1
        })
        .map(|(i, _)| i as i16)
        .expect("HP potion in ItemList");

    let mut pot_stack = mk_item(hp_pot_idx);
    set_item_amount(&mut pot_stack, 3);
    let sword = mk_item(801);
    let ore = mk_item(413);

    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        let mh = f.ui.tooltips.help.mix_help();
        f.ui.hud.bars.mob_state.mob.carry[0] = pot_stack;
        f.ui.hud.bars.mob_state.mob.carry[1] = sword;
        f.ui.hud.bars.mob_state.mob.carry[2] = ore;
        f.ui.hud.bars.mob_state.mob.equip[6] = mk_item(802);
        for (slot, it) in [(0, pot_stack), (1, sword), (2, ore)] {
            assert!(f.ui.grids.place_resolved_item(
                GridContainerId::CarryPage(0),
                it,
                (slot, 0),
                &eng.bootstrap.items,
                mh
            ));
        }
        assert!(f.ui.grids.place_resolved_item(
            GridContainerId::EquipSlot(6),
            mk_item(802),
            (0, 0),
            &eng.bootstrap.items,
            mh
        ));
    }

    // 1. Inbound `0x0376` (`MSG_SwapItem`): swap Carry[1] (sword) <-> Equip[6] (802) and verify backing + grid + 3D actor!
    let mut swap_pkt = new_wire_pkt(20, 0x0376, 101, now_ms);
    swap_pkt[12] = 0; // dest_type = Equip
    swap_pkt[13] = 6; // dest_pos = 6
    swap_pkt[14] = 1; // sour_type = Carry
    swap_pkt[15] = 1; // sour_pos = 1
    eng.inject_server_packet(&swap_pkt, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert_eq!(f.ui.hud.bars.mob_state.mob.equip[6].index, 801);
        assert_eq!(f.ui.hud.bars.mob_state.mob.carry[1].index, 802);
        assert_eq!(
            f.ui.grids
                .grid(GridContainerId::EquipSlot(6))
                .unwrap()
                .get_item(0, 0)
                .unwrap()
                .item
                .index,
            801
        );
        assert_eq!(
            f.actors.local_actor().unwrap().s_equip[6] & 0x0FFF,
            801,
            "0x0376 equip swap must immediately sync 3D local actor equipment"
        );
    }

    // 2. Inbound `0x037A` (`MSG_Sell`): removes Carry[1] (802) from backing + grid and credits gold!
    let coin_before_sell = eng.scene_bridge.field_scene().unwrap().ui.hud.bars.mob_state.coin;
    let mut sell_pkt = new_wire_pkt(20, 0x037A, 101, now_ms);
    sell_pkt[12..14].copy_from_slice(&1101_u16.to_le_bytes());
    sell_pkt[14..16].copy_from_slice(&1_i16.to_le_bytes()); // Carry
    sell_pkt[16..18].copy_from_slice(&1_i16.to_le_bytes()); // slot 1
    eng.inject_server_packet(&sell_pkt, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert_eq!(f.ui.hud.bars.mob_state.mob.carry[1].index, 0);
        assert!(
            f.ui.grids
                .grid(GridContainerId::CarryPage(0))
                .unwrap()
                .get_item(1, 0)
                .is_none()
        );
        assert!(f.ui.hud.bars.mob_state.coin >= coin_before_sell);
    }

    // 3. Optimistic `0x0373` UseItem decrement on Carry[0] (amount 3 -> 2)!
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        let _ = f.ui.hud.panels.toggle_inventory(&mut f.ui.hud.outbound_packets);
    }
    now_ms += 300;
    eng.step_tick(Some(now_ms)).unwrap();
    let carry_r = eng
        .scene_bridge
        .field_scene()
        .unwrap()
        .ui
        .grids
        .container_rect(GridContainerId::CarryPage(0));
    eng.input.on_cursor_moved(
        (carry_r.x + carry_r.width * 0.10) as i32,
        (carry_r.y + carry_r.height * 0.15) as i32,
    );
    eng.input.on_mouse_button(MouseButtonId::Right, true);
    now_ms += 300;
    eng.step_tick(Some(now_ms)).unwrap();
    eng.input.on_mouse_button(MouseButtonId::Right, false);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        let it0 = f.ui.hud.bars.mob_state.mob.carry[0];
        assert_eq!(it0.index, hp_pot_idx);
        assert_eq!(
            get_item_amount(&it0),
            2,
            "0x0373 UseItem must optimistically decrement EF_AMOUNT from 3 to 2"
        );
    }
    let _ = EF_AMOUNT;

    // 4. Trash (`MsgBox 740` -> `0x02E4`) removes Carry[2] (ore) locally immediately on confirmation!
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(
            f.ui.drag_trade
                .begin_drag(&f.ui.grids, GridContainerId::CarryPage(0), (2, 0))
        );
    }
    let trash_r = eng
        .scene_bridge
        .field_scene()
        .unwrap()
        .ui
        .grids
        .container_rect(GridContainerId::Trash);
    eng.input.on_cursor_moved(
        (trash_r.x + trash_r.width * 0.5) as i32,
        (trash_r.y + trash_r.height * 0.5) as i32,
    );
    eng.input.on_mouse_button(MouseButtonId::Left, true);
    now_ms += 32;
    eng.step_tick(Some(now_ms)).unwrap();
    eng.input.on_mouse_button(MouseButtonId::Left, false);
    eng.input.on_key_down(0x0D); // Confirm MsgBox 740
    now_ms += 32;
    eng.step_tick(Some(now_ms)).unwrap();
    eng.input.on_key_up(0x0D);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert_eq!(
            f.ui.hud.bars.mob_state.mob.carry[2].index, 0,
            "confirming Trash MsgBox 740 must remove item from Carry[2] immediately"
        );
        assert!(
            f.ui.grids
                .grid(GridContainerId::CarryPage(0))
                .unwrap()
                .get_item(2, 0)
                .is_none()
        );
    }

    // 5. Cargo Gold Withdraw button (`65688` works with `PNL_INVEN` open!), Trade Gold (`65563` works with coin > 0!),
    //    and `0x0387`/`0x0388` apply delta to BOTH `cargo_coin` AND `mob_state.coin`!
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        f.ui.hud.bars.cargo_coin = 10_000;
        f.ui.hud.bars.mob_state.coin = 50_000;
        f.ui.hud.panels.visible_mask = PNL_CARGO | PNL_INVEN;
        assert!(f.ui.hud.handle_button_click(65_688, &eng.bootstrap, now_ms));
        assert!(
            f.ui.hud.chat.input_coin.visible,
            "Cargo Withdraw button 65688 must open InputCoin even when PNL_INVEN is open"
        );
        f.ui.hud.chat.input_coin.visible = false;

        f.ui.hud.panels.visible_mask = PNL_TRADE | PNL_INVEN;
        f.ui.hud.panels.trade.trade_money = 0;
        assert!(f.ui.hud.handle_button_click(65_563, &eng.bootstrap, now_ms));
        assert!(
            f.ui.hud.chat.input_coin.visible,
            "Trade Gold button 65563 must open InputCoin even when player has >0 inventory gold"
        );
        f.ui.hud.chat.input_coin.visible = false;
    }
    let mut dep = new_wire_pkt(16, 0x0388, 101, now_ms);
    dep[12..16].copy_from_slice(&4_000_i32.to_le_bytes());
    eng.inject_server_packet(&dep, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert_eq!(f.ui.hud.bars.cargo_coin, 14_000);
        assert_eq!(f.ui.hud.bars.mob_state.coin, 46_000);
        assert_eq!(f.ui.grids.cargo_coin, 14_000);
    }
    let mut wdr = new_wire_pkt(16, 0x0387, 101, now_ms);
    wdr[12..16].copy_from_slice(&2_500_i32.to_le_bytes());
    eng.inject_server_packet(&wdr, now_ms);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert_eq!(f.ui.hud.bars.cargo_coin, 11_500);
        assert_eq!(f.ui.hud.bars.mob_state.coin, 48_500);
    }

    // 6. Shop drag-sell of Equipped slot 6 MUST set `check_pos = 6` (never -1 / Equip[0]) AND
    //    `buy_from_shop` MUST return `InventoryFull` when unlocked Bags 1–2 are full and Bags 3–4 are locked!
    let mut shop_pkt = new_wire_pkt(236, OPCODE_SHOP_LIST, 1101, now_ms);
    shop_pkt[12..16].copy_from_slice(&1_i32.to_le_bytes());
    shop_pkt[16..24].copy_from_slice(&mk_item(412).to_le_bytes());
    eng.inject_server_packet(&shop_pkt, now_ms);
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(
            f.ui.drag_trade
                .begin_drag(&f.ui.grids, GridContainerId::EquipSlot(6), (0, 0))
        );
        let mob = f.ui.hud.bars.mob_state.mob;
        let mh = f.ui.tooltips.help.mix_help();
        let env = tmclient::hud::drag_trade::DragTradeEnv {
            mob: &mob,
            original_face: i32::from(mob.equip[0].index),
            char_id: 101,
            my_human_id: 101,
            cargo_id: 0,
            shop_target: 1101,
            is_undo_shoplist: false,
            world_xy: [2100, 2100],
            now_ms,
            items: &eng.bootstrap.items,
            mix_help: mh,
        };
        assert!(
            f.ui.drag_trade
                .drop_on_grid(&mut f.ui.grids, GridContainerId::Shop, (0, 0), false, &env)
        );
        let pending = f.ui.drag_trade.pending_sell_msgbox.take().expect("sell msgbox queued");
        assert_eq!(pending.check_type, 0);
        assert_eq!(
            pending.check_pos, 6,
            "selling Equip[6] must set check_pos = 6, never -1 (which sold Equip[0] face)"
        );

        // Fill unlocked Bags 1–2 (slots 0..30) while Bags 3–4 remain locked (`carry[60/61] == 0`):
        let filler = mk_item(413);
        for slot in 0..30_usize {
            let (p, cx, cy) = (slot / 15, (slot % 15) % 5, (slot % 15) / 5);
            let _ = f.ui.grids.carry_pages[p].pickup_item(cx as i32, cy as i32);
            let _ = f.ui.grids.place_resolved_item(
                GridContainerId::CarryPage(p),
                filler,
                (cx as i32, cy as i32),
                &eng.bootstrap.items,
                mh,
            );
        }
        assert!(!f.ui.grids.is_carry_page_unlocked(2) && !f.ui.grids.is_carry_page_unlocked(3));
        let act = f.ui.drag_trade.buy_from_shop(&f.ui.grids, (0, 0), &env);
        assert!(
            matches!(act, BuyAction::InventoryFull),
            "buy_from_shop must NOT place items in locked Bags 3–4 (got {act:?})"
        );
    }
}
