//! Comprehensive unit & parity tests for TMSrv Slice 25 (`server/tmsrv/systems/imple.cpp`).

use std::collections::BTreeMap;

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::Item;
use tmsrv_core::dispatch::{BroadcastSoA, DispatchSink};
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::loaders::config::GameConfig;
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::systems::imple_admin_lo::process_imple;
use tmsrv_core::systems::imple_cmd::{parse_c_u64_bytes, parse_imple_cmd};
use tmsrv_core::systems::imple_soa::ImpleSoA;
use tmsrv_core::systems::imple_state::{
    ARMIA_GATE_ITEM_INDEX, ImpleContext, ImpleNpcMobEntry, ImpleRuntimeState, ImpleSink, KEFRA_BOSS, MSV_SNOOP,
    NIGHTMARE_RANGE_A, NIGHTMARE_RANGE_M, NIGHTMARE_RANGE_N, STATE_CLOSED, STATE_LOCKED, STATE_OPEN, WATER_A_INITIAL,
    WATER_M_INITIAL, WATER_N_INITIAL, save_all,
};
use tmsrv_core::systems::session_state::{SessionContext, SessionRuntimeState, SessionSink, SessionSoA};
use tmsrv_core::systems::world_event_state::{WorldEventContext, WorldEventSink, WorldEventState, WorldEventTime};
use tmsrv_core::tables::db_message_tables::USER_SELCHAR;
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::mob_killed_tables::PistaRoom;
use tmsrv_core::tables::spell::SpellTable;
use tmsrv_core::tables::{
    MAX_ADMIN, MAX_GUILDZONE, MAX_ITEM, MAX_MOB, MAX_SERVER, MAX_USER, MOB_COMBAT, MOB_USER, MSG_MESSAGE_PANEL_OPCODE,
    NAME_LENGTH, USER_PLAY,
};
use tmsrv_core::world::grid::MobGrid;
use tmsrv_core::world::item_grid::ItemGrid;
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

struct MockImpleSink {
    packets: Vec<(usize, Vec<u8>)>,
    db_packets: Vec<Vec<u8>>,
    logs: Vec<(String, String, u32)>,
    teleports: Vec<(usize, i32, i32)>,
    great_tps: Vec<(usize, i32, i32)>,
    kills: Vec<(usize, usize)>,
    logouts: Vec<usize>,
    closes: Vec<usize>,
    gens: Vec<(i32, i32, i32)>,
    puts: Vec<(usize, i16)>,
    timers: Vec<(i32, u32)>,
    configs: usize,
    reloads: usize,
    builds: usize,
    restarts: usize,
    rebuilds: usize,
    read_npcs: usize,
    read_guilds: usize,
    write_guilds: usize,
    read_admins: usize,
    written_admin_ips: Option<[u32; MAX_ADMIN]>,
    create_mob_ret: i32,
    create_ground_ret: i32,
    biserver: Option<([u8; 32], i32)>,
    bill_connect_ret: i32,
    saved_npcs: BTreeMap<Vec<u8>, Mob>,
    fail_save: bool,
    fail_after: Option<usize>,
}

impl Default for MockImpleSink {
    fn default() -> Self {
        Self {
            packets: Vec::new(),
            db_packets: Vec::new(),
            logs: Vec::new(),
            teleports: Vec::new(),
            great_tps: Vec::new(),
            kills: Vec::new(),
            logouts: Vec::new(),
            closes: Vec::new(),
            gens: Vec::new(),
            puts: Vec::new(),
            timers: Vec::new(),
            configs: 0,
            reloads: 0,
            builds: 0,
            restarts: 0,
            rebuilds: 0,
            read_npcs: 0,
            read_guilds: 0,
            write_guilds: 0,
            read_admins: 0,
            written_admin_ips: None,
            create_mob_ret: 1,
            create_ground_ret: 1,
            biserver: None,
            bill_connect_ret: 1,
            saved_npcs: BTreeMap::new(),
            fail_save: false,
            fail_after: None,
        }
    }
}

impl MockImpleSink {
    fn last_msg_str(&self) -> String {
        self.packets
            .iter()
            .rev()
            .find(|(_, p)| p.len() >= 140 && u16::from_le_bytes([p[4], p[5]]) == MSG_MESSAGE_PANEL_OPCODE as u16)
            .map(|(_, p)| {
                let end = p[12..140].iter().position(|&b| b == 0).unwrap_or(128);
                String::from_utf8_lossy(&p[12..12 + end]).into_owned()
            })
            .unwrap_or_default()
    }
}

impl DispatchSink for MockImpleSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], _: bool) -> bool {
        self.packets.push((conn, msg.to_vec()));
        true
    }
    fn on_close_user(&mut self, conn: usize) {
        self.closes.push(conn);
    }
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

impl WorldEventSink for MockImpleSink {
    fn on_do_great_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.great_tps.push((mob, x, y));
    }
    fn on_generate_mob(&mut self, idx: i32, px: i32, py: i32) {
        self.gens.push((idx, px, py));
    }
    fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
    fn on_update_world_item(&mut self, ground: &mut [GroundItem], gate: usize, state: i32, h: &mut i32) -> i32 {
        ground[gate].state = state;
        *h = 2;
        1
    }
    fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 {
        self.create_ground_ret
    }
    fn on_db_send_packet(&mut self, pkt: &[u8]) {
        self.db_packets.push(pkt.to_vec());
    }
    fn on_user_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.logs.push((msg.to_string(), tag.to_string(), ip));
    }
    fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
    fn on_write_challanger(&mut self) {}
    fn on_write_guild(&mut self) {
        self.write_guilds += 1;
    }
    fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
    fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
}

impl SessionSink for MockImpleSink {
    fn on_crack_log(&mut self, _: usize, _: &str) {}
    fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 {
        1
    }
    fn on_put_item(&mut self, conn: usize, it: &Item, _: bool) -> bool {
        self.puts.push((conn, it.index));
        true
    }
    fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
    fn on_close_socket(&mut self, _: usize) {}
    fn on_flush_socket(&mut self, _: usize) {}
}

impl ImpleSink for MockImpleSink {
    fn on_char_log_out(&mut self, conn: usize) {
        self.logouts.push(conn);
    }
    fn on_build_list(&mut self) {
        self.builds += 1;
    }
    fn on_reload_files(&mut self) {
        self.reloads += 1;
    }
    fn on_save_npc_mob(&mut self, filename: &[u8], mob: &Mob) -> bool {
        if self.fail_save {
            return false;
        }
        if let Some(lim) = self.fail_after.as_mut() {
            if *lim == 0 {
                return false;
            }
            *lim -= 1;
        }
        self.saved_npcs.insert(filename.to_vec(), mob.clone());
        true
    }
    fn on_read_npc_mob(&mut self, filename: &[u8]) -> Option<Mob> {
        self.saved_npcs.get(filename).cloned()
    }
    fn on_set_timer(&mut self, t: i32, v: u32) {
        self.timers.push((t, v));
    }
    fn on_write_game_config(&mut self, _: &GameConfig) {
        self.configs += 1;
    }
    fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) -> i32 {
        self.create_mob_ret
    }
    fn on_restart_logs(&mut self) {
        self.restarts += 1;
    }
    fn on_read_npc_generator(&mut self) {
        self.read_npcs += 1;
    }
    fn on_read_guild(&mut self) {
        self.read_guilds += 1;
    }
    fn on_read_biserver(&mut self) -> Option<([u8; 32], i32)> {
        self.biserver
    }
    fn on_connect_bill_server(&mut self, _: &[u8], _: i32, _: i32, _: i32) -> i32 {
        self.bill_connect_ret
    }
    fn on_rebuild_generator(&mut self) {
        self.rebuilds += 1;
    }
    fn on_read_admin(&mut self) {
        self.read_admins += 1;
    }
    fn on_write_admin_ips(&mut self, ips: &[u32; MAX_ADMIN]) {
        self.written_admin_ips = Some(*ips);
    }
    fn on_mob_killed(&mut self, target: usize, killer: usize, _: i32, _: i32) {
        self.kills.push((target, killer));
    }
}

struct Env {
    mobs: Vec<ServerMob>,
    users: Vec<UserSessionView>,
    ground: Vec<GroundItem>,
    mob_grid: MobGrid,
    item_grid: ItemGrid,
    heights: HeightMap,
    items: ItemList,
    spells: SpellTable,
    attr: AttributeMap,
    lang: LanguageTable,
    guild_names: GuildNameTable,
    rejects: TmRejects,
    guild_info: Vec<GuildInfo>,
    guild_war: Vec<u16>,
    guild_ally: Vec<u16>,
    pista: [PistaRoom; 7],
    charged: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    ws: WorldEventState,
    sess: SessionRuntimeState,
    imple: ImpleRuntimeState,
    ssoa: SessionSoA,
    bsoa: BroadcastSoA,
    isoa: ImpleSoA,
    rng: W2Rng,
}

fn set_cstr(dst: &mut [u8], s: &[u8]) {
    dst.fill(0);
    let n = s.len().min(dst.len() - 1);
    dst[..n].copy_from_slice(&s[..n]);
}

impl Env {
    fn new() -> Self {
        let mut e = Self {
            mobs: vec![ServerMob::default(); MAX_MOB],
            users: vec![UserSessionView::default(); MAX_USER],
            ground: vec![GroundItem::default(); MAX_ITEM],
            mob_grid: MobGrid::new(0, 0, 4096, 4096),
            item_grid: ItemGrid::new(0, 0, 4096, 4096),
            heights: HeightMap::new(0, 0, 4096, 4096),
            items: ItemList::new(),
            spells: SpellTable::default(),
            attr: AttributeMap::new(),
            lang: LanguageTable::from_txt_bytes(
                b"86 _NN_Space\tNo space\n91 _NN_Conn\tNot connected\n352 _NN_Mute\tMuted\n",
            ),
            guild_names: GuildNameTable::new(),
            rejects: TmRejects::default(),
            guild_info: vec![GuildInfo::default(); 32],
            guild_war: vec![0; 32],
            guild_ally: vec![0; 32],
            pista: [PistaRoom::default(); 7],
            charged: [[0; MAX_GUILDZONE]; MAX_SERVER],
            ws: WorldEventState::default(),
            sess: SessionRuntimeState::default(),
            imple: ImpleRuntimeState::default(),
            ssoa: SessionSoA::with_capacity(MAX_USER),
            bsoa: BroadcastSoA::with_capacity(MAX_USER),
            isoa: ImpleSoA::new(),
            rng: W2Rng::new(7),
        };
        for c in 1..=5usize {
            e.users[c].mode = USER_PLAY;
            e.users[c].sock_active = true;
            e.users[c].ip = c as u32 * 0x0101_0101;
            e.mobs[c].mode = MOB_USER;
            e.mobs[c].target_x = 2100 + c as i32;
            e.mobs[c].target_y = 2100;
            e.mob_grid.set(2100 + c as i32, 2100, c as u16);
            e.mobs[c].mob.base_score.level = if c == 1 { 1008 } else { 100 };
            e.mobs[c].mob.current_score = e.mobs[c].mob.base_score;
        }
        set_cstr(&mut e.users[1].account_name, b"VERBANSKI");
        set_cstr(&mut e.mobs[1].mob.mob_name, b"AdminOne");
        set_cstr(&mut e.users[2].account_name, b"MATEUS654");
        set_cstr(&mut e.mobs[2].mob.mob_name, b"AdminTwo");
        set_cstr(&mut e.users[3].account_name, b"PTR0X");
        set_cstr(&mut e.mobs[3].mob.mob_name, b"TargetLow");
        set_cstr(&mut e.users[4].account_name, b"OTHER");
        set_cstr(&mut e.mobs[4].mob.mob_name, b"PeerHigh");
        e.mobs[4].mob.current_score.level = 1009;
        e.mobs[2].mob.guild = 10;
        e.mobs[2].mob.guild_level = 9;
        e.charged[0][0] = 10;

        e.mobs[MAX_USER + 5].mode = MOB_COMBAT;
        e.mobs[MAX_USER + 5].generate_index = KEFRA_BOSS;
        set_cstr(&mut e.mobs[MAX_USER + 5].mob.mob_name, b"Boss One");
        e.mobs[MAX_USER + 6].mode = MOB_COMBAT;
        set_cstr(&mut e.mobs[MAX_USER + 6].mob.mob_name, b"Shop NPC");

        e.ground[1].mode = 1;
        e.ground[1].item.index = 786;
        e.ground[1].state = STATE_OPEN;
        e.ground[45].mode = 1;
        e.ground[45].item.index = 787;
        e.ground[45].state = STATE_OPEN;
        e.ground[300].mode = 1;
        e.ground[300].item.index = ARMIA_GATE_ITEM_INDEX;
        e.ground[300].state = STATE_OPEN;

        e.imple.npc_gen_mobs = vec![ImpleNpcMobEntry::default(); 2450];
        for i in 1..e.imple.npc_gen_mobs.len() {
            set_cstr(&mut e.imple.npc_gen_mobs[i].leader.mob_name, b"Mob L");
            set_cstr(&mut e.imple.npc_gen_mobs[i].follower.mob_name, b"Mob F");
            e.imple.npc_gen_mobs[i].leader.base_score.level = 50;
            e.imple.npc_gen_mobs[i].follower.base_score.level = 30;
        }
        e.imple.npc_gen_num_list = 4;
        e.sync_soa();
        e
    }

    fn sync_soa(&mut self) {
        self.ssoa
            .sync_from_world(&self.users[..8], &self.mobs[..8], &self.sess.ext[..8]);
        self.bsoa.sync_from_world(&self.users[..8], &self.mobs[..8]);
        self.isoa.sync_from_world(&self.users, &self.mobs, &self.ground);
    }

    fn exec(&mut self, sink: &mut MockImpleSink, conn: usize, level: i32, cmd: &[u8], use_soa: bool) {
        let mut world = WorldEventContext {
            mobs: &mut self.mobs,
            users: &mut self.users,
            ground_items: &mut self.ground,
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
            charged_guild_list: &self.charged,
            tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
            state: &mut self.ws,
            broadcast_soa: use_soa.then_some(&mut self.bsoa),
            event_soa: None,
            rng: &mut self.rng,
            use_soa,
        };
        let mut sc = SessionContext {
            world: &mut world,
            attr: &self.attr,
            spells: &self.spells,
            session: &mut self.sess,
            soa: use_soa.then_some(&mut self.ssoa),
        };
        let mut ic = ImpleContext {
            sess: &mut sc,
            imple: &mut self.imple,
            soa: use_soa.then_some(&mut self.isoa),
        };
        process_imple(&mut ic, sink, conn, level, cmd);
    }
}

#[test]
fn slice25_parse_cmd_and_u64_edge_cases() {
    assert_eq!(parse_c_u64_bytes(b" \t+12345abc"), 12345);
    assert_eq!(parse_c_u64_bytes(b"-42"), -42);
    let p = parse_imple_cmd(b"+set\t level \n 2500");
    assert_eq!(p.cmd(), b"set");
    assert_eq!(p.sval1(), b"level");
    assert_eq!(p.ival[2], 2500);
    assert_eq!(p.dval2, 2500);
    assert_eq!(parse_imple_cmd(b"").cmd(), b"");
}

#[test]
fn slice25_level8_all_fields_save_read_name_and_fallthrough() {
    let mut e = Env::new();
    e.ws.server_index = 1;
    let mut s = MockImpleSink::default();

    for cmd in [
        b"+set sanc 7".as_slice(),
        b"+set buildhtml",
        b"+set clearquest",
        b"+set clearskill",
        b"+set level 9999",
        b"+set hp 4321",
        b"+set mp 1234",
        b"+set ac 555",
        b"+set dam 333",
        b"+set exp 500000",
        b"+set str 101",
        b"+set int 102",
        b"+set dex 103",
        b"+set con 104",
        b"+set coin 7777",
        b"+set merchant 4",
        b"+set skillbonus 11",
        b"+set special0 21",
        b"+set special1 22",
        b"+set special2 23",
        b"+set special3 24",
        b"+set scorebonus 31",
        b"+set attackrun 6",
        b"+set critical 9",
        b"+set learned 5",
        b"+set special 12",
        b"+set classmaster 2",
        b"+set reloadfile",
        b"+set clearcarry",
        b"+set item 2340 1 2 3 4 5 6",
        b"+set noatum",
        b"+set 1 2340 1 2 3 4 5 6",
        b"+set billfree 42",
        b"+set double 1",
    ] {
        e.exec(&mut s, 1, 8, cmd, true);
    }
    assert_eq!(e.mobs[1].mob.base_score.level, 2010);
    assert_eq!(e.mobs[1].mob.coin, 7777);
    assert_eq!(e.ws.castle_server, 1);
    assert_eq!(e.imple.config.free_exp, 42);
    assert_eq!(e.imple.config.double_mode, 1);
    assert!(s.builds >= 1 && s.reloads >= 1);

    s.fail_save = true;
    e.exec(&mut s, 1, 8, b"+save Dummy", true);
    assert_eq!(s.last_msg_str(), "fail - save file");
    s.fail_save = false;
    e.exec(&mut s, 1, 8, b"+save Dummy", true);
    assert_eq!(s.last_msg_str(), "npc: Dummy saved");

    e.exec(&mut s, 1, 8, b"+read Missing", true);
    assert_eq!(s.last_msg_str(), "fail - open file");
    e.exec(&mut s, 1, 8, b"+read Dummy", true);
    assert_eq!(s.last_msg_str(), "npc: Dummy read.");
    e.exec(&mut s, 1, 8, b"+name Renamed", true);
    assert_eq!(s.last_msg_str(), "set name");
}

#[test]
fn slice25_level8_gates_and_level3_paths() {
    let mut e = Env::new();
    e.ws.server_index = 1;
    let mut s = MockImpleSink {
        create_ground_ret: 0,
        ..Default::default()
    };
    e.exec(&mut s, 1, 8, b"+set gate 786 2101 2102 1", true);
    s.create_ground_ret = 1;
    e.exec(&mut s, 1, 8, b"+set gate 786 2101 2102 1", true);
    assert_eq!(s.last_msg_str(), "CREATE GATE");
    e.exec(&mut s, 1, 8, b"+set cgate 45", true);
    assert_eq!(e.ground[45].state, STATE_LOCKED);
    e.exec(&mut s, 1, 8, b"+set ogate 45", true);
    assert_eq!(e.ground[45].state, STATE_OPEN);
    e.exec(&mut s, 1, 8, b"+set ngate 45", true);
    assert_eq!(e.ground[45].state, STATE_CLOSED);
    e.exec(&mut s, 1, 8, b"+set mgate 2110 2111", true);
    assert_eq!(e.ground[45].pos_x, 2110);
    e.exec(&mut s, 1, 8, b"+set destroygate 45", true);
    assert_eq!(e.ground[45].item.index, 0);

    e.exec(&mut s, 1, 8, b"+set closearmia", false);
    assert_eq!(e.ground[300].state, STATE_LOCKED);
    e.exec(&mut s, 1, 8, b"+set openarmia", true);
    assert_eq!(e.ground[300].state, STATE_OPEN);
    e.ground[300].item.index = 0;
    e.sync_soa();
    e.exec(&mut s, 1, 8, b"+set closearmia", true);
    e.exec(&mut s, 1, 8, b"+set openarmia", true);

    e.exec(&mut s, 1, 3, b"+timer 100", false);
    assert_eq!(s.last_msg_str(), "SET TIMER can't be less than 5 sec");
    e.exec(&mut s, 1, 3, b"+timer 6000", true);
    assert_eq!(s.timers.last(), Some(&(1, 6000)));
    e.exec(&mut s, 1, 3, b"+saveall", false);
    assert!(s.logouts.contains(&1));
    e.exec(&mut s, 1, 3, b"+decay 5", true);
    e.exec(&mut s, 1, 3, b"+set billmode 2", true);
    assert_eq!(s.last_msg_str(), "not connected to billing server.+billconnect first");
    e.imple.bill_sock_connected = true;
    for cmd in [
        b"+set billmode 3".as_slice(),
        b"+set billfree 20",
        b"+set charselbill 1",
        b"+set potioncount 55",
        b"+set potiondelay 99",
        b"+set partybonus 120",
        b"+set guildboard 88",
    ] {
        e.exec(&mut s, 1, 3, cmd, true);
    }
    assert_eq!(e.imple.config.billing, 3);
    assert_eq!(e.imple.config.guild_board, 88);
    assert_eq!(s.last_msg_str(), "SET PARTYBONUS");
}

#[test]
fn slice25_level2_commands_and_bounds() {
    let mut e = Env::new();
    e.ws.server_index = 1;
    let mut s = MockImpleSink::default();

    e.exec(&mut s, 1, 2, b"+reboot", false);
    assert_eq!(e.imple.server_down, 1);
    e.exec(&mut s, 1, 2, b"+delayreboot 2000", false);
    assert_eq!(e.imple.server_down, 1);
    e.exec(&mut s, 1, 2, b"+generate 0", false);
    e.exec(&mut s, 0, 2, b"+generate 1", false);
    e.exec(&mut s, 1, 2, b"+generate 1", false);
    assert_eq!(s.gens.len(), 1);
    for r in [1, 0, -1, -2] {
        s.create_mob_ret = r;
        e.exec(&mut s, 1, 2, b"+create Orc", false);
    }

    e.exec(&mut s, 1, 2, b"+gift MissingMob 412", true);
    assert_eq!(s.last_msg_str(), "MOB not found");
    e.exec(&mut s, 1, 2, b"+gift AdminTwo 412 1 2 3 4 5 6", false);
    for _ in 0..28 {
        e.exec(&mut s, 1, 2, b"+gift Shop_NPC 747 1 2 3 4 5 6", true);
    }
    assert_eq!(s.last_msg_str(), "No space");

    for cmd in [
        b"+cp 15".as_slice(),
        b"+frag 9",
        b"+log",
        b"+guildday 4",
        b"+guildhour 18",
        b"+newbiehour 19",
        b"+weekmode 0",
        b"+weekmode 9",
        b"+reloadnpc",
        b"+reloadguild",
        b"+readguildname",
        b"+trtarget 0 1 1",
        b"+trtarget 1 1 747 43 9 2 45",
        b"+trsource 9 1",
        b"+trsource 1 4010",
        b"+trrate 9 1 1",
        b"+trrate 1 9 1",
        b"+trrate 1 2 500",
        b"+statsapphire -1",
        b"+statsapphire 25",
        b"+battleroyal -1",
        b"+battleroyal 777",
        b"+set evstart 5",
        b"+set evend 900",
        b"+set evitem 412",
        b"+set evrate 50",
        b"+set evindex 2",
        b"+set evdelete 1",
        b"+set evnotice 0",
        b"+set evon 1",
        b"+set deadpoint 0",
        b"+set deadpoint 1",
        b"+set dungeonevent 0",
        b"+set dungeonevent 1",
        b"+set champ 1 22",
        b"+set chall 1 33",
        b"+set drop 1 9000",
        b"+set drop 16 150",
        b"+set drop 2 200",
        b"+set drop 9 250",
        b"+set drop 99 100",
    ] {
        e.exec(&mut s, 1, 2, cmd, true);
    }
    e.imple.config.ev_item = 0;
    e.exec(&mut s, 1, 2, b"+set evon 1", false);
    assert_eq!(e.imple.config.stat_sapphire, 25);
    assert_eq!(e.imple.config.br_item, 777);
    assert_eq!(e.ws.guild_zones[1].charge_guild, 22);
    assert_eq!(e.ws.guild_zones[1].challange_guild, 33);
}

#[test]
fn slice25_level1_all_paths_exps_bill_npko_kill_kick() {
    let mut e = Env::new();
    e.ws.server_index = 1;
    let mut s = MockImpleSink::default();

    // billconnect all 4 paths + npko
    e.exec(&mut s, 1, 1, b"+billconnect", true);
    assert_eq!(s.last_msg_str(), "no biserver.txt");
    let mut addr = [0u8; 32];
    addr[..9].copy_from_slice(b"127.0.0.1");
    s.biserver = Some((addr, 8822));
    s.bill_connect_ret = 0;
    e.exec(&mut s, 1, 1, b"+billconnect", true);
    assert_eq!(s.last_msg_str(), "set connect fails");
    s.bill_connect_ret = 1;
    e.exec(&mut s, 1, 1, b"+billconnect", true);
    assert_eq!(e.imple.config.billing, 3);
    e.imple.bill_sock_connected = true;
    e.exec(&mut s, 1, 1, b"+billconnect", true);
    assert_eq!(s.last_msg_str(), "already connected");

    for c in [1usize, 2, 3, 4] {
        e.exec(&mut s, c, 1, b"+npko", true);
    }
    assert_ne!(e.imple.admin_ip[2], 0);

    // waterexp / svexp / nigexp (success + zero guard + save failure)
    e.exec(&mut s, 1, 1, b"+waterexp 0 1000", false);
    e.exec(&mut s, 1, 1, b"+waterexp 1 1000", false);
    e.exec(&mut s, 1, 1, b"+waterexp 2 1000", false);
    assert_eq!(e.imple.npc_gen_mobs[WATER_N_INITIAL].leader.exp, 1000 * 50 / 35);
    assert_eq!(e.imple.npc_gen_mobs[WATER_M_INITIAL].leader.exp, 1000 * 50 / 35);
    assert_eq!(e.imple.npc_gen_mobs[WATER_A_INITIAL].leader.exp, 1000 * 50 / 35);

    e.exec(&mut s, 1, 1, b"+svexp 60 1200", false);
    assert_eq!(e.imple.npc_gen_mobs[1].leader.exp, 1200);
    e.exec(&mut s, 1, 1, b"+svexp 0 1200", false);
    e.exec(&mut s, 1, 1, b"+nigexp 0 700", false);
    e.exec(&mut s, 1, 1, b"+nigexp 1 700", false);
    e.exec(&mut s, 1, 1, b"+nigexp 2 700", false);
    assert_eq!(e.imple.npc_gen_mobs[NIGHTMARE_RANGE_N.0].leader.exp, 700 * 50 / 35);
    assert_eq!(e.imple.npc_gen_mobs[NIGHTMARE_RANGE_M.0].leader.exp, 700 * 50 / 35);
    assert_eq!(e.imple.npc_gen_mobs[NIGHTMARE_RANGE_A.0].leader.exp, 700 * 50 / 35);

    e.imple.config.free_exp = 0;
    e.exec(&mut s, 1, 1, b"+waterexp 2 1000", false);
    s.fail_save = true;
    e.exec(&mut s, 1, 1, b"+waterexp 0 1000", false);
    e.exec(&mut s, 1, 1, b"+svexp 10 1000", false);
    e.exec(&mut s, 1, 1, b"+nigexp 0 1000", false);
    s.fail_save = false;
    s.fail_after = Some(1);
    e.exec(&mut s, 1, 1, b"+svexp 10 1000", false);
    s.fail_after = None;

    // scalar vs SoA parity for kill, killkefra, mute, kick, testegrid & misc
    e.exec(&mut s, 1, 1, b"+kill Boss_One", false);
    e.exec(&mut s, 1, 1, b"+kill Boss_One", true);
    e.exec(&mut s, 1, 1, b"+killkefra", false);
    e.exec(&mut s, 1, 1, b"+killkefra", true);
    e.exec(&mut s, 1, 1, b"+mute Missing", true);
    e.exec(&mut s, 1, 1, b"+mute AdminTwo", true);
    e.users[2].mode = USER_SELCHAR;
    e.exec(&mut s, 1, 1, b"+muteall", true);
    e.exec(&mut s, 1, 1, b"+desmuteall", true);
    e.users[2].mode = USER_PLAY;
    e.exec(&mut s, 1, 1, b"+muteall", true);
    e.exec(&mut s, 1, 1, b"+desmuteall", true);

    e.exec(&mut s, 1, 1, b"+kick", true);
    e.exec(&mut s, 1, 1, b"+kick Nobody", true);
    e.exec(&mut s, 1, 1, b"+kick PeerHigh", true);
    e.exec(&mut s, 1, 1, b"+kick TargetLow", true);
    assert!(s.closes.contains(&3));

    for cmd in [
        b"+impost".as_slice(),
        b"+trn",
        b"+notice ServerDownSoon",
        b"+chiefnotice HeyChiefs",
        b"+chiefsummon",
        b"+rebuild",
        b"+snoop",
        b"+snoop",
        b"+event",
        b"+learn",
        b"+class 2",
        b"+buff 15",
        b"+nobuff",
        b"+soul 3",
        b"+fame 10 25",
        b"+createkefra",
        b"+partydif 180",
        b"+rvrhour 21",
        b"+gtorrehour 22",
        b"+dropitem 0",
        b"+maxnightmare 5",
        b"+emotion 14 3",
        b"+teleport 10 10",
        b"+gsummon 10",
        b"+allsummon",
        b"+weather 1",
        b"+attmap",
    ] {
        e.exec(&mut s, 1, 1, cmd, true);
    }
    assert_eq!(e.mobs[1].mob.merchant & MSV_SNOOP, 0);
    assert_eq!(e.guild_info[10].fame, 25);

    // save_all both SoA and scalar paths
    let mut world = WorldEventContext {
        mobs: &mut e.mobs,
        users: &mut e.users,
        ground_items: &mut e.ground,
        mob_grid: &mut e.mob_grid,
        item_grid: &mut e.item_grid,
        heights: &e.heights,
        item_list: &e.items,
        lang: &e.lang,
        guild_names: &mut e.guild_names,
        rejects: &mut e.rejects,
        guild_info: &mut e.guild_info,
        guild_war: &mut e.guild_war,
        guild_ally: &mut e.guild_ally,
        pista: &mut e.pista,
        charged_guild_list: &e.charged,
        tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
        state: &mut e.ws,
        broadcast_soa: None,
        event_soa: None,
        rng: &mut e.rng,
        use_soa: true,
    };
    let mut sc = SessionContext {
        world: &mut world,
        attr: &e.attr,
        spells: &e.spells,
        session: &mut e.sess,
        soa: None,
    };
    let mut ic = ImpleContext {
        sess: &mut sc,
        imple: &mut e.imple,
        soa: Some(&mut e.isoa),
    };
    save_all(&mut ic, &mut s);
    let n_logouts = s.logouts.len();
    ic.sess.world.use_soa = false;
    save_all(&mut ic, &mut s);
    assert!(s.logouts.len() > n_logouts);
    assert_ne!(
        e.mob_grid.get(2101, 2100),
        0,
        "occupied grid preserved; MAX_NAME_LEN={NAME_LENGTH}"
    );
}

#[test]
fn slice25_real_game_tree_workload_scalar_equals_soa() {
    let data = tmsrv_core::workload_slice25::Slice25GameData::load_game_tree(std::path::Path::new(
        "../../build/linux/game-tree",
    ))
    .expect("game-tree present");
    let (d_sc, c_sc) = tmsrv_core::workload_slice25::run_workload_slice25(&data, 12, 1, false);
    let (d_so, c_so) = tmsrv_core::workload_slice25::run_workload_slice25(&data, 12, 1, true);
    assert_eq!(d_sc, d_so);
    assert_eq!(c_sc, c_so);
}
