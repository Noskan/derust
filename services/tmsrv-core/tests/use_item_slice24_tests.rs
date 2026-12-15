//! Comprehensive integration & parity tests for TMSrv Slice 24 (`UseItem_Quests.cpp`).

use std::path::Path;

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::{Item, ItemEffect};
use dbsrv_core::protocol::{
    CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL,
};
use tmsrv_core::dispatch::{BroadcastSoA, DispatchSink};
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::items::sanc::get_item_sanc;
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::packets::use_item_wire::MsgUseItemWire;
use tmsrv_core::systems::session_state::{SessionContext, SessionRuntimeState, SessionSink, SessionSoA};
use tmsrv_core::systems::use_item_soa::UseItemSoA;
use tmsrv_core::systems::use_item_state::{UseItemConfig, UseItemContext, UseItemSink, exec_msg_use_item};
use tmsrv_core::systems::whisper_state::WhisperLocalTime;
use tmsrv_core::systems::world_event_state::{WorldEventContext, WorldEventSink, WorldEventState, WorldEventTime};
use tmsrv_core::tables::effects::{EF_AMOUNT, EF_SANC, EF_VOLATILE};
use tmsrv_core::tables::item_list::{ItemList, StaticEffect};
use tmsrv_core::tables::mob_killed_tables::PistaRoom;
use tmsrv_core::tables::spawn_tables::ITEM_PLACE_CARRY;
use tmsrv_core::tables::spell::SpellTable;
use tmsrv_core::tables::world_tables::{NEXT_LEVEL, NEXT_LEVEL_CELESTIAL};
use tmsrv_core::tables::{MAX_AFFECT, MAX_GUILDZONE, MAX_ITEM, MAX_SERVER, MAX_USER, MOB_COMBAT, MOB_USER, USER_PLAY};
use tmsrv_core::workload_slice24::{Slice24GameData, run_workload_slice24};
use tmsrv_core::world::grid::MobGrid;
use tmsrv_core::world::item_grid::ItemGrid;
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

#[derive(Default)]
struct TestS24Sink {
    packets: Vec<(usize, Vec<u8>)>,
    teleports: Vec<(usize, i32, i32)>,
    deletes: Vec<(usize, i32)>,
    gens: Vec<i32>,
    puts: Vec<(usize, i16)>,
    circlets: Vec<usize>,
    item_levels: Vec<usize>,
    logouts: Vec<usize>,
    logs: Vec<String>,
}

impl DispatchSink for TestS24Sink {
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
    fn on_set_circlet_sub_god(&mut self, conn: usize) {
        self.circlets.push(conn);
    }
    fn on_do_item_level(&mut self, conn: usize) {
        self.item_levels.push(conn);
    }
    fn on_delete_mob(&mut self, mob: usize, reason: i32) {
        self.deletes.push((mob, reason));
    }
    fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
}

impl WorldEventSink for TestS24Sink {
    fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
    fn on_generate_mob(&mut self, idx: i32, _: i32, _: i32) {
        self.gens.push(idx);
    }
    fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
    fn on_update_world_item(&mut self, _: &mut [GroundItem], _: usize, _: i32, _: &mut i32) -> i32 {
        0
    }
    fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 {
        0
    }
    fn on_db_send_packet(&mut self, _: &[u8]) {}
    fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
    fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
    fn on_write_challanger(&mut self) {}
    fn on_write_guild(&mut self) {}
    fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
    fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
}

impl SessionSink for TestS24Sink {
    fn on_crack_log(&mut self, _: usize, _: &str) {}
    fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 {
        1
    }
    fn on_put_item(&mut self, conn: usize, item: &Item, _: bool) -> bool {
        self.puts.push((conn, item.index));
        true
    }
    fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
    fn on_close_socket(&mut self, _: usize) {}
    fn on_flush_socket(&mut self, _: usize) {}
}

impl UseItemSink for TestS24Sink {
    fn on_item_log(&mut self, msg: &str, _: &str, _: u32) {
        self.logs.push(msg.to_string());
    }
    fn on_add_crack_error(&mut self, _: usize, _: i32, _: i32) {}
    fn on_remove_trade(&mut self, _: usize) {}
    fn on_rebuild_generator(&mut self) {}
    fn on_char_logout(&mut self, conn: usize) {
        self.logouts.push(conn);
    }
    fn on_use_item_quests_dungeons(&mut self, _: usize, _: i32, _: i32) -> bool {
        false
    }
    fn on_use_item_gems_mithril(&mut self, _: usize, _: i32, _: i32) -> bool {
        false
    }
    fn on_use_item_extractions_specials(&mut self, _: usize, _: i32, _: i32) -> bool {
        false
    }
}

struct S24Harness {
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
    pista: [PistaRoom; 7],
    charged_guild_list: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    ws: WorldEventState,
    attr: AttributeMap,
    spells: SpellTable,
    session_state: SessionRuntimeState,
    cfg: UseItemConfig,
    rng: W2Rng,
    broadcast_soa: Option<BroadcastSoA>,
    session_soa: Option<SessionSoA>,
    use_soa: Option<UseItemSoA>,
    msg_vec: Vec<u8>,
    log_buf: [u8; 512],
}

impl S24Harness {
    fn new(use_soa: bool) -> Self {
        let mut items = ItemList::new();
        let set_vol = |items: &mut ItemList, idx: usize, vol: i16| {
            let e = &mut items.entries_mut()[idx];
            let nm = format!("Item{idx}");
            e.name[..nm.len()].copy_from_slice(nm.as_bytes());
            e.effects[0] = StaticEffect {
                effect: i16::from(EF_VOLATILE),
                value: vol,
            };
            e.compact_effects[0] = e.effects[0];
            e.compact_len = 1;
        };
        for id in 4117..=4121 {
            set_vol(&mut items, id, 191);
        }
        set_vol(&mut items, 4122, 194);
        for (id, v) in [
            (3324, 173),
            (3390, 173),
            (3325, 174),
            (3391, 174),
            (3326, 175),
            (3392, 175),
        ] {
            set_vol(&mut items, id, v);
        }
        for id in [3171, 3172, 1731] {
            set_vol(&mut items, id, 20);
        }
        for id in 3432..=3437 {
            set_vol(&mut items, id, 195);
        }
        set_vol(&mut items, 3508, 195);
        set_vol(&mut items, 5338, 211);
        set_vol(&mut items, 5137, 212);
        for id in 4106..=4109 {
            set_vol(&mut items, id, 187);
        }
        for id in [646, 647, 3378] {
            set_vol(&mut items, id, 230);
        }

        let lang = LanguageTable::from_txt_bytes(
            b"53 _NN_Level_Up\tLvlUp\n71 _NN_Youve_Done_It_Already\tDone\n172 _NN_OnlyVillage\tVillage\n178 _NN_My_King_Bless1\tBless\n205 _NN_Cant_with_armor\tArmor\n229 _NN_Party_Leader_Only\tLeader\n295 _NN_Someone_is_on_quest\tBusy\n296 _NN_Only_at_tor_alter\tAltar\n298 _NN_Level_limit\tLvLim\n340 _NN_Level_Limit2\tLvLim2\n345 _NN_CantEatMore\tNoEat\n349 _NN_Night_Limited\tNightLim\n373 _DN_Level_Limit\tLv%d\n382 _NN_Need_BeforeQuest\tBefore\n383 _DN_Play_Quest\tPlay:%s\n473 _NS_GETEXP\tExp:%d\n476 _NN_FAILURE\tFail\n532 _DD_NightmareTime\tNT:%d:%d\n",
        );

        let mut mobs = vec![ServerMob::default(); MAX_USER + 16];
        let mut users = vec![UserSessionView::default(); MAX_USER];
        let mut mob_grid = MobGrid::new(0, 0, 4096, 4096);
        for c in 1..=4usize {
            users[c].mode = USER_PLAY;
            users[c].sock_active = true;
            mobs[c].mode = MOB_USER;
            mobs[c].target_x = 2100 + c as i32;
            mobs[c].target_y = 2100;
            mobs[c].leader = -1;
            mob_grid.set(2100 + c as i32, 2100, c as u16);
            mobs[c].mob.class = (c % 4) as u8;
            mobs[c].mob.clan = 7;
            mobs[c].mob.base_score.level = 100;
            mobs[c].mob.base_score.hp = 1000;
            mobs[c].mob.base_score.max_hp = 1000;
            mobs[c].mob.base_score.mp = 500;
            mobs[c].mob.base_score.max_mp = 500;
            mobs[c].mob.current_score = mobs[c].mob.base_score;
            mobs[c].extra.class_master = CLASS_MASTER_MORTAL;
        }
        mobs[MAX_USER].mode = MOB_COMBAT;
        mobs[MAX_USER].target_x = 800;
        mobs[MAX_USER].target_y = 3650;
        mob_grid.set(800, 3650, MAX_USER as u16);

        let mut broadcast_soa = use_soa.then(|| BroadcastSoA::with_capacity(MAX_USER));
        if let Some(b) = broadcast_soa.as_mut() {
            b.sync_from_world(&users, &mobs);
        }
        let mut session_soa = use_soa.then(|| SessionSoA::with_capacity(MAX_USER));
        let session_state = SessionRuntimeState::default();
        if let Some(s) = session_soa.as_mut() {
            s.sync_from_world(&users, &mobs, &session_state.ext);
        }
        let mut use_soa_buf = use_soa.then(UseItemSoA::new);
        if let Some(u) = use_soa_buf.as_mut() {
            u.sync_from_world(&users, &mobs);
        }
        Self {
            mobs,
            users,
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid,
            item_grid: ItemGrid::new(0, 0, 4096, 4096),
            heights: HeightMap::new(0, 0, 4096, 4096),
            items,
            lang,
            guild_names: GuildNameTable::new(),
            rejects: TmRejects::default(),
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            ws: WorldEventState::default(),
            attr: AttributeMap::default(),
            spells: SpellTable::default(),
            session_state,
            cfg: UseItemConfig {
                wall_unix_secs: 1_700_002_800,
                ..UseItemConfig::default()
            },
            rng: W2Rng::new(7),
            broadcast_soa,
            session_soa,
            use_soa: use_soa_buf,
            msg_vec: Vec::new(),
            log_buf: [0; 512],
        }
    }

    fn run_use(&mut self, sink: &mut TestS24Sink, conn: usize, item: Item, item_id: u16, use_soa: bool) {
        self.mobs[conn].mob.carry[0] = item;
        let pkt = MsgUseItemWire {
            id: conn as i16,
            sour_type: ITEM_PLACE_CARRY,
            sour_pos: 0,
            dest_type: 0,
            dest_pos: 0,
            grid_x: 2100,
            grid_y: 2100,
            item_id,
        }
        .encode(100_000);
        let mut guild_info = [];
        let mut guild_war = [];
        let mut guild_ally = [];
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
            guild_info: &mut guild_info,
            guild_war: &mut guild_war,
            guild_ally: &mut guild_ally,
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
            soa: self.session_soa.as_mut(),
        };
        let mut ctx = UseItemContext {
            sess: &mut sess,
            cfg: &self.cfg,
            use_soa: self.use_soa.as_mut(),
            msg_vec: &mut self.msg_vec,
            log_buf: &mut self.log_buf,
        };
        exec_msg_use_item(&mut ctx, sink, conn, &pkt);
    }
}

#[test]
fn quest_boxes_191_party_sharing_molar_194_and_hunting_195_amount_one_safe() {
    let mut h = S24Harness::new(false);
    let mut sink = TestS24Sink::default();

    // Party setup: 1 is leader of 2 and 4
    h.mobs[1].party_list[0] = 2;
    h.mobs[1].party_list[1] = 4;
    h.mobs[2].leader = 1;
    h.mobs[4].leader = 1;
    h.mobs[2].mob.base_score.level = 50;
    h.mobs[2].mob.current_score.level = 50;
    h.mobs[2].mob.exp = NEXT_LEVEL[51] + 5;
    h.mobs[1].mob.base_score.level = 50;
    h.mobs[1].mob.current_score.level = 50;
    h.mobs[1].mob.exp = NEXT_LEVEL[51] - 50;
    h.mobs[1].extra.day_log_year_day = 999;
    h.mobs[4].mob.base_score.level = 50;
    h.mobs[4].mob.current_score.level = 50;
    h.mobs[4].mob.exp = NEXT_LEVEL[51] - 50;
    h.mobs[4].extra.day_log_year_day = 999;

    // Leader and party member level up via quest box 4117 (Vol 191)
    h.run_use(&mut sink, 2, Item::new(4117, [ItemEffect::default(); 3]), 4117, false);
    assert_eq!(h.mobs[2].mob.carry[0].index, 0);
    assert_eq!(h.mobs[1].mob.coin, 0);
    assert_eq!(h.mobs[2].mob.coin, 2000);
    assert!(sink.circlets.contains(&1) && sink.circlets.contains(&2) && sink.circlets.contains(&4));
    assert!(sink.item_levels.contains(&1) && sink.item_levels.contains(&2) && sink.item_levels.contains(&4));

    // OOB check guard for wrong classmaster and out-of-range level
    h.mobs[3].extra.class_master = CLASS_MASTER_CELESTIAL;
    h.run_use(&mut sink, 3, Item::new(4117, [ItemEffect::default(); 3]), 4117, false);
    assert_eq!(h.mobs[3].mob.carry[0].index, 4117);

    // Molar do Gargula 4122 (Vol 194)
    h.mobs[1].extra.class_master = CLASS_MASTER_MORTAL;
    h.mobs[1].mob.base_score.level = 200;
    h.mobs[1].mob.current_score.level = 200;
    h.mobs[1].mob.equip[1].index = 1201;
    h.mobs[1].mob.equip[1].effects[0] = ItemEffect {
        effect: EF_SANC,
        value: 2,
    };
    h.run_use(&mut sink, 1, Item::new(4122, [ItemEffect::default(); 3]), 4122, false);
    assert_eq!(get_item_sanc(&h.mobs[1].mob.equip[1]), 6);
    assert_eq!(h.mobs[1].extra.mortal_quests[2], 1);

    // Already done Molar
    h.run_use(&mut sink, 1, Item::new(4122, [ItemEffect::default(); 3]), 4122, false);
    assert_eq!(h.mobs[1].mob.carry[0].index, 4122);

    // Hunting scroll Vol 195 with amount == 1 (previously C++ OOB bug on post-consume read!)
    h.run_use(
        &mut sink,
        1,
        Item::new(
            3432,
            [
                ItemEffect {
                    effect: EF_AMOUNT,
                    value: 1,
                },
                Default::default(),
                Default::default(),
            ],
        ),
        1,
        false,
    );
    assert_eq!(h.mobs[1].mob.carry[0].index, 0);
    assert_eq!(sink.teleports.last().copied(), Some((1, 2370, 2106)));

    // Hunting scroll guards: item_id out of range and invalid index 3508
    h.run_use(&mut sink, 1, Item::new(3508, [ItemEffect::default(); 3]), 1, false);
    h.run_use(&mut sink, 1, Item::new(3432, [ItemEffect::default(); 3]), 99, false);
}

#[test]
fn nightmare_carta_ideal_mystery_furia_cristais_and_courage_paths() {
    for use_soa in [false, true] {
        let mut h = S24Harness::new(use_soa);
        let mut sink = TestS24Sink::default();

        // Pesadelo A solo (3392) bypasses window/NT check yet decrements NT!
        h.mobs[1].target_x = 19 * 128 + 5;
        h.mobs[1].target_y = 13 * 128 + 5;
        h.mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL;
        h.mobs[1].mob.current_score.level = 190;
        h.mobs[1].extra.nt = 5;
        h.run_use(&mut sink, 1, Item::new(3392, [ItemEffect::default(); 3]), 3392, use_soa);
        assert_eq!(h.mobs[1].extra.nt, 4);

        // Pesadelo N/M party limit check & M party teleport
        h.mobs[1].target_x = 16 * 128 + 5;
        h.mobs[1].target_y = 16 * 128 + 5;
        h.mobs[1].mob.current_score.level = 100;
        h.mobs[1].party_list[0] = 2;
        h.mobs[2].mob.home_town_x = 8 * 128 + 4;
        h.mobs[2].mob.home_town_y = 2 * 128 + 4;
        h.cfg.wall_unix_secs = 1_700_002_800 + 300; // min == 5
        h.run_use(&mut sink, 1, Item::new(3325, [ItemEffect::default(); 3]), 3325, use_soa);
        assert_eq!(h.ws.party_pesa[1], 1);
        assert!(sink.teleports.contains(&(2, 8 * 128 + 4, 2 * 128 + 4)));

        // Carta de Duelo (Vol 20) at Altar clears MAX_USER NPC in [767,897)x[3582,3712)
        h.mobs[1].target_x = 261 * 4;
        h.mobs[1].target_y = 422 * 4;
        if let Some(u) = h.use_soa.as_mut() {
            u.update_user_pos(1, 261 * 4, 422 * 4, true);
        }
        sink.deletes.clear();
        sink.gens.clear();
        h.run_use(&mut sink, 1, Item::new(1731, [ItemEffect::default(); 3]), 1731, use_soa);
        assert_eq!(h.ws.carta_time, 60);
        assert!(sink.deletes.contains(&(MAX_USER, 3)));
        assert_eq!(sink.gens.first().copied(), Some(2412));
        assert_eq!(sink.gens.last().copied(), Some(2420));

        // Pedra Ideal (5338) Arch -> Celestial & Celestial -> Sub-Celestial
        h.mobs[1].extra.class_master = CLASS_MASTER_ARCH;
        h.mobs[1].mob.current_score.level = 398;
        h.mobs[1].extra.arch_quests[1] = 99;
        h.mobs[1].mob.equip[1] = Item::empty();
        h.run_use(&mut sink, 1, Item::new(5338, [ItemEffect::default(); 3]), 5338, use_soa);
        assert_eq!(h.mobs[1].extra.class_master, CLASS_MASTER_CELESTIAL);
        assert_eq!(h.mobs[1].mob.equip[1].index, 3501);
        assert_eq!(h.mobs[1].extra.celestial_levels[0], 4);
        assert!(sink.logouts.contains(&1));

        // Now Celestial -> Sub
        h.mobs[1].mob.current_score.level = 125;
        h.mobs[1].mob.equip[11].index = 1762;
        h.run_use(&mut sink, 1, Item::new(5338, [ItemEffect::default(); 3]), 5338, use_soa);
        assert_eq!(h.mobs[1].extra.class_master, CLASS_MASTER_CELESTIAL_CS);
        assert_eq!(h.mobs[1].extra.save_celestial[1].class, 2);
        assert_eq!(h.mobs[1].mob.equip[11].index, 0);

        // Pedra Misteriosa (4148) in village
        h.mobs[1].target_x = 2100;
        h.mobs[1].target_y = 2100;
        h.mobs[1].affect[0].kind = 4;
        h.mobs[1].affect[1].kind = 2;
        if let Some(u) = h.use_soa.as_mut() {
            u.sync_affects(1, &h.mobs[1].affect);
        }
        h.run_use(&mut sink, 1, Item::new(4148, [ItemEffect::default(); 3]), 4148, use_soa);
        assert_eq!(h.mobs[1].extra.class_master, CLASS_MASTER_SCELESTIAL);
        assert_eq!(h.mobs[1].affect[0].kind, 4);
        assert_eq!(h.mobs[1].affect[1].kind, 0);

        // Escritura (5137) + Selo (4146)
        h.mobs[1].extra.last_nt = 0;
        h.run_use(&mut sink, 1, Item::new(5137, [ItemEffect::default(); 3]), 5137, use_soa);
        assert_eq!(h.mobs[1].extra.nt, 17);
        h.mobs[1].extra.class_master = CLASS_MASTER_MORTAL;
        h.mobs[1].mob.current_score.level = 355;
        h.mobs[1].extra.fame = 2_000_000_005;
        h.run_use(&mut sink, 1, Item::new(4146, [ItemEffect::default(); 3]), 4146, use_soa);
        assert_eq!(h.mobs[1].extra.fame, 2_000_000_010);
        assert_eq!(h.mobs[1].mob.equip[15].index, 3191);

        // Cristais 4106..=4109 sequential
        h.mobs[2].extra.class_master = CLASS_MASTER_ARCH;
        h.mobs[2].mob.base_score.level = 360;
        h.mobs[2].mob.current_score.level = 360;
        h.mobs[2].mob.exp = NEXT_LEVEL[360] + 100_000_000;
        for (i, id) in (4106..=4109).enumerate() {
            h.mobs[2].mob.base_score.level = 360;
            h.mobs[2].mob.current_score.level = 360;
            h.mobs[2].mob.exp = NEXT_LEVEL[360] + 100_000_000;
            h.run_use(
                &mut sink,
                2,
                Item::new(id, [ItemEffect::default(); 3]),
                id as u16,
                use_soa,
            );
            assert_eq!(h.mobs[2].extra.arch_quests[4], (i + 1) as i8);
        }

        // Pedra da Fúria (3020) Reset Celestial & Lv90 + Remédio/Elixir Coragem
        h.mobs[3].extra.class_master = CLASS_MASTER_CELESTIAL;
        h.mobs[3].mob.base_score.level = 200;
        h.mobs[3].mob.current_score.level = 200;
        h.mobs[3].mob.exp = NEXT_LEVEL_CELESTIAL[200];
        h.mobs[3].extra.circle = 1;
        h.mobs[3].extra.fame = 600;
        h.run_use(&mut sink, 3, Item::new(3020, [ItemEffect::default(); 3]), 3020, use_soa);
        assert_eq!(h.mobs[3].extra.celestial_quests[7], 1);

        h.mobs[3].affect.fill(Default::default());
        if let Some(u) = h.use_soa.as_mut() {
            u.sync_affects(3, &h.mobs[3].affect);
        }
        h.run_use(&mut sink, 3, Item::new(3378, [ItemEffect::default(); 3]), 3378, use_soa);
        assert_eq!(h.mobs[3].affect[0].kind, 30);
        assert_eq!(h.mobs[3].affect[0].value, 2000);
        assert_eq!(h.mobs[3].affect[0].time, 324_000);
        assert_eq!(h.mobs[3].affect.len(), MAX_AFFECT);
    }
}

#[test]
fn slice24_workload_parity_between_scalar_and_soa() {
    let data = Slice24GameData::load_game_tree(Path::new("../../build/linux/game-tree"))
        .or_else(|_| Slice24GameData::load_game_tree(Path::new("build/linux/game-tree")))
        .expect("game-tree");
    let (d_sc, c_sc) = run_workload_slice24(&data, 10, 1, false);
    let (d_so, c_so) = run_workload_slice24(&data, 10, 1, true);
    assert_eq!(d_sc, d_so);
    assert_eq!(c_sc, c_so);
    assert_eq!(WhisperLocalTime::from_unix_local(1_700_000_000, 0).yday(), 317);
}
