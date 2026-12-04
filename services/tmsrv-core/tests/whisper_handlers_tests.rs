//! Comprehensive integration & parity tests for TMSrv Slice 19 (`handlers/social/_MSG_MessageWhisper.cpp`).

use std::path::Path;

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::Item;
use dbsrv_core::protocol::{CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL};
use tmsrv_core::dispatch::{BroadcastSoA, DispatchSink};
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::packets::builders::build_create_mob;
use tmsrv_core::packets::whisper_wire::{
    CHAT_LENGTH, MAX_PIN_LENGTH, MSG_DB_ACTIVATE_PIN_CODE_OPCODE, MSG_DB_ACTIVATE_PIN_CODE_SIZE,
    MSG_DB_BUG_REPORT_OPCODE, MSG_DB_BUG_REPORT_SIZE, MSG_DB_NOTICE_OPCODE, MSG_DB_NOTICE_SIZE,
    MSG_DB_PRIMARY_ACCOUNT_OPCODE, MSG_DB_PRIMARY_ACCOUNT_SIZE, MSG_DB_SERVER_CHANGE_OPCODE, MSG_DB_SERVER_CHANGE_SIZE,
    MSG_GUILD_ALLY_OPCODE, MSG_GUILD_INFO_OPCODE, MSG_MAGIC_TRUMPET_OPCODE, MSG_MAGIC_TRUMPET_SIZE,
    MSG_MESSAGE_WHISPER_SIZE, MSG_PK_INFO_OPCODE, MSG_WAR_OPCODE, MsgMessageWhisperWire,
};
use tmsrv_core::systems::session_state::{SessionContext, SessionRuntimeState, SessionSink, SessionSoA};
use tmsrv_core::systems::social_state::SocialHandlerSink;
use tmsrv_core::systems::whisper_chat::exec_msg_message_whisper;
use tmsrv_core::systems::whisper_soa::WhisperSoA;
use tmsrv_core::systems::whisper_state::{
    WhisperConfig, WhisperContext, WhisperLocalTime, WhisperRuntimeState, WhisperSink,
};
use tmsrv_core::systems::world_event_state::{WorldEventContext, WorldEventSink, WorldEventState, WorldEventTime};
use tmsrv_core::tables::effects::EF_AMOUNT;
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::mob_killed_tables::PistaRoom;
use tmsrv_core::tables::spell::SpellTable;
use tmsrv_core::tables::{
    MAX_GUILDZONE, MAX_SERVER, MAX_USER, MOB_USER, MSG_CNF_MOB_KILL_OPCODE, MSG_CREATE_MOB_OPCODE,
    MSG_CREATE_MOB_TRADE_OPCODE, NAME_LENGTH, USER_PLAY,
};
use tmsrv_core::workload_slice19::{Slice19GameData, run_workload_slice19};
use tmsrv_core::world::grid::MobGrid;
use tmsrv_core::world::item_grid::ItemGrid;
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

#[derive(Default)]
struct TestWhisperSink {
    packets: Vec<(usize, Vec<u8>)>,
    db_packets: Vec<Vec<u8>>,
    user_logs: Vec<(String, String, u32)>,
    chat_logs: Vec<(String, String, u32)>,
    teleports: Vec<(usize, i32, i32)>,
    summons: Vec<(usize, i32, i32)>,
    imple_calls: Vec<(usize, i32, String)>,
    metrics: Vec<(usize, f64)>,
    write_guild_calls: usize,
    db_connected: bool,
    allow_guild_append: bool,
    appended_guilds: Vec<(i32, i32, i32, Vec<u8>)>,
}

impl TestWhisperSink {
    fn new() -> Self {
        Self {
            db_connected: true,
            allow_guild_append: true,
            ..Default::default()
        }
    }
}

impl DispatchSink for TestWhisperSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], _: bool) -> bool {
        self.packets.push((conn, msg.to_vec()));
        true
    }
    fn on_close_user(&mut self, _: usize) {}
    fn on_do_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.teleports.push((mob, x, y));
    }
    fn on_set_req_hp(&mut self, _: &mut [UserSessionView], _: &[ServerMob], _: usize) {}
    fn on_set_req_mp(&mut self, _: &mut [UserSessionView], _: &[ServerMob], _: usize) {}
    fn on_set_circlet_sub_god(&mut self, _: usize) {}
    fn on_do_item_level(&mut self, _: usize) {}
    fn on_delete_mob(&mut self, _: usize, _: i32) {}
    fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
}

impl WorldEventSink for TestWhisperSink {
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
    fn on_initialize_guild_names(&mut self, table: &mut GuildNameTable) {
        for &(g, s, c, ref name) in &self.appended_guilds {
            table.set_server_guild_name(g as usize, s as usize, c as usize, name);
        }
    }
    fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
}

impl SessionSink for TestWhisperSink {
    fn on_crack_log(&mut self, _: usize, _: &str) {}
    fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 {
        1
    }
    fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool {
        true
    }
    fn on_process_imple(&mut self, conn: usize, level: i32, cmd: &str) {
        self.imple_calls.push((conn, level, cmd.to_owned()));
    }
    fn on_close_socket(&mut self, _: usize) {}
    fn on_flush_socket(&mut self, _: usize) {}
}

impl SocialHandlerSink for TestWhisperSink {
    fn on_chat_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.chat_logs.push((msg.to_owned(), tag.to_owned(), ip));
    }
}

impl WhisperSink for TestWhisperSink {
    fn on_append_guild_file(&mut self, group: i32, server: i32, counter: i32, name: &[u8]) -> bool {
        if !self.allow_guild_append {
            return false;
        }
        self.appended_guilds.push((group, server, counter, name.to_vec()));
        true
    }
    fn on_metric_add(&mut self, id: usize, val: f64) {
        self.metrics.push((id, val));
    }
    fn on_do_summon(&mut self, target: usize, x: i32, y: i32) {
        self.summons.push((target, x, y));
    }
    fn on_db_sock_connected(&self) -> bool {
        self.db_connected
    }
}

struct WhisperRig {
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
    session_soa: Option<SessionSoA>,
    whisper_soa: Option<WhisperSoA>,
    rng: W2Rng,
    attr: AttributeMap,
    spells: SpellTable,
    session_state: SessionRuntimeState,
    whisper_state: WhisperRuntimeState,
    sink: TestWhisperSink,
    use_soa: bool,
}

impl WhisperRig {
    fn new(use_soa: bool) -> Self {
        let lang = LanguageTable::from_txt_bytes(
            b"24 _NN_Only_Guild_Master_can\tOnly guild master\n\
              52 _SN_Summoned_By_S\tSummoned by %s\n\
              89 _NN_Summon\tsummon\n\
              90 _NN_Cant_Use_Killed\tCant use killed\n\
              91 _NN_Not_Connected\tNot connected\n\
              92 _NN_Cant_Use_To_Yourself\tCant use to yourself\n\
              93 _NN_Cant_Use_To_Killed\tCant use to killed\n\
              94 _NN_Only_To_Party_Or_Guild\tOnly party or guild\n\
              95 _NN_Didnt_Learn_Summon_Skill\tNo summon skill\n\
              96 _NN_Cant_Use_That_Here\tCant use here\n\
              97 _NN_Too_High_Level\tToo high level\n\
              99 _NN_Relocate\trelo\n\
              100 _SN_S_Relocate_To_You\t%s relocated\n\
              101 _NN_Reply\treply\n\
              102 _NN_No_One_To_Reply\tNo one to reply\n\
              104 _NN_Only_Guild_Member_Can\tOnly guild member\n\
              144 _NN_Only_Guild_Master_Can\tOnly guild master summon\n\
              145 _NN_Disqualified_By_Guild_Master\tDisqualified\n\
              146 _NN_Disqualify\tDisqualify\n\
              147 _NN_Haven_Guild_Medal\tAlready has medal\n\
              148 _NN_Deprivate\tDeprivate\n\
              165 _NN_Deny_Whisper\tWhisper denied\n\
              173 _NN_Only_Named_Guild\tOnly named guild\n\
              184 _NN_Kingdom\treino\n\
              185 _NN_King\trei\n\
              204 _DN_D_Cost\tCost %d\n\
              216 _NN_Summon_Guild\tconvocar\n\
              353 _NN_No_Speak\tMuted\n\
              363 _DN_Show_Chao\tCP %d\n\
              373 _DN_Level_Limit\tLevel limit %d\n\
              383 _DN_Play_Quest\tQuest %s\n\
              384 _NN_NoHave_Quest\tNo quest\n\
              385 _NN_SND_MESSAGE\tSND\n\
              420 _DN_CHANGE_COUNT\tNT %d\n\
              421 _SN_CREATEGUILD\tCreated guild %s\n\
              435 _NN_Check_User_Info\tCit:%d Fame:%d\n\
              513 _DN_NO_TOWNSPEOPLE\tNo citizen\n\
              526 _NN_ONLYTRADE\tOnly trade\n\
              529 _NN_PINCODE_INVALID\tInvalid pin\n\
              530 _NN_PINCODE_3TIMES\tPin 3 times\n\
              533 _DN_REMAINDONATE\tWP %d\n\
              535 _NN_GUILDCREATECLAN\tInvalid clan\n",
        );
        let mut mobs = vec![ServerMob::default(); 32];
        let mut users = vec![UserSessionView::default(); 32];
        let mut mob_grid = MobGrid::new(0, 0, 4096, 4096);
        let ws = WorldEventState {
            current_time: 100_000,
            num_server_in_group: 4,
            ..Default::default()
        };
        let mut session_state = SessionRuntimeState::default();
        for c in 1..=8 {
            users[c].mode = USER_PLAY;
            users[c].sock_fd = 10 + c as i32;
            users[c].sock_active = true;
            let acc = format!("ACC{c:02}");
            users[c].account_name[..acc.len()].copy_from_slice(acc.as_bytes());
            users[c].ip = 0x7f00_0000 + c as u32;
            session_state.ext[c].slot = (c % 4) as i32;
            session_state.ext[c].donate = (500 + c) as i32;

            mobs[c].mode = MOB_USER;
            mobs[c].target_x = 2100 + c as i32;
            mobs[c].target_y = 2105;
            mob_grid.set(mobs[c].target_x, mobs[c].target_y, c as u16);
            let mname = format!("Hero{c:02}");
            mobs[c].mob.mob_name[..mname.len()].copy_from_slice(mname.as_bytes());
            mobs[c].mob.clan = 7;
            mobs[c].mob.coin = 300_000_000;
            mobs[c].mob.current_score.level = if c == 1 { 1005 } else { 200 };
            mobs[c].mob.base_score.level = mobs[c].mob.current_score.level;
            mobs[c].mob.current_score.hp = 2000;
            mobs[c].mob.current_score.max_hp = 2000;
            mobs[c].mob.current_score.special[3] = 200;
            mobs[c].extra.citizen = 1;
            mobs[c].extra.fame = 100;
            mobs[c].extra.nt = 5;
            mobs[c].mob.guild = if c <= 4 { 10 } else { 0 };
            mobs[c].mob.guild_level = if c == 1 || c == 2 { 9 } else { 0 };
            mobs[c].mob.equip[15].index = 508;
            session_state.ext[c].donate = 777;
            session_state.ext[c].mac = [1, 2, 3, 4];
        }
        let mut guild_names = GuildNameTable::new();
        guild_names.set_server_guild_name(0, 0, 10, b"AlphaGuild");
        let mut guild_info = vec![GuildInfo::default(); 65536];
        guild_info[10].fame = 420;
        let mut guild_ally = vec![0u16; 65536];
        guild_ally[10] = 11;
        guild_ally[11] = 10;

        let broadcast_soa = use_soa.then(|| {
            let mut s = BroadcastSoA::with_capacity(MAX_USER);
            s.sync_from_world(&users, &mobs);
            s
        });
        let session_soa = use_soa.then(|| {
            let mut s = SessionSoA::with_capacity(MAX_USER);
            s.sync_from_world(&users, &mobs, &session_state.ext);
            s
        });
        let whisper_soa = use_soa.then(|| {
            let mut s = WhisperSoA::new();
            s.sync_from_world(&users, &mobs, &session_state.ext);
            s
        });

        Self {
            mobs,
            users,
            ground_items: vec![],
            mob_grid,
            item_grid: ItemGrid::new(0, 0, 4096, 4096),
            heights: HeightMap::new(0, 0, 4096, 4096),
            items: ItemList::new(),
            lang,
            guild_names,
            rejects: TmRejects::default(),
            guild_info,
            guild_war: vec![0u16; 65536],
            guild_ally,
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            ws,
            broadcast_soa,
            session_soa,
            whisper_soa,
            rng: W2Rng::new(1),
            attr: AttributeMap::new(),
            spells: SpellTable::default(),
            session_state,
            whisper_state: WhisperRuntimeState::default(),
            sink: TestWhisperSink::new(),
            use_soa,
        }
    }

    fn send_cmd(&mut self, conn: usize, name: &[u8], text: &[u8]) {
        self.sink.packets.clear();
        self.sink.db_packets.clear();
        self.sink.user_logs.clear();
        self.sink.chat_logs.clear();
        self.sink.teleports.clear();
        self.sink.summons.clear();
        self.sink.imple_calls.clear();
        self.sink.metrics.clear();

        let mut mob_name = [0u8; NAME_LENGTH];
        let nn = name.len().min(NAME_LENGTH - 1);
        mob_name[..nn].copy_from_slice(&name[..nn]);
        let mut msg = [0u8; CHAT_LENGTH];
        let tn = text.len().min(CHAT_LENGTH - 1);
        msg[..tn].copy_from_slice(&text[..tn]);
        let raw = MsgMessageWhisperWire {
            id: conn as i16,
            mob_name,
            text: msg,
            color: 0,
        }
        .encode(self.ws.current_time);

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
            use_soa: self.use_soa,
        };
        let mut sess = SessionContext {
            world: &mut world,
            attr: &self.attr,
            spells: &self.spells,
            session: &mut self.session_state,
            soa: if self.use_soa { self.session_soa.as_mut() } else { None },
        };
        let mut ctx = WhisperContext {
            sess: &mut sess,
            state: &mut self.whisper_state,
            whisper_soa: if self.use_soa { self.whisper_soa.as_mut() } else { None },
        };
        exec_msg_message_whisper(&mut ctx, &mut self.sink, conn, &raw);
    }
}

fn pkt_text(raw: &[u8]) -> String {
    let body = &raw[12..];
    let end = body.iter().position(|&b| b == 0).unwrap_or(body.len());
    String::from_utf8_lossy(&body[..end]).into_owned()
}

fn pkt_op(raw: &[u8]) -> i16 {
    i16::from_le_bytes([raw[4], raw[5]])
}

#[test]
fn whisper_wire_sizes_and_localtime_match_cpp() {
    assert_eq!(MSG_MESSAGE_WHISPER_SIZE, 160);
    assert_eq!(MSG_DB_SERVER_CHANGE_SIZE, 20);
    assert_eq!(MSG_MAGIC_TRUMPET_SIZE, 160);
    assert_eq!(MSG_DB_BUG_REPORT_SIZE, 184);
    assert_eq!(MSG_DB_ACTIVATE_PIN_CODE_SIZE, 104);
    assert_eq!(MSG_DB_NOTICE_SIZE, 108);
    assert_eq!(MSG_DB_PRIMARY_ACCOUNT_SIZE, 32);
    assert_eq!(MAX_PIN_LENGTH, 37);
    assert!(MsgMessageWhisperWire::decode(&[0u8; 10]).is_none());

    let lt = WhisperLocalTime::from_unix_local(1_773_662_400, -10_800);
    assert_eq!(
        (lt.year, lt.mon, lt.day, lt.hour, lt.min, lt.sec),
        (2026, 3, 16, 9, 0, 0)
    );
    let lt_leap = WhisperLocalTime::from_unix_local(1_709_164_800, 0);
    assert_eq!((lt_leap.year, lt_leap.mon, lt_leap.day), (2024, 2, 29));
}

#[test]
fn whisper_general_player_and_gm_commands_work() {
    let mut rig = WhisperRig::new(true);

    // Invalid conn/mode/packet guards
    rig.send_cmd(0, b"day", b"");
    rig.send_cmd(9999, b"day", b"");
    rig.users[2].mode = 0;
    rig.send_cmd(2, b"day", b"");
    assert!(rig.sink.packets.is_empty());
    rig.users[2].mode = USER_PLAY;

    rig.send_cmd(2, b"cp", b"");
    assert_eq!(pkt_text(&rig.sink.packets[0].1), "CP -75");

    rig.send_cmd(2, b"getout", b"");
    assert_eq!(rig.mobs[2].extra.citizen, 0);
    assert_eq!(pkt_text(&rig.sink.packets[0].1), "No citizen");

    rig.send_cmd(2, b"srv", b"1");
    assert!(rig.sink.db_packets.is_empty());
    rig.send_cmd(2, b"srv", b"99");
    assert!(rig.sink.db_packets.is_empty());
    rig.send_cmd(2, b"srv", b"2");
    assert_eq!(pkt_op(&rig.sink.db_packets[0]), MSG_DB_SERVER_CHANGE_OPCODE);

    rig.send_cmd(2, b"gfame", b"");
    assert_eq!(pkt_text(&rig.sink.packets[0].1), "420");
    rig.send_cmd(3, b"gfame", b"");
    assert!(rig.sink.packets.is_empty());

    // /qst 0..5
    for q in 0..=5 {
        rig.mobs[2].extra.arch_quests[4] = q;
        rig.send_cmd(2, b"qst", b"");
        assert_eq!(rig.sink.packets.len(), 1);
    }

    rig.send_cmd(2, b"nt", b"");
    assert_eq!(pkt_text(&rig.sink.packets[0].1), "NT 5");

    rig.send_cmd(2, b"nig", b"");
    assert_eq!(pkt_text(&rig.sink.packets[0].1), "!!090000");

    rig.send_cmd(2, b"time", b"");
    assert_eq!(pkt_text(&rig.sink.packets[0].1), "16-03-2026 09:00:00");

    rig.send_cmd(2, b"day", b"");
    assert_eq!(pkt_text(&rig.sink.packets[0].1), "!#11  2");

    rig.send_cmd(2, b"w2dupe", b"");
    assert_eq!(rig.session_state.ext[2].test_keep_trade, 1);
    assert_eq!(pkt_text(&rig.sink.packets[0].1), "w2dupe");

    rig.send_cmd(2, b"snd", b"AwayNow");
    assert_eq!(pkt_text(&rig.sink.packets[0].1), "SND AwayNow");

    rig.send_cmd(2, b"wp", b"");
    assert_eq!(pkt_text(&rig.sink.packets[0].1), "WP 777");

    rig.send_cmd(2, b"contaprincipal", b"");
    assert_eq!(pkt_op(&rig.sink.db_packets[0]), MSG_DB_PRIMARY_ACCOUNT_OPCODE);

    // /gm non-UTF8 fallback & valid UTF-8
    rig.send_cmd(1, b"gm", b"+move 1 2");
    assert_eq!(rig.sink.imple_calls, vec![(1, 5, "+move 1 2".to_owned())]);
    rig.send_cmd(1, b"GM", b"\xff\xfe");
    assert_eq!(rig.sink.imple_calls.len(), 1);

    // /not admin-only vs non-admin fallback
    rig.send_cmd(1, b"not", b"Server restart");
    assert_eq!(pkt_op(&rig.sink.db_packets[0]), MSG_DB_NOTICE_OPCODE);

    // /kingdom & /king across clans + localized alias
    for (clan, expected_kd) in [(7, (1690, 1618)), (8, (1690, 1842)), (0, (1702, 1726))] {
        rig.mobs[2].mob.clan = clan;
        rig.send_cmd(2, b"reino", b"");
        assert_eq!(rig.sink.teleports, vec![(2, expected_kd.0, expected_kd.1)]);
        rig.send_cmd(2, b"rei", b"");
        if clan == 7 {
            assert_eq!(rig.sink.teleports, vec![(2, 1748, 1574)]);
        } else if clan == 8 {
            assert_eq!(rig.sink.teleports, vec![(2, 1748, 1880)]);
        } else {
            assert!(rig.sink.teleports.is_empty());
        }
    }
}

#[test]
fn whisper_spk_tab_bug_pin_cover_all_guards() {
    let mut rig = WhisperRig::new(true);

    // /spk muted, absent, single & stacked
    rig.whisper_state.mute_chat[2] = 1;
    rig.send_cmd(2, b"spk", b"Muted shout");
    assert_eq!(pkt_text(&rig.sink.packets[0].1), "Muted");
    rig.whisper_state.mute_chat[2] = 0;

    rig.send_cmd(2, b"spk", b"No trumpet");
    assert!(rig.sink.db_packets.is_empty());

    rig.mobs[2].mob.carry[35].index = 3330; // Locked without bag 3467
    if let Some(soa) = rig.whisper_soa.as_mut() {
        soa.update_carry_slot(2, 35, 3330);
    }
    rig.send_cmd(2, b"spk", b"Bag locked");
    assert!(rig.sink.db_packets.is_empty());

    rig.mobs[2].mob.carry[60].index = 3467;
    rig.mobs[2].mob.carry[35].effects[0].effect = EF_AMOUNT;
    rig.mobs[2].mob.carry[35].effects[0].value = 2;
    rig.send_cmd(2, b"spk", b"Shout1");
    assert_eq!(pkt_op(&rig.sink.db_packets[0]), MSG_MAGIC_TRUMPET_OPCODE);
    assert_eq!(rig.mobs[2].mob.carry[35].effects[0].value, 1);
    rig.send_cmd(2, b"spk", b"Shout2");
    assert_eq!(rig.mobs[2].mob.carry[35].index, 0);

    // /tab level limit, normal mode, trade mode, newbie server & PvP zone PK flags
    rig.mobs[2].extra.class_master = CLASS_MASTER_MORTAL;
    rig.mobs[2].mob.current_score.level = 50;
    rig.send_cmd(2, b"tab", b"Low");
    assert_eq!(pkt_text(&rig.sink.packets[0].1), "Level limit 70");

    rig.mobs[2].extra.class_master = CLASS_MASTER_CELESTIAL;
    rig.mobs[2].mob.current_score.level = 60;
    rig.users[2].trade_mode = 1;
    rig.whisper_state.cfg = WhisperConfig {
        newbie_event_server: 0,
        castle_state: 1,
        g_torre_state: 1,
        num_server_in_group: 4,
        ..Default::default()
    };
    rig.mob_grid.set(rig.mobs[2].target_x, rig.mobs[2].target_y, 0);
    rig.mobs[2].target_x = 1050;
    rig.mobs[2].target_y = 1700; // Castle zone -> PK = 1
    rig.mob_grid.set(1050, 1700, 2);
    if let Some(ws) = rig.whisper_soa.as_mut() {
        ws.update_mob_pos(2, 1050, 1700, true);
    }
    rig.send_cmd(2, b"tab", b"ShopTag");
    assert!(
        rig.sink
            .packets
            .iter()
            .any(|p| pkt_op(&p.1) == MSG_CREATE_MOB_TRADE_OPCODE)
    );
    assert!(rig.sink.packets.iter().any(|p| pkt_op(&p.1) == MSG_PK_INFO_OPCODE));

    rig.whisper_state.cfg.newbie_event_server = 1;
    rig.users[2].trade_mode = 0;
    rig.send_cmd(2, b"tab", b"NewbieTag");
    assert!(rig.sink.packets.iter().any(|p| pkt_op(&p.1) == MSG_CREATE_MOB_OPCODE));

    // /bug blank, db disconnected, success, cooldown
    rig.send_cmd(2, b"bug", b"   ");
    assert!(pkt_text(&rig.sink.packets[0].1).contains("Uso: /bug"));
    rig.sink.db_connected = false;
    rig.send_cmd(2, b"bug", b"Crash near town");
    assert!(pkt_text(&rig.sink.packets[0].1).contains("Relato nao enviado"));
    rig.sink.db_connected = true;
    rig.send_cmd(2, b"bug", b"Crash near town");
    assert_eq!(pkt_op(&rig.sink.db_packets[0]), MSG_DB_BUG_REPORT_OPCODE);
    assert_eq!(rig.sink.metrics.len(), 1);
    rig.send_cmd(2, b"bug", b"Too fast");
    assert!(pkt_text(&rig.sink.packets[0].1).contains("Aguarde 1 minuto"));

    // /pin invalid, 3-times lock, and window reset
    rig.send_cmd(2, b"pin", b"short");
    assert_eq!(pkt_text(&rig.sink.packets[0].1), "Invalid pin");
    rig.mobs[2].extra.donate_last_time = rig.whisper_state.wall_time;
    rig.mobs[2].extra.donate_count = 3;
    rig.send_cmd(2, b"pin", b"123456789012345678901234567890123456");
    assert_eq!(pkt_text(&rig.sink.packets[0].1), "Pin 3 times");
    rig.whisper_state.wall_time += 8000;
    rig.send_cmd(2, b"pin", b"123456789012345678901234567890123456");
    assert_eq!(pkt_op(&rig.sink.db_packets[0]), MSG_DB_ACTIVATE_PIN_CODE_OPCODE);
    assert_eq!(rig.mobs[2].extra.donate_count, 0);
}

#[test]
fn whisper_guild_lifecycle_and_summon_relo_cover_all_guards() {
    for use_soa in [false, true] {
        let mut rig = WhisperRig::new(use_soa);

        // /create guards
        rig.send_cmd(5, b"create", b"");
        rig.mobs[5].mob.coin = 100;
        rig.send_cmd(5, b"create", b"NewG");
        assert_eq!(pkt_text(&rig.sink.packets[0].1), "Cost 100000000");

        rig.mobs[5].mob.coin = 300_000_000;
        rig.mobs[5].mob.clan = 0;
        rig.send_cmd(5, b"create", b"NewG");
        assert_eq!(pkt_text(&rig.sink.packets[0].1), "Invalid clan");

        rig.mobs[5].mob.clan = 7;
        rig.mobs[5].extra.citizen = 0;
        rig.send_cmd(5, b"create", b"NewG");
        assert_eq!(pkt_text(&rig.sink.packets[0].1), "No citizen");

        rig.mobs[5].extra.citizen = 1;
        rig.ws.server_index = -1;
        rig.send_cmd(5, b"create", b"NewG");
        assert!(rig.sink.user_logs[0].0.contains("Server index undefined"));
        rig.ws.server_index = 0;
        rig.whisper_state.guild_counter = 0;
        rig.send_cmd(5, b"create", b"NewG");
        assert!(rig.sink.user_logs[0].0.contains("Guild counter zero"));
        rig.whisper_state.guild_counter = 2048;
        rig.sink.allow_guild_append = false;
        rig.send_cmd(5, b"create", b"NewG");
        assert!(rig.sink.user_logs[0].0.contains("no open file"));

        // Successful /create -> /subcreate -> /abandonar -> /handover -> /expulsar -> /fimguerra -> /fimirma
        rig.mobs[5].mob.guild = 0;
        rig.sink.allow_guild_append = true;
        rig.send_cmd(5, b"create", b"NewGuild");
        assert_eq!(rig.mobs[5].mob.guild, 2048);
        assert_eq!(rig.mobs[5].mob.guild_level, 9);
        assert!(rig.guild_names.has_server_guild_name(0, 0, 2048));

        // /fimguerra & /fimirma named vs unnamed (preserves C++ `myguild & MAX_GUILD == 0` quirk)
        rig.send_cmd(1, b"fimguerra", b"");
        assert_eq!(pkt_text(&rig.sink.packets[0].1), "Only named guild");
        rig.guild_names.set_server_guild_name(0, 0, 0, b"MaskZero");
        rig.send_cmd(1, b"fimguerra", b"");
        assert_eq!(pkt_op(&rig.sink.db_packets[0]), MSG_WAR_OPCODE);
        rig.send_cmd(1, b"fimirma", b"");
        assert_eq!(pkt_op(&rig.sink.db_packets[0]), MSG_GUILD_ALLY_OPCODE);

        // /subcreate all 3 sub slots + guards
        rig.send_cmd(1, b"subcreate", b"Ghost Sub");
        assert_eq!(pkt_text(&rig.sink.packets[0].1), "Not connected");
        rig.send_cmd(3, b"subcreate", b"Hero04 Sub");
        assert_eq!(pkt_text(&rig.sink.packets[0].1), "Only guild master");
        rig.send_cmd(1, b"subcreate", b"Hero02 Sub");
        assert_eq!(pkt_text(&rig.sink.packets[0].1), "Already has medal");

        rig.mobs[1].mob.guild = 10;
        rig.send_cmd(1, b"subcreate", b"Hero03 SubA");
        assert_eq!(rig.mobs[3].mob.guild_level, 6);
        rig.send_cmd(1, b"subcreate", b"Hero04 SubB");
        assert_eq!(rig.mobs[4].mob.guild_level, 7);

        // /abandonar as sub-leader & member
        rig.send_cmd(3, b"abandonar", b"");
        assert_eq!(rig.mobs[3].mob.guild, 0);
        rig.send_cmd(4, b"abandonar", b"");
        assert_eq!(rig.mobs[4].mob.guild, 0);
        assert_eq!(rig.guild_info[10].sub2, 0);

        // /handover + /expulsar
        rig.mobs[3].mob.guild = 10;
        if let Some(ws) = rig.whisper_soa.as_mut() {
            ws.update_guild_slot(3, true, 10, 0);
        }
        rig.send_cmd(1, b"handover", b"Hero03");
        assert_eq!(rig.mobs[3].mob.guild_level, 9);
        assert_eq!(rig.mobs[1].mob.guild_level, 0);
        assert_eq!(pkt_op(&rig.sink.db_packets[0]), MSG_GUILD_INFO_OPCODE);
        rig.send_cmd(3, b"expulsar", b"Missing");
        assert_eq!(pkt_text(&rig.sink.packets[0].1), "Not connected");
        rig.send_cmd(3, b"expulsar", b"Hero02");

        // /summonguild, /summon, /relo
        rig.send_cmd(1, b"summonguild", b"");
        assert_eq!(pkt_text(&rig.sink.packets[0].1), "Only guild master summon");
        rig.mobs[3].target_x = 100;
        rig.mobs[3].target_y = 100;
        rig.send_cmd(3, b"convocar", b"");
        assert_eq!(pkt_text(&rig.sink.packets[0].1), "Cant use here");

        rig.mobs[3].target_x = 2103;
        rig.mobs[3].target_y = 2105;
        rig.send_cmd(3, b"convocar", b"");
        assert!(!rig.sink.teleports.is_empty());

        rig.mobs[2].mob.class = 1;
        rig.mobs[2].mob.learned_skill[0] = 0x40000;
        rig.mobs[2].mob.guild = 10;
        rig.mobs[3].mob.guild = 10;
        rig.mobs[2].leader = 0;
        rig.mobs[3].leader = 0;
        rig.send_cmd(2, b"summon", b"Hero03");
        assert_eq!(pkt_text(&rig.sink.packets[0].1), "Only party or guild");
        rig.mobs[3].leader = 2;
        rig.send_cmd(2, b"summon", b"Hero03");
        assert_eq!(rig.sink.summons, vec![(3, 2102, 2105)]);
        rig.send_cmd(2, b"relo", b"+acc03");
        assert_eq!(rig.sink.teleports, vec![(2, 2103, 2105)]);

        // Guard checks on /summon & /relo
        rig.mobs[2].mob.current_score.hp = 0;
        rig.send_cmd(2, b"summon", b"Hero03");
        assert_eq!(pkt_text(&rig.sink.packets[0].1), "Cant use killed");
        rig.mobs[2].mob.current_score.hp = 2000;
        rig.send_cmd(2, b"summon", b"Hero02");
        assert_eq!(pkt_text(&rig.sink.packets[0].1), "Cant use to yourself");
        rig.users[2].only_trade = 1;
        rig.send_cmd(2, b"relo", b"Hero03");
        assert_eq!(pkt_text(&rig.sink.packets[0].1), "Only trade");
    }
}

#[test]
fn whisper_chat_channels_pm_reply_and_soa_helpers_match() {
    let mut rig = WhisperRig::new(true);

    // Guild '-' & Ally '--'
    rig.mobs[5].mob.guild = 11;
    if let Some(ws) = rig.whisper_soa.as_mut() {
        ws.update_guild_slot(5, true, 11, 0);
    }
    rig.send_cmd(2, b"", b"-hello guild");
    assert!(rig.sink.packets.iter().all(|p| p.0 != 5));
    assert!(rig.sink.packets.iter().any(|p| p.0 == 1 || p.0 == 3));
    rig.send_cmd(2, b"", b"--hello ally");
    assert!(rig.sink.packets.iter().any(|p| p.0 == 5));

    // Party '='
    rig.mobs[6].party_list[0] = 7;
    rig.mobs[7].leader = 6;
    rig.send_cmd(7, b"", b"=hello pt");
    assert!(rig.sink.packets.iter().any(|p| p.0 == 6));
    rig.send_cmd(6, b"", b"=hello pt2");
    assert!(rig.sink.packets.iter().any(|p| p.0 == 7));

    // Kingdom '@@' & Citizen '@' + 3000ms cooldown
    rig.whisper_state.tick_count = 5000;
    rig.send_cmd(2, b"", b"@@kingdom hi");
    assert!(rig.sink.chat_logs[0].0.starts_with("chat_kingdom,"));
    rig.whisper_state.tick_count = 6000;
    rig.send_cmd(2, b"", b"@citizen spam");
    assert_eq!(pkt_text(&rig.sink.packets[0].1), "Aguarde 3 segundos.");
    rig.whisper_state.tick_count = 10_000;
    rig.send_cmd(2, b"", b"@citizen ok");
    assert!(rig.sink.chat_logs[0].0.starts_with("chat_cidadao,"));

    // PM + /r + raw Hangul/Latin-1 reply aliases + user info lookup + DenyWhisper
    rig.send_cmd(2, b"r", b"no one");
    assert_eq!(pkt_text(&rig.sink.packets[0].1), "No one to reply");

    rig.mobs[3].snd[..4].copy_from_slice(b"Busy");
    rig.send_cmd(2, b"Hero03", b"");
    assert!(pkt_text(&rig.sink.packets[0].1).contains("Cit:1 Fame:100 [AlphaGuild]"));
    assert_eq!(pkt_text(&rig.sink.packets[1].1), "SND Busy");

    rig.send_cmd(2, b"Hero03", b"-pm dashes stripped");
    assert_eq!(rig.sink.packets[0].0, 3);
    rig.send_cmd(3, b"r", b"reply works");
    assert_eq!(rig.sink.packets[0].0, 2);
    rig.send_cmd(2, b"\xc3\xb1\xc2\xba", b"alias1");
    assert_eq!(rig.sink.packets[0].0, 3);
    rig.send_cmd(3, b"\xc2\xa6\xc3\xb5", b"alias2");
    assert_eq!(rig.sink.packets[0].0, 2);

    rig.session_state.ext[3].whisper = 1;
    rig.send_cmd(2, b"Hero03", b"blocked");
    assert_eq!(pkt_text(&rig.sink.packets[0].1), "Whisper denied");

    // Direct WhisperSoA unit checks (including >64 fallback & MSG_CNF_MOB_KILL bypass & PvP zone CreateMob patch)
    let mut soa = WhisperSoA::new();
    let mut users = vec![UserSessionView::default(); 75];
    let mut mobs = vec![ServerMob::default(); 75];
    let ext = vec![tmsrv_core::systems::session_state::UserSessionExt::default(); 75];
    let mut grid = MobGrid::new(0, 0, 4096, 4096);
    for c in 1..=70 {
        users[c].mode = USER_PLAY;
        mobs[c].mode = MOB_USER;
        mobs[c].target_x = 1000 + (c as i32 % 10);
        mobs[c].target_y = 1450 + (c as i32 / 10);
        grid.set(mobs[c].target_x, mobs[c].target_y, c as u16);
    }
    soa.sync_from_world(&users, &mobs, &ext);
    let mut sink = TestWhisperSink::new();
    let (cm, _) = build_create_mob(&mut mobs, 1, 100, 0);
    let mut cm_raw = cm.encode(MSG_CREATE_MOB_OPCODE);
    assert!(!soa.multicast_aoi_in_order(&mobs, &grid, &mut sink, (1000, 1450), &mut cm_raw, 0));

    let mut small = WhisperSoA::with_capacity(16);
    small.update_guild_slot(0, true, 10, 0);
    small.update_guild_slot(2, true, 10, 0);
    small.update_guild_slot(2, false, 0, 0);
    small.update_mob_pos(1, 1000, 1450, true);
    let mut kill_msg = [0u8; 16];
    kill_msg[4..6].copy_from_slice(&MSG_CNF_MOB_KILL_OPCODE.to_le_bytes());
    assert!(!small.multicast_aoi_in_order(&mobs, &grid, &mut sink, (1000, 1450), &mut kill_msg, 0));
    assert!(small.multicast_aoi_in_order(&mobs, &grid, &mut sink, (1000, 1450), &mut cm_raw, 0));
}

#[test]
fn real_game_tree_workload_slice19_scalar_equals_soa() {
    let data = Slice19GameData::load_game_tree(Path::new("../../build/linux/game-tree"))
        .expect("build/linux/game-tree should load");
    let (sc_digests, sc_combined) = run_workload_slice19(&data, 6, 1, false);
    let (so_digests, so_combined) = run_workload_slice19(&data, 6, 1, true);
    assert_eq!(sc_digests, so_digests);
    assert_eq!(sc_combined, so_combined);
}
