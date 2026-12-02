//! Integration & bug-fix parity tests for `tmsrv_core::dispatch`, `packets::send_packets`, and `systems::mount`.

use std::path::Path;

use dbsrv_core::protocol::types::{Affect, Item, ItemEffect, Score};
use tmsrv_core::dispatch::broadcast::{
    mapa_multicast, send_env_effect, send_env_effect_kingdom, send_env_effect_leader, send_guild_list,
    send_guild_notice, send_message_area, send_notice, send_notice_area, send_notice_chief,
    send_short_signal_parm2_area, send_signal_parm_area, send_summon_chief, send_weather, sync_kingdom_multicast,
    sync_multicast,
};
use tmsrv_core::dispatch::grid_multicast::{
    grid_multicast_move, grid_multicast_pos, party_grid_multicast, send_grid_mob,
};
use tmsrv_core::dispatch::unicast::{
    send_add_party, send_affect, send_auto_trade, send_cargo_coin, send_carry, send_chat, send_client_message_ok,
    send_client_signal, send_client_signal_parm, send_client_signal_parm2, send_client_signal_parm3,
    send_client_signal_short_parm2, send_create_item, send_create_mob, send_equip, send_etc, send_hp_mode, send_item,
    send_pk_info, send_remove_item, send_remove_mob, send_remove_party, send_req_party, send_say, send_score,
    send_set_hp_mp, send_shop_list, send_war_info,
};
use tmsrv_core::dispatch::{BroadcastSoA, DispatchSink, DispatchWorld};
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::packets::builders::build_create_mob;
use tmsrv_core::packets::send_packets::*;
use tmsrv_core::systems::mount::{link_mount_hp, mount_process, process_adult_mount};
use tmsrv_core::tables::effects::{EF_MOUNTHP, EF_SANC};
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::item_tables::CLASS_MASTER_MORTAL;
use tmsrv_core::tables::world_tables::NEXT_LEVEL;
use tmsrv_core::tables::{
    ITEM_PLACE_EQUIP, MAX_GUILDZONE, MAX_SERVER, MAX_SUMMONLIST, MAX_USER, MOB_EMPTY, MOB_PEACE, MOB_USER,
    MSG_CNF_MOB_KILL_OPCODE, MSG_CREATE_MOB_OPCODE, MSG_SEND_AUTO_TRADE_OPCODE, STATE_OPEN, USER_PLAY,
};
use tmsrv_core::workload_slice5::{Slice5GameData, run_workload_slice5};
use tmsrv_core::world::grid::{ItemGrid, MobGrid};
use tmsrv_core::world::terrain::HeightMap;

#[derive(Default)]
struct RecordingSink {
    sent: Vec<(usize, Vec<u8>, bool)>,
    closed: Vec<usize>,
    teleports: Vec<(usize, i32, i32)>,
    circlet: Vec<usize>,
    item_level: Vec<usize>,
    deleted: Vec<(usize, i32)>,
    summons: Vec<(usize, i32, i16, i32)>,
    fail_conn: Option<usize>,
}

impl DispatchSink for RecordingSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], flush: bool) -> bool {
        if self.fail_conn == Some(conn) {
            return false;
        }
        self.sent.push((conn, msg.to_vec(), flush));
        true
    }
    fn on_close_user(&mut self, conn: usize) {
        self.closed.push(conn);
    }
    fn on_do_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.teleports.push((mob, x, y));
    }
    fn on_set_req_hp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        users[conn].req_hp = mobs[conn].mob.current_score.hp / 2;
    }
    fn on_set_req_mp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        users[conn].req_mp = mobs[conn].mob.current_score.mp / 2;
    }
    fn on_set_circlet_sub_god(&mut self, conn: usize) {
        self.circlet.push(conn);
    }
    fn on_do_item_level(&mut self, conn: usize) {
        self.item_level.push(conn);
    }
    fn on_delete_mob(&mut self, mob: usize, reason: i32) {
        self.deleted.push((mob, reason));
    }
    fn on_generate_summon(&mut self, conn: usize, summon_id: i32, item: &Item, num: i32) {
        self.summons.push((conn, summon_id, item.index, num));
    }
}

struct TestRig {
    mobs: Vec<ServerMob>,
    users: Vec<UserSessionView>,
    ground_items: Vec<GroundItem>,
    mob_grid: MobGrid,
    item_grid: ItemGrid,
    heights: HeightMap,
    soa: BroadcastSoA,
    item_list: ItemList,
    lang: LanguageTable,
    guild_names: GuildNameTable,
    rejects: TmRejects,
    guild_zones_tax_charge: [(i32, i32, i32); MAX_GUILDZONE],
    charged_guild_list: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    guild_war: Vec<u16>,
    guild_ally: Vec<u16>,
    summon_max_hp: Vec<i32>,
    npc_gen_resists: Vec<[u8; 4]>,
}

impl TestRig {
    fn new() -> Self {
        let mut rig = Self {
            mobs: vec![ServerMob::default(); 1050],
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); 32],
            mob_grid: MobGrid::new(2080, 2080, 64, 64),
            item_grid: ItemGrid::new(2080, 2080, 64, 64),
            heights: HeightMap::new(2080, 2080, 64, 64),
            soa: BroadcastSoA::with_capacity(MAX_USER),
            item_list: ItemList::new(),
            lang: LanguageTable::from_txt_bytes(
                b"53 L\tLvUp\n54 Q3\tQ3\n55 Q2\tQ2\n56 Q1\tQ1\n162 NG\tNoneOnline\n218 W\tWar=%s\n219 WT\tWarTo=%s\n220 WF\tWarFrom=%s\n283 AT\tAllyTo=%s\n284 AF\tAllyFrom=%s\n",
            ),
            guild_names: GuildNameTable::new(),
            rejects: TmRejects::new(),
            guild_zones_tax_charge: [(7, 1, 20); MAX_GUILDZONE],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            guild_war: vec![0; 64],
            guild_ally: vec![0; 64],
            summon_max_hp: (0..MAX_SUMMONLIST).map(|m| 500 + m as i32 * 20).collect(),
            npc_gen_resists: Vec::new(),
        };
        rig.charged_guild_list[1][2] = 20;
        rig.charged_guild_list[5][2] = 30;
        rig.guild_names.set_server_guild_name(0, 0, 12, b"RedGuild");
        rig.guild_names.set_server_guild_name(0, 0, 13, b"BlueGuild");
        rig.guild_names.set_server_guild_name(0, 0, 14, b"AllyGuild");
        let mount_eff = tmsrv_core::tables::item_list::StaticEffect {
            effect: i16::from(EF_MOUNTHP),
            value: 50,
        };
        let slot = &mut rig.item_list.entries_mut()[2330];
        slot.pos = 14;
        slot.effects[0] = mount_eff;
        slot.compact_len = 1;
        slot.compact_effects[0] = mount_eff;
        for i in [1usize, 2, 3, 4, 5] {
            rig.users[i].mode = USER_PLAY;
            rig.users[i].sock_active = true;
            rig.users[i].coin = 9999;
            rig.mobs[i].mode = MOB_USER;
            rig.mobs[i].target_x = 2100 + i as i32;
            rig.mobs[i].target_y = 2100 + i as i32;
            rig.mobs[i].mob.mob_name[..5].copy_from_slice(&[b'H', b'e', b'r', b'o', b'0' + i as u8]);
            rig.mobs[i].mob.current_score.hp = 500;
            rig.mobs[i].mob.current_score.max_hp = 600;
            rig.mobs[i].mob.current_score.mp = 200;
            rig.mobs[i].mob.base_score.level = 100;
            rig.mobs[i].mob.current_score.level = 100;
            rig.mob_grid.set(rig.mobs[i].target_x, rig.mobs[i].target_y, i as u16);
        }
        rig
    }

    fn world(&mut self, use_soa: bool) -> DispatchWorld<'_> {
        if use_soa {
            self.soa.sync_from_world(&self.users, &self.mobs);
        }
        DispatchWorld {
            mobs: &mut self.mobs,
            users: &mut self.users,
            ground_items: &mut self.ground_items,
            mob_grid: &mut self.mob_grid,
            item_grid: &mut self.item_grid,
            heights: &self.heights,
            soa: if use_soa { Some(&mut self.soa) } else { None },
            item_list: &self.item_list,
            lang: &self.lang,
            guild_names: &self.guild_names,
            rejects: &mut self.rejects,
            guild_zones_tax_charge: &self.guild_zones_tax_charge,
            charged_guild_list: &self.charged_guild_list,
            guild_war: &self.guild_war,
            guild_ally: &self.guild_ally,
            pista4_leaders: [2, 3, 4],
            summon_max_hp: &self.summon_max_hp,
            npc_gen_resists: &self.npc_gen_resists,
            current_time: 123_456,
            now_secs: 100_000,
            server_index: 0,
            server_group: 0,
            br_state: 1,
            rvr_state: 0,
            castle_state: 0,
            g_torre_state: 0,
            current_weather: 2,
            newbie_event_server: 0,
        }
    }
}

fn mk(id: i16, e0: u8, v0: u8) -> Item {
    Item {
        index: id,
        effects: [
            ItemEffect { effect: e0, value: v0 },
            ItemEffect::default(),
            ItemEffect::default(),
        ],
    }
}

#[test]
fn all_17_packet_encoders_exact_wire_sizes() {
    assert_eq!(encode_standard(1, 2, 3).len(), 12);
    assert_eq!(encode_standard_parm(1, 2, 3, 4).len(), 16);
    assert_eq!(encode_standard_parm2(1, 2, 3, 4, 5).len(), 20);
    assert_eq!(encode_standard_short_parm2(1, 2, 3, 4, 5).len(), 16);
    assert_eq!(encode_standard_parm3(1, 2, 3, 4, 5, 6).len(), 24);
    let panel = encode_message_panel(257, 0, 99, &[b'A'; 110]);
    assert_eq!(panel.len(), 140);
    assert_eq!((panel[106], panel[107]), (0, 0));
    assert_eq!(encode_message_box_ok(258, 0, 99, 1, 2, b"OK").len(), 116);
    assert_eq!(encode_message_chat(819, 1, 99, b"Hi").len(), 140);
    assert_eq!(encode_env_effect(930, 30000, 99, 1, 2, 3, 4, 5, 6).len(), 24);
    assert_eq!(encode_motion(874, 1, 99, 2, 3, 4).len(), 20);
    assert_eq!(encode_send_item(386, 1, 99, 0, 14, &Item::empty()).len(), 24);
    assert_eq!(encode_update_equip(875, 1, 99, &[0; 16], &[0; 16]).len(), 60);
    let sc = Score::default();
    let f = UpdateScoreFields {
        score: &sc,
        critical: 1,
        save_mana: 2,
        affect: [0; 32],
        guild: 10,
        guild_level: 1,
        resist: [5; 4],
        regen_hp: 1,
        regen_mp: 2,
        req_hp: 10,
        req_mp: 20,
        magic: 3,
        rsv: 0,
        learned_skill: 0,
    };
    assert_eq!(encode_update_score(822, 1, 99, &f).len(), 152);
    assert_eq!(encode_update_etc(823, 1, 99, 1, 2, 3, 4, 5, 6, 7, 8).len(), 48);
    assert_eq!(encode_cnf_mob_kill(824, 0, 99, 1, 2, 3, 4).len(), 32);
    assert_eq!(encode_shop_list(380, 30000, 99, 1, &[Item::empty(); 27], 5).len(), 236);
    let pm = PartyMemberWire {
        class: 1,
        party_pos: 2,
        level: 50,
        max_hp: 100,
        hp: 90,
        party_id: 5,
        mob_name: b"Hero1\0\0\0\0\0\0\0\0\0\0\0",
    };
    assert_eq!(encode_send_req_party(895, 30000, 99, &pm, 7).len(), 44);
    assert_eq!(encode_cnf_add_party(893, 30000, 99, &pm).len(), 40);
    assert_eq!(encode_update_carry(389, 1, 99, &[Item::empty(); 64], 500).len(), 528);
    assert_eq!(encode_set_hp_mp(385, 1, 99, 10, 20, 5, 10).len(), 28);
    assert_eq!(encode_set_hp_mode(658, 1, 99, 100, 22).len(), 20);
    assert_eq!(encode_send_affect(953, 1, 99, &[Affect::default(); 32]).len(), 268);
    assert_eq!(
        encode_send_auto_trade(919, 30000, 99, &[0; 24], &[Item::empty(); 12], &[0; 12], &[0; 12], 5, 1).len(),
        196
    );
}

#[test]
fn broadcast_and_bugfix_parity_scalar_and_soa() {
    for use_soa in [false, true] {
        let mut rig = TestRig::new();
        rig.mobs[1].mob.guild = 20;
        rig.mobs[1].mob.guild_level = 9;
        rig.mobs[2].mob.guild = 15; // uncharged chief -> C++ used to `return;` early!
        rig.mobs[2].mob.guild_level = 9;
        rig.mobs[3].mob.guild = 30;
        rig.mobs[3].mob.guild_level = 9;
        rig.mobs[4].mob.clan = 7;
        rig.mobs[5].mob.clan = 8;
        rig.mobs[5].target_x = 2115; // inside y1..y2=2105, but x > x2=2110 -> tests SendMessageArea fix
        rig.mobs[5].target_y = 2105;

        let mut sink = RecordingSink::default();
        let mut world = rig.world(use_soa);

        send_summon_chief(&world, &mut sink);
        assert_eq!(sink.teleports.len(), 2, "must not abort on uncharged chief #2");
        assert_eq!(sink.teleports[0], (1, 316, 4023));
        assert_eq!(sink.teleports[1], (3, 326, 4025));

        sink.sent.clear();
        send_notice(&mut world, &mut sink, b"'xskip");
        assert!(sink.sent.is_empty());
        send_notice(&mut world, &mut sink, b"Global");
        assert_eq!(sink.sent.len(), 5);

        sink.sent.clear();
        send_notice_chief(&mut world, &mut sink, b"Chief");
        assert_eq!(sink.sent.len(), 3);
        send_notice_area(&mut world, &mut sink, b"Box", 2099, 2099, 2110, 2110);
        send_guild_notice(&mut world, &mut sink, 20, b"Guild");
        let sig = encode_standard_parm(358, 1, 10, 1);
        sync_multicast(&world, &mut sink, 1, &sig, 1);
        sync_kingdom_multicast(&world, &mut sink, 1, 7, &sig, 0);
        mapa_multicast(&world, &mut sink, 2101 / 128, 2101 / 128, &sig, 0);

        // SendMessageArea bug fix: x=2115 > x2=2110 must NOT receive even though y=2105 <= x2.
        sink.sent.clear();
        send_message_area(&world, &mut sink, 2099, 2099, 2110, 2110, &sig, 0);
        assert!(sink.sent.iter().all(|(c, _, _)| *c != 5));
        assert!(sink.sent.iter().any(|(c, _, _)| *c == 1));

        // SendEnvEffectLeader checks Pista[4].Party[2] as well.
        sink.sent.clear();
        send_env_effect_leader(&mut world, &mut sink, 2104, 2104, 2105, 2105, 1, 1);
        assert!(
            sink.sent.is_empty(),
            "3rd party leader at (2104,2104) suppresses env effect"
        );
        send_env_effect_leader(&mut world, &mut sink, 2101, 2101, 2102, 2102, 1, 1);
        assert!(!sink.sent.is_empty());
        send_env_effect_kingdom(&mut world, &mut sink, 2101, 2101, 2102, 2102, 1, 1, 9);
        send_env_effect(&mut world, &mut sink, 2101, 2101, 2102, 2102, 1, 1);
        send_signal_parm_area(&world, &mut sink, 2100, 2100, 2106, 2106, 1, 0x300, 7);
        send_short_signal_parm2_area(&world, &mut sink, 2100, 2100, 2106, 2106, 1, 0x301, 2, 3);

        // Weather + SendGuildList war/ally + closed socket on_close_user
        sink.fail_conn = Some(4);
        sink.closed.clear();
        send_weather(&world, &mut sink);
        assert_eq!(sink.closed, vec![4]);
    }
}

#[test]
fn unicast_send_guild_list_dark_shadowlands_and_divine_affect() {
    let mut rig = TestRig::new();
    rig.mobs[1].mob.guild = 12;
    rig.mobs[2].mob.guild = 12;
    rig.guild_war[12] = 13;
    rig.guild_war[13] = 12;
    rig.guild_war[15] = 12;
    rig.guild_ally[12] = 14;
    rig.guild_ally[16] = 12;
    rig.users[2].trade_mode = 1;
    rig.mobs[2].mob.current_score.hp = 40_000;
    rig.mobs[2].mob.current_score.max_hp = 50_000;
    rig.mobs[1].target_x = 900;
    rig.mobs[1].target_y = 1450;
    rig.mob_grid.set(2101, 2101, 0);
    rig.mob_grid.set(900, 1450, 1);
    rig.mobs[2].affect[0] = Affect {
        kind: 34,
        level: 1,
        value: 0,
        time: 35_000_000,
    };
    rig.mobs[2].extra.divine_end = 1000; // expired <= 3600 -> resets slot time to 450
    rig.mobs[3].affect[0] = Affect {
        kind: 34,
        level: 1,
        value: 0,
        time: 35_000_000,
    };
    rig.mobs[3].extra.divine_end = 100_000 + 3 * 86400; // > 3600 -> quantized days

    let mut sink = RecordingSink::default();
    let mut world = rig.world(false);

    send_guild_list(&mut world, &mut sink, 1);
    assert!(sink.sent.iter().any(|(_, m, _)| m.windows(4).any(|w| w == b"War=")));
    assert!(sink.sent.iter().any(|(_, m, _)| m.windows(8).any(|w| w == b"WarFrom=")));
    assert!(sink.sent.iter().any(|(_, m, _)| m.windows(7).any(|w| w == b"AllyTo=")));
    assert!(
        sink.sent
            .iter()
            .any(|(_, m, _)| m.windows(9).any(|w| w == b"AllyFrom="))
    );

    // BR name mask + trade mob branch + PK info + AddParty scaling + AutoTrade 196B
    rig.mobs[2].target_x = 2610;
    rig.mobs[2].target_y = 1715;
    let mut world = rig.world(false);
    sink.sent.clear();
    send_create_mob(&mut world, &mut sink, 1, 2, 1);
    assert_eq!(sink.sent[0].1.len(), 256);
    assert_eq!(sink.sent[0].1[5..6], [0x03]); // opcode 99 | 0x0300 -> CreateMobTrade
    assert!(sink.sent[0].2);
    send_auto_trade(&world, &mut sink, 1, 2);
    assert!(
        sink.sent
            .iter()
            .any(|(_, m, _)| m.len() == 196 && m[4] == (MSG_SEND_AUTO_TRADE_OPCODE as u8))
    );

    send_add_party(&world, &mut sink, 1, 2, 3);
    let last = &sink.sent.last().unwrap().1;
    assert_eq!(last.len(), 40);
    assert_eq!(i16::from_le_bytes([last[16], last[17]]), 500); // 50000 scaled to (50001/100)

    send_affect(&mut world, &mut sink, 2);
    assert_eq!(world.mobs[2].affect[0].time, 450);
    send_affect(&mut world, &mut sink, 3);
    assert_ne!(world.mobs[3].affect[0].time, 450);

    // Dark Shadowlands override inside GridMulticast
    let (cm, _) = build_create_mob(world.mobs, 1, 123_456, 0);
    let mut raw = cm.encode(MSG_CREATE_MOB_OPCODE);
    sink.sent.clear();
    let mut ds_grid = MobGrid::new(884, 1434, 33, 33);
    ds_grid.set(900, 1450, 1);
    std::mem::swap(world.mob_grid, &mut ds_grid);
    grid_multicast_pos(&mut world, &mut sink, 900, 1450, &mut raw, 0);
    std::mem::swap(world.mob_grid, &mut ds_grid);
    assert_eq!(u16::from_le_bytes([sink.sent[0].1[36], sink.sent[0].1[37]]), 3505);
    assert_eq!(u16::from_le_bytes([sink.sent[0].1[64], sink.sent[0].1[65]]), 3999);

    // Covers remaining unicast helpers & guards cleanly
    send_client_message_ok(&world, &mut sink, 1, b"MsgOk", 1, 2);
    send_client_signal(&world, &mut sink, 1, 1, 0x201);
    send_client_signal_parm(&world, &mut sink, 1, 1, 0x202, 5);
    send_client_signal_parm2(&world, &mut sink, 1, 1, 0x203, 5, 6);
    send_client_signal_parm3(&world, &mut sink, 1, 1, 0x204, 5, 6, 7);
    send_client_signal_short_parm2(&world, &mut sink, 1, 1, 0x205, 5, 6);
    send_cargo_coin(&world, &mut sink, 1);
    send_shop_list(&world, &mut sink, 1, 2, 1);
    send_war_info(&mut world, &mut sink, 1, 7);
    send_req_party(&world, &mut sink, 1, 2, 1);
    send_remove_party(&world, &mut sink, 1, 2);
    send_carry(&world, &mut sink, 1);
    send_set_hp_mp(&mut world, &mut sink, 1);
    send_hp_mode(&world, &mut sink, 1);
    send_chat(&mut world, &mut sink, 1, b"Chat");
    send_say(&mut world, &mut sink, 1, b"Say");
    send_score(&mut world, &mut sink, 2);
    send_etc(&world, &mut sink, 1);
    send_pk_info(&mut world, &mut sink, 1, 2);
    send_create_item(&world, &mut sink, 1, 1, 0);
    send_remove_mob(&world, &mut sink, 1, 2, 1, 0);
    send_item(&world, &mut sink, 1, ITEM_PLACE_EQUIP, 14, &mk(2360, 10, 0));
    send_equip(&mut world, &mut sink, 1, 0);
}

#[test]
fn grid_multicast_levelup_move_send_grid_and_mount_system() {
    for use_soa in [false, true] {
        let mut rig = TestRig::new();
        rig.mobs[1].extra.class_master = CLASS_MASTER_MORTAL;
        rig.mobs[1].mob.exp = NEXT_LEVEL[101]; // triggers segment 4 level-up!
        rig.mobs[2].extra.class_master = CLASS_MASTER_MORTAL;
        rig.mobs[2].mob.exp = NEXT_LEVEL[100] + (NEXT_LEVEL[101] - NEXT_LEVEL[100]) / 2 + 1; // seg 2
        rig.mobs[1].party_list[0] = 2;
        rig.mobs[2].leader = 1;
        rig.mobs[1000].mode = MOB_PEACE;
        rig.mobs[1000].mob.clan = 4;
        rig.mobs[1000].mob.equip[0] = mk(315, 0, 0);
        rig.mobs[1000].mob.current_score.hp = 42;
        rig.mobs[1000].summoner = 1;
        rig.mobs[1].party_list[1] = 1000;
        rig.mobs[1].mob.equip[14] = mk(2330, 10, 0); // baby mount with EF_MOUNTHP
        rig.mobs[1001].mode = MOB_EMPTY;
        rig.mob_grid.set(2107, 2107, 1001);
        rig.ground_items[1] = GroundItem {
            mode: 1,
            pos_x: 2106,
            pos_y: 2106,
            state: STATE_OPEN,
            item: mk(412, EF_SANC, 7),
            ..GroundItem::default()
        };
        rig.item_grid.set(2106, 2106, 1);
        rig.item_grid.set(2107, 2107, 2); // mode=0 -> gets pruned

        let ilist = rig.item_list.clone();
        let mut sink = RecordingSink::default();
        let mut world = rig.world(use_soa);

        let mut kill = encode_cnf_mob_kill(MSG_CNF_MOB_KILL_OPCODE, 0, 10, 0, 1000, 1, 0);
        grid_multicast_pos(&mut world, &mut sink, 2101, 2101, &mut kill, 0);
        assert_eq!(sink.circlet, vec![1]);
        assert_eq!(sink.item_level, vec![1]);

        send_grid_mob(&mut world, &mut sink, 1);
        assert_eq!(world.mob_grid.get(2107, 2107), 0);
        assert_eq!(world.item_grid.get(2107, 2107), 0);

        grid_multicast_move(&mut world, &mut sink, 1, 2125, 2125, Some(&[0u8; 24]));
        assert_eq!((world.mobs[1].target_x, world.mobs[1].target_y), (2125, 2125));
        party_grid_multicast(
            &world,
            &mut sink,
            2125,
            2125,
            &encode_standard_parm(358, 1, 10, 0),
            0,
            1,
        );

        let m_copy = world.mobs[1].mob.equip[14];
        mount_process(&mut world, &ilist, &mut sink, 1, None);
        assert!(sink.deleted.is_empty(), "None mount must return early");
        mount_process(&mut world, &ilist, &mut sink, 1, Some(&m_copy));
        assert_eq!(sink.deleted, vec![(1000, 3)]);
        assert_eq!(sink.summons, vec![(1, 10, 2330, 1)]);

        link_mount_hp(&mut world, &mut sink, 1000);
        assert_eq!(
            i16::from_le_bytes([
                world.mobs[1].mob.equip[14].effects[0].effect,
                world.mobs[1].mob.equip[14].effects[0].value,
            ]),
            42
        );

        // Adult mount unsigned feed > 127 (i.e. 200) must NOT be treated as <= 0!
        world.mobs[1].mob.equip[14] = Item {
            index: 2360,
            effects: [
                ItemEffect { effect: 50, value: 0 },
                ItemEffect::default(),
                ItemEffect { effect: 200, value: 0 },
            ],
        };
        sink.sent.clear();
        process_adult_mount(&mut world, &mut sink, 1, 60);
        assert_eq!(world.mobs[1].mob.equip[14].effects[2].effect, 0);
        assert!(sink.sent.len() >= 2, "0-crossing emits both SendEquip and SendItem");
    }
}

#[test]
fn real_game_tree_workload_slice5_scalar_equals_soa() {
    let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/linux/game-tree");
    let data = Slice5GameData::load_game_tree(&tree).expect("load Slice5GameData");
    let (d_scalar, c_scalar) = run_workload_slice5(8, 1, &data, false);
    let (d_soa, c_soa) = run_workload_slice5(8, 1, &data, true);
    assert_eq!(d_scalar, d_soa);
    assert_eq!(c_scalar, c_soa);
}

#[test]
fn coverage_boost_dispatch_mount_edges_and_cli_slice5() {
    use std::process::Command;

    // BroadcastSoA resize/oob & ItemGrid getters
    let mut small_soa = BroadcastSoA::with_capacity(2);
    let users_big = vec![UserSessionView::default(); 8];
    let mobs_big = vec![ServerMob::default(); 8];
    small_soa.sync_from_world(&users_big, &mobs_big);
    small_soa.set_pos(999, 1, 2);
    small_soa.set_clan(999, 1);

    // Move scalar & SoA with exit + enter + empty cleanup + height collisions
    for use_soa in [false, true] {
        let mut rig = TestRig::new();
        rig.mobs[1].target_x = 2096;
        rig.mobs[1].target_y = 2096;
        rig.mobs[2].target_x = 2097;
        rig.mobs[2].target_y = 2096;
        rig.mobs[3].target_x = 2132;
        rig.mobs[3].target_y = 2132;
        rig.mobs[1002].mode = MOB_EMPTY;
        rig.mob_grid = MobGrid::new(2080, 2080, 80, 80);
        rig.item_grid = ItemGrid::new(2080, 2080, 80, 80);
        rig.heights = HeightMap::new(2080, 2080, 80, 80);
        rig.mob_grid.set(2096, 2096, 999); // occupied collision at old pos
        rig.mob_grid.set(2130, 2130, 888); // occupied collision at dst pos
        rig.mob_grid.set(2097, 2096, 2);
        rig.mob_grid.set(2132, 2132, 1002); // empty mob gets pruned on enter
        rig.ground_items[1] = GroundItem {
            mode: 1,
            pos_x: 2097,
            pos_y: 2097,
            state: STATE_OPEN,
            item: mk(412, EF_SANC, 7),
            ..GroundItem::default()
        };
        rig.ground_items[2] = GroundItem {
            mode: 1,
            pos_x: 2131,
            pos_y: 2131,
            state: STATE_OPEN,
            item: mk(413, EF_SANC, 7),
            ..GroundItem::default()
        };
        rig.item_grid.set(2097, 2097, 1); // leaves view
        rig.item_grid.set(2131, 2131, 2); // enters view

        let mut sink = RecordingSink::default();
        let mut world = rig.world(use_soa);
        assert_eq!((world.item_grid.pos_x(), world.item_grid.pos_y()), (2080, 2080));
        assert_eq!((world.item_grid.width(), world.item_grid.height()), (80, 80));
        assert!(!world.item_grid.cells().is_empty());
        assert!(world.item_grid.row_slice(2080, 2080, 2090).is_some());
        assert!(world.item_grid.row_slice(0, 2080, 2090).is_none());
        grid_multicast_move(&mut world, &mut sink, 1, 2130, 2130, Some(&[0u8; 24]));

        // send_guild_list SoA long >70B line + empty members + non-reciprocal war + guild=0
        let mut rig2 = TestRig::new();
        for i in 1..=20usize {
            rig2.users[i].mode = USER_PLAY;
            rig2.users[i].sock_active = true;
            rig2.mobs[i].mob.guild = 12;
            rig2.mobs[i].mob.mob_name[..7].copy_from_slice(b"MemberX");
        }
        rig2.guild_war[12] = 13;
        let mut sink2 = RecordingSink::default();
        let mut w2 = rig2.world(use_soa);
        send_guild_list(&mut w2, &mut sink2, 1);
        assert!(sink2.sent.iter().any(|(_, m, _)| m.windows(6).any(|w| w == b"WarTo=")));
        w2.mobs[1].mob.guild = 0;
        send_guild_list(&mut w2, &mut sink2, 1);
        w2.mobs[1].mob.guild = 19;
        send_guild_list(&mut w2, &mut sink2, 1);
        send_guild_list(&mut w2, &mut sink2, 0);
    }

    // Closed-socket & guard paths in unicast, unicast_state, mount
    let mut rig = TestRig::new();
    rig.mobs[1].mob.equip[14] = mk(2360, 0, 0); // dead adult mount -> SendEquip calls SendItem
    rig.mobs[2].mob.guild = 9999; // OOB guild -> sanitized to 0
    rig.guild_war[12] = 9999;
    rig.guild_ally[12] = 9999;
    rig.mobs[3].mob.guild = 12;
    rig.users[2].trade_mode = 1;
    let ilist = rig.item_list.clone();
    let mut sink = RecordingSink {
        fail_conn: Some(1),
        ..RecordingSink::default()
    };
    let mut world = rig.world(false);
    send_equip(&mut world, &mut sink, 1, 0);
    send_etc(&world, &mut sink, 1);
    send_cargo_coin(&world, &mut sink, 1);
    send_shop_list(&world, &mut sink, 1, 2, 0);
    send_req_party(&world, &mut sink, 1, 2, 0);
    send_add_party(&world, &mut sink, 1, 2, 0);
    send_remove_party(&world, &mut sink, 1, 2);
    send_carry(&world, &mut sink, 1);
    send_set_hp_mp(&mut world, &mut sink, 1);
    send_hp_mode(&world, &mut sink, 1);
    send_auto_trade(&world, &mut sink, 1, 2);
    assert!(sink.closed.len() >= 10);

    // Out-of-bounds / guard branches
    send_war_info(&mut world, &mut sink, 2, 0);
    assert_eq!(world.mobs[2].mob.guild, 0);
    send_war_info(&mut world, &mut sink, 3, 0);
    send_auto_trade(&world, &mut sink, 0, 2);
    send_item(&world, &mut sink, 0, 0, 0, &Item::empty());
    send_score(&mut world, &mut sink, 9999);
    send_etc(&world, &mut sink, 0);
    send_cargo_coin(&world, &mut sink, 0);
    send_shop_list(&world, &mut sink, 0, 1, 0);
    send_req_party(&world, &mut sink, 0, 1, 0);
    send_add_party(&world, &mut sink, 0, 1, 0);
    send_remove_party(&world, &mut sink, 0, 1);
    send_carry(&world, &mut sink, 0);
    send_set_hp_mp(&mut world, &mut sink, 0);
    send_hp_mode(&world, &mut sink, 0);
    send_affect(&mut world, &mut sink, 0);
    send_client_message_ok(&world, &mut sink, 0, b"x", 0, 0);
    send_client_signal(&world, &mut sink, 0, 0, 0);
    send_client_signal_parm(&world, &mut sink, 0, 0, 0, 0);
    send_client_signal_parm2(&world, &mut sink, 0, 0, 0, 0, 0);
    send_client_signal_parm3(&world, &mut sink, 0, 0, 0, 0, 0, 0);
    send_client_signal_short_parm2(&world, &mut sink, 0, 0, 0, 0, 0);
    send_create_mob(&mut world, &mut sink, 0, 1, 0);
    send_create_item(&world, &mut sink, 0, 1, 0);
    send_remove_mob(&world, &mut sink, 0, 1, 0, 0);
    send_remove_item(&world, &mut sink, 0, 1, 0);
    send_pk_info(&mut world, &mut sink, 0, 1);
    world.newbie_event_server = 1;
    send_pk_info(&mut world, &mut sink, 1, 2);

    // Mount guards
    mount_process(&mut world, &ilist, &mut sink, 0, None);
    let m1 = world.mobs[1].mob.equip[14];
    mount_process(&mut world, &ilist, &mut sink, 1, Some(&mk(2330, 0, 0)));
    mount_process(&mut world, &ilist, &mut sink, 1, Some(&m1));
    link_mount_hp(&mut world, &mut sink, 1);
    link_mount_hp(&mut world, &mut sink, 1000);
    process_adult_mount(&mut world, &mut sink, 0, 10);
    process_adult_mount(&mut world, &mut sink, 2, 10);
    world.mobs[1].mob.equip[14] = Item {
        index: 2360,
        effects: [
            ItemEffect { effect: 5, value: 0 },
            ItemEffect::default(),
            ItemEffect { effect: 0, value: 0 },
        ],
    };
    process_adult_mount(&mut world, &mut sink, 1, 5);

    // CLI `--slice5` check
    let exe = env!("CARGO_BIN_EXE_tmsrv-core-cli");
    let err = Command::new(exe).arg("--slice5").output().expect("cli err");
    assert!(!err.status.success());
    let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/linux/game-tree");
    let ok = Command::new(exe)
        .args(["--slice5", "--parity"])
        .arg(&tree)
        .args(["2", "1"])
        .output()
        .expect("cli ok");
    assert!(ok.status.success());
}
