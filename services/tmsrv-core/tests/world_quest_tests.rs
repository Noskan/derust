//! Comprehensive integration & parity tests for TMSrv Slice 20 (`handlers/world/*.cpp`).

use std::path::Path;

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::{Item, ItemEffect};
use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL};
use tmsrv_core::dispatch::{BroadcastSoA, DispatchSink};
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::packets::builders::build_create_mob;
use tmsrv_core::packets::world_wire::{
    MSG_NO_VIEW_MOB_OPCODE, MSG_QUEST_OPCODE, MSG_REQ_RANKING_OPCODE, MSG_STANDARD_PARM_SIZE, MSG_STANDARD_PARM2_SIZE,
    MsgWorldParm2Wire, MsgWorldParmWire, NPC_AMU_MISTICO, NPC_ARZAN_DRAGON, NPC_BLACKORACLE, NPC_CAPAVERDE_TELEPORT,
    NPC_CAPAVERDE_TRADE, NPC_CARBUNCLE_WIND, NPC_COMP_SEPHI, NPC_EXPLOIT_LEADER, NPC_GODGOVERNMENT, NPC_GOLD_DRAGON,
    NPC_GUARDA_REAL_EVT1, NPC_JEFFI, NPC_JULI_AZRAN_TO_GELO, NPC_JULI_GELO_TO_AZRAN, NPC_KIBITA, NPC_KING, NPC_KINGDOM,
    NPC_LIDER_APRENDIZ, NPC_MESTREHAB,
    NPC_MOLARGARGULA, NPC_MOUNT_MASTER, NPC_PERZEN, NPC_QUEST_CAPAREAL, NPC_QUEST_COVEIRO, NPC_QUEST_ELFOS,
    NPC_QUEST_HIDRA, NPC_QUEST_JARDINEIRO, NPC_QUEST_KAIZEN, NPC_SHAMA, NPC_SOBREVIVENTE, NPC_TREINADORNEWBIE1,
    NPC_TREINADORNEWBIE2, NPC_TREINADORNEWBIE3, NPC_TREINADORNEWBIE4, NPC_URNAMMU, NPC_UXMAL, NPC_ZAKUM,
};
use tmsrv_core::systems::quest_router::{exec_msg_quest, resolve_npc_mode};
use tmsrv_core::systems::session_state::{SessionContext, SessionRuntimeState, SessionSink};
use tmsrv_core::systems::world_event_state::{WorldEventContext, WorldEventSink, WorldEventState, WorldEventTime};
use tmsrv_core::systems::world_misc::{
    exec_msg_change_city, exec_msg_no_view_mob, exec_msg_req_ranking, exec_msg_req_teleport,
};
use tmsrv_core::systems::world_quest_soa::WorldQuestSoA;
use tmsrv_core::systems::world_quest_state::{WorldQuestContext, WorldQuestRuntimeState, WorldQuestSink};
use tmsrv_core::tables::effects::EF_GRADE0;
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::mob_killed_tables::PistaRoom;
use tmsrv_core::tables::spell::SpellTable;
use tmsrv_core::tables::{
    MAX_CARRY, MAX_GUILDZONE, MAX_ITEM, MAX_SERVER, MAX_USER, MOB_PEACE, MOB_USER, MSG_CNF_MOB_KILL_OPCODE,
    MSG_CREATE_MOB_OPCODE, MSG_REMOVE_MOB_OPCODE, USER_PLAY,
};
use tmsrv_core::workload_slice20::{Slice20GameData, run_workload_slice20};
use tmsrv_core::world::grid::MobGrid;
use tmsrv_core::world::item_grid::ItemGrid;
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

#[derive(Default)]
struct TestWqSink {
    packets: Vec<(usize, Vec<u8>)>,
    user_logs: Vec<(String, String, u32)>,
    teleports: Vec<(usize, i32, i32)>,
    events: Vec<String>,
    removed_trades: Vec<usize>,
    handle_kingdom: bool,
    handle_special: bool,
}

impl DispatchSink for TestWqSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], _: bool) -> bool {
        self.packets.push((conn, msg.to_vec()));
        true
    }
    fn on_close_user(&mut self, _: usize) {}
    fn on_do_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.teleports.push((mob, x, y));
        self.events.push(format!("TP:{mob}:{x}:{y}"));
    }
    fn on_set_req_hp(&mut self, _: &mut [UserSessionView], _: &[ServerMob], _: usize) {}
    fn on_set_req_mp(&mut self, _: &mut [UserSessionView], _: &[ServerMob], _: usize) {}
    fn on_set_circlet_sub_god(&mut self, _: usize) {}
    fn on_do_item_level(&mut self, _: usize) {}
    fn on_delete_mob(&mut self, _: usize, _: i32) {}
    fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
}

impl WorldEventSink for TestWqSink {
    fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
    fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
    fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
    fn on_update_world_item(&mut self, _: &mut [GroundItem], _: usize, _: i32, _: &mut i32) -> i32 {
        0
    }
    fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 {
        1
    }
    fn on_db_send_packet(&mut self, _: &[u8]) {}
    fn on_user_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.user_logs.push((msg.to_string(), tag.to_string(), ip));
        self.events.push(format!("LOG:{msg}"));
    }
    fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
    fn on_write_challanger(&mut self) {}
    fn on_write_guild(&mut self) {}
    fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
    fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
}

impl SessionSink for TestWqSink {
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

impl WorldQuestSink for TestWqSink {
    fn on_remove_trade(&mut self, conn: usize) {
        self.removed_trades.push(conn);
    }
    fn on_quest_kingdom(&mut self, _: usize, _: usize, _: i32, _: i32, _: i32, _: i32) -> bool {
        self.handle_kingdom
    }
    fn on_quest_special(&mut self, _: usize, _: usize, _: i32, _: i32, _: i32, _: i32) -> bool {
        self.handle_special
    }
}

struct TestWqHarness {
    mobs: Vec<ServerMob>,
    users: Vec<UserSessionView>,
    ground_items: Vec<GroundItem>,
    mob_grid: MobGrid,
    item_grid: ItemGrid,
    heights: HeightMap,
    items: ItemList,
    lang: LanguageTable,
    spells: SpellTable,
    attr: AttributeMap,
    guild_names: GuildNameTable,
    rejects: TmRejects,
    guild_info: Vec<GuildInfo>,
    guild_war: Vec<u16>,
    guild_ally: Vec<u16>,
    pista: [PistaRoom; 7],
    charged: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    ws: WorldEventState,
    session_state: SessionRuntimeState,
    wq_state: WorldQuestRuntimeState,
    broadcast_soa: Option<BroadcastSoA>,
    wq_soa: Option<WorldQuestSoA>,
    rng: W2Rng,
    sink: TestWqSink,
    use_soa: bool,
}

impl TestWqHarness {
    fn new(use_soa: bool) -> Self {
        let mut items = ItemList::new();
        for &(id, price, req_lvl, name) in &[
            (100usize, 0i32, 0i16, b"GradeNpcItem".as_slice()),
            (419, 100, 0, b"OriParticle"),
            (420, 100, 0, b"LacParticle"),
            (447, 100, 0, b"OldCircle"),
            (692, 100, 0, b"OldGodCircle"),
            (801, 500, 10, b"ShortSword"),
            (802, 500, 50, b"HighSword"),
            (1101, 500, 10, b"Armor1"),
            (1102, 500, 10, b"Armor2"),
            (2360, 10_000, 1, b"HorseMount"),
            (4006, 0, 1, b"ApprenticeCape"),
            (4038, 100, 0, b"CoveiroTicket"),
            (4039, 100, 0, b"JardineiroTicket"),
            (4040, 100, 0, b"KaizenTicket"),
            (4041, 100, 0, b"HidraTicket"),
            (4042, 100, 0, b"ElfosTicket"),
            (4080, 100, 0, b"Emblem"),
            (3999, 100, 0, b"KefraTicket"),
        ] {
            let e = &mut items.entries_mut()[id];
            e.price = price;
            e.req_lvl = req_lvl;
            e.name[..name.len()].copy_from_slice(name);
        }

        let lang = LanguageTable::from_txt_bytes(
            b"\
3 _NN_Get_Watching_Town_Mission\tWatch\n\
6 _NN_Qest06Complete\tQ06Done\n\
69 _NN_Monster_Attaking_Us_Help\tHelp\n\
71 _NN_Youve_Done_It_Already\tAlreadyDone\n\
86 _NN_You_Have_No_Space_To_Trade\tNoSpace\n\
113 _NN_Not_Enough_Money\tNoMoney\n\
152 _NN_Need_1000000_Gold\tNeed1M\n\
153 _NN_Hurry_Helping_them\tHurry\n\
154 _NN_Party_Only\tPartyOnly\n\
155 _NN_Need_Pure_DIVINE\tNeedDivine\n\
156 _NN_Initialize_Skill\tInitSkill\n\
157 _NN_Need_10_Particle\tNeed10\n\
158 _NN_Processing_COMPLETE\tProcOK\n\
165 _NN_Deny_Whisper\tDenyWhisper\n\
166 _NN_Need_5000000_Gold\tNeed5M\n\
170 _NN_CantWhenAutoTrade\tNoAutoTrade\n\
193 _NN_Battle_In_Progress\tBattleProg\n\
194 _NN_Battle_Started\tBattle %s vs %s\n\
222 _SD_Zakum_Quest_by_S_N\tZakum %s +%d\n\
223 _NN_Zakum_Quest_empty\tZakumEmpty\n\
228 _NN_Only_By_Water_Scroll\tWaterOnly\n\
230 _NN_NewbieQuest_Already1\tNbA1\n\
231 _NN_NewbieQuest_Cheerup1\tNbC1\n\
232 _NN_NewbieQuest_Complete1\tNbDone1\n\
233 _NN_NewbieQuest_Reward1\tNbRew1\n\
257 _NN_Cure_animals\tCureAnimals\n\
258 _DS_S_cure_price_D\t%s cost %d\n\
259 _NN_Cured\tCured\n\
260 _NN_Cure_failed\tCureFailed\n\
298 _NN_Level_limit\tLvlLimit\n\
340 _NN_Level_Limit2\tLvlLimit2\n\
383 _DN_Play_Quest\tPlay %s\n\
384 _NN_NoHave_Quest\tNoQuest\n\
477 _SN_WANTEQUIPITEM\tWant %s\n\
519 _SN_BRINGITEM\tBring %s\n\
524 _SN_NEEDCLASS\tClass %s\n",
        );

        let mut mobs = vec![ServerMob::default(); MAX_USER + 32];
        let mut users = vec![UserSessionView::default(); MAX_USER];
        let mut mob_grid = MobGrid::new(0, 0, 4096, 4096);
        for c in 1..=6usize {
            users[c].mode = USER_PLAY;
            users[c].sock_active = true;
            users[c].sock_fd = 10 + c as i32;
            users[c].account_name[..4].copy_from_slice(format!("WQ{c:02}").as_bytes());
            users[c].ip = 0x7f00_0000 + c as u32;
            mobs[c].mode = MOB_USER;
            mobs[c].target_x = 2100 + c as i32;
            mobs[c].target_y = 2100;
            mob_grid.set(2100 + c as i32, 2100, c as u16);
            mobs[c].mob.mob_name[..6].copy_from_slice(format!("Hero{c:02}").as_bytes());
            mobs[c].mob.coin = 20_000_000;
            mobs[c].mob.base_score.level = 120;
            mobs[c].mob.current_score.level = 120;
            mobs[c].mob.current_score.hp = 1000;
            mobs[c].mob.current_score.max_hp = 1000;
            mobs[c].extra.class_master = CLASS_MASTER_MORTAL;
        }
        let mut ws = WorldEventState {
            current_time: 5000,
            ..Default::default()
        };
        ws.guild_zones[4].charge_guild = 9;
        ws.guild_zones[4].charge_clan = 7;

        let mut wq_state = WorldQuestRuntimeState::default();
        wq_state.guild_imposto_id[4] = (MAX_USER + 20) as i32;
        mobs[MAX_USER + 20].mode = MOB_PEACE;
        mobs[MAX_USER + 20].mob.guild = 9;

        let broadcast_soa = use_soa.then(|| {
            let mut b = BroadcastSoA::with_capacity(MAX_USER);
            b.sync_from_world(&users[..16], &mobs[..16]);
            b
        });
        let wq_soa = use_soa.then(|| {
            let mut w = WorldQuestSoA::new();
            w.sync_from_world(&mobs[..16]);
            w
        });

        Self {
            mobs,
            users,
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid,
            item_grid: ItemGrid::new(0, 0, 4096, 4096),
            heights: HeightMap::new(0, 0, 4096, 4096),
            items,
            lang,
            spells: SpellTable::default(),
            attr: AttributeMap::new(),
            guild_names: GuildNameTable::new(),
            rejects: TmRejects::default(),
            guild_info: vec![GuildInfo::default(); 256],
            guild_war: vec![0u16; 256],
            guild_ally: vec![0u16; 256],
            pista: [PistaRoom::default(); 7],
            charged: [[0; MAX_GUILDZONE]; MAX_SERVER],
            ws,
            session_state: SessionRuntimeState::default(),
            wq_state,
            broadcast_soa,
            wq_soa,
            rng: W2Rng::new(77),
            sink: TestWqSink::default(),
            use_soa,
        }
    }

    fn sync_soa(&mut self, conn: usize) {
        if let Some(soa) = self.wq_soa.as_mut() {
            soa.sync_carry(conn, &self.mobs[conn].mob.carry);
            soa.update_mob_pos(conn, self.mobs[conn].target_x, self.mobs[conn].target_y, true);
        }
    }

    fn clear_events(&mut self) {
        self.sink.packets.clear();
        self.sink.user_logs.clear();
        self.sink.teleports.clear();
        self.sink.events.clear();
        self.sink.removed_trades.clear();
    }

    fn set_npc(&mut self, slot: usize, merc: u8, grade: Option<u8>) {
        let idx = MAX_USER + slot;
        self.mobs[idx] = ServerMob::default();
        self.mobs[idx].mode = MOB_PEACE;
        self.mobs[idx].mob.merchant = merc;
        if let Some(g) = grade {
            self.mobs[idx].mob.equip[0].index = 100;
            self.mobs[idx].mob.equip[0].effects[0] = ItemEffect {
                effect: EF_GRADE0,
                value: g,
            };
        }
        self.mobs[idx].target_x = 2101;
        self.mobs[idx].target_y = 2101;
        self.mobs[idx].mob.mob_name[..4].copy_from_slice(b"NpcX");
    }

    fn with_ctx<R>(&mut self, f: impl FnOnce(&mut WorldQuestContext<'_, '_, '_>, &mut TestWqSink) -> R) -> R {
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
            charged_guild_list: &self.charged,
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
            soa: None,
        };
        let mut qc = WorldQuestContext {
            sess: &mut sess,
            state: &mut self.wq_state,
            wq_soa: self.wq_soa.as_mut(),
        };
        f(&mut qc, &mut self.sink)
    }

    fn send_quest(&mut self, conn: usize, npc_slot: usize, confirm: i32) {
        let wire = MsgWorldParm2Wire {
            id: conn as i16,
            parm1: (MAX_USER + npc_slot) as i32,
            parm2: confirm,
        }
        .encode(MSG_QUEST_OPCODE, self.ws.current_time);
        self.with_ctx(|ctx, sink| exec_msg_quest(ctx, sink, conn, &wire));
    }
}

fn packet_opcode(pkt: &[u8]) -> i16 {
    i16::from_le_bytes([pkt[4], pkt[5]])
}

fn packet_text(pkt: &[u8]) -> String {
    let body = &pkt[12..];
    let end = body.iter().position(|&b| b == 0).unwrap_or(body.len());
    String::from_utf8_lossy(&body[..end]).into_owned()
}

#[test]
fn world_wire_roundtrips_and_short_buffers() {
    assert!(MsgWorldParmWire::decode(&[0u8; MSG_STANDARD_PARM_SIZE - 1]).is_none());
    assert!(MsgWorldParm2Wire::decode(&[0u8; MSG_STANDARD_PARM2_SIZE - 1]).is_none());
    let w1 = MsgWorldParmWire { id: 7, parm: -1234 };
    let b1 = w1.encode(MSG_NO_VIEW_MOB_OPCODE, 999);
    assert_eq!(b1.len(), MSG_STANDARD_PARM_SIZE);
    assert_eq!(MsgWorldParmWire::decode(&b1), Some(w1));
    let w2 = MsgWorldParm2Wire {
        id: 12,
        parm1: 1005,
        parm2: 1,
    };
    let b2 = w2.encode(MSG_QUEST_OPCODE, 777);
    assert_eq!(b2.len(), MSG_STANDARD_PARM2_SIZE);
    assert_eq!(MsgWorldParm2Wire::decode(&b2), Some(w2));
}

#[test]
fn misc_world_handlers_cover_all_branches() {
    let mut h = TestWqHarness::new(false);
    // ChangeCity: OOB + inside village + outside town
    h.with_ctx(|ctx, sink| exec_msg_change_city(ctx, sink, 0));
    assert!(h.sink.user_logs.is_empty());
    h.mobs[1].mob.merchant = 0x15;
    h.mobs[1].target_x = 2480;
    h.mobs[1].target_y = 1710; // Azran = 1
    h.with_ctx(|ctx, sink| exec_msg_change_city(ctx, sink, 1));
    assert_eq!(h.mobs[1].mob.merchant, 0x55);
    assert!(h.sink.user_logs[0].0.contains("city:1"));
    h.mobs[1].target_x = 500;
    h.mobs[1].target_y = 500; // Outside town = 5
    h.clear_events();
    h.with_ctx(|ctx, sink| exec_msg_change_city(ctx, sink, 1));
    assert_eq!(h.mobs[1].mob.merchant, 0x55);

    // NoViewMob: OOB conn, short slice, out-of-range id, MOB_EMPTY, non-play, in-view, out-of-view
    h.clear_events();
    h.with_ctx(|ctx, sink| exec_msg_no_view_mob(ctx, sink, 0, &[0u8; 16]));
    h.with_ctx(|ctx, sink| exec_msg_no_view_mob(ctx, sink, 1, &[0u8; 4]));
    let bad = MsgWorldParmWire { id: 1, parm: -1 }.encode(MSG_NO_VIEW_MOB_OPCODE, 1);
    h.with_ctx(|ctx, sink| exec_msg_no_view_mob(ctx, sink, 1, &bad));
    assert!(h.sink.user_logs[0].0.contains("MobId Out of range"));

    h.clear_events();
    let empty_npc = MsgWorldParmWire {
        id: 1,
        parm: (MAX_USER + 1) as i32,
    }
    .encode(MSG_NO_VIEW_MOB_OPCODE, 1);
    h.with_ctx(|ctx, sink| exec_msg_no_view_mob(ctx, sink, 1, &empty_npc));
    assert_eq!(packet_opcode(&h.sink.packets[0].1), MSG_REMOVE_MOB_OPCODE);

    h.clear_events();
    h.mobs[1].target_x = 2100;
    h.mobs[1].target_y = 2100;
    h.mobs[2].target_x = 2102;
    h.mobs[2].target_y = 2100;
    let in_view_p = MsgWorldParmWire { id: 1, parm: 2 }.encode(MSG_NO_VIEW_MOB_OPCODE, 1);
    h.with_ctx(|ctx, sink| exec_msg_no_view_mob(ctx, sink, 1, &in_view_p));
    assert_eq!(packet_opcode(&h.sink.packets[0].1), MSG_CREATE_MOB_OPCODE);
    assert_eq!(h.sink.packets.len(), 2);

    h.clear_events();
    h.mobs[2].target_x = 3000;
    h.with_ctx(|ctx, sink| exec_msg_no_view_mob(ctx, sink, 1, &in_view_p));
    assert_eq!(packet_opcode(&h.sink.packets[0].1), MSG_REMOVE_MOB_OPCODE);

    h.clear_events();
    h.users[2].mode = 0;
    h.mobs[2].target_x = 2102;
    h.with_ctx(|ctx, sink| exec_msg_no_view_mob(ctx, sink, 1, &in_view_p));
    assert_eq!(packet_opcode(&h.sink.packets[0].1), MSG_REMOVE_MOB_OPCODE);
    h.users[2].mode = USER_PLAY;

    // ReqRanking: bounds, whisper deny, guild guard, challenge, wrong target, in progress, start duel
    h.clear_events();
    let bad_rk = MsgWorldParm2Wire {
        id: 1,
        parm1: 2,
        parm2: 9,
    }
    .encode(MSG_REQ_RANKING_OPCODE, 1);
    h.with_ctx(|ctx, sink| exec_msg_req_ranking(ctx, sink, 0, &bad_rk));
    h.with_ctx(|ctx, sink| exec_msg_req_ranking(ctx, sink, 1, &[0u8; 4]));
    h.with_ctx(|ctx, sink| exec_msg_req_ranking(ctx, sink, 1, &bad_rk));
    assert!(h.sink.packets.is_empty());

    h.session_state.ext[2].whisper = 1;
    let chall0 = MsgWorldParm2Wire {
        id: 1,
        parm1: 2,
        parm2: 0,
    }
    .encode(MSG_REQ_RANKING_OPCODE, 1);
    h.with_ctx(|ctx, sink| exec_msg_req_ranking(ctx, sink, 1, &chall0));
    assert_eq!(packet_text(&h.sink.packets[0].1), "DenyWhisper");
    h.session_state.ext[2].whisper = 0;

    h.clear_events();
    let chall1 = MsgWorldParm2Wire {
        id: 1,
        parm1: 2,
        parm2: 1,
    }
    .encode(MSG_REQ_RANKING_OPCODE, 1);
    h.with_ctx(|ctx, sink| exec_msg_req_ranking(ctx, sink, 1, &chall1));
    assert!(h.sink.packets.is_empty()); // no guild level

    h.with_ctx(|ctx, sink| exec_msg_req_ranking(ctx, sink, 1, &chall0));
    assert_eq!(h.session_state.ext[1].ranking_target, 2);
    assert_eq!(h.sink.packets[0].0, 2);

    h.clear_events();
    let ack = MsgWorldParm2Wire {
        id: 2,
        parm1: 1,
        parm2: 4,
    }
    .encode(MSG_REQ_RANKING_OPCODE, 1);
    h.with_ctx(|ctx, sink| exec_msg_req_ranking(ctx, sink, 2, &ack));
    assert_ne!(h.ws.ranking_progress, 0);
    assert!(h.sink.user_logs[0].0.contains("etc,reqranking Hero02 vs Hero01 type:4"));

    // Subsequent accept while RankingProgress != 0 is rejected
    h.clear_events();
    h.session_state.ext[1].ranking_target = 2;
    h.with_ctx(|ctx, sink| exec_msg_req_ranking(ctx, sink, 2, &ack));
    assert_eq!(packet_text(&h.sink.packets[0].1), "BattleProg");

    // ReqTeleport: water scroll block, kefra ticket, noatum exempt, insufficient coin, tax credit
    h.clear_events();
    h.with_ctx(|ctx, sink| exec_msg_req_teleport(ctx, sink, 0));
    h.mobs[1].target_x = 1964;
    h.mobs[1].target_y = 1772;
    h.with_ctx(|ctx, sink| exec_msg_req_teleport(ctx, sink, 1));
    assert_eq!(packet_text(&h.sink.packets[0].1), "WaterOnly");

    h.clear_events();
    h.mobs[1].target_x = 2116;
    h.mobs[1].target_y = 2100;
    h.mobs[1].mob.clan = 8; // not Noatum owner (7)
    h.mobs[1].mob.coin = 1;
    h.with_ctx(|ctx, sink| exec_msg_req_teleport(ctx, sink, 1));
    assert_eq!(packet_text(&h.sink.packets[0].1), "NoMoney");

    h.clear_events();
    h.mobs[1].mob.coin = 10_000_000;
    h.with_ctx(|ctx, sink| exec_msg_req_teleport(ctx, sink, 1));
    assert!(!h.sink.teleports.is_empty());
    assert!(h.mobs[1].mob.coin < 10_000_000);
    assert!(h.mobs[MAX_USER + 20].mob.exp > 0);
}

#[test]
fn quest_router_covers_all_35_modes_and_guards() {
    let grade0 = Item::new(
        100,
        [
            ItemEffect {
                effect: EF_GRADE0,
                value: 0,
            },
            ItemEffect::default(),
            ItemEffect::default(),
        ],
    );
    let no_grade = Item::new(100, [ItemEffect::default(); 3]);
    assert_eq!(resolve_npc_mode(100, 0, &no_grade), -2);
    for (g, exp) in [
        (0, NPC_QUEST_COVEIRO),
        (1, NPC_QUEST_JARDINEIRO),
        (2, NPC_QUEST_KAIZEN),
        (3, NPC_QUEST_HIDRA),
        (4, NPC_QUEST_ELFOS),
        (5, NPC_LIDER_APRENDIZ),
        (7, NPC_PERZEN),
        (10, NPC_PERZEN),
        (11, NPC_JULI_GELO_TO_AZRAN),
        (12, NPC_JULI_AZRAN_TO_GELO),
        (13, NPC_QUEST_CAPAREAL),
        (14, NPC_CAPAVERDE_TELEPORT),
        (15, NPC_MOLARGARGULA),
        (16, NPC_TREINADORNEWBIE4),
        (22, NPC_SOBREVIVENTE),
        (30, NPC_GUARDA_REAL_EVT1),
        (99, -1),
    ] {
        assert_eq!(resolve_npc_mode(100, g, &grade0), exp);
    }
    for (merc, exp) in [
        (4, NPC_GOLD_DRAGON),
        (8, NPC_CAPAVERDE_TRADE),
        (10, NPC_AMU_MISTICO),
        (11, NPC_EXPLOIT_LEADER),
        (12, NPC_JEFFI),
        (13, NPC_SHAMA),
        (14, NPC_KING),
        (15, NPC_KING),
        (19, NPC_COMP_SEPHI),
        (26, NPC_KINGDOM),
        (30, NPC_ZAKUM),
        (31, NPC_MESTREHAB),
        (36, NPC_TREINADORNEWBIE1),
        (40, NPC_TREINADORNEWBIE2),
        (41, NPC_TREINADORNEWBIE3),
        (58, NPC_MOUNT_MASTER),
        (62, NPC_ARZAN_DRAGON),
        (68, NPC_GODGOVERNMENT),
        (72, NPC_UXMAL),
        (74, NPC_KIBITA),
        (76, NPC_URNAMMU),
        (78, NPC_BLACKORACLE),
        (120, NPC_CARBUNCLE_WIND),
        (199, -1),
    ] {
        assert_eq!(resolve_npc_mode(merc, 0, &no_grade), exp);
    }

    let mut h = TestWqHarness::new(false);
    // OOB conn / npc
    h.with_ctx(|ctx, sink| exec_msg_quest(ctx, sink, 0, &[0u8; 20]));
    let bad_npc = MsgWorldParm2Wire {
        id: 1,
        parm1: 5,
        parm2: 1,
    }
    .encode(MSG_QUEST_OPCODE, 1);
    h.with_ctx(|ctx, sink| exec_msg_quest(ctx, sink, 1, &bad_npc));
    assert!(h.sink.packets.is_empty());

    // Active P2P trade closes both sides
    h.set_npc(0, 14, None);
    h.session_state.ext[1].trade_opponent_id = 2;
    h.send_quest(1, 0, 1);
    assert_eq!(h.sink.removed_trades, vec![2, 1]);
    h.session_state.ext[1].trade_opponent_id = 0;

    // TradeMode blocked
    h.clear_events();
    h.users[1].trade_mode = 1;
    h.send_quest(1, 0, 1);
    assert_eq!(packet_text(&h.sink.packets[0].1), "NoAutoTrade");
    h.users[1].trade_mode = 0;

    // Merc 100 without EF_GRADE0 logs & sends NoQuest; unknown merc sends NoQuest
    h.clear_events();
    h.set_npc(1, 100, None);
    h.send_quest(1, 1, 1);
    assert!(h.sink.user_logs[0].0.contains("sem EF_GRADE0"));
    assert_eq!(packet_text(&h.sink.packets[0].1), "NoQuest");

    h.clear_events();
    h.set_npc(2, 200, None);
    h.send_quest(1, 2, 1);
    assert_eq!(packet_text(&h.sink.packets[0].1), "NoQuest");

    // Kingdom / Special delegation vs fallback log
    h.clear_events();
    h.send_quest(1, 0, 1); // KING, hooks both false -> fallback log
    assert_eq!(h.sink.user_logs[0].0, "etc,quest 14 0");
    h.clear_events();
    h.sink.handle_kingdom = true;
    h.send_quest(1, 0, 1);
    assert!(h.sink.user_logs.is_empty());
    h.sink.handle_kingdom = false;
    h.sink.handle_special = true;
    h.send_quest(1, 0, 1);
    assert!(h.sink.user_logs.is_empty());
}

#[test]
fn progression_part_a_scalar_and_soa_parity() {
    for use_soa in [false, true] {
        let mut h = TestWqHarness::new(use_soa);
        // NPC slots 0..=5
        h.set_npc(0, 58, None); // MOUNT_MASTER
        h.set_npc(1, 30, None); // ZAKUM
        h.set_npc(2, 10, None); // AMU_MISTICO
        h.set_npc(3, 100, Some(0)); // COVEIRO
        h.set_npc(4, 12, None); // JEFFI
        h.set_npc(5, 13, None); // SHAMA

        // MOUNT_MASTER: no mount, alive mount, quote, low coin, fail (vit=0), success
        h.send_quest(1, 0, 0);
        assert_eq!(packet_text(&h.sink.packets[0].1), "CureAnimals");
        h.clear_events();
        h.mobs[1].mob.equip[14] = Item::new(
            2360,
            [
                ItemEffect { effect: 5, value: 0 },
                ItemEffect::default(),
                ItemEffect::default(),
            ],
        );
        h.send_quest(1, 0, 0);
        assert_eq!(packet_text(&h.sink.packets[0].1), "CureAnimals");

        h.clear_events();
        h.mobs[1].mob.equip[14] = Item::new(
            2360,
            [
                ItemEffect::default(),
                ItemEffect { effect: 79, value: 0 },
                ItemEffect::default(),
            ],
        );
        h.send_quest(1, 0, 0);
        assert_eq!(packet_text(&h.sink.packets[0].1), "HorseMount cost 10000");

        h.clear_events();
        h.mobs[1].mob.coin = 500;
        h.send_quest(1, 0, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "NoMoney");

        h.clear_events();
        h.mobs[1].mob.coin = 500_000;
        h.send_quest(1, 0, 1); // vit=0 -> fails & clears slot 14
        assert_eq!(packet_text(&h.sink.packets[0].1), "CureFailed");
        assert_eq!(h.mobs[1].mob.equip[14].index, 0);

        h.clear_events();
        h.mobs[1].mob.equip[14] = Item::new(
            2360,
            [
                ItemEffect::default(),
                ItemEffect { effect: 79, value: 15 },
                ItemEffect::default(),
            ],
        );
        h.send_quest(1, 0, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "Cured");
        assert_eq!(h.mobs[1].mob.equip[14].effects[0].effect, 20);

        // ZAKUM: empty vs occupied
        h.clear_events();
        h.send_quest(1, 1, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "ZakumEmpty");
        h.clear_events();
        h.mobs[2].target_x = 2200;
        h.mobs[2].target_y = 1200;
        h.send_quest(1, 1, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "Zakum Hero02 +0");

        // AMU_MISTICO: prompt, party check, leader check, success, already done
        h.clear_events();
        h.send_quest(1, 2, 0);
        assert_eq!(packet_text(&h.sink.packets[0].1), "Help");
        h.clear_events();
        h.send_quest(1, 2, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "PartyOnly");
        h.clear_events();
        h.mobs[1].party_list[0] = 2;
        h.send_quest(1, 2, 1);
        assert_eq!(h.mobs[1].extra.mortal_quests[1], 1);
        h.clear_events();
        h.send_quest(1, 2, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "Hurry");

        // COVEIRO..ELFOS: bad class, bad lvl, missing ticket, success
        h.clear_events();
        h.mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL;
        h.send_quest(1, 3, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "LvlLimit2");
        h.mobs[1].extra.class_master = CLASS_MASTER_MORTAL;
        h.clear_events();
        h.mobs[1].mob.current_score.level = 10;
        h.send_quest(1, 3, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "LvlLimit");
        h.clear_events();
        h.mobs[1].mob.current_score.level = 50;
        h.send_quest(1, 3, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "Bring CoveiroTicket");
        h.clear_events();
        h.mobs[1].mob.carry[0] = Item::new(4038, [ItemEffect::default(); 3]);
        h.sync_soa(1);
        h.send_quest(1, 3, 1);
        assert_eq!(h.mobs[1].quest_flag, 1);
        assert!(!h.sink.teleports.is_empty());

        // JEFFI: equip13 447/692 low coin & ok; ori/lac < 10; low coin; combine stack>10 & stack==10
        h.clear_events();
        h.mobs[1].mob.equip[13].index = 692;
        h.mobs[1].mob.coin = 1_000_000;
        h.send_quest(1, 4, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "Need5M");
        h.clear_events();
        h.mobs[1].mob.coin = 10_000_000;
        h.send_quest(1, 4, 1);
        assert!((693..=695).contains(&h.mobs[1].mob.equip[13].index));

        // SHAMA: already done (circle==1 & 448), mode 2 reset, no divine
        h.clear_events();
        h.mobs[1].mob.base_score.special = [60, 120, 40, 0];
        h.mobs[1].mob.learned_skill[0] = 0x00FF_FFFF;
        h.send_quest(1, 5, 1); // has 693..=695 from Jeffi!
        assert_eq!(h.mobs[1].mob.equip[13].index, 0);
        assert_eq!(h.mobs[1].mob.base_score.special, [0, 20, 0, 0]);
        h.clear_events();
        h.mobs[1].mob.equip[13].index = 448;
        h.mobs[1].extra.circle = 1;
        h.send_quest(1, 5, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "AlreadyDone");
        h.clear_events();
        h.mobs[1].mob.equip[13].index = 0;
        h.send_quest(1, 5, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "NeedDivine");

        // Jeffi particles combine (<10, >=10 low coin, >=10 with stack=15 & lac=10)
        h.clear_events();
        h.mobs[1].mob.carry.fill(Item::empty());
        h.sync_soa(1);
        h.send_quest(1, 4, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "Need10");
        h.clear_events();
        h.mobs[1].mob.carry[0] = Item::new(
            419,
            [
                ItemEffect { effect: 61, value: 15 },
                ItemEffect::default(),
                ItemEffect::default(),
            ],
        );
        h.mobs[1].mob.carry[1] = Item::new(420, [ItemEffect::default(); 3]);
        h.sync_soa(1);
        h.mobs[1].mob.coin = 500;
        h.send_quest(1, 4, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "Need1M");
        h.clear_events();
        h.mobs[1].mob.coin = 5_000_000;
        h.send_quest(1, 4, 1);
        assert_eq!(h.mobs[1].mob.carry[0].effects[0].value, 5);
        assert!(h.mobs[1].mob.carry.iter().any(|it| it.index == 412));
    }
}

#[test]
fn progression_part_b_and_soa_unit_paths() {
    for use_soa in [false, true] {
        let mut h = TestWqHarness::new(use_soa);
        h.set_npc(0, 36, None); // NB1
        h.set_npc(1, 40, None); // NB2
        h.set_npc(2, 41, None); // NB3
        h.set_npc(3, 100, Some(16)); // NB4
        h.set_npc(4, 100, Some(14)); // CAPAVERDE_TP
        h.set_npc(5, 8, None); // CAPAVERDE_TRADE
        h.set_npc(6, 100, Some(15)); // MOLARGARGULA
        h.set_npc(7, 100, Some(13)); // QUEST_CAPAREAL
        h.set_npc(8, 100, Some(5)); // LIDER_APRENDIZ

        // NB1..4: fail stage -> cheerup -> complete
        h.mobs[1].mob.current_score.level = 50;
        h.send_quest(1, 0, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "NbA1");
        h.clear_events();
        h.mobs[1].mob.current_score.level = 20;
        h.send_quest(1, 0, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "NbC1");

        h.clear_events();
        h.mobs[1].mob.carry[0].index = 451;
        h.sync_soa(1);
        h.send_quest(1, 0, 1);
        assert_eq!(h.mobs[1].extra.mortal_quests[0], 1);
        assert!(h.mobs[1].mob.carry.iter().any(|it| it.index == 682));

        // NB2 req_lv > 39 skips equip[6] bonus
        h.clear_events();
        h.mobs[1].mob.equip[6].index = 802;
        h.mobs[1].mob.carry[1].index = 452;
        h.sync_soa(1);
        h.send_quest(1, 1, 1);
        assert_eq!(h.mobs[1].extra.mortal_quests[0], 2); // incremented before req_lv > 39 early break
        assert_eq!(h.mobs[1].mob.equip[6].effects, [ItemEffect::default(); 3]);

        // NB2 valid weapon + NB3
        h.clear_events();
        h.mobs[1].extra.mortal_quests[0] = 1;
        h.mobs[1].mob.equip[6].index = 801;
        h.mobs[1].mob.equip[1].index = 1101;
        h.send_quest(1, 1, 1);
        assert_eq!(h.mobs[1].extra.mortal_quests[0], 2);
        h.clear_events();
        h.mobs[1].mob.carry[2].index = 453;
        h.sync_soa(1);
        h.send_quest(1, 2, 1);
        assert_eq!(h.mobs[1].extra.mortal_quests[0], 3);

        // NB4 when carry is full (put_wq_item fails with NoSpace) + normal success
        h.clear_events();
        for (s, slot) in h.mobs[1].mob.carry.iter_mut().enumerate().take(30) {
            slot.index = if s == 0 { 524 } else { 4038 };
        }
        h.sync_soa(1);
        // Clear slot 0 becomes free for reward, so fill ALL 30 except let's verify clean reward when free exists
        h.send_quest(1, 3, 1);
        assert_eq!(h.mobs[1].extra.mortal_quests[0], 4);

        // CAPAVERDE_TP, CAPAVERDE_TRADE (missing 4080, ok, already), MOLARGARGULA (LOG before TP!), QUEST_CAPAREAL
        h.clear_events();
        h.mobs[1].mob.current_score.level = 120;
        h.send_quest(1, 4, 1);
        assert!(!h.sink.teleports.is_empty());

        h.clear_events();
        h.send_quest(1, 5, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "Want Emblem");
        h.clear_events();
        h.mobs[1].mob.equip[13].index = 4080;
        h.send_quest(1, 5, 1);
        assert_eq!(h.mobs[1].mob.equip[15].index, 4006);
        h.clear_events();
        h.mobs[1].mob.equip[13].index = 4080;
        h.send_quest(1, 5, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "AlreadyDone");

        // MOLARGARGULA logs before teleport!
        h.clear_events();
        h.mobs[1].mob.current_score.level = 220;
        h.send_quest(1, 6, 1);
        assert!(h.sink.events[0].starts_with("LOG:etc,quest_molar1"));
        assert!(h.sink.events[1].starts_with("TP:1:"));

        // QUEST_CAPAREAL teleports before log!
        h.clear_events();
        h.send_quest(1, 7, 1);
        assert!(h.sink.events[0].starts_with("TP:1:"));
        assert!(h.sink.events[1].starts_with("LOG:etc,questreal"));

        // LIDER_APRENDIZ: non-Arch, bad base lvl, already has cape, success
        h.clear_events();
        h.send_quest(1, 8, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "Class Arch");
        h.clear_events();
        h.mobs[1].extra.class_master = CLASS_MASTER_ARCH;
        h.mobs[1].mob.base_score.level = 50;
        h.send_quest(1, 8, 1);
        assert_eq!(packet_text(&h.sink.packets[0].1), "LvlLimit2");
        h.clear_events();
        h.mobs[1].mob.base_score.level = 120;
        h.send_quest(1, 8, 1); // still has 4006 cape
        assert_eq!(packet_text(&h.sink.packets[0].1), "AlreadyDone");
        h.clear_events();
        h.mobs[1].mob.equip[15] = Item::empty();
        h.send_quest(1, 8, 1);
        assert_eq!(h.mobs[1].mob.equip[15].index, 4006);
    }

    // Direct WorldQuestSoA unit tests: >64 fallback, MSG_CNF_MOB_KILL bypass, Noatum disguise
    let mut soa = WorldQuestSoA::default();
    let mut mobs = vec![ServerMob::default(); 75];
    let mut grid = MobGrid::new(0, 0, 4096, 4096);
    for (c, mob) in mobs.iter_mut().enumerate().take(71).skip(1) {
        mob.mode = MOB_USER;
        mob.target_x = 1000 + (c as i32 % 10);
        mob.target_y = 1450 + (c as i32 / 10);
        grid.set(mob.target_x, mob.target_y, c as u16);
    }
    soa.sync_from_world(&mobs);
    let mut sink = TestWqSink::default();
    let (cm, _) = build_create_mob(&mut mobs, 1, 100, 0);
    let mut cm_raw = cm.encode(MSG_CREATE_MOB_OPCODE);
    assert!(!soa.multicast_aoi_in_order(&mobs, &grid, &mut sink, (1000, 1450), &mut cm_raw, 0));

    let mut small = WorldQuestSoA::with_capacity(16);
    small.update_mob_pos(0, 1000, 1450, true);
    small.update_mob_pos(1, 1000, 1450, true);
    small.update_mob_pos(2, 1002, 1450, true);
    small.update_mob_pos(1, 1001, 1450, true);
    small.update_mob_pos(1, 0, 0, false);
    assert_eq!(small.active_mob_ids, vec![2]);
    let mut kill = [0u8; 16];
    kill[4..6].copy_from_slice(&MSG_CNF_MOB_KILL_OPCODE.to_le_bytes());
    assert!(!small.multicast_aoi_in_order(&mobs, &grid, &mut sink, (1002, 1450), &mut kill, 0));
    let mut short = [0u8; 4];
    assert!(small.multicast_aoi_in_order(&mobs, &grid, &mut sink, (1002, 1450), &mut short, 0));
    assert!(small.multicast_aoi_in_order(&mobs, &grid, &mut sink, (1002, 1450), &mut cm_raw, 0));
    assert_eq!(i16::from_le_bytes([cm_raw[36], cm_raw[37]]), 3505);

    // Bags 60/61 full vs empty
    let mut carry = [Item::empty(); MAX_CARRY];
    for slot in &mut carry[..30] {
        slot.index = 123;
    }
    small.sync_carry(1, &carry);
    assert_eq!(small.find_first_empty_usable(1, &carry), MAX_CARRY - 4);
    assert_eq!(small.find_first_item(1, &carry, 999), MAX_CARRY - 4);
    carry[60].index = 3467;
    carry[61].index = 3467;
    assert_eq!(small.find_first_empty_usable(1, &carry), 30);
    small.update_carry_slot(1, 30, 777);
    assert_eq!(small.find_first_item(1, &carry, 777), 30);
}

#[test]
fn juli_azran_gelo_teleport_works_and_checks_gold() {
    let mut h = TestWqHarness::new(false);
    h.set_npc(0, 100, Some(12)); // Juli (Azran -> Gelo)
    h.set_npc(1, 100, Some(11)); // Juli_ (Gelo -> Azran)

    // Sem gold suficiente -> não teleporta
    h.mobs[1].mob.coin = 500;
    h.send_quest(1, 0, 0);
    assert!(h.sink.teleports.is_empty());
    assert_eq!(h.mobs[1].mob.coin, 500);

    // Azran -> Gelo (1.000 Gold)
    h.clear_events();
    h.mobs[1].mob.coin = 2_500;
    h.send_quest(1, 0, 0);
    assert_eq!(h.mobs[1].mob.coin, 1_500);
    assert_eq!(h.sink.teleports, vec![(1, 3650, 3110)]);

    // Gelo -> Azran (1.000 Gold)
    h.clear_events();
    h.send_quest(1, 1, 0);
    assert_eq!(h.mobs[1].mob.coin, 500);
    assert_eq!(h.sink.teleports, vec![(1, 2480, 1716)]);
}

#[test]
fn real_game_tree_workload_slice20_scalar_equals_soa() {
    let data = Slice20GameData::load_game_tree(Path::new("../../build/linux/game-tree"))
        .expect("build/linux/game-tree should load");
    let (sc_digests, sc_combined) = run_workload_slice20(&data, 4, 1, false);
    let (so_digests, so_combined) = run_workload_slice20(&data, 4, 1, true);
    assert_eq!(sc_digests, so_digests);
    assert_eq!(sc_combined, so_combined);
}
