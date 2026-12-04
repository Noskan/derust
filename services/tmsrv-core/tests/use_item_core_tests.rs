//! Comprehensive integration & parity tests for TMSrv Slice 22 (`_MSG_UseItem` + `Refine` + `Scrolls`).

use std::path::Path;

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::{Item, ItemEffect};
use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL};
use tmsrv_core::dispatch::{BroadcastSoA, DispatchSink};
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::packets::use_item_wire::{MSG_USE_ITEM_OPCODE, MSG_USE_ITEM_SIZE, MsgUseItemWire};
use tmsrv_core::systems::session_state::{SessionContext, SessionRuntimeState, SessionSink, SessionSoA};
use tmsrv_core::systems::use_item_refine_b::handle_use_item_potions_and_refine;
use tmsrv_core::systems::use_item_scrolls_b::handle_use_item_mounts_and_scrolls;
use tmsrv_core::systems::use_item_soa::UseItemSoA;
use tmsrv_core::systems::use_item_state::{UseItemConfig, UseItemContext, UseItemSink, exec_msg_use_item};
use tmsrv_core::systems::world_event_state::{WorldEventContext, WorldEventSink, WorldEventState, WorldEventTime};
use tmsrv_core::tables::effects::{
    EF_AMOUNT, EF_DAMAGE, EF_HP, EF_INCUBATE, EF_INCUDELAY, EF_ITEMLEVEL, EF_MP, EF_NOSANC, EF_SANC, EF_VOLATILE,
};
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::mob_killed_tables::PistaRoom;
use tmsrv_core::tables::spawn_tables::ITEM_PLACE_CARRY;
use tmsrv_core::tables::spell::SpellTable;
use tmsrv_core::tables::{
    ITEM_PLACE_EQUIP, MAX_GUILDZONE, MAX_ITEM, MAX_SERVER, MAX_USER, MOB_USER, REF_10, REF_11, REF_12, REF_13, REF_14,
    REF_15, USER_PLAY,
};
use tmsrv_core::workload_slice22::{Slice22GameData, run_workload_slice22};
use tmsrv_core::world::grid::MobGrid;
use tmsrv_core::world::item_grid::ItemGrid;
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

#[derive(Default)]
struct TestUseSink {
    packets: Vec<(usize, Vec<u8>)>,
    db_packets: Vec<Vec<u8>>,
    item_logs: Vec<(String, String, u32)>,
    crack_logs: Vec<(usize, String)>,
    crack_errs: Vec<(usize, i32, i32)>,
    removed_trades: Vec<usize>,
    rebuilt_gen: usize,
    teleports: Vec<(usize, i32, i32)>,
    summons: Vec<(usize, i32, i32)>,
    mobs_gen: Vec<i32>,
    item_level_calls: usize,
    sub_god_calls: usize,
    stub_handle_mask: u8,
}

impl DispatchSink for TestUseSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], _: bool) -> bool {
        self.packets.push((conn, msg.to_vec()));
        true
    }
    fn on_close_user(&mut self, _: usize) {}
    fn on_do_teleport(&mut self, mob: usize, x: i32, y: i32) {
        self.teleports.push((mob, x, y));
    }
    fn on_set_req_hp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        if conn > 0 && conn < users.len() && conn < mobs.len() {
            users[conn].req_hp = users[conn].req_hp.min(mobs[conn].mob.current_score.max_hp);
        }
    }
    fn on_set_req_mp(&mut self, users: &mut [UserSessionView], mobs: &[ServerMob], conn: usize) {
        if conn > 0 && conn < users.len() && conn < mobs.len() {
            users[conn].req_mp = users[conn].req_mp.min(mobs[conn].mob.current_score.max_mp);
        }
    }
    fn on_set_circlet_sub_god(&mut self, _: usize) {
        self.sub_god_calls += 1;
    }
    fn on_do_item_level(&mut self, _: usize) {
        self.item_level_calls += 1;
    }
    fn on_delete_mob(&mut self, _: usize, _: i32) {}
    fn on_generate_summon(&mut self, conn: usize, id: i32, _: &Item, mode: i32) {
        self.summons.push((conn, id, mode));
    }
}

impl WorldEventSink for TestUseSink {
    fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
    fn on_generate_mob(&mut self, idx: i32, _: i32, _: i32) {
        self.mobs_gen.push(idx);
    }
    fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
    fn on_update_world_item(&mut self, _: &mut [GroundItem], _: usize, _: i32, _: &mut i32) -> i32 {
        0
    }
    fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 {
        0
    }
    fn on_db_send_packet(&mut self, pkt: &[u8]) {
        self.db_packets.push(pkt.to_vec());
    }
    fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
    fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
    fn on_write_challanger(&mut self) {}
    fn on_write_guild(&mut self) {}
    fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
    fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
}

impl SessionSink for TestUseSink {
    fn on_crack_log(&mut self, conn: usize, msg: &str) {
        self.crack_logs.push((conn, msg.to_string()));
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

impl UseItemSink for TestUseSink {
    fn on_item_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.item_logs.push((msg.to_string(), tag.to_string(), ip));
    }
    fn on_add_crack_error(&mut self, conn: usize, val: i32, err_type: i32) {
        self.crack_errs.push((conn, val, err_type));
    }
    fn on_remove_trade(&mut self, conn: usize) {
        self.removed_trades.push(conn);
    }
    fn on_rebuild_generator(&mut self) {
        self.rebuilt_gen += 1;
    }
    fn on_use_item_quests_dungeons(&mut self, _: usize, _: i32, _: i32) -> bool {
        (self.stub_handle_mask & 1) != 0
    }
    fn on_use_item_gems_mithril(&mut self, _: usize, _: i32, _: i32) -> bool {
        (self.stub_handle_mask & 2) != 0
    }
    fn on_use_item_extractions_specials(&mut self, _: usize, _: i32, _: i32) -> bool {
        (self.stub_handle_mask & 4) != 0
    }
}

struct UseHarness {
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

impl UseHarness {
    fn new(use_soa: bool) -> Self {
        let mut items = ItemList::new();
        let set_item = |items: &mut ItemList, idx: usize, vol: i16, pos: i16, uniq: i16, grade: i16, extra: i16| {
            let e = &mut items.entries_mut()[idx];
            e.name[..4].copy_from_slice(b"Item");
            e.pos = pos;
            e.unique = uniq;
            e.grade = grade;
            e.extra = extra;
            if vol > 0 {
                e.effects[0].effect = EF_VOLATILE as i16;
                e.effects[0].value = vol;
                e.compact_effects[0] = e.effects[0];
                e.compact_len = 1;
            }
        };
        set_item(&mut items, 6000, 1, 0, 0, 0, 0);
        items.entries_mut()[6000].effects[1] = tmsrv_core::tables::item_list::StaticEffect {
            effect: EF_HP as i16,
            value: 300,
        };
        items.entries_mut()[6000].effects[2] = tmsrv_core::tables::item_list::StaticEffect {
            effect: EF_MP as i16,
            value: 200,
        };
        items.entries_mut()[6000].compact_effects[1] = items.entries_mut()[6000].effects[1];
        items.entries_mut()[6000].compact_effects[2] = items.entries_mut()[6000].effects[2];
        items.entries_mut()[6000].compact_len = 3;
        set_item(&mut items, 6001, 4, 0, 0, 0, 0);
        set_item(&mut items, 6002, 5, 0, 0, 0, 0);
        set_item(&mut items, 4141, 5, 0, 0, 0, 0);
        set_item(&mut items, 801, 0, 4, 5, 2, 0);
        set_item(&mut items, 802, 0, 4, 5, 2, 0);
        items.entries_mut()[802].effects[0] = tmsrv_core::tables::item_list::StaticEffect {
            effect: EF_NOSANC as i16,
            value: 1,
        };
        items.entries_mut()[802].compact_effects[0] = items.entries_mut()[802].effects[0];
        items.entries_mut()[802].compact_len = 1;
        set_item(&mut items, 803, 0, 4, 5, 2, 0);
        items.entries_mut()[803].effects[0] = tmsrv_core::tables::item_list::StaticEffect {
            effect: EF_ITEMLEVEL as i16,
            value: 2,
        };
        items.entries_mut()[803].compact_effects[0] = items.entries_mut()[803].effects[0];
        items.entries_mut()[803].compact_len = 1;
        set_item(&mut items, 6032, 0, 256, 0, 0, 0);
        set_item(&mut items, 6030, 0, 4, 5, 2, 6031);
        set_item(&mut items, 6035, 0, 4, 6, 2, 6031);
        set_item(&mut items, 6036, 0, 4, 7, 2, 6031);
        set_item(&mut items, 6037, 0, 4, 8, 2, 6031);
        set_item(&mut items, 6038, 0, 4, 5, 4, 0);
        set_item(&mut items, 6039, 0, 4, -1, 2, 0);
        set_item(&mut items, 2300, 0, 0, 0, 0, 0);
        items.entries_mut()[2300].effects[1] = tmsrv_core::tables::item_list::StaticEffect {
            effect: EF_INCUBATE as i16,
            value: 2,
        };
        items.entries_mut()[2300].compact_effects[0] = items.entries_mut()[2300].effects[1];
        items.entries_mut()[2300].compact_len = 1;
        for id in 1752..=1759usize {
            set_item(&mut items, id, 0, 4, 0, 0, 0);
        }
        for id in [575, 576, 577, 578, 579] {
            set_item(&mut items, id, 9, 0, 0, 0, 0);
        }
        for id in [787, 1764, 1765, 3310, 3311, 3312, 3319, 3320, 3321, 3322] {
            set_item(&mut items, id, 10, 0, 0, 0, 0);
        }
        set_item(&mut items, 6003, 6, 0, 0, 0, 0);
        set_item(&mut items, 6004, 7, 0, 0, 0, 0);
        set_item(&mut items, 6005, 8, 0, 0, 0, 0);
        set_item(&mut items, 6007, 11, 0, 0, 0, 0);
        set_item(&mut items, 6008, 12, 0, 0, 0, 0);
        set_item(&mut items, 6009, 13, 0, 0, 0, 0);
        set_item(&mut items, 6010, 14, 0, 0, 0, 0);
        set_item(&mut items, 2420, 15, 0, 0, 0, 0);
        set_item(&mut items, 2439, 15, 0, 0, 0, 0);
        set_item(&mut items, 2390, 16, 0, 0, 0, 0);
        set_item(&mut items, 6011, 17, 0, 0, 0, 0);
        set_item(&mut items, 6012, 19, 0, 0, 0, 0);
        set_item(&mut items, 6013, 21, 0, 0, 0, 0);
        set_item(&mut items, 6014, 131, 0, 0, 0, 0);
        set_item(&mut items, 6015, 169, 0, 0, 0, 0);
        set_item(&mut items, 6029, 30, 0, 0, 0, 0);
        set_item(&mut items, 6016, 31, 0, 0, 0, 0);
        set_item(&mut items, 6017, 42, 0, 0, 0, 0);
        set_item(&mut items, 6018, 47, 0, 0, 0, 0);
        set_item(&mut items, 6019, 64, 0, 0, 0, 0);
        set_item(&mut items, 6040, 65, 0, 0, 0, 0);
        set_item(&mut items, 6041, 66, 0, 0, 0, 0);
        set_item(&mut items, 6020, 58, 0, 0, 0, 0);
        set_item(&mut items, 6021, 198, 0, 0, 0, 0);
        set_item(&mut items, 6022, 63, 0, 0, 0, 0);
        set_item(&mut items, 6023, 210, 0, 0, 0, 0);
        set_item(&mut items, 6026, 250, 0, 0, 0, 0);

        let mut mobs = vec![ServerMob::default(); MAX_USER + 4];
        let mut users = vec![UserSessionView::default(); MAX_USER];
        let mut mob_grid = MobGrid::new(0, 0, 4096, 4096);
        for c in 1..=6usize {
            users[c].mode = USER_PLAY;
            users[c].sock_active = true;
            mobs[c].mode = MOB_USER;
            mobs[c].target_x = 2100 + c as i32;
            mobs[c].target_y = 2100;
            mob_grid.set(2100 + c as i32, 2100, c as u16);
            mobs[c].mob.mob_name[..4].copy_from_slice(b"Hero");
            mobs[c].mob.clan = if c % 2 == 0 { 7 } else { 8 };
            mobs[c].mob.base_score.level = 120;
            mobs[c].mob.base_score.hp = 2000;
            mobs[c].mob.base_score.max_hp = 2000;
            mobs[c].mob.base_score.mp = 1200;
            mobs[c].mob.base_score.max_mp = 1200;
            mobs[c].mob.current_score = mobs[c].mob.base_score;
            mobs[c].extra.class_master = CLASS_MASTER_MORTAL;
        }
        let mut broadcast_soa = use_soa.then(|| BroadcastSoA::with_capacity(MAX_USER));
        if let Some(b) = broadcast_soa.as_mut() {
            b.sync_from_world(&users, &mobs);
        }
        let mut session_soa = use_soa.then(|| SessionSoA::with_capacity(MAX_USER));
        if let Some(s) = session_soa.as_mut() {
            s.sync_from_world(&users, &mobs, &SessionRuntimeState::default().ext);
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
            lang: LanguageTable::from_txt_bytes(
                b"53 _NN_Lv\tLvUp\n74 _NN_Eq\tEqOnly\n75 _NN_Max\tMax\n76 _NN_Fail\tFail\n77 _NN_FailLv\tFailLv\n96 _NN_Here\tCantHere\n109 _NN_Alr\tAlready\n176 _NN_Succ\tSucc\n186 _NN_Warp\tWarp\n224 _NN_Lv1\tLv1\n229 _NN_Lead\tLead\n253 _NN_Inc\tInc\n254 _NN_UpMax\tUpMax\n255 _NN_Gr\tGrowth\n256 _NN_NM\tNotMatch\n261 _NN_Wait\tWait\n274 _SN_Seph\tLearn %s\n279 _NN_Cw\tCastle\n282 _NN_King\tKing\n295 _NN_Busy\tBusy %s %d\n345 _NN_Eat\tEat\n462 _SS_Comb\tComb\n473 _NS_Exp\tExp %d\n",
            ),
            guild_names: GuildNameTable::new(),
            rejects: TmRejects::default(),
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            ws: WorldEventState::default(),
            attr: AttributeMap::new(),
            spells: SpellTable::default(),
            session_state: SessionRuntimeState::default(),
            cfg: UseItemConfig::default(),
            rng: W2Rng::new(42),
            broadcast_soa,
            session_soa,
            use_soa: use_soa_buf,
            msg_vec: Vec::with_capacity(128),
            log_buf: [0; 512],
        }
    }

    fn run_pkt(&mut self, sink: &mut TestUseSink, conn: usize, pkt: MsgUseItemWire) {
        let raw = pkt.encode(self.ws.current_time);
        self.with_ctx(|ctx| exec_msg_use_item(ctx, sink, conn, &raw));
    }

    fn with_ctx<R>(&mut self, f: impl FnOnce(&mut UseItemContext<'_, '_, '_>) -> R) -> R {
        let mut guild_info = [];
        let mut guild_war = [];
        let mut guild_ally = [];
        let use_soa = self.use_soa.is_some();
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
        f(&mut ctx)
    }
}

fn base_pkt(conn: usize, sour_pos: i32, dest_type: i32, dest_pos: i32, item_id: i16) -> MsgUseItemWire {
    MsgUseItemWire {
        id: conn as i16,
        sour_type: ITEM_PLACE_CARRY,
        sour_pos,
        dest_type,
        dest_pos,
        grid_x: 2101,
        grid_y: 2100,
        item_id: item_id as u16,
    }
}

#[test]
fn wire_soa_and_exec_guards_cover_all_paths() {
    assert!(MsgUseItemWire::decode(&[0u8; MSG_USE_ITEM_SIZE - 1]).is_none());
    let w = base_pkt(1, 0, ITEM_PLACE_EQUIP, 6, 6000);
    let enc = w.encode(999);
    assert_eq!(i16::from_le_bytes([enc[4], enc[5]]), MSG_USE_ITEM_OPCODE);
    assert_eq!(MsgUseItemWire::decode(&enc), Some(w));

    let mut h = UseHarness::new(true);
    let mut s = TestUseSink::default();

    // UseItemSoA direct edge guards
    if let Some(soa) = h.use_soa.as_mut() {
        soa.update_affect(MAX_USER + 1, 0, 4);
        soa.update_affect(1, 99, 4);
        soa.update_affect(1, 0, 4);
        assert_eq!(soa.find_empty_affect(1, 4), 0);
        assert_eq!(soa.find_empty_affect(MAX_USER + 1, 0), -1);
        for slot in 0..32 {
            soa.update_affect(2, slot, 7);
        }
        assert_eq!(soa.find_empty_affect(2, 0), -1);
        assert_eq!(soa.find_empty_affect(2, 99), -1);
        soa.update_user_pos(0, 10, 10, true);
        soa.update_user_pos(MAX_USER + 1, 10, 10, true);
        soa.update_user_pos(5, 1100, 1100, true);
        soa.update_user_pos(1, 1100, 1100, false);
        soa.update_user_pos(6, 1100, 1100, false);
        soa.sync_affects(MAX_USER + 1, &h.mobs[1].affect);
    }

    // exec_msg_use_item boundary guards
    h.with_ctx(|ctx| {
        exec_msg_use_item(ctx, &mut s, 0, &enc);
        exec_msg_use_item(ctx, &mut s, MAX_USER, &enc);
        exec_msg_use_item(ctx, &mut s, 1, &[0u8; 8]);
    });
    h.users[1].mode = 0;
    h.run_pkt(&mut s, 1, w);
    h.users[1].mode = USER_PLAY;

    h.session_state.ext[1].trade_opponent_id = 2;
    h.run_pkt(&mut s, 1, w);
    assert_eq!(s.removed_trades, vec![2, 1]);

    h.users[1].trade_mode = 1;
    h.run_pkt(&mut s, 1, w);
    h.users[1].trade_mode = 0;

    h.mobs[1].mob.current_score.hp = 0;
    h.mobs[1].mob.carry[0] = Item::new(6000, Default::default());
    h.run_pkt(&mut s, 1, w);
    assert_eq!(s.crack_errs, vec![(1, 1, 15)]);
    h.mobs[1].mob.current_score.hp = 1500;

    let mut bad_g = w;
    bad_g.grid_x = 5000;
    h.run_pkt(&mut s, 1, bad_g);
    assert_eq!(s.crack_logs.len(), 1);

    h.run_pkt(&mut s, 1, base_pkt(1, 99, 0, 6, 6000));
    h.mobs[1].mob.carry[0] = Item::new(6026, Default::default());
    h.run_pkt(&mut s, 1, w);
    assert!(h.rejects.count("UseItem", Some("sem_efeito")) >= 1);

    // Slice 23 delegation stubs & sock_active=false branch
    h.mobs[1].mob.carry[0] = Item::new(6023, Default::default());
    s.stub_handle_mask = 1;
    h.run_pkt(&mut s, 1, w);
    s.stub_handle_mask = 2;
    h.run_pkt(&mut s, 1, w);
    s.stub_handle_mask = 4;
    h.run_pkt(&mut s, 1, w);
    s.stub_handle_mask = 0;

    h.users[1].sock_active = false;
    h.mobs[1].mob.carry[0] = Item::new(6026, Default::default());
    h.run_pkt(&mut s, 1, w);
    h.with_ctx(|ctx| {
        assert!(!handle_use_item_potions_and_refine(
            ctx,
            &mut s,
            1,
            &base_pkt(1, 99, 0, 6, 6000),
            1,
            1
        ));
        assert!(!handle_use_item_mounts_and_scrolls(
            ctx,
            &mut s,
            1,
            &base_pkt(1, 99, 0, 6, 6000),
            11,
            1
        ));
    });
}

#[test]
fn potions_and_refine_a_b_c_cover_every_branch() {
    let mut h = UseHarness::new(false);
    let mut s = TestUseSink::default();

    // Vol 1 potion + cooldown
    h.mobs[1].mob.carry[0] = Item::new(
        6000,
        [
            ItemEffect {
                effect: EF_AMOUNT,
                value: 3,
            },
            Default::default(),
            Default::default(),
        ],
    );
    h.cfg.current_tick_ms = 1000;
    h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, 6000));
    h.cfg.current_tick_ms = 1100; // blocked by cooldown
    h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, 6000));
    h.cfg.current_tick_ms = 2000;
    h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, 6000));

    // PO/PL guards: missing dest, carry non-sealed, carry volatile, equip 0, equip 12..14, EF_NOSANC
    h.mobs[1].mob.carry[0] = Item::new(6001, Default::default());
    h.run_pkt(&mut s, 1, base_pkt(1, 0, ITEM_PLACE_EQUIP, 99, 6001));
    h.mobs[1].mob.carry[1] = Item::new(801, Default::default());
    h.run_pkt(&mut s, 1, base_pkt(1, 0, ITEM_PLACE_CARRY, 1, 6001));
    h.mobs[1].mob.carry[1] = Item::new(6000, Default::default());
    h.run_pkt(&mut s, 1, base_pkt(1, 0, ITEM_PLACE_CARRY, 1, 6001));
    h.mobs[1].mob.equip[0] = Item::new(801, Default::default());
    h.run_pkt(&mut s, 1, base_pkt(1, 0, ITEM_PLACE_EQUIP, 0, 6001));
    h.mobs[1].mob.equip[12] = Item::new(801, Default::default());
    h.run_pkt(&mut s, 1, base_pkt(1, 0, ITEM_PLACE_EQUIP, 12, 6001));
    h.mobs[1].mob.equip[6] = Item::new(802, Default::default());
    h.run_pkt(&mut s, 1, base_pkt(1, 0, ITEM_PLACE_EQUIP, 6, 6001));

    // Sealed carry + ensure_refine_slot full + REF_10..15 + earring +10 + arch stone 1752..1759
    for sid in [1234i16, 1369, 1519, 1669, 1901, 1714] {
        h.mobs[1].mob.carry[1] = Item::new(
            sid,
            [
                ItemEffect {
                    effect: EF_DAMAGE,
                    value: 10,
                },
                ItemEffect {
                    effect: EF_DAMAGE,
                    value: 10,
                },
                ItemEffect {
                    effect: EF_DAMAGE,
                    value: 10,
                },
            ],
        );
        h.mobs[1].mob.carry[0] = Item::new(6001, Default::default());
        h.run_pkt(&mut s, 1, base_pkt(1, 0, ITEM_PLACE_CARRY, 1, 6001));
    }
    for ref_val in [
        0u8,
        6,
        9,
        REF_10 as u8,
        REF_11 as u8,
        REF_12 as u8,
        REF_13 as u8,
        REF_14 as u8,
        REF_15 as u8,
    ] {
        h.mobs[1].mob.carry[1] = Item::new(
            1234,
            [
                ItemEffect {
                    effect: EF_SANC,
                    value: ref_val,
                },
                Default::default(),
                Default::default(),
            ],
        );
        h.mobs[1].mob.carry[0] = Item::new(6001, Default::default());
        h.run_pkt(&mut s, 1, base_pkt(1, 0, ITEM_PLACE_CARRY, 1, 6001));
        h.mobs[1].mob.equip[6] = Item::new(
            803,
            [
                ItemEffect {
                    effect: EF_SANC,
                    value: ref_val,
                },
                Default::default(),
                Default::default(),
            ],
        );
        h.mobs[1].mob.carry[0] = Item::new(4141, Default::default());
        h.run_pkt(&mut s, 1, base_pkt(1, 0, ITEM_PLACE_EQUIP, 6, 4141));
        h.mobs[1].mob.equip[6] = Item::new(
            803,
            [
                ItemEffect {
                    effect: EF_SANC,
                    value: ref_val,
                },
                Default::default(),
                Default::default(),
            ],
        );
        h.mobs[1].mob.carry[0] = Item::new(6001, Default::default());
        h.run_pkt(&mut s, 1, base_pkt(1, 0, ITEM_PLACE_EQUIP, 6, 6001));
    }
    for _ in 0..30 {
        h.mobs[1].mob.equip[8] = Item::new(
            6032,
            [
                ItemEffect {
                    effect: EF_SANC,
                    value: REF_10 as u8,
                },
                Default::default(),
                Default::default(),
            ],
        );
        h.mobs[1].mob.carry[0] = Item::new(6002, Default::default());
        h.run_pkt(&mut s, 1, base_pkt(1, 0, ITEM_PLACE_EQUIP, 8, 6002));
    }
    for stone in 1752..=1759i16 {
        for _ in 0..25 {
            h.mobs[1].mob.equip[6] = Item::new(stone, Default::default());
            h.mobs[1].mob.carry[0] = Item::new(6001, Default::default());
            h.run_pkt(&mut s, 1, base_pkt(1, 0, ITEM_PLACE_EQUIP, 6, 6001));
        }
    }
    // Egg incudelay + incubation growth + sanc_grade
    h.mobs[1].mob.equip[14] = Item::new(
        2300,
        [
            ItemEffect { effect: 116, value: 0 },
            ItemEffect {
                effect: EF_DAMAGE,
                value: 1,
            },
            ItemEffect {
                effect: EF_INCUDELAY,
                value: 1,
            },
        ],
    );
    h.mobs[1].mob.carry[0] = Item::new(6002, Default::default());
    h.run_pkt(&mut s, 1, base_pkt(1, 0, ITEM_PLACE_EQUIP, 14, 6002));
    for _ in 0..5 {
        h.mobs[1].mob.equip[14] = Item::new(
            2300,
            [
                ItemEffect {
                    effect: EF_SANC,
                    value: 1,
                },
                Default::default(),
                Default::default(),
            ],
        );
        h.mobs[1].mob.carry[0] = Item::new(4141, Default::default());
        h.run_pkt(&mut s, 1, base_pkt(1, 0, ITEM_PLACE_EQUIP, 14, 4141));
    }

    // Vol 6 Pilula Orc (done & fresh), Vol 7 Fada (MORTAL & CELESTIAL & max), Vol 8 Olho (MORTAL & non-MORTAL)
    for _ in 0..2 {
        h.mobs[1].mob.carry[0] = Item::new(6003, Default::default());
        h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, 6003));
    }
    for cm in [CLASS_MASTER_MORTAL, CLASS_MASTER_CELESTIAL, CLASS_MASTER_ARCH] {
        h.mobs[1].extra.class_master = cm;
        for _ in 0..4 {
            h.mobs[1].mob.carry[0] = Item::new(6004, Default::default());
            h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, 6004));
        }
        h.mobs[1].mob.carry[0] = Item::new(6005, Default::default());
        h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, 6005));
    }
    h.mobs[1].extra.class_master = CLASS_MASTER_MORTAL;
    h.mobs[1].mob.base_score.level = 400;
    h.mobs[1].mob.carry[0] = Item::new(6004, Default::default());
    h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, 6004));

    // Vol 9 LE + Kappa all IDs + SoA vs Scalar
    h.mobs[1].mob.carry[0] = Item::new(575, Default::default());
    h.run_pkt(&mut s, 1, base_pkt(1, 0, ITEM_PLACE_EQUIP, 99, 575));
    h.mobs[1].mob.carry[0] = Item::new(579, Default::default());
    h.run_pkt(&mut s, 1, base_pkt(1, 0, ITEM_PLACE_EQUIP, 2, 579));
    for (le, eq_id) in [
        (575, 6039),
        (576, 6035),
        (577, 6036),
        (578, 6037),
        (575, 6038),
        (575, 6030),
    ] {
        for _ in 0..4 {
            h.mobs[1].mob.equip[2] = Item::new(eq_id, Default::default());
            h.mobs[1].mob.carry[0] = Item::new(le, Default::default());
            h.run_pkt(&mut s, 1, base_pkt(1, 0, ITEM_PLACE_EQUIP, 2, le));
        }
    }
    for kid in [787, 1764, 1765, 3310, 3311, 3312, 3319, 3320, 3321, 3322] {
        h.mobs[1].mob.carry[0] = Item::new(kid, Default::default());
        h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, kid));
    }
}

#[test]
fn mounts_and_scrolls_cover_every_branch_scalar_and_soa() {
    for use_soa in [false, true] {
        let mut h = UseHarness::new(use_soa);
        let mut s = TestUseSink::default();

        // Vol 11..14
        for id in [6007i16, 6008, 6009, 6010] {
            h.mobs[1].mob.carry[0] = Item::new(id, Default::default());
            h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, id));
        }
        // Racao & Amago race mapping + mismatch + dead + adult fail/success + baby growth
        for rid in [2420i16, 2439] {
            for mount in [2330i16, 2336, 2349, 2350, 2351, 2354, 2359, 2360] {
                h.mobs[1].mob.equip[14] = Item::new(
                    mount,
                    [
                        ItemEffect {
                            effect: 0x88,
                            value: 0x13,
                        },
                        Default::default(),
                        Default::default(),
                    ],
                );
                h.mobs[1].mob.carry[0] = Item::new(rid, Default::default());
                h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 14, rid));
            }
        }
        h.cfg.local_server = true;
        for (eq, lv) in [
            (2330i16, 20u8),
            (2331, 45),
            (2332, 95),
            (2357, 5),
            (2358, 5),
            (2360, 120),
            (2360, 10),
        ] {
            h.mobs[1].mob.equip[14] = Item::new(
                eq,
                [
                    ItemEffect {
                        effect: 0x88,
                        value: 0x13,
                    },
                    ItemEffect { effect: lv, value: 0 },
                    Default::default(),
                ],
            );
            h.mobs[1].mob.carry[0] = Item::new(2390, Default::default());
            h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 14, 2390));
        }

        // Vol 17 GuildBoard & Vol 19 Fireworks
        h.mobs[1].mob.carry[0] = Item::new(6011, Default::default());
        h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, 6011));
        h.mobs[1].mob.carry[0] = Item::new(6012, Default::default());
        h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, 6012));

        // Water scrolls: out-of-zone, non-leader, occupied room, empty room, sala 9
        h.mobs[1].mob.carry[0] = Item::new(6013, Default::default());
        h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, 6013));
        h.mobs[1].target_x = 491 * 4;
        h.mobs[1].target_y = 443 * 4;
        if let Some(us) = h.use_soa.as_mut() {
            us.update_user_pos(1, 491 * 4, 443 * 4, true);
        }
        h.mobs[1].leader = 2;
        h.mobs[1].mob.carry[0] = Item::new(6013, Default::default());
        h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, 6013));
        h.mobs[1].leader = 0;
        h.mobs[2].target_x = 1121;
        h.mobs[2].target_y = 3554;
        if let Some(us) = h.use_soa.as_mut() {
            us.update_user_pos(2, 1121, 3554, true);
        }
        h.mobs[1].mob.carry[0] = Item::new(6013, Default::default());
        h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, 6013)); // busy room!
        h.mobs[2].target_x = 2102;
        if let Some(us) = h.use_soa.as_mut() {
            us.update_user_pos(2, 2102, 2100, true);
        }
        h.mobs[1].party_list[0] = 3;
        for id in [6013i16, 6014, 6015, 6029] {
            h.mobs[1].mob.carry[0] = Item::new(id, Default::default());
            h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, id));
        }

        // Sephira, Contracts, Divine, Vigor, BauXP, Frango
        for _ in 0..2 {
            h.mobs[1].mob.carry[0] = Item::new(6016, Default::default());
            h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, 6016));
        }
        h.mobs[1].mob.clan = 0;
        h.mobs[1].mob.carry[0] = Item::new(6017, Default::default());
        h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, 6017));
        h.mobs[1].mob.clan = 7;
        h.cfg.castle_state = 1;
        for cid in [6017i16, 6018] {
            h.mobs[1].mob.carry[0] = Item::new(cid, Default::default());
            h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, cid));
        }
        for id in [6019i16, 6040, 6041, 6020, 6021, 6022, 6022] {
            h.mobs[1].mob.carry[0] = Item::new(id, Default::default());
            h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, id));
        }
        h.mobs[1].affect[5].kind = 30;
        h.mobs[1].affect[5].time = 30;
        h.mobs[1].mob.carry[0] = Item::new(6022, Default::default());
        h.run_pkt(&mut s, 1, base_pkt(1, 0, 0, 6, 6022));
    }
}

#[test]
fn real_game_tree_workload_slice22_scalar_equals_soa() {
    assert!(Slice22GameData::load_game_tree(Path::new("/nonexistent_slice22_tree")).is_err());
    let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/linux/game-tree");
    let data = Slice22GameData::load_game_tree(&tree).expect("load game-tree");
    let (d_sc, c_sc) = run_workload_slice22(&data, 6, 1, false);
    let (d_so, c_so) = run_workload_slice22(&data, 6, 1, true);
    assert_eq!(d_sc, d_so);
    assert_eq!(c_sc, c_so);
}
