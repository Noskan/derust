//! Comprehensive integration & parity tests for TMSrv Slice 18 (`handlers/social/*.cpp`).

use std::path::Path;

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::Item;
use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL};
use tmsrv_core::dispatch::{BroadcastSoA, DispatchSink};
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::packets::send_packets::{encode_accept_party, encode_message_chat};
use tmsrv_core::packets::social_wire::{
    MSG_ACCEPT_PARTY_OPCODE, MSG_CHALLANGE_CONFIRM_OPCODE, MSG_CHALLANGE_OPCODE, MSG_GUILD_ALLY_OPCODE,
    MSG_GUILD_DISABLE_OPCODE, MSG_INVITE_GUILD_OPCODE, MSG_MESSAGE_CHAT_OPCODE, MSG_REMOVE_PARTY_OPCODE,
    MSG_REQ_CHALLANGE_OPCODE, MSG_SEND_REQ_PARTY_OPCODE, MSG_WAR_OPCODE, MsgAcceptPartyWire, MsgMessageChatWire,
    MsgSendReqPartyWire, MsgStandardParm2Wire, MsgStandardParmWire,
};
use tmsrv_core::systems::session_state::{SessionContext, SessionRuntimeState, SessionSink};
use tmsrv_core::systems::social_chat::exec_msg_message_chat;
use tmsrv_core::systems::social_guild::{
    exec_msg_challange, exec_msg_challange_confirm, exec_msg_guild_ally, exec_msg_invite_guild, exec_msg_war,
};
use tmsrv_core::systems::social_party::{exec_msg_accept_party, exec_msg_remove_party, exec_msg_send_req_party};
use tmsrv_core::systems::social_soa::SocialSoA;
use tmsrv_core::systems::social_state::{SocialContext, SocialHandlerSink, SocialRuntimeState};
use tmsrv_core::systems::world_event_state::{WorldEventContext, WorldEventSink, WorldEventState, WorldEventTime};
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::mob_killed_tables::PistaRoom;
use tmsrv_core::tables::spell::SpellTable;
use tmsrv_core::tables::{MAX_CARRY, MAX_GUILDZONE, MAX_PARTY, MAX_SERVER, MAX_USER, MOB_PEACE, MOB_USER, USER_PLAY};
use tmsrv_core::workload_slice18::{Slice18GameData, run_workload_slice18};
use tmsrv_core::world::grid::MobGrid;
use tmsrv_core::world::item_grid::ItemGrid;
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

#[derive(Default)]
struct TestSocialSink {
    packets: Vec<(usize, Vec<u8>)>,
    db_packets: Vec<Vec<u8>>,
    user_logs: Vec<(String, String, u32)>,
    chat_logs: Vec<(String, String, u32)>,
    crack_logs: Vec<(usize, String)>,
    write_guild_calls: usize,
}

impl DispatchSink for TestSocialSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], _: bool) -> bool {
        self.packets.push((conn, msg.to_vec()));
        true
    }
    fn on_close_user(&mut self, _: usize) {}
    fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
    fn on_set_req_hp(&mut self, _: &mut [UserSessionView], _: &[ServerMob], _: usize) {}
    fn on_set_req_mp(&mut self, _: &mut [UserSessionView], _: &[ServerMob], _: usize) {}
    fn on_set_circlet_sub_god(&mut self, _: usize) {}
    fn on_do_item_level(&mut self, _: usize) {}
    fn on_delete_mob(&mut self, _: usize, _: i32) {}
    fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
}

impl WorldEventSink for TestSocialSink {
    fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
    fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
    fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
    fn on_update_world_item(&mut self, _: &mut [GroundItem], _: usize, _: i32, _: &mut i32) -> i32 {
        0
    }
    fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 {
        0
    }
    fn on_db_send_packet(&mut self, msg: &[u8]) {
        self.db_packets.push(msg.to_vec());
    }
    fn on_user_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.user_logs.push((msg.to_owned(), tag.to_owned(), ip));
    }
    fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
    fn on_write_challanger(&mut self) {}
    fn on_write_guild(&mut self) {
        self.write_guild_calls += 1;
    }
    fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
    fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
}

impl SessionSink for TestSocialSink {
    fn on_crack_log(&mut self, conn: usize, msg: &str) {
        self.crack_logs.push((conn, msg.to_owned()));
    }
    fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 {
        1
    }
    fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool {
        true
    }
    fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
    fn on_close_socket(&mut self, _: usize) {}
    fn on_flush_socket(&mut self, _: usize) {}
}

impl SocialHandlerSink for TestSocialSink {
    fn on_chat_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.chat_logs.push((msg.to_owned(), tag.to_owned(), ip));
    }
}

struct TestRig {
    mobs: Vec<ServerMob>,
    users: Vec<UserSessionView>,
    ground_items: Vec<GroundItem>,
    mob_grid: MobGrid,
    item_grid: ItemGrid,
    heights: HeightMap,
    items: ItemList,
    lang: LanguageTable,
    guild_names: GuildNameTable,
    rejects: TmRejects,
    guild_info: Vec<GuildInfo>,
    guild_war: Vec<u16>,
    guild_ally: Vec<u16>,
    pista: [PistaRoom; 7],
    charged_guild_list: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    ws: WorldEventState,
    broadcast_soa: Option<BroadcastSoA>,
    social_soa: Option<SocialSoA>,
    rng: W2Rng,
    attr: AttributeMap,
    spells: SpellTable,
    session_state: SessionRuntimeState,
    social_state: SocialRuntimeState,
    sink: TestSocialSink,
}

impl TestRig {
    fn new(use_soa: bool) -> Self {
        let lang = LanguageTable::from_txt_bytes(
            b"24 NN_Only_Guild_Master_Can\tOnly guild master\n\
              57 SS_Champion_And_Challanger\t%s vs %s\n\
              58 SN_No_Challanger\tNo chall for %s\n\
              86 NN_You_Have_No_Space_To_Trade\tNo space\n\
              91 NN_Not_Connected\tNot connected\n\
              119 NN_Other_Partys_Member\tOther party member\n\
              120 NN_Have_Own_Party_Already\tHave own party\n\
              121 NN_Dropped_Current_Party_First\tDrop party first\n\
              122 NN_Partys_Full\tParty full\n\
              168 NN_Guild_Tax_0_TO_30\tTax 0..30\n\
              169 DD_Set_Guild_Tax\tTax %d %d\n\
              174 NN_Only_Once_Per_Day\tOnce per day\n\
              187 DS_S_Challanged\tBid %d %s\n\
              215 NN_Party_Level_Limit\tParty level limit\n\
              273 NN_Cant_get_more_than_2G\tCant >2G\n\
              353 NN_No_Speak\tMuted\n\
              390 NN_NotEquip_Saturday\tSunday ban\n\
              414 I64D_TOWN_TAX\tTown tax %lld\n\
              417 NN_GIVE_TOWN_TAX\tTax collected\n\
              422 SN_JOINGUILD\tJoined %s\n\
              526 NN_ONLYTRADE\tOnlyTrade\n",
        );
        let mut rig = Self {
            mobs: vec![ServerMob::default(); MAX_USER + 32],
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: Vec::new(),
            mob_grid: MobGrid::new(0, 0, 4096, 4096),
            item_grid: ItemGrid::new(0, 0, 4096, 4096),
            heights: HeightMap::new(0, 0, 64, 64),
            items: ItemList::new(),
            lang,
            guild_names: GuildNameTable::new(),
            rejects: TmRejects::default(),
            guild_info: vec![GuildInfo::default(); 65536],
            guild_war: vec![0; 65536],
            guild_ally: vec![0; 65536],
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            ws: WorldEventState::default(),
            broadcast_soa: use_soa.then(|| BroadcastSoA::with_capacity(MAX_USER)),
            social_soa: use_soa.then(SocialSoA::new),
            rng: W2Rng::new(42),
            attr: AttributeMap::new(),
            spells: SpellTable::default(),
            session_state: SessionRuntimeState::default(),
            social_state: SocialRuntimeState::default(),
            sink: TestSocialSink::default(),
        };
        rig.guild_names.set_server_guild_name(0, 0, 10, b"Alpha");
        rig.guild_names.set_server_guild_name(0, 0, 11, b"Beta");
        rig.ws.guild_zones[0].charge_guild = 10;
        for c in 1..=20 {
            rig.users[c].mode = USER_PLAY;
            rig.users[c].sock_active = true;
            rig.users[c].sock_fd = 10 + c as i32;
            rig.users[c].ip = 0x7f00_0000 + c as u32;
            rig.users[c].account_name[..4].copy_from_slice(format!("AC{c:02}").as_bytes());
            rig.mobs[c].mode = MOB_USER;
            rig.mobs[c].target_x = 2100 + c as i32;
            rig.mobs[c].target_y = 2100;
            rig.mob_grid.set(2100 + c as i32, 2100, c as u16);
            rig.mobs[c].mob.mob_name[..4].copy_from_slice(format!("PL{c:02}").as_bytes());
            rig.mobs[c].extra.class_master = CLASS_MASTER_MORTAL;
            rig.mobs[c].mob.base_score.level = 100;
            rig.mobs[c].mob.current_score.level = 100;
            rig.mobs[c].mob.current_score.hp = 1000;
            rig.mobs[c].mob.current_score.max_hp = 1000;
            rig.mobs[c].mob.clan = 7;
            rig.mobs[c].mob.coin = 500_000_000;
            rig.mobs[c].extra.citizen = 1;
        }
        let npc = MAX_USER + 10;
        rig.mobs[npc].mode = MOB_PEACE;
        rig.mobs[npc].target_x = 2105;
        rig.mobs[npc].target_y = 2105;
        rig.mobs[npc].mob.base_score.level = 0;
        rig.mobs[npc].mob.merchant = 6;
        rig.mobs[npc].mob.exp = 500_000_000;
        if use_soa {
            rig.sync_soa();
        }
        rig
    }

    fn sync_soa(&mut self) {
        if let Some(b) = self.broadcast_soa.as_mut() {
            b.active_play_ids.clear();
            for c in 1..=20 {
                b.update_slot(c, &self.users[c], &self.mobs[c]);
            }
        }
        if let Some(s) = self.social_soa.as_mut() {
            s.sync_from_world(&self.mobs[..=20], &self.ws.guild_zones);
        }
    }

    fn run<R>(&mut self, use_soa: bool, f: impl FnOnce(&mut SocialContext<'_, '_, '_>, &mut TestSocialSink) -> R) -> R {
        let mut world = WorldEventContext {
            mobs: &mut self.mobs,
            users: &mut self.users,
            ground_items: &mut self.ground_items,
            mob_grid: &mut self.mob_grid,
            item_grid: &mut self.item_grid,
            heights: &self.heights,
            item_list: &self.items,
            lang: &self.lang,
            guild_names: &mut self.guild_names,
            rejects: &mut self.rejects,
            guild_info: &mut self.guild_info,
            guild_war: &mut self.guild_war,
            guild_ally: &mut self.guild_ally,
            pista: &mut self.pista,
            charged_guild_list: &self.charged_guild_list,
            tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
            state: &mut self.ws,
            broadcast_soa: self.broadcast_soa.as_mut(),
            event_soa: None,
            rng: &mut self.rng,
            use_soa,
        };
        let mut sess = SessionContext {
            world: &mut world,
            attr: &self.attr,
            spells: &self.spells,
            session: &mut self.session_state,
            soa: None,
        };
        let mut ctx = SocialContext {
            sess: &mut sess,
            state: &mut self.social_state,
            social_soa: if use_soa { self.social_soa.as_mut() } else { None },
        };
        f(&mut ctx, &mut self.sink)
    }
}

fn msg_text(raw: &[u8]) -> String {
    let slice = &raw[12..];
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).into_owned()
}

fn packet_op(raw: &[u8]) -> i16 {
    i16::from_le_bytes([raw[4], raw[5]])
}

#[test]
fn social_wire_codecs_and_soa_edge_cases() {
    assert!(MsgStandardParmWire::decode(&[0u8; 15]).is_none());
    assert!(MsgStandardParm2Wire::decode(&[0u8; 19]).is_none());
    assert!(MsgAcceptPartyWire::decode(&[0u8; 31]).is_none());
    assert!(MsgSendReqPartyWire::decode(&[0u8; 43]).is_none());
    assert!(MsgMessageChatWire::decode(&[0u8; 139]).is_none());

    let mut raw_ap = encode_accept_party(MSG_ACCEPT_PARTY_OPCODE, 7, 5, &[b'X'; 16]);
    raw_ap[29] = b'Z';
    let ap = MsgAcceptPartyWire::decode(&raw_ap).unwrap();
    assert_eq!(ap.leader_id, 5);
    assert_eq!(ap.mob_name[15], 0);

    let rq = MsgSendReqPartyWire::encode(MSG_SEND_REQ_PARTY_OPCODE, 3, 99, 3, b"LeaderOne", 9);
    let rqd = MsgSendReqPartyWire::decode(&rq).unwrap();
    assert_eq!(rqd.party_id, 3);
    assert_eq!(rqd.target_id, 9);

    let mut mc = encode_message_chat(MSG_MESSAGE_CHAT_OPCODE, 2, 0, b"hi");
    mc[138] = b'A';
    mc[139] = b'B';
    let mcd = MsgMessageChatWire::decode(&mc).unwrap();
    assert_eq!(&mcd.text[126..128], &[0, 0]);

    let mut soa = SocialSoA::default();
    let mut carry = [Item::empty(); MAX_CARRY];
    soa.sync_party_mask(MAX_USER + 5, &[0; MAX_PARTY]);
    soa.sync_carry_mask(MAX_USER + 5, &carry);
    soa.update_carry_slot(MAX_USER + 5, 0, 4011);
    soa.sync_carry_mask(1, &carry);
    assert_eq!(soa.first_free_carry_usable(1, &carry), 0);
    for (slot, it) in carry.iter_mut().enumerate().take(30) {
        it.index = 100;
        soa.update_carry_slot(1, slot, 100);
    }
    assert_eq!(soa.first_free_carry_usable(1, &carry), 60);
    carry[60].index = 3467;
    assert_eq!(soa.first_free_carry_usable(1, &carry), 30);
    for (slot, it) in carry.iter_mut().enumerate().take(45).skip(30) {
        it.index = 100;
        soa.update_carry_slot(1, slot, 100);
    }
    carry[61].index = 3467;
    assert_eq!(soa.first_free_carry_usable(1, &carry), 45);
    for (slot, it) in carry.iter_mut().enumerate().take(60).skip(45) {
        it.index = 100;
        soa.update_carry_slot(1, slot, 100);
    }
    soa.update_carry_slot(1, 5, 0);
    assert_eq!(soa.first_free_carry_usable(1, &carry), 5);

    soa.update_mob_pos(0, 10, 10, true);
    soa.update_mob_pos(1, 950, 1450, true);
    soa.update_mob_pos(2, 951, 1450, true);
    soa.update_mob_pos(1, 952, 1450, false);
    assert_eq!(soa.active_mob_ids, vec![2]);
    let mut big_soa = SocialSoA::new();
    for id in 1..=65 {
        big_soa.update_mob_pos(id, 100, 100, true);
    }
    let mobs_small = vec![ServerMob::default(); 70];
    let grid_small = MobGrid::new(0, 0, 16, 16);
    let mut sink = TestSocialSink::default();
    let mut dummy = [0u8; 232];
    assert!(!big_soa.multicast_aoi_in_order(&mobs_small, &grid_small, &mut sink, (100, 100), &mut dummy, 0));
}

#[test]
fn party_request_accept_remove_and_guards() {
    for &use_soa in &[false, true] {
        let mut rig = TestRig::new(use_soa);

        // OOB & short guards
        rig.run(use_soa, |ctx, sink| {
            exec_msg_send_req_party(ctx, sink, 0, &[0u8; 44]);
            exec_msg_send_req_party(ctx, sink, 1, &[0u8; 10]);
            exec_msg_accept_party(ctx, sink, 0, &[0u8; 32]);
            exec_msg_accept_party(ctx, sink, 1, &[0u8; 10]);
            exec_msg_remove_party(ctx, sink, 0, &[0u8; 16]);
            exec_msg_remove_party(ctx, sink, 1, &[0u8; 10]);
        });

        // Wrong party_id & target OOB & offline & leader & only_trade & has own party & level limit
        let bad_pid = MsgSendReqPartyWire::encode(MSG_SEND_REQ_PARTY_OPCODE, 1, 0, 2, b"PL01", 3);
        rig.run(use_soa, |ctx, sink| exec_msg_send_req_party(ctx, sink, 1, &bad_pid));
        assert!(
            rig.sink
                .user_logs
                .last()
                .unwrap()
                .0
                .contains("REQParty leader out of range")
        );

        let bad_tgt = MsgSendReqPartyWire::encode(MSG_SEND_REQ_PARTY_OPCODE, 1, 0, 1, b"PL01", 0);
        rig.run(use_soa, |ctx, sink| exec_msg_send_req_party(ctx, sink, 1, &bad_tgt));
        assert!(
            rig.sink
                .user_logs
                .last()
                .unwrap()
                .0
                .contains("REQParty target out of range")
        );

        rig.users[3].mode = 0;
        let req3 = MsgSendReqPartyWire::encode(MSG_SEND_REQ_PARTY_OPCODE, 1, 0, 1, b"PL01", 3);
        rig.run(use_soa, |ctx, sink| exec_msg_send_req_party(ctx, sink, 1, &req3));
        assert_eq!(msg_text(&rig.sink.packets.last().unwrap().1), "Not connected");
        rig.users[3].mode = USER_PLAY;

        rig.mobs[3].leader = 4;
        rig.run(use_soa, |ctx, sink| exec_msg_send_req_party(ctx, sink, 1, &req3));
        assert_eq!(msg_text(&rig.sink.packets.last().unwrap().1), "Other party member");
        rig.mobs[3].leader = 0;

        rig.users[1].only_trade = 1;
        rig.run(use_soa, |ctx, sink| exec_msg_send_req_party(ctx, sink, 1, &req3));
        assert_eq!(msg_text(&rig.sink.packets.last().unwrap().1), "OnlyTrade");
        rig.users[1].only_trade = 0;

        rig.mobs[3].party_list[0] = 5;
        if use_soa {
            rig.sync_soa();
        }
        rig.run(use_soa, |ctx, sink| exec_msg_send_req_party(ctx, sink, 1, &req3));
        assert_eq!(msg_text(&rig.sink.packets.last().unwrap().1), "Have own party");
        rig.mobs[3].party_list[0] = 0;

        rig.mobs[1].extra.class_master = CLASS_MASTER_ARCH;
        rig.mobs[3].mob.base_score.level = 300;
        if use_soa {
            rig.sync_soa();
        }
        rig.run(use_soa, |ctx, sink| exec_msg_send_req_party(ctx, sink, 1, &req3));
        assert_eq!(msg_text(&rig.sink.packets.last().unwrap().1), "Party level limit");
        rig.mobs[1].extra.class_master = CLASS_MASTER_MORTAL;
        rig.mobs[3].mob.base_score.level = 100;

        // BR arena suppression
        rig.ws.br_state = 1;
        rig.ws.br_item = 1;
        rig.mobs[1].target_x = 2620;
        rig.mobs[1].target_y = 1720;
        rig.run(use_soa, |ctx, sink| exec_msg_send_req_party(ctx, sink, 1, &req3));
        assert_eq!(rig.mobs[3].last_req_party, 0);
        rig.ws.br_state = 0;
        rig.mobs[1].target_x = 2101;
        rig.mobs[1].target_y = 2100;

        // Valid req -> wrong MobName / no req PARTYHACK / only_trade / BR arena / full party
        rig.run(use_soa, |ctx, sink| exec_msg_send_req_party(ctx, sink, 1, &req3));
        assert_eq!(rig.mobs[3].last_req_party, 1);

        let wrong_name = encode_accept_party(MSG_ACCEPT_PARTY_OPCODE, 0, 1, b"Wrong");
        rig.run(use_soa, |ctx, sink| exec_msg_accept_party(ctx, sink, 3, &wrong_name));
        assert_eq!(msg_text(&rig.sink.packets.last().unwrap().1), "Not connected");

        let no_req = encode_accept_party(MSG_ACCEPT_PARTY_OPCODE, 0, 1, b"PL01");
        rig.run(use_soa, |ctx, sink| exec_msg_accept_party(ctx, sink, 4, &no_req));
        assert!(rig.sink.crack_logs.iter().any(|&(c, ref s)| c == 4 && s == "PARTYHACK"));

        // Accept first, second, third members + remove unknown falls back to self + remove target
        let p1_name = rig.mobs[1].mob.mob_name;
        for m in 2..=4 {
            let rq = MsgSendReqPartyWire::encode(MSG_SEND_REQ_PARTY_OPCODE, 1, 0, 1, &p1_name, m as i32);
            rig.run(use_soa, |ctx, sink| exec_msg_send_req_party(ctx, sink, 1, &rq));
            let ac = encode_accept_party(MSG_ACCEPT_PARTY_OPCODE, 0, 1, &p1_name);
            rig.run(use_soa, |ctx, sink| exec_msg_accept_party(ctx, sink, m, &ac));
            assert_eq!(rig.mobs[m].leader, 1);
        }
        // Leader trying to request while has party? Leader=0 holds party_list
        // Member 2 trying SendReqParty fails with Dropped_Current_Party_First
        let mem_req = MsgSendReqPartyWire::encode(MSG_SEND_REQ_PARTY_OPCODE, 2, 0, 2, b"PL02", 5);
        rig.run(use_soa, |ctx, sink| exec_msg_send_req_party(ctx, sink, 2, &mem_req));
        assert_eq!(msg_text(&rig.sink.packets.last().unwrap().1), "Drop party first");

        // Accept with leader OOB
        let bad_ldr_ac = encode_accept_party(MSG_ACCEPT_PARTY_OPCODE, 0, 0, &p1_name);
        rig.run(use_soa, |ctx, sink| exec_msg_accept_party(ctx, sink, 5, &bad_ldr_ac));
        assert!(
            rig.sink
                .user_logs
                .last()
                .unwrap()
                .0
                .contains("CNFParty leader out of range")
        );

        // AcceptParty with Party Full
        rig.mobs[6].last_req_party = 7;
        let p7_name = rig.mobs[7].mob.mob_name;
        rig.mobs[7].party_list = [10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 8];
        if use_soa {
            rig.sync_soa();
        }
        let ac7 = encode_accept_party(MSG_ACCEPT_PARTY_OPCODE, 0, 7, &p7_name);
        rig.run(use_soa, |ctx, sink| exec_msg_accept_party(ctx, sink, 6, &ac7));
        assert_eq!(msg_text(&rig.sink.packets.last().unwrap().1), "Party full");

        // AcceptParty max_clevel+1 vs max_clevel boundary
        rig.mobs[9].extra.class_master = CLASS_MASTER_CELESTIAL;
        rig.mobs[9].mob.base_score.level = 100;
        rig.mobs[8].extra.class_master = CLASS_MASTER_MORTAL;
        rig.mobs[8].mob.base_score.level = 100;
        rig.mobs[8].last_req_party = 9;
        let p9_name = rig.mobs[9].mob.mob_name;
        let ac9 = encode_accept_party(MSG_ACCEPT_PARTY_OPCODE, 0, 9, &p9_name);
        rig.run(use_soa, |ctx, sink| exec_msg_accept_party(ctx, sink, 8, &ac9));
        assert_eq!(msg_text(&rig.sink.packets.last().unwrap().1), "Party level limit");

        // Remove member & leader kicking member & OOB fallback
        let rm_unk = MsgStandardParmWire::encode(MSG_REMOVE_PARTY_OPCODE, 1, 0, 9999);
        rig.run(use_soa, |ctx, sink| exec_msg_remove_party(ctx, sink, 1, &rm_unk));
        // Removed self (leader 1) -> all party_list cleared
        assert!(rig.mobs[1].party_list.iter().all(|&x| x == 0));

        // Rebuild quick party for RemoveParty member branch & kick branch
        rig.mobs[12].party_list[0] = 13;
        rig.mobs[13].leader = 12;
        if use_soa {
            rig.sync_soa();
        }
        let rm_self = MsgStandardParmWire::encode(MSG_REMOVE_PARTY_OPCODE, 13, 0, 12);
        rig.run(use_soa, |ctx, sink| exec_msg_remove_party(ctx, sink, 13, &rm_self));
        assert_eq!(rig.mobs[13].leader, 0);
    }
}

#[test]
fn guild_challange_ally_war_and_invite() {
    for &use_soa in &[false, true] {
        let mut rig = TestRig::new(use_soa);
        let npc = MAX_USER + 10;

        // OOB / short guards
        rig.run(use_soa, |ctx, sink| {
            exec_msg_challange(ctx, sink, 0, &[0u8; 16]);
            exec_msg_challange(ctx, sink, 1, &[0u8; 8]);
            exec_msg_challange_confirm(ctx, sink, 0, &[0u8; 20]);
            exec_msg_challange_confirm(ctx, sink, 1, &[0u8; 8]);
            exec_msg_guild_ally(ctx, sink, 0, &[0u8; 20]);
            exec_msg_war(ctx, sink, 1, &[0u8; 8]);
            exec_msg_invite_guild(ctx, sink, 0, &[0u8; 20]);
            exec_msg_invite_guild(ctx, sink, 1, &[0u8; 8]);
        });

        // Challange WeekMode 0..=3 with and without challenger, WeekMode 4 (gold, >2G, coins, non-owner), WeekMode 5
        rig.ws.week_mode = 1;
        let ch = MsgStandardParmWire::encode(MSG_CHALLANGE_OPCODE, 1, 0, npc as i32);
        rig.run(use_soa, |ctx, sink| exec_msg_challange(ctx, sink, 1, &ch));
        assert_eq!(msg_text(&rig.sink.packets.last().unwrap().1), "No chall for Alpha");

        rig.ws.guild_zones[0].challange_guild = 11;
        rig.ws.challanger_money[0] = 350;
        rig.run(use_soa, |ctx, sink| exec_msg_challange(ctx, sink, 1, &ch));
        assert_eq!(msg_text(&rig.sink.packets.last().unwrap().1), "Alpha vs Beta");

        rig.ws.week_mode = 4;
        rig.mobs[1].mob.guild = 10;
        rig.mobs[1].mob.guild_level = 9;
        // >2G guard
        rig.mobs[1].mob.coin = 1_900_000_000;
        rig.mobs[npc].mob.exp = 500_000_000;
        rig.run(use_soa, |ctx, sink| exec_msg_challange(ctx, sink, 1, &ch));
        assert_eq!(msg_text(&rig.sink.packets.last().unwrap().1), "Cant >2G");

        // < 1B gold payout
        rig.mobs[1].mob.coin = 100;
        rig.run(use_soa, |ctx, sink| exec_msg_challange(ctx, sink, 1, &ch));
        assert_eq!(rig.mobs[1].mob.coin, 500_000_100);
        assert_eq!(rig.mobs[npc].mob.exp, 0);

        // exp <= 0 town tax message
        rig.mobs[npc].mob.exp = 0;
        rig.run(use_soa, |ctx, sink| exec_msg_challange(ctx, sink, 1, &ch));
        assert_eq!(msg_text(&rig.sink.packets.last().unwrap().1), "Town tax 0");

        // >= 1B coin items (2x 4011) + full bag abort branch
        rig.mobs[npc].mob.exp = 2_100_000_000;
        rig.run(use_soa, |ctx, sink| exec_msg_challange(ctx, sink, 1, &ch));
        assert_eq!(rig.mobs[npc].mob.exp, 100_000_000);
        assert_eq!(rig.mobs[1].mob.carry[0].index, 4011);
        assert_eq!(rig.mobs[1].mob.carry[1].index, 4011);

        // Non-owner WeekMode 4 -> say tax
        rig.mobs[1].mob.guild = 11;
        rig.run(use_soa, |ctx, sink| exec_msg_challange(ctx, sink, 1, &ch));
        assert_eq!(msg_text(&rig.sink.packets.last().unwrap().1), "Town tax 100000000");

        // Full carry bag aborts >= 1B coin collection
        rig.mobs[1].mob.guild = 10;
        rig.mobs[npc].mob.exp = 2_100_000_000;
        for it in rig.mobs[1].mob.carry.iter_mut().take(30) {
            it.index = 100;
        }
        if use_soa {
            rig.sync_soa();
        }
        rig.run(use_soa, |ctx, sink| exec_msg_challange(ctx, sink, 1, &ch));
        assert_eq!(msg_text(&rig.sink.packets.last().unwrap().1), "No space");

        // WeekMode 5
        rig.ws.week_mode = 5;
        rig.run(use_soa, |ctx, sink| exec_msg_challange(ctx, sink, 1, &ch));
        assert_eq!(packet_op(&rig.sink.packets.last().unwrap().1), MSG_REQ_CHALLANGE_OPCODE);

        // ChallangeConfirm (guild 11 challenges zone 0 owned by 10)
        rig.mobs[1].mob.guild = 11;
        rig.guild_info[11].fame = 200;
        let cc = MsgStandardParm2Wire::encode(MSG_CHALLANGE_CONFIRM_OPCODE, 1, 0, npc as i32, 0);
        rig.run(use_soa, |ctx, sink| exec_msg_challange_confirm(ctx, sink, 1, &cc));
        assert_eq!(rig.guild_info[11].fame, 100);
        rig.mobs[1].mob.guild = 10;

        // GuildAlly & War
        let ga = MsgStandardParm2Wire::encode(MSG_GUILD_ALLY_OPCODE, 1, 0, 10, 11);
        let gw = MsgStandardParm2Wire::encode(MSG_WAR_OPCODE, 1, 0, 10, 11);
        rig.run(use_soa, |ctx, sink| {
            exec_msg_guild_ally(ctx, sink, 1, &ga);
            exec_msg_war(ctx, sink, 1, &gw);
        });
        assert_eq!(rig.sink.db_packets.len(), 3); // challange + ally + war

        // InviteGuild: Sunday rejection & regular invite
        rig.social_state.cfg.wday = 0;
        let ig = MsgStandardParm2Wire::encode(MSG_INVITE_GUILD_OPCODE, 1, 0, 2, 1);
        rig.run(use_soa, |ctx, sink| exec_msg_invite_guild(ctx, sink, 1, &ig));
        assert_eq!(msg_text(&rig.sink.packets.last().unwrap().1), "Sunday ban");

        rig.social_state.cfg.wday = 1;
        rig.mobs[1].mob.coin = 150_000_000;
        rig.run(use_soa, |ctx, sink| exec_msg_invite_guild(ctx, sink, 1, &ig));
        assert_eq!(rig.mobs[2].mob.guild, 10);
        assert_eq!(rig.mobs[1].mob.coin, 50_000_000);
        assert_eq!(rig.sink.user_logs.last().unwrap().1, "PL01");
    }
}

#[test]
fn chat_commands_guildtax_toggles_br_mask_and_mute() {
    for &use_soa in &[false, true] {
        let mut rig = TestRig::new(use_soa);
        rig.mobs[1].mob.guild = 10;
        rig.mobs[1].mob.guild_level = 9;
        if use_soa {
            rig.sync_soa();
        }

        // OOB / short / non-play guards
        rig.users[2].mode = 0;
        let hi = encode_message_chat(MSG_MESSAGE_CHAT_OPCODE, 2, 0, b"hi");
        rig.run(use_soa, |ctx, sink| {
            exec_msg_message_chat(ctx, sink, 0, &hi);
            exec_msg_message_chat(ctx, sink, 1, &[0u8; 10]);
            exec_msg_message_chat(ctx, sink, 2, &hi);
        });

        for cmd in [
            b"guildoff".as_slice(),
            b"guildon",
            b"guild",
            b"whisper",
            b"whisper",
            b"partychat",
            b"partychat",
            b"kingdomchat",
            b"kingdomchat",
            b"guildchat",
            b"guildchat",
            b"chatting",
            b"chatting",
        ] {
            let pkt = encode_message_chat(MSG_MESSAGE_CHAT_OPCODE, 1, 0, cmd);
            rig.run(use_soa, |ctx, sink| exec_msg_message_chat(ctx, sink, 1, &pkt));
        }
        assert!(
            rig.sink
                .packets
                .iter()
                .any(|p| packet_op(&p.1) == MSG_GUILD_DISABLE_OPCODE)
        );

        // guildtax: bad ("abc"), out-of-range ("35"), valid ("0"), repeat same day
        for (txt, expected) in [
            ("guildtax abc", "Tax 0..30"),
            ("guildtax 35", "Tax 0..30"),
            ("guildtax 0", "Tax 0 0"),
            ("guildtax 15", "Once per day"),
        ] {
            let pkt = encode_message_chat(MSG_MESSAGE_CHAT_OPCODE, 1, 0, txt.as_bytes());
            rig.run(use_soa, |ctx, sink| exec_msg_message_chat(ctx, sink, 1, &pkt));
            assert_eq!(msg_text(&rig.sink.packets.last().unwrap().1), expected);
        }
        assert_eq!(rig.sink.write_guild_calls, 1);

        // Mute & BR mask
        rig.social_state.mute_chat[1] = 1;
        let chat = encode_message_chat(MSG_MESSAGE_CHAT_OPCODE, 1, 0, b"SecretHello");
        rig.run(use_soa, |ctx, sink| exec_msg_message_chat(ctx, sink, 1, &chat));
        assert_eq!(msg_text(&rig.sink.packets.last().unwrap().1), "Muted");

        rig.social_state.mute_chat[1] = 0;
        rig.ws.br_state = 1;
        rig.ws.br_item = 1;
        rig.mob_grid.set(rig.mobs[1].target_x, rig.mobs[1].target_y, 0);
        rig.mobs[1].target_x = 950;
        rig.mobs[1].target_y = 1450;
        rig.mob_grid.set(950, 1450, 1);
        rig.mob_grid.set(951, 1450, 2);
        rig.mobs[2].target_x = 951;
        rig.mobs[2].target_y = 1450;
        if use_soa {
            rig.sync_soa();
        }
        rig.run(use_soa, |ctx, sink| exec_msg_message_chat(ctx, sink, 1, &chat));
        assert_eq!(rig.sink.chat_logs.last().unwrap().0, "chat, PL01 : ??????Hello");
    }
}

#[test]
fn real_game_tree_workload_slice18_scalar_equals_soa() {
    let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/linux/game-tree");
    let data = Slice18GameData::load_game_tree(&tree).expect("game-tree present");
    let (ds, cs) = run_workload_slice18(&data, 8, 1, false);
    let (da, ca) = run_workload_slice18(&data, 8, 1, true);
    assert_eq!(ds, da);
    assert_eq!(cs, ca);
}
