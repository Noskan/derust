//! Comprehensive integration & parity tests for TMSrv Slice 21 (`Quest_Kingdom` + `Quest_Special`).

use std::path::Path;

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::{Item, ItemEffect};
use dbsrv_core::protocol::{CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_MORTAL};
use tmsrv_core::dispatch::{BroadcastSoA, DispatchSink};
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::packets::quest_wire::{
    MSG_DB_CREATE_ARCH_SIZE, MsgDbCreateArchWire, NN_CANT_WITH_ARMOR, NN_NEED_5_MATERIALS, NN_NEED_LEVEL,
    NN_NOT_EQUIP_SATURDAY, NN_SNOWIMP_CREATE_SUCCESS, NN_STAT_INITIALIZED, NN_TREASURE_MAP, TreasureEntry,
};
use tmsrv_core::packets::world_wire::{
    MSG_QUEST_OPCODE, MsgWorldParm2Wire, NPC_ARZAN_DRAGON, NPC_BLACKORACLE, NPC_CARBUNCLE_WIND, NPC_COMP_SEPHI,
    NPC_EXPLOIT_LEADER, NPC_GODGOVERNMENT, NPC_GOLD_DRAGON, NPC_GUARDA_REAL_EVT1, NPC_KIBITA, NPC_KING, NPC_KINGDOM,
    NPC_MESTREHAB, NPC_PERZEN, NPC_SOBREVIVENTE, NPC_URNAMMU, NPC_UXMAL,
};
use tmsrv_core::systems::quest_ext_soa::QuestExtSoA;
use tmsrv_core::systems::quest_ext_state::{
    QuestExtConfig, QuestExtContext, QuestExtSink, exec_msg_quest_ext, quest_local_wday,
};
use tmsrv_core::systems::quest_kingdom_a::king_sapphire_requirement;
use tmsrv_core::systems::session_state::{SessionContext, SessionRuntimeState, SessionSink};
use tmsrv_core::systems::world_event_state::{WorldEventContext, WorldEventSink, WorldEventState, WorldEventTime};
use tmsrv_core::systems::world_quest_soa::WorldQuestSoA;
use tmsrv_core::systems::world_quest_state::{WorldQuestContext, WorldQuestRuntimeState, WorldQuestSink};
use tmsrv_core::tables::effects::{EF_GRADE0, EF_SANC};
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::mob_killed_tables::PistaRoom;
use tmsrv_core::tables::spell::SpellTable;
use tmsrv_core::tables::{MAX_CARRY, MAX_GUILDZONE, MAX_ITEM, MAX_SERVER, MAX_USER, MOB_PEACE, MOB_USER, USER_PLAY};
use tmsrv_core::workload_slice21::{Slice21GameData, run_workload_slice21};
use tmsrv_core::world::grid::MobGrid;
use tmsrv_core::world::item_grid::ItemGrid;
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

#[derive(Default)]
struct TestExtSink {
    packets: Vec<(usize, Vec<u8>)>,
    db_packets: Vec<Vec<u8>>,
    user_logs: Vec<(String, String, u32)>,
    teleports: Vec<(usize, i32, i32)>,
    removed_trades: Vec<usize>,
    logouts: Vec<usize>,
}

impl DispatchSink for TestExtSink {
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

impl WorldEventSink for TestExtSink {
    fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
    fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
    fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
    fn on_update_world_item(&mut self, _: &mut [GroundItem], _: usize, _: i32, _: &mut i32) -> i32 {
        0
    }
    fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 {
        1
    }
    fn on_db_send_packet(&mut self, msg: &[u8]) {
        self.db_packets.push(msg.to_vec());
    }
    fn on_user_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.user_logs.push((msg.to_string(), tag.to_string(), ip));
    }
    fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
    fn on_write_challanger(&mut self) {}
    fn on_write_guild(&mut self) {}
    fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
    fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
}

impl SessionSink for TestExtSink {
    fn on_crack_log(&mut self, _: usize, _: &str) {}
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

impl WorldQuestSink for TestExtSink {
    fn on_remove_trade(&mut self, conn: usize) {
        self.removed_trades.push(conn);
    }
    fn on_quest_kingdom(&mut self, _: usize, _: usize, _: i32, _: i32, _: i32, _: i32) -> bool {
        false
    }
    fn on_quest_special(&mut self, _: usize, _: usize, _: i32, _: i32, _: i32, _: i32) -> bool {
        false
    }
}

impl QuestExtSink for TestExtSink {
    fn on_char_logout(&mut self, conn: usize) {
        self.logouts.push(conn);
    }
}

struct ExtHarness {
    mobs: Vec<ServerMob>,
    users: Vec<UserSessionView>,
    ground_items: Vec<GroundItem>,
    mob_grid: MobGrid,
    item_grid: ItemGrid,
    heights: HeightMap,
    attr: AttributeMap,
    items: ItemList,
    lang: LanguageTable,
    spells: SpellTable,
    guild_names: GuildNameTable,
    rejects: TmRejects,
    guild_info: Vec<GuildInfo>,
    guild_war: Vec<u16>,
    guild_ally: Vec<u16>,
    pista: [PistaRoom; 7],
    charged_guild_list: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    ws: WorldEventState,
    session_state: SessionRuntimeState,
    wq_state: WorldQuestRuntimeState,
    cfg: QuestExtConfig,
    b_soa: BroadcastSoA,
    wq_soa: WorldQuestSoA,
    ext_soa: QuestExtSoA,
    rng: W2Rng,
    sink: TestExtSink,
}

impl ExtHarness {
    fn new() -> Self {
        let mut mobs = vec![ServerMob::default(); MAX_USER + 24];
        let mut users = vec![UserSessionView::default(); MAX_USER];
        let mut mob_grid = MobGrid::new(0, 0, 4096, 4096);
        users[1].mode = USER_PLAY;
        users[1].sock_fd = 101;
        users[1].sock_active = true;
        users[1].account_name[..4].copy_from_slice(b"TST1");
        mobs[1].mode = MOB_USER;
        mobs[1].mob.mob_name[..5].copy_from_slice(b"Hero1");
        mobs[1].target_x = 2100;
        mobs[1].target_y = 2100;
        mobs[1].mob.coin = 200_000_000;
        mobs[1].mob.clan = 7;
        mobs[1].mob.guild = 1;
        mobs[1].mob.guild_level = 9;
        mobs[1].mob.base_score.level = 320;
        mobs[1].mob.base_score.str_stat = 220;
        mobs[1].mob.current_score = mobs[1].mob.base_score;
        mobs[1].mob.current_score.hp = 2000;
        mobs[1].mob.current_score.max_hp = 2000;
        mobs[1].extra.class_master = CLASS_MASTER_MORTAL;
        mob_grid.set(2100, 2100, 1);

        let lang_txt = b"\
5 NN5\tok5\n61 SN61\ts61 %s\n62 NN62\tok62\n63 NN63\tok63\n64 NN64\tok64\n\
65 SN65\ts65 %s\n66 SN66\ts66 %s\n67 NN67\tok67\n68 NN68\tok68\n\
177 DN177\ts177 %d\n178 NN178\tok178\n179 NN179\tok179\n180 NN180\tok180\n\
189 DN189\ts189 %d\n199 NN199\tok199\n200 NN200\tok200\n201 NN201\tok201\n\
202 NN202\tok202\n203 DN203\ts203 %d\n205 NN205\tok205\n229 NN229\tok229\n\
267 NN267\tok267\n268 NN268\tok268\n291 NN291\tok291\n292 NN292\tok292\n\
293 NN293\tok293\n302 NN302\tok302\n303 NN303\tok303\n305 NN305\tok305\n\
309 NN309\tok309\n311 NN311\tok311\n340 NN340\tok340\n349 NN349\tok349\n\
350 NN350\tok350\n384 NN384\tok384\n390 NN390\tok390\n420 DN420\td420 %d\n\
427 DD427\tok427\n477 SN477\ts477 %s\n478 SN478\ts478 %s\n499 NN499\tok499\n\
516 DN516\tok516\n517 DN517\tok517\n518 DN518\tok518\n519 SN519\ts519 %s\n\
523 DN523\td523 %d\n524 SN524\ts524 %s\n534 SN534\ts534 %s\n";

        let mut cfg = QuestExtConfig::default();
        cfg.treasure[0].source = 485;
        cfg.treasure[0].rate = [350, 650, 850, 950, 990];
        cfg.treasure[0].target = [
            Item::new(412, Default::default()),
            Item::new(413, Default::default()),
            Item::new(697, Default::default()),
            Item::new(1726, Default::default()),
            Item::empty(),
        ];

        Self {
            mobs,
            users,
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid,
            item_grid: ItemGrid::new(0, 0, 4096, 4096),
            heights: HeightMap::new(0, 0, 4096, 4096),
            attr: AttributeMap::new(),
            items: ItemList::new(),
            lang: LanguageTable::from_txt_bytes(lang_txt),
            spells: SpellTable::default(),
            guild_names: GuildNameTable::new(),
            rejects: TmRejects::default(),
            guild_info: vec![GuildInfo::default(); 64],
            guild_war: vec![0u16; 64],
            guild_ally: vec![0u16; 64],
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            ws: WorldEventState {
                current_time: 1000,
                ..WorldEventState::default()
            },
            session_state: SessionRuntimeState::default(),
            wq_state: WorldQuestRuntimeState::default(),
            cfg,
            b_soa: BroadcastSoA::with_capacity(MAX_USER),
            wq_soa: WorldQuestSoA::new(),
            ext_soa: QuestExtSoA::new(),
            rng: W2Rng::new(42),
            sink: TestExtSink::default(),
        }
    }

    fn set_npc(&mut self, off: usize, merc: u8, grade: Option<u8>, clan: i8, cls: u8) -> usize {
        let idx = MAX_USER + off;
        let m = &mut self.mobs[idx];
        m.mode = MOB_PEACE;
        m.mob.merchant = merc;
        m.mob.clan = clan;
        m.mob.class = cls;
        m.target_x = 2101;
        m.target_y = 2101;
        m.mob.mob_name[..4].copy_from_slice(b"Npc1");
        if let Some(g) = grade {
            m.mob.equip[0].index = 100;
            m.mob.equip[0].effects[0] = ItemEffect {
                effect: EF_GRADE0,
                value: g,
            };
        } else {
            m.mob.equip[0] = Item::empty();
        }
        self.mob_grid.set(2101, 2101, idx as u16);
        idx
    }

    fn dispatch(&mut self, conn: usize, npc: usize, confirm: i32, use_soa: bool) {
        if use_soa {
            self.b_soa.sync_from_world(&self.users[..8], &self.mobs[..8]);
            self.wq_soa.sync_from_world(&self.mobs[..8]);
            self.ext_soa.sync_carry(1, &self.mobs[1].mob.carry);
        }
        let pkt = MsgWorldParm2Wire {
            id: conn as i16,
            parm1: npc as i32,
            parm2: confirm,
        }
        .encode(MSG_QUEST_OPCODE, self.ws.current_time);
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
            broadcast_soa: use_soa.then_some(&mut self.b_soa),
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
        let mut wq = WorldQuestContext {
            sess: &mut sess,
            state: &mut self.wq_state,
            wq_soa: use_soa.then_some(&mut self.wq_soa),
        };
        let mut ctx = QuestExtContext {
            wq: &mut wq,
            cfg: &self.cfg,
            ext_soa: use_soa.then_some(&mut self.ext_soa),
        };
        exec_msg_quest_ext(&mut ctx, &mut self.sink, conn, &pkt);
    }

    fn dispatch_raw(&mut self, conn: usize, raw: &[u8]) {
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
            broadcast_soa: None,
            event_soa: None,
            rng: &mut self.rng,
            use_soa: false,
        };
        let mut sess = SessionContext {
            world: &mut world,
            attr: &self.attr,
            spells: &self.spells,
            session: &mut self.session_state,
            soa: None,
        };
        let mut wq = WorldQuestContext {
            sess: &mut sess,
            state: &mut self.wq_state,
            wq_soa: None,
        };
        let mut ctx = QuestExtContext {
            wq: &mut wq,
            cfg: &self.cfg,
            ext_soa: None,
        };
        exec_msg_quest_ext(&mut ctx, &mut self.sink, conn, raw);
    }
}

#[test]
fn quest_ext_wire_and_soa_helpers() {
    assert!(MsgDbCreateArchWire::decode(&[0u8; 10]).is_none());
    let mut name = [0u8; 16];
    name[..5].copy_from_slice(b"Arch1");
    let wire = MsgDbCreateArchWire {
        id: 7,
        mob_name: name,
        mob_class: 2,
        mortal_face: 1,
        mortal_slot: 3,
    };
    let enc = wire.encode(999);
    assert_eq!(enc.len(), MSG_DB_CREATE_ARCH_SIZE);
    let dec = MsgDbCreateArchWire::decode(&enc).expect("valid 40B wire");
    assert_eq!(dec, wire);

    let mut es = QuestExtSoA::default();
    es.sync_carry(MAX_USER + 5, &[Item::empty(); MAX_CARRY]);
    es.update_carry_slot(MAX_USER + 5, 0, 697);
    es.update_carry_slot(1, 61, 697);
    assert_eq!(
        es.count_sapphires(MAX_USER + 5, &[Item::empty(); MAX_CARRY]),
        (0, false)
    );
    es.update_carry_slot(1, 0, 697);
    es.update_carry_slot(1, 1, 4131);
    es.update_carry_slot(1, 2, 3336);
    es.update_carry_slot(1, 3, 999);
    let mut carry = [Item::empty(); MAX_CARRY];
    carry[0].index = 697;
    carry[1].index = 4131;
    carry[2].index = 3336;
    carry[3].index = 999;
    assert_eq!(es.count_sapphires(1, &carry), (11, true));

    assert_eq!(king_sapphire_requirement(1, 8), 60);
    assert_eq!(king_sapphire_requirement(2, 8), 32);
    assert_eq!(king_sapphire_requirement(4, 8), 16);
    assert_eq!(king_sapphire_requirement(16, 8), 4);
    assert_eq!(king_sapphire_requirement(32, 8), 2);
    assert_eq!(king_sapphire_requirement(64, 8), 1);
    assert_eq!(king_sapphire_requirement(8, 8), 8);
    assert_eq!(king_sapphire_requirement(8, 7), 8);
}

#[test]
fn quest_kingdom_king_and_kingdom_all_branches() {
    let mut h = ExtHarness::new();
    let king = h.set_npc(0, 14, None, 7, 0);
    let kingdom = h.set_npc(1, 26, None, 0, 0);

    // Mismatched clan exits cleanly.
    h.mobs[1].mob.clan = 8;
    h.dispatch(1, king, 1, false);
    assert!(h.sink.packets.is_empty());

    // Confirm == 0 sends sapphire prompt.
    h.mobs[1].mob.clan = 7;
    h.dispatch(1, king, 0, true);
    assert!(!h.sink.packets.is_empty());

    // Arch request via eq10=1742, eq11=1761 without 4 stones.
    h.mobs[1].mob.equip[10].index = 1742;
    h.mobs[1].mob.equip[11].index = 1761;
    h.dispatch(1, king, 1, false);
    assert_eq!(h.sink.db_packets.len(), 1);
    h.mobs[1].mode = MOB_USER;

    // 4 element stones -> 5338 Ideal Stone.
    for (k, slot) in h.mobs[1].mob.carry.iter_mut().enumerate().take(4) {
        slot.index = 5334 + k as i16;
    }
    h.dispatch(1, king, 1, true);
    assert_eq!(h.mobs[1].mob.carry[0].index, 5338);
    assert_eq!(h.mobs[1].mob.equip[10].index, 0);

    // Celestial cape upgrade (short sapphires -> prompt; sufficient -> 3197 + fame reset).
    h.mobs[1].mob.carry.fill(Item::empty());
    h.mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL;
    h.mobs[1].mob.equip[15].index = 3199;
    h.guild_info[1].fame = 500;
    h.dispatch(1, king, 1, false);
    assert_eq!(h.mobs[1].mob.equip[15].index, 3199);
    h.mobs[1].mob.carry[0].index = 4131;
    h.dispatch(1, king, 1, false);
    assert_eq!(h.mobs[1].mob.equip[15].index, 3197);
    assert_eq!(h.guild_info[1].fame, 0);

    // Mortal cape mode >= 2 blesses immediately; bypass 4081 clears equip[13]; mode 0/1 upgrades.
    h.mobs[1].extra.class_master = CLASS_MASTER_MORTAL;
    h.dispatch(1, king, 1, false); // cape_mode 2
    h.mobs[1].mob.current_score.level = 100;
    h.mobs[1].mob.equip[15].index = 548;
    h.dispatch(1, king, 1, false); // NN_NEED_LEVEL
    assert_eq!(NN_NEED_LEVEL, 180);
    h.mobs[1].mob.current_score.level = 300;
    h.mobs[1].mob.carry[0] = Item::empty();
    h.mobs[1].mob.equip[13].index = 4081;
    h.dispatch(1, king, 1, false);
    assert_eq!(h.mobs[1].mob.equip[13].index, 0);
    assert_eq!(h.mobs[1].mob.equip[15].index, 545);

    // Upgrade 3193 & 3196 & 549.
    for (src, dst) in [(3193, 3191), (3196, 3194), (549, 543)] {
        h.mobs[1].mob.equip[15].index = src;
        h.mobs[1].mob.carry[0].index = 4131;
        h.dispatch(1, king, 1, false);
        assert_eq!(h.mobs[1].mob.equip[15].index, dst);
    }

    // KINGDOM: weekend check, non-clan, confirm==0, short sapphires, valid downgrades.
    assert_eq!(NN_NOT_EQUIP_SATURDAY, 390);
    h.cfg.wall_unix_secs = 1_700_352_000; // Sunday
    assert_eq!(quest_local_wday(&h.cfg), 0);
    h.dispatch(1, kingdom, 1, false);
    h.cfg.wall_unix_secs = 1_700_000_000; // Tuesday
    h.mobs[1].mob.clan = 0;
    h.dispatch(1, kingdom, 1, true);
    h.mobs[1].mob.clan = 7;
    h.dispatch(1, kingdom, 0, true);
    h.mobs[1].mob.carry[0] = Item::empty();
    h.dispatch(1, kingdom, 1, true);
    for (src, dst) in [(543, 549), (545, 548), (3191, 3193), (3194, 3196), (3197, 3199)] {
        h.mobs[1].mob.clan = 7;
        h.mobs[1].mob.equip[15].index = src;
        h.mobs[1].mob.carry[0].index = 4131;
        h.mobs[1].mob.carry[1].index = 4131;
        h.dispatch(1, kingdom, 1, true);
        assert_eq!(h.mobs[1].mob.equip[15].index, dst);
    }
    assert_eq!(NPC_KING, 16);
    assert_eq!(NPC_KINGDOM, 17);
}

#[test]
fn quest_kingdom_urnammu_uxmal_arzan_gold_exploit_god() {
    let mut h = ExtHarness::new();
    let urnammu = h.set_npc(0, 76, None, 0, 0);
    let uxmal = h.set_npc(1, 72, None, 0, 0);
    let arzan = h.set_npc(2, 62, None, 0, 0);
    let gold = h.set_npc(3, 4, None, 0, 0);
    let exploit = h.set_npc(4, 11, None, 0, 0);
    let godgov = h.set_npc(5, 68, None, 0, 0);

    // URNAMMU guards & success.
    h.dispatch(1, urnammu, 1, false);
    h.mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL_CS;
    h.dispatch(1, urnammu, 1, false);
    h.mobs[1].mob.equip[11].index = 1762;
    h.dispatch(1, urnammu, 1, false);
    h.mobs[1].extra.fame = 2500;
    h.mobs[1].extra.save_celestial[1].base_score.special = [70, 70, 70, 70];
    h.dispatch(1, urnammu, 1, false);
    assert_eq!(h.mobs[1].extra.save_celestial[1].class, 2);
    assert_eq!(h.mobs[1].extra.fame, 500);

    // UXMAL guards & success.
    h.cfg.wall_unix_secs = 1_700_000_000; // min=13 -> busy
    h.dispatch(1, uxmal, 1, false);
    h.cfg.wall_unix_secs = 1_700_000_220; // min=17
    h.mobs[1].leader = 2;
    h.dispatch(1, uxmal, 1, false);
    h.mobs[1].leader = 0;
    h.dispatch(1, uxmal, 1, false); // missing 5134
    h.mobs[1].mob.carry[0].index = 5134;
    h.dispatch(1, uxmal, 1, false);
    assert_eq!(h.pista[0].party[0].leader_id, 1);
    h.mobs[1].mob.carry[0].index = 5134;
    h.dispatch(1, uxmal, 1, false); // duplicate leader
    h.pista[0].party[0].leader_id = 5;
    h.pista[0].party[1].leader_id = 6;
    h.dispatch(1, uxmal, 1, false); // room full

    // ARZAN_DRAGON low gold, missing mats, success in scalar & SoA.
    assert_eq!(NN_NEED_5_MATERIALS, 291);
    assert_eq!(NN_SNOWIMP_CREATE_SUCCESS, 292);
    h.mobs[1].mob.carry.fill(Item::empty());
    h.mobs[1].mob.coin = 100;
    h.dispatch(1, arzan, 1, false);
    h.mobs[1].mob.coin = 10_000_000;
    h.dispatch(1, arzan, 1, false);
    for slot in &mut h.mobs[1].mob.carry[..10] {
        slot.index = 1721;
    }
    h.mobs[1].mob.carry[10].index = 1722;
    h.mobs[1].mob.carry[11].index = 1722;
    for slot in &mut h.mobs[1].mob.carry[12..16] {
        slot.index = 1723;
    }
    h.mobs[1].mob.carry[16].index = 1724;
    h.mobs[1].mob.carry[17].index = 1725;
    h.dispatch(1, arzan, 1, false);
    assert!(h.mobs[1].mob.carry.iter().any(|it| it.index == 1726));

    // GOLD_DRAGON: 6-piece map, partial piece -> 485, x>=8 OOB-safe, roll miss, missing crystals, no weapon, sanc>0, enchant.
    h.mobs[1].mob.carry.fill(Item::empty());
    for (s, id) in [(0, 788), (1, 789), (9, 790), (10, 791), (18, 792), (19, 793)] {
        h.mobs[1].mob.carry[s].index = id;
    }
    h.dispatch(1, gold, 1, true);
    assert_eq!(NN_TREASURE_MAP, 267);
    h.mobs[1].mob.carry[0].index = 788;
    h.dispatch(1, gold, 1, false);
    assert_eq!(h.mobs[1].mob.carry[0].index, 485);

    // Place 485 at slot >= 8 (`g_pTreasure[x]` C++ OOB safety check!).
    h.mobs[1].mob.carry[0] = Item::empty();
    h.mobs[1].mob.carry[12].index = 485;
    h.rng = W2Rng::new(999);
    h.dispatch(1, gold, 1, false);

    // 7 crystals: missing -> no weapon -> sanc>0 -> success.
    h.mobs[1].mob.carry.fill(Item::empty());
    h.dispatch(1, gold, 1, false);
    for (k, slot) in h.mobs[1].mob.carry.iter_mut().enumerate().take(7) {
        slot.index = 421 + k as i16;
    }
    h.mobs[1].mob.equip[6] = Item::empty();
    h.dispatch(1, gold, 1, false);
    h.mobs[1].mob.equip[6].index = 801;
    h.mobs[1].mob.equip[6].effects[0] = ItemEffect {
        effect: EF_SANC,
        value: 3,
    };
    h.dispatch(1, gold, 1, false);
    h.mobs[1].mob.equip[6].effects[0] = ItemEffect::default();
    h.mobs[1].mob.equip[0].index = 5;
    h.dispatch(1, gold, 1, true);

    // EXPLOIT_LEADER across tm=0,1,2 & 3 level tiers, plus GODGOVERNMENT low/high kill.
    h.mobs[1].extra.mortal_quests[1] = 0;
    h.dispatch(1, exploit, 1, false);
    h.mobs[1].extra.mortal_quests[1] = 1;
    h.dispatch(1, exploit, 1, false);
    for lv in [30, 60, 90] {
        h.mobs[1].mob.carry.fill(Item::empty());
        h.mobs[1].extra.mortal_quests[1] = 2;
        h.mobs[1].mob.current_score.level = lv;
        h.dispatch(1, exploit, 1, false);
        assert_eq!(h.mobs[1].extra.mortal_quests[1], 3);
    }

    h.mobs[1].mob.carry[58].effects[2].value = 75;
    h.dispatch(1, godgov, 1, false);
    h.mobs[1].mob.carry[58].effects[2].value = 180;
    h.mobs[1].mob.carry[59].effects[1].value = 135;
    h.dispatch(1, godgov, 1, true);

    let _ = (
        NPC_URNAMMU,
        NPC_UXMAL,
        NPC_ARZAN_DRAGON,
        NPC_GOLD_DRAGON,
        NPC_EXPLOIT_LEADER,
        NPC_GODGOVERNMENT,
    );
}

#[test]
fn quest_special_all_8_npcs_and_router_guards() {
    let mut h = ExtHarness::new();
    let hab = h.set_npc(0, 31, None, 0, 0);
    let sephi = h.set_npc(1, 19, None, 0, 2);
    let oracle = h.set_npc(2, 78, None, 0, 0);
    let carb = h.set_npc(3, 120, None, 0, 0);
    h.mobs[carb].mob.short_skill = [44, 45, 255, 255];
    let perzen = h.set_npc(4, 100, Some(8), 0, 0);
    h.mobs[perzen].mob.carry[0].index = 4110;
    h.mobs[perzen].mob.carry[1].index = 3989;
    let kibita = h.set_npc(5, 74, None, 0, 0);
    let sobrev = h.set_npc(6, 100, Some(22), 0, 0);
    let guarda = h.set_npc(7, 100, Some(30), 0, 0);
    let bad_grade = h.set_npc(8, 100, None, 0, 0);
    let unmapped = h.set_npc(9, 100, Some(99), 0, 0);
    let fallback = h.set_npc(10, 99, None, 0, 0);

    // MESTREHAB: confirm=0, armor, short sapphires, RetornoHab 3336, sapphires consume, class > 3 guard.
    assert_eq!(NN_CANT_WITH_ARMOR, 205);
    assert_eq!(NN_STAT_INITIALIZED, 202);
    h.dispatch(1, hab, 0, false);
    h.mobs[1].mob.equip[2].index = 1201;
    h.dispatch(1, hab, 1, false);
    h.mobs[1].mob.equip[2] = Item::empty();
    h.dispatch(1, hab, 1, false); // short sapphires
    h.mobs[1].mob.carry[0].index = 3336;
    h.dispatch(1, hab, 1, true);
    assert_eq!(h.mobs[1].mob.carry[0].index, 0);
    for slot in &mut h.mobs[1].mob.carry[..3] {
        slot.index = 4131;
    }
    h.dispatch(1, hab, 1, false);
    h.mobs[1].mob.class = 9;
    h.mobs[1].mob.carry[0].index = 3336;
    h.dispatch(1, hab, 1, false);
    h.mobs[1].mob.class = 1;

    // COMP_SEPHI: confirm=0, short stones, success in scalar & SoA.
    h.dispatch(1, sephi, 0, false);
    h.mobs[1].mob.carry.fill(Item::empty());
    h.dispatch(1, sephi, 1, false);
    for (k, slot) in h.mobs[1].mob.carry.iter_mut().enumerate().take(8) {
        slot.index = 1744 + k as i16;
    }
    h.dispatch(1, sephi, 1, true);
    assert!(h.mobs[1].mob.carry.iter().any(|it| it.index == 1762));

    // BLACKORACLE: missing souls, short sapphires, success.
    h.mobs[1].mob.carry.fill(Item::empty());
    h.dispatch(1, oracle, 1, false);
    h.mobs[1].mob.carry[2].index = 1740;
    h.mobs[1].mob.carry[3].index = 1741;
    h.dispatch(1, oracle, 1, false);
    h.mobs[1].mob.carry[4].index = 4131;
    h.dispatch(1, oracle, 1, false);
    assert!(h.mobs[1].mob.carry.iter().any(|it| it.index == 1742));

    // CARBUNCLE_WIND: level >= 100 fail, < 100 success.
    h.dispatch(1, carb, 1, false);
    h.mobs[1].mob.current_score.level = 60;
    h.dispatch(1, carb, 1, false);

    // PERZEN: missing item -> carry[0] present.
    h.mobs[1].mob.carry.fill(Item::empty());
    h.dispatch(1, perzen, 1, false);
    h.mobs[1].mob.carry[0].index = 4110;
    h.dispatch(1, perzen, 1, false);
    assert_eq!(h.mobs[1].mob.carry[0].index, 3989);

    // KIBITA: citizen join, soul nobuff, soul buff + full affect slot, soul stone cape + logout, sorry.
    h.mobs[1].extra.citizen = 0;
    h.dispatch(1, kibita, 1, false);
    assert_eq!(h.mobs[1].extra.citizen, 1);

    h.cfg.kibita_soul = true;
    h.cfg.wall_unix_secs = 1_699_995_600; // Tue 21:00 UTC
    h.mobs[1].mob.current_score.level = 150;
    h.mobs[1].mob.carry.fill(Item::empty());
    h.dispatch(1, kibita, 1, false); // nobuff
    h.mobs[1].mob.carry[0].index = 420;
    h.dispatch(1, kibita, 1, false); // buff + teleport
    assert!(!h.sink.teleports.is_empty());

    // Affect array full returns early safely.
    for aff in &mut h.mobs[1].affect {
        aff.kind = 10;
    }
    h.mobs[1].mob.carry[0].index = 420;
    h.dispatch(1, kibita, 1, false);
    for aff in &mut h.mobs[1].affect {
        aff.kind = 0;
    }

    // Soul stone limit across clans 7, 8, and 0, plus CharLogOut trigger.
    h.mobs[1].mob.current_score.level = 370;
    for (cls, stone, clan, eq) in [(0, 5334, 7, 3194), (1, 5336, 8, 3195), (2, 5335, 0, 3196)] {
        h.mobs[1].mob.learned_skill[0] = 0;
        h.mobs[1].mob.class = cls;
        h.mobs[1].mob.clan = clan;
        h.mobs[1].mob.carry[0].index = stone;
        h.dispatch(1, kibita, 1, false);
        assert_eq!(h.mobs[1].mob.equip[15].index, eq);
    }
    assert_eq!(h.sink.logouts.len(), 3);
    h.dispatch(1, kibita, 1, false); // DN_TOWN_SORRY

    // SOBREVIVENTE & GUARDA_REAL_EVT1 missing & success.
    h.mobs[1].mob.carry.fill(Item::empty());
    h.dispatch(1, sobrev, 1, false);
    h.mobs[1].mob.carry[0].index = 4127;
    h.dispatch(1, sobrev, 1, false);
    assert_eq!(h.mobs[1].extra.kefra_ticket, 100);

    h.mobs[1].mob.carry.fill(Item::empty());
    h.dispatch(1, guarda, 1, false);
    h.mobs[1].mob.carry[0].index = 4055;
    h.dispatch(1, guarda, 1, false);
    assert_eq!(h.mobs[1].mob.carry[0].index, 0);

    // exec_msg_quest_ext guards: bad len, OOB conn, OOB npc, trade opp, trade mode, npc_mode -2/-1, fallback.
    h.dispatch_raw(1, &[0u8; 4]);
    h.dispatch_raw(0, &[0u8; 20]);
    h.dispatch(1, 0, 1, false);
    h.session_state.ext[1].trade_opponent_id = 2;
    h.dispatch(1, fallback, 1, false);
    assert_eq!(h.sink.removed_trades.len(), 2);
    h.session_state.ext[1].trade_opponent_id = 0;
    h.users[1].trade_mode = 1;
    h.dispatch(1, fallback, 1, false);
    h.users[1].trade_mode = 0;
    h.dispatch(1, bad_grade, 1, false);
    h.dispatch(1, unmapped, 1, false);
    h.dispatch(1, fallback, 1, false);
    assert_eq!(TreasureEntry::default().source, 0);
    let _ = (
        NPC_MESTREHAB,
        NPC_COMP_SEPHI,
        NPC_BLACKORACLE,
        NPC_CARBUNCLE_WIND,
        NPC_PERZEN,
        NPC_KIBITA,
        NPC_SOBREVIVENTE,
        NPC_GUARDA_REAL_EVT1,
    );
}

#[test]
fn real_game_tree_workload_slice21_scalar_equals_soa() {
    let tree = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("build/linux/game-tree");
    let data = Slice21GameData::load_game_tree(&tree).expect("load Slice21GameData");
    let (ds, cs) = run_workload_slice21(&data, 8, 1, false);
    let (da, ca) = run_workload_slice21(&data, 8, 1, true);
    assert_eq!(ds, da);
    assert_eq!(cs, ca);
}
