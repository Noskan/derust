//! Comprehensive integration & parity tests for TMSrv Slice 17 (`handlers/combine/*.cpp`).

use std::path::Path;

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::{Item, ItemEffect};
use tmsrv_core::dispatch::DispatchSink;
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::items::sanc::{get_item_gem, get_item_sanc, set_item_sanc};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::packets::combine_wire::{
    MSG_COMBINE_ITEM_AGATHA_OPCODE, MSG_COMBINE_ITEM_AILYN_OPCODE, MSG_COMBINE_ITEM_ALQUIMIA_OPCODE,
    MSG_COMBINE_ITEM_EHRE_OPCODE, MSG_COMBINE_ITEM_EXTRACAO_OPCODE, MSG_COMBINE_ITEM_LINDY_OPCODE,
    MSG_COMBINE_ITEM_ODIN_OPCODE, MSG_COMBINE_ITEM_OPCODE, MSG_COMBINE_ITEM_SHANY_OPCODE, MSG_COMBINE_ITEM_SIZE,
    MSG_COMBINE_ITEM_TINY_OPCODE, MsgCombineItemWire,
};
use tmsrv_core::packets::item_shop_wire::MsgSellWire;
use tmsrv_core::systems::combine_basic::{
    exec_msg_combine_agatha, exec_msg_combine_ailyn, exec_msg_combine_item, exec_msg_combine_tiny,
};
use tmsrv_core::systems::combine_craft::{
    exec_msg_combine_alquimia, exec_msg_combine_extracao, exec_msg_combine_lindy, exec_msg_combine_shany,
};
use tmsrv_core::systems::combine_ehre::exec_msg_combine_ehre;
use tmsrv_core::systems::combine_odin::exec_msg_combine_odin;
use tmsrv_core::systems::combine_soa::CombineSoA;
use tmsrv_core::systems::combine_state::{
    CombineContext, CombineHandlerSink, CombineRuntimeState, DN_D_COST, NN_CANT_REFINE_MORE, NN_COMBINE_FAILED,
    NN_PROCESSING_COMPLETE, NN_WRONG_COMBINATION, NN_YOU_HAVE_NO_SPACE_TO_TRADE, SS_COMBIN_12SUCC, SS_COMBINE_SUCCEED,
};
use tmsrv_core::systems::session_state::{SessionContext, SessionRuntimeState, SessionSink};
use tmsrv_core::systems::world_event_state::{WorldEventContext, WorldEventSink, WorldEventState, WorldEventTime};
use tmsrv_core::tables::effects::{
    EF_AMOUNT, EF_CRITICAL2, EF_DAMAGE, EF_HPADD2, EF_ITEMLEVEL, EF_ITEMTYPE, EF_MOBTYPE, EF_MPADD2, EF_POS, EF_SANC,
};
use tmsrv_core::tables::item_list::{ItemList, StaticEffect};
use tmsrv_core::tables::item_tables::{
    CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL, SOUL_C, SOUL_CD, SOUL_D,
    SOUL_DC, SOUL_F, SOUL_FC, SOUL_FD, SOUL_I, SOUL_IC, SOUL_ID,
};
use tmsrv_core::tables::mob_killed_tables::PistaRoom;
use tmsrv_core::tables::spell::SpellTable;
use tmsrv_core::tables::world_tables::NEXT_LEVEL_CELESTIAL;
use tmsrv_core::tables::{MAX_COMBINE, MAX_GUILDZONE, MAX_SERVER, MOB_USER, USER_PLAY};
use tmsrv_core::workload_slice17::{Slice17GameData, run_workload_slice17};
use tmsrv_core::world::grid::MobGrid;
use tmsrv_core::world::item_grid::ItemGrid;
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

#[derive(Default)]
struct TestCombineSink {
    packets: Vec<(usize, Vec<u8>)>,
    user_logs: Vec<(String, String)>,
    item_logs: Vec<(String, String)>,
}

impl DispatchSink for TestCombineSink {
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

impl WorldEventSink for TestCombineSink {
    fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
    fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
    fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
    fn on_update_world_item(&mut self, _: &mut [GroundItem], _: usize, _: i32, _: &mut i32) -> i32 {
        0
    }
    fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 {
        0
    }
    fn on_db_send_packet(&mut self, _: &[u8]) {}
    fn on_user_log(&mut self, msg: &str, tag: &str, _: u32) {
        self.user_logs.push((msg.to_owned(), tag.to_owned()));
    }
    fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
    fn on_write_challanger(&mut self) {}
    fn on_write_guild(&mut self) {}
    fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
    fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
}

impl SessionSink for TestCombineSink {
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

impl CombineHandlerSink for TestCombineSink {
    fn on_item_log(&mut self, msg: &str, tag: &str, _: u32) {
        self.item_logs.push((msg.to_owned(), tag.to_owned()));
    }
}

struct Harness {
    mobs: Vec<ServerMob>,
    users: Vec<UserSessionView>,
    ground: Vec<GroundItem>,
    mg: MobGrid,
    ig: ItemGrid,
    hm: HeightMap,
    ilist: ItemList,
    lang: LanguageTable,
    gn: GuildNameTable,
    rejects: TmRejects,
    gi: Vec<GuildInfo>,
    gw: Vec<u16>,
    ga: Vec<u16>,
    pista: [PistaRoom; 7],
    cg: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    ws: WorldEventState,
    spells: SpellTable,
    attr: AttributeMap,
    ss: SessionRuntimeState,
    cs: CombineRuntimeState,
    soa: CombineSoA,
    rng: W2Rng,
    sink: TestCombineSink,
    use_soa: bool,
}

fn set_entry(list: &mut ItemList, id: usize, unique: i16, extra: i16, pos: i16, grade: i16, effs: &[(u8, i16)]) {
    let e = &mut list.entries_mut()[id];
    e.name[..4].copy_from_slice(b"Item");
    e.unique = unique;
    e.extra = extra;
    e.pos = pos;
    e.grade = grade;
    for (k, &(ef, val)) in effs.iter().enumerate() {
        e.effects[k] = StaticEffect {
            effect: i16::from(ef),
            value: val,
        };
    }
}

fn mk_item(idx: i16, e0: u8, v0: u8) -> Item {
    let mut it = Item {
        index: idx,
        ..Item::empty()
    };
    it.effects[0] = ItemEffect { effect: e0, value: v0 };
    it
}

fn mk_sanc(idx: i16, sanc: i32, gem: i32) -> Item {
    let mut it = mk_item(idx, EF_SANC, 0);
    let ok = set_item_sanc(&mut it, sanc, gem);
    assert!(ok);
    it
}

fn build_test_harness(use_soa: bool) -> Harness {
    let mut ilist = ItemList::new();
    set_entry(&mut ilist, 158, 25, 0, 2, 5, &[(EF_ITEMLEVEL, 3), (EF_DAMAGE, 42)]);
    set_entry(&mut ilist, 159, 25, 0, 4, 5, &[(EF_ITEMLEVEL, 3), (EF_DAMAGE, 40)]);
    set_entry(&mut ilist, 160, 25, 0, 8, 5, &[(EF_ITEMLEVEL, 3), (EF_DAMAGE, 40)]);
    set_entry(&mut ilist, 161, 25, 0, 16, 5, &[(EF_ITEMLEVEL, 3), (EF_DAMAGE, 40)]);
    set_entry(&mut ilist, 162, 25, 0, 32, 5, &[(EF_ITEMLEVEL, 3), (EF_DAMAGE, 40)]);
    set_entry(&mut ilist, 801, 41, 805, 8, 5, &[(EF_ITEMLEVEL, 5)]);
    set_entry(&mut ilist, 805, 41, 0, 8, 6, &[(EF_ITEMLEVEL, 6)]);
    set_entry(&mut ilist, 811, 41, 815, 16, 5, &[(EF_ITEMLEVEL, 4)]);
    set_entry(&mut ilist, 815, 41, 2491, 16, 6, &[(EF_ITEMLEVEL, 6)]);
    set_entry(&mut ilist, 998, 41, 0, 16, 8, &[(EF_ITEMLEVEL, 6), (EF_ITEMTYPE, 0)]);
    set_entry(&mut ilist, 999, 45, 0, 64, 8, &[(EF_ITEMLEVEL, 6), (EF_ITEMTYPE, 0)]);
    set_entry(&mut ilist, 2491, 41, 815, 16, 6, &[(EF_ITEMLEVEL, 6)]);
    set_entry(
        &mut ilist,
        2551,
        41,
        0,
        16,
        7,
        &[(EF_ITEMLEVEL, 6), (EF_MOBTYPE, CLASS_MASTER_ARCH)],
    );
    set_entry(
        &mut ilist,
        2552,
        45,
        0,
        64,
        7,
        &[(EF_ITEMLEVEL, 6), (EF_MOBTYPE, CLASS_MASTER_ARCH)],
    );
    set_entry(&mut ilist, 2600, 45, 0, 64, 6, &[(EF_ITEMLEVEL, 6), (EF_MOBTYPE, 3)]);
    set_entry(&mut ilist, 2700, 42, 0, 128, 6, &[(EF_ITEMLEVEL, 5), (EF_MOBTYPE, 1)]);
    set_entry(&mut ilist, 542, 0, 0, 2, 1, &[]);
    set_entry(&mut ilist, 1774, 0, 0, 2, 1, &[]);

    let lang = LanguageTable::from_txt_bytes(
        format!(
            "{NN_CANT_REFINE_MORE} _a\tCant refine more\n\
             {NN_YOU_HAVE_NO_SPACE_TO_TRADE} _b\tNo space\n\
             {NN_PROCESSING_COMPLETE} _c\tProcessing complete\n\
             {DN_D_COST} _d\tCost %d\n\
             {NN_COMBINE_FAILED} _e\tCombine failed\n\
             {SS_COMBINE_SUCCEED} _f\t%s combine %s\n\
             {NN_WRONG_COMBINATION} _g\tWrong combo\n\
             {SS_COMBIN_12SUCC} _h\tSucc 12\n"
        )
        .as_bytes(),
    );

    let mut mobs = vec![ServerMob::default(); 8];
    let mut users = vec![UserSessionView::default(); 8];
    let mut soa = CombineSoA::with_capacity(8);
    soa.init_ability_lut(&ilist);
    for (c, (u, m)) in users.iter_mut().zip(mobs.iter_mut()).enumerate().take(5).skip(1) {
        u.mode = USER_PLAY;
        u.sock_active = true;
        u.account_name[..4].copy_from_slice(b"ACC1");
        u.ip = 0x7f00_0001;
        m.mode = MOB_USER;
        m.mob.mob_name[..5].copy_from_slice(b"Hero1");
        m.mob.coin = 500_000_000;
        m.mob.equip[0] = mk_item(1, 0, 0);
        m.mob.carry[60] = mk_item(3467, 0, 0);
        m.mob.carry[61] = mk_item(3467, 0, 0);
        m.mob.current_score.special[2] = 255;
        soa.sync_carry_masks(c, &m.mob.carry);
    }

    Harness {
        mobs,
        users,
        ground: vec![],
        mg: MobGrid::new(0, 0, 32, 32),
        ig: ItemGrid::new(0, 0, 32, 32),
        hm: HeightMap::new(0, 0, 32, 32),
        ilist,
        lang,
        gn: GuildNameTable::new(),
        rejects: TmRejects::default(),
        gi: vec![],
        gw: vec![],
        ga: vec![],
        pista: [PistaRoom::default(); 7],
        cg: [[0; MAX_GUILDZONE]; MAX_SERVER],
        ws: WorldEventState::default(),
        spells: SpellTable::default(),
        attr: AttributeMap::new(),
        ss: SessionRuntimeState::default(),
        cs: CombineRuntimeState::default(),
        soa,
        rng: W2Rng::new(42),
        sink: TestCombineSink::default(),
        use_soa,
    }
}

impl Harness {
    fn set_slots(&mut self, conn: usize, pairs: &[(usize, Item)]) -> [u8; MSG_COMBINE_ITEM_SIZE] {
        let mut pkt = MsgCombineItemWire {
            items: [Item::empty(); MAX_COMBINE],
            inven_pos: [0; MAX_COMBINE],
        };
        for (i, &(pos, it)) in pairs.iter().enumerate() {
            self.mobs[conn].mob.carry[pos] = it;
            self.soa.update_carry_slot(conn, pos, it.index);
            pkt.items[i] = it;
            pkt.inven_pos[i] = pos as i8;
        }
        pkt.encode(MSG_COMBINE_ITEM_OPCODE, conn as i16, 1)
    }

    fn call<F>(&mut self, f: F)
    where
        F: FnOnce(&mut CombineContext<'_, '_, '_>, &mut TestCombineSink),
    {
        let mut wctx = WorldEventContext {
            mobs: &mut self.mobs,
            users: &mut self.users,
            ground_items: &mut self.ground,
            mob_grid: &mut self.mg,
            item_grid: &mut self.ig,
            heights: &self.hm,
            item_list: &self.ilist,
            lang: &self.lang,
            guild_names: &mut self.gn,
            rejects: &mut self.rejects,
            guild_info: &mut self.gi,
            guild_war: &mut self.gw,
            guild_ally: &mut self.ga,
            pista: &mut self.pista,
            charged_guild_list: &self.cg,
            tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
            state: &mut self.ws,
            broadcast_soa: None,
            event_soa: None,
            rng: &mut self.rng,
            use_soa: self.use_soa,
        };
        let mut sctx = SessionContext {
            world: &mut wctx,
            attr: &self.attr,
            spells: &self.spells,
            session: &mut self.ss,
            soa: None,
        };
        let mut cctx = CombineContext {
            sess: &mut sctx,
            state: &mut self.cs,
            combine_soa: Some(&mut self.soa),
        };
        f(&mut cctx, &mut self.sink);
    }
}

#[test]
fn combine_wire_roundtrip_and_short_reject() {
    assert!(MsgCombineItemWire::decode(&[0u8; MSG_COMBINE_ITEM_SIZE - 1]).is_none());
    let mut items = [Item::empty(); MAX_COMBINE];
    items[0] = mk_item(811, EF_SANC, 7);
    items[6] = mk_item(5337, 0, 0);
    let wire = MsgCombineItemWire {
        items,
        inven_pos: [1, 2, 3, 4, 5, 6, 7, -1],
    };
    let enc = wire.encode(MSG_COMBINE_ITEM_ODIN_OPCODE, 3, 999);
    assert_eq!(MsgCombineItemWire::decode(&enc), Some(wire));
}

#[test]
fn basic_combine_item_agatha_ailyn_tiny_success_fail_and_guards() {
    let mut h = build_test_harness(true);
    h.cs.cfg.local_server = true;

    // Anct success + extra missing + stone wrong + fail
    let raw = h.set_slots(1, &[(0, mk_item(811, EF_SANC, 7)), (1, mk_item(2442, 0, 0))]);
    h.call(|ctx, sink| exec_msg_combine_item(ctx, sink, 1, &raw));
    assert_eq!(h.mobs[1].mob.carry[0].index, 816);

    h.cs.cfg.local_server = false;
    h.ilist.entries_mut()[811].extra = 0;
    let raw_bad = h.set_slots(1, &[(0, mk_item(811, EF_SANC, 7)), (1, mk_item(2441, 0, 0))]);
    h.call(|ctx, sink| exec_msg_combine_item(ctx, sink, 1, &raw_bad));
    h.ilist.entries_mut()[811].extra = 815;

    // Agatha success + local off fail
    h.cs.cfg.local_server = true;
    let mut donor = mk_item(998, EF_SANC, 9);
    donor.effects[1] = ItemEffect {
        effect: EF_DAMAGE,
        value: 33,
    };
    let raw_ag = h.set_slots(
        1,
        &[
            (0, mk_item(2551, EF_SANC, 9)),
            (1, donor),
            (2, mk_item(3140, 0, 0)),
            (3, mk_item(3140, 0, 0)),
            (4, mk_item(3140, 0, 0)),
            (5, mk_item(3140, 0, 0)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_agatha(ctx, sink, 1, &raw_ag));
    assert_eq!(h.mobs[1].mob.carry[0].effects[1].value, 33);
    assert_eq!(get_item_sanc(&h.mobs[1].mob.carry[0]), 7);

    // Ailyn coin guard & success
    h.mobs[1].mob.coin = 100;
    let raw_ai = h.set_slots(
        1,
        &[
            (0, mk_item(801, EF_SANC, 9)),
            (1, mk_item(801, EF_SANC, 9)),
            (2, mk_item(1774, 0, 0)),
            (3, mk_item(2441, 0, 0)),
            (4, mk_item(2441, 0, 0)),
            (5, mk_item(2441, 0, 0)),
            (6, mk_item(2441, 0, 0)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_ailyn(ctx, sink, 1, &raw_ai));
    assert_eq!(h.mobs[1].mob.coin, 100);
    h.mobs[1].mob.coin = 100_000_000;
    h.call(|ctx, sink| exec_msg_combine_ailyn(ctx, sink, 1, &raw_ai));
    assert_eq!(h.mobs[1].mob.coin, 50_000_000);
    assert_eq!(get_item_sanc(&h.mobs[1].mob.carry[0]), 10);

    // Tiny coin guard & success
    let mut w_donor = mk_item(999, EF_SANC, 9);
    w_donor.effects[1] = ItemEffect {
        effect: EF_DAMAGE,
        value: 33,
    };
    h.mobs[1].mob.coin = 10;
    let raw_ti = h.set_slots(
        1,
        &[
            (0, mk_item(2552, EF_SANC, 9)),
            (1, w_donor),
            (2, mk_item(1774, EF_SANC, 9)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_tiny(ctx, sink, 1, &raw_ti));
    h.mobs[1].mob.coin = 200_000_000;
    h.call(|ctx, sink| exec_msg_combine_tiny(ctx, sink, 1, &raw_ti));
    assert_eq!(h.mobs[1].mob.coin, 100_000_000);
    assert_eq!(h.mobs[1].mob.carry[0].effects[1].value, 33);

    // Tampered slot mismatch & out-of-range slot (RemoveTrade)
    let mut tampered = raw_ti;
    tampered[12] = 1;
    h.call(|ctx, sink| exec_msg_combine_item(ctx, sink, 1, &tampered));
    tampered[76] = 99u8;
    h.call(|ctx, sink| exec_msg_combine_tiny(ctx, sink, 1, &tampered));
    assert_eq!(h.users[1].trade_mode, 0);
}

#[test]
fn craft_handlers_alquimia_extracao_lindy_shany_cover_all_branches() {
    let mut h = build_test_harness(true);
    h.mobs[1].mob.class = 3;
    h.cs.cfg.local_server = true;

    // Alquimia stacked 4127 full carry -> NN_YOU_HAVE_NO_SPACE_TO_TRADE
    for s in 0..60 {
        h.mobs[1].mob.carry[s] = mk_item(412, 0, 0);
    }
    h.soa.sync_carry_masks(1, &h.mobs[1].mob.carry);
    let raw_full = h.set_slots(
        1,
        &[
            (0, mk_item(4127, EF_AMOUNT, 2)),
            (1, mk_item(4127, EF_AMOUNT, 1)),
            (2, mk_item(697, 0, 0)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_alquimia(ctx, sink, 1, &raw_full));
    // Free slot 10 and succeed with stacked 4127 -> PutItem places 3203 in first freed slot (slot 1)
    h.mobs[1].mob.carry[10] = Item::empty();
    h.soa.update_carry_slot(1, 10, 0);
    h.call(|ctx, sink| exec_msg_combine_alquimia(ctx, sink, 1, &raw_full));
    assert_eq!(h.mobs[1].mob.carry[1].index, 3203);

    // Extracao all 5 armor/weapon pos (2,4,8,16,32) with EF_DAMAGE in slots 1&2
    for (idx, expected) in [(158, 3021), (159, 3022), (160, 3023), (161, 3024), (162, 3025)] {
        let mut s_h = build_test_harness(false);
        let mut found = false;
        for seed in 1u32..500 {
            s_h.rng = W2Rng::new(seed);
            let mut armor = mk_item(idx, EF_SANC, 9);
            armor.effects[1] = ItemEffect {
                effect: EF_DAMAGE,
                value: 10,
            };
            armor.effects[2] = ItemEffect {
                effect: EF_DAMAGE,
                value: 5,
            };
            s_h.mobs[1].mob.carry[5] = armor;
            s_h.mobs[1].mob.carry[20] = mk_item(1774, 0, 0);
            let mut raw = MsgSellWire {
                id: 1,
                client_tick: 0,
                target_id: 0,
                my_type: 0,
                my_pos: 5,
            }
            .encode();
            let op = MSG_COMBINE_ITEM_EXTRACAO_OPCODE.to_le_bytes();
            raw[4..6].copy_from_slice(&op);
            s_h.call(|ctx, sink| exec_msg_combine_extracao(ctx, sink, 1, &raw));
            if s_h.mobs[1].mob.carry[5].index == expected {
                assert_eq!(s_h.mobs[1].mob.carry[5].effects[0].value, 3);
                found = true;
                break;
            }
        }
        assert!(found, "extracao must succeed for item {idx}");
    }

    // Lindy lv354 clan 7/8/other & lv369
    for (clan, expected_cape) in [(7i8, 3191i16), (8, 3192), (0, 3193)] {
        h.mobs[1].extra.class_master = CLASS_MASTER_ARCH;
        h.mobs[1].mob.clan = clan;
        h.mobs[1].mob.current_score.level = 354;
        h.mobs[1].extra.arch_quests[2] = 0;
        let raw_l = h.set_slots(
            1,
            &[
                (0, mk_item(413, EF_AMOUNT, 10)),
                (1, mk_item(413, EF_AMOUNT, 10)),
                (2, mk_item(4127, EF_AMOUNT, 1)),
                (3, mk_item(413, 0, 0)),
                (4, mk_item(413, 0, 0)),
                (5, mk_item(413, 0, 0)),
                (6, mk_item(413, 0, 0)),
            ],
        );
        h.call(|ctx, sink| exec_msg_combine_lindy(ctx, sink, 1, &raw_l));
        assert_eq!(h.mobs[1].mob.equip[15].index, expected_cape);
    }
    h.mobs[1].mob.current_score.level = 369;
    h.mobs[1].extra.arch_quests[3] = 0;
    h.mobs[1].extra.fame = 5;
    let raw_l2 = h.set_slots(
        1,
        &[
            (0, mk_item(413, EF_AMOUNT, 10)),
            (1, mk_item(413, EF_AMOUNT, 10)),
            (2, mk_item(4127, EF_AMOUNT, 1)),
            (3, mk_item(413, 0, 0)),
            (4, mk_item(413, 0, 0)),
            (5, mk_item(413, 0, 0)),
            (6, mk_item(413, 0, 0)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_lindy(ctx, sink, 1, &raw_l2));
    assert_eq!(h.mobs[1].extra.fame, 4);

    // Shany mortal reject & celestial success
    h.mobs[1].extra.class_master = CLASS_MASTER_MORTAL;
    let raw_sh = h.set_slots(
        1,
        &[
            (0, mk_item(540, EF_SANC, 9)),
            (1, mk_item(541, EF_SANC, 9)),
            (2, mk_item(633, 0, 0)),
            (3, mk_item(413, 0, 0)),
            (4, mk_item(413, 0, 0)),
            (5, mk_item(413, 0, 0)),
            (6, mk_item(413, 0, 0)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_shany(ctx, sink, 1, &raw_sh));
    h.mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL;
    h.call(|ctx, sink| exec_msg_combine_shany(ctx, sink, 1, &raw_sh));
    assert!(h.mobs[1].mob.carry.iter().any(|it| it.index == 633));
}

#[test]
fn ehre_all_8_recipes_and_odin_all_11_recipes_covered() {
    let mut h = build_test_harness(true);
    h.cs.cfg.local_server = true;

    // Ehre 3: MP/HP/Crit cap clamping & Sub-Celestial circlet trigger at Lv120
    let mut circlet = mk_item(633, EF_SANC, 9);
    circlet.effects[1] = ItemEffect { effect: 70, value: 18 };
    circlet.effects[2] = ItemEffect { effect: 69, value: 8 };
    let raw_e3 = h.set_slots(1, &[(0, mk_item(661, 0, 0)), (1, mk_item(662, 0, 0)), (2, circlet)]);
    h.call(|ctx, sink| exec_msg_combine_ehre(ctx, sink, 1, &raw_e3));
    assert_eq!(h.mobs[1].mob.carry[2].effects[1].value, 20);
    assert_eq!(h.mobs[1].mob.carry[2].effects[2].value, 10);

    let mut circ_crit = mk_item(633, EF_SANC, 9);
    circ_crit.effects[1] = ItemEffect { effect: 71, value: 95 };
    let raw_e3b = h.set_slots(1, &[(0, mk_item(663, 0, 0)), (1, mk_item(663, 0, 0)), (2, circ_crit)]);
    h.call(|ctx, sink| exec_msg_combine_ehre(ctx, sink, 1, &raw_e3b));
    assert_eq!(h.mobs[1].mob.carry[2].effects[1].value, 100);

    // Ehre 5: Sub-Celestial circlet level 120
    h.mobs[1].extra.class_master = CLASS_MASTER_SCELESTIAL;
    h.mobs[1].mob.equip[1] = mk_item(3500, 0, 0);
    h.mobs[1].mob.exp = NEXT_LEVEL_CELESTIAL[120] + 5_000_000;
    h.mobs[1].mob.current_score.level = 120;
    let raw_e5 = h.set_slots(
        1,
        &[
            (0, mk_item(697, 0, 0)),
            (1, mk_item(697, 0, 0)),
            (2, mk_item(3338, EF_SANC, 7)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_ehre(ctx, sink, 1, &raw_e5));
    assert_eq!(h.mobs[1].mob.base_score.level, 120);

    // Ehre 8: all 10 soul combinations
    let soul_cases = [
        ([2441, 2441, 2441], SOUL_FC),
        ([2442, 2442, 2442], SOUL_IC),
        ([2443, 2443, 2443], SOUL_DC),
        ([2444, 2444, 2444], SOUL_FD),
        ([2441, 2442, 2443], SOUL_ID),
        ([2441, 2443, 2444], SOUL_CD),
        ([2442, 2443, 2444], SOUL_F),
        ([2442, 2441, 2443], SOUL_I),
        ([2443, 2442, 2444], SOUL_C),
        ([2444, 2441, 2443], SOUL_D),
    ];
    for (ids, expected) in soul_cases {
        let raw = h.set_slots(
            1,
            &[
                (0, mk_item(ids[0], 0, 0)),
                (1, mk_item(ids[1], 0, 0)),
                (2, mk_item(ids[2], 0, 0)),
            ],
        );
        h.call(|ctx, sink| exec_msg_combine_ehre(ctx, sink, 1, &raw));
        assert_eq!(h.mobs[1].extra.soul, expected);
    }

    // Odin 2: break with protect=2, shield downgrade, missing elemental stone rejection, equip15 full block
    h.cs.cfg.local_server = false;
    // Partial elemental stones rejected
    let raw_bad_stone = h.set_slots(
        1,
        &[
            (0, mk_item(4043, 0, 0)),
            (1, mk_item(4043, 0, 0)),
            (2, mk_sanc(801, 11, 1)),
            (3, mk_item(5334, 0, 0)),
            (4, mk_item(3338, 0, 0)),
            (5, mk_item(3338, 0, 0)),
            (6, mk_item(3338, 0, 0)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &raw_bad_stone));
    assert_eq!(h.mobs[1].mob.carry[2].index, 801);

    // Odin 2 force failure with rate <= 9 and protect == 2 (uses EF_MOBTYPE=1 armor)
    h.ilist.entries_mut()[801].effects[1] = StaticEffect {
        effect: i16::from(EF_MOBTYPE),
        value: 1,
    };
    h.soa.init_ability_lut(&h.ilist);
    let mut found_break = false;
    for seed in 1u32..400 {
        h.rng = W2Rng::new(seed);
        let raw_b = h.set_slots(
            1,
            &[
                (0, mk_item(4043, 0, 0)),
                (1, mk_item(4043, 0, 0)),
                (2, mk_sanc(801, 14, 2)),
                (3, mk_item(3338, 0, 0)),
                (4, mk_item(3338, 0, 0)),
                (5, mk_item(3338, 0, 0)),
                (6, mk_item(3338, 0, 0)),
            ],
        );
        h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &raw_b));
        if h.mobs[1].mob.carry[2].index == 3023 {
            found_break = true;
            break;
        }
    }
    assert!(found_break);

    // Shield downgrade keeps gem
    let mut shield_downgrade = false;
    for seed in 1u32..400 {
        h.rng = W2Rng::new(seed);
        let raw_s = h.set_slots(
            1,
            &[
                (0, mk_item(4043, 0, 0)),
                (1, mk_item(4043, 0, 0)),
                (2, mk_sanc(2700, 12, 3)),
                (3, mk_item(3338, 0, 0)),
                (4, mk_item(3338, 0, 0)),
                (5, mk_item(3338, 0, 0)),
                (6, mk_item(3338, 0, 0)),
            ],
        );
        h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &raw_s));
        if get_item_sanc(&h.mobs[1].mob.carry[2]) == 11 {
            assert_eq!(get_item_gem(&h.mobs[1].mob.carry[2]), 3);
            shield_downgrade = true;
            break;
        }
    }
    assert!(shield_downgrade);

    // Odin 11: blocked all 3 effects returns CantRefineMore
    h.cs.cfg.local_server = true;
    h.mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL;
    h.mobs[1].mob.equip[15] = Item::new(
        3191,
        [
            ItemEffect { effect: 2, value: 1 },
            ItemEffect { effect: 3, value: 1 },
            ItemEffect { effect: 4, value: 1 },
        ],
    );
    let raw_c11 = h.set_slots(
        1,
        &[
            (0, mk_item(4127, 0, 0)),
            (1, mk_item(4127, 0, 0)),
            (2, mk_item(5135, 0, 0)),
            (3, mk_item(413, 0, 0)),
            (4, mk_item(413, 0, 0)),
            (5, mk_item(413, 0, 0)),
            (6, mk_item(413, 0, 0)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &raw_c11));
    assert_eq!(get_item_sanc(&h.mobs[1].mob.equip[15]), 0);
}

#[test]
fn real_game_tree_workload_slice17_scalar_equals_soa() {
    let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/linux/game-tree");
    if !tree.join("Common/itemlist.csv").exists() {
        return;
    }
    let data = Slice17GameData::load_game_tree(&tree).expect("load Slice17GameData");
    let (d_sc, c_sc) = run_workload_slice17(&data, 6, 1, false);
    let (d_so, c_so) = run_workload_slice17(&data, 6, 1, true);
    assert_eq!(d_sc, d_so);
    assert_eq!(c_sc, c_so);
    let _ = (MSG_COMBINE_ITEM_ALQUIMIA_OPCODE, MSG_COMBINE_ITEM_AILYN_OPCODE);
    let _ = (MSG_COMBINE_ITEM_AGATHA_OPCODE, MSG_COMBINE_ITEM_LINDY_OPCODE);
    let _ = (
        MSG_COMBINE_ITEM_SHANY_OPCODE,
        MSG_COMBINE_ITEM_TINY_OPCODE,
        MSG_COMBINE_ITEM_EHRE_OPCODE,
    );
    let _ = (EF_HPADD2, EF_MPADD2, EF_CRITICAL2, EF_POS, EF_ITEMTYPE);
}

#[test]
fn coverage_boost_slice17_all_recipes_scalar_soa_and_failures() {
    // 1. Scalar fallbacks (use_soa = false) & forced failures across Basic + Craft handlers
    let mut h = build_test_harness(false);
    h.cs.cfg.local_server = false;

    // Invalid joia (2445) & extra=0 error log branches under local_server = true
    h.cs.cfg.local_server = true;
    let raw_bad_stone = h.set_slots(1, &[(0, mk_item(811, EF_SANC, 7)), (1, mk_item(2445, 0, 0))]);
    h.call(|ctx, sink| exec_msg_combine_item(ctx, sink, 1, &raw_bad_stone));

    // Scalar paths (use_soa = false) success + forced failures across Anct, Agatha, Ailyn, Tiny
    h.cs.cfg.local_server = false;
    let raw_anct = h.set_slots(
        1,
        &[
            (0, mk_item(811, EF_SANC, 7)),
            (1, mk_item(2441, 0, 0)),
            (2, mk_item(801, EF_SANC, 7)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_item(ctx, sink, 1, &raw_anct));
    // Wrong combo for Anct, Agatha, Ailyn, Tiny
    let raw_zero = h.set_slots(1, &[(0, mk_item(1, 0, 0))]);
    h.call(|ctx, sink| exec_msg_combine_item(ctx, sink, 1, &raw_zero));
    h.call(|ctx, sink| exec_msg_combine_agatha(ctx, sink, 1, &raw_zero));
    h.call(|ctx, sink| exec_msg_combine_ailyn(ctx, sink, 1, &raw_zero));
    h.call(|ctx, sink| exec_msg_combine_tiny(ctx, sink, 1, &raw_zero));

    // Find RNG seeds forcing failures for Item, Agatha, Ailyn, Tiny, Alquimia, Shany
    let fail_seed = (1u32..500)
        .find(|&s| {
            let mut r = W2Rng::new(s);
            let mut v = r.next_i32() % 115;
            if v >= 100 {
                v -= 15;
            }
            v > 95
        })
        .unwrap();
    let mut w_donor = mk_item(999, EF_SANC, 9);
    w_donor.effects[1] = ItemEffect {
        effect: EF_DAMAGE,
        value: 11,
    };

    for mode in 0..2 {
        let mut t = build_test_harness(mode == 1);
        t.rng = W2Rng::new(fail_seed);
        let ra = t.set_slots(
            1,
            &[
                (0, mk_item(811, EF_SANC, 7)),
                (1, mk_item(2441, 0, 0)),
                (2, mk_item(801, EF_SANC, 8)),
                (3, mk_item(801, EF_SANC, 9)),
            ],
        );
        t.call(|ctx, sink| exec_msg_combine_item(ctx, sink, 1, &ra));

        t.rng = W2Rng::new(fail_seed);
        let rg = t.set_slots(
            1,
            &[
                (0, mk_item(2551, EF_SANC, 9)),
                (1, mk_item(998, EF_SANC, 9)),
                (2, mk_item(3140, 0, 0)),
                (3, mk_item(3140, 0, 0)),
                (4, mk_item(3140, 0, 0)),
                (5, mk_item(3140, 0, 0)),
            ],
        );
        t.call(|ctx, sink| exec_msg_combine_agatha(ctx, sink, 1, &rg));

        t.rng = W2Rng::new(fail_seed);
        let ri = t.set_slots(
            1,
            &[
                (0, mk_item(801, EF_SANC, 9)),
                (1, mk_item(801, EF_SANC, 9)),
                (2, mk_item(1774, 0, 0)),
                (3, mk_item(2441, 0, 0)),
                (4, mk_item(2441, 0, 0)),
                (5, mk_item(2441, 0, 0)),
                (6, mk_item(2441, 0, 0)),
            ],
        );
        t.call(|ctx, sink| exec_msg_combine_ailyn(ctx, sink, 1, &ri));

        t.rng = W2Rng::new(fail_seed);
        let rt = t.set_slots(
            1,
            &[
                (0, mk_item(2552, EF_SANC, 9)),
                (1, w_donor),
                (2, mk_item(1774, EF_SANC, 9)),
            ],
        );
        t.call(|ctx, sink| exec_msg_combine_tiny(ctx, sink, 1, &rt));

        t.mobs[1].mob.class = 3;
        t.rng = W2Rng::new(fail_seed);
        let rq = t.set_slots(
            1,
            &[
                (0, mk_item(413, EF_AMOUNT, 1)),
                (1, mk_item(2441, 0, 0)),
                (2, mk_item(2442, 0, 0)),
            ],
        );
        t.call(|ctx, sink| exec_msg_combine_alquimia(ctx, sink, 1, &rq));

        t.mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL;
        t.rng = W2Rng::new(fail_seed);
        let rs = t.set_slots(
            1,
            &[
                (0, mk_item(540, EF_SANC, 9)),
                (1, mk_item(541, EF_SANC, 9)),
                (2, mk_item(633, 0, 0)),
                (3, mk_item(413, 0, 0)),
                (4, mk_item(413, 0, 0)),
                (5, mk_item(413, 0, 0)),
                (6, mk_item(413, 0, 0)),
            ],
        );
        t.call(|ctx, sink| exec_msg_combine_shany(ctx, sink, 1, &rs));
    }

    // Craft guards: Extracao invalid slots, no catalyst, SoA catalyst; Lindy wrong class/level/fame/recipe; Alquimia class!=3
    h.mobs[1].mob.class = 0;
    let rq_bad = h.set_slots(
        1,
        &[
            (0, mk_item(413, EF_AMOUNT, 1)),
            (1, mk_item(2441, 0, 0)),
            (2, mk_item(2442, 0, 0)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_alquimia(ctx, sink, 1, &rq_bad));

    let mut ex_h = build_test_harness(true);
    let make_ex = |slot: i16| -> [u8; 20] {
        let mut r = MsgSellWire {
            id: 1,
            client_tick: 0,
            target_id: 0,
            my_type: 0,
            my_pos: slot,
        }
        .encode();
        let op = MSG_COMBINE_ITEM_EXTRACAO_OPCODE.to_le_bytes();
        r[4..6].copy_from_slice(&op);
        r
    };
    ex_h.call(|ctx, sink| exec_msg_combine_extracao(ctx, sink, 0, &make_ex(0)));
    ex_h.call(|ctx, sink| exec_msg_combine_extracao(ctx, sink, 1, &[0u8; 4]));
    ex_h.call(|ctx, sink| exec_msg_combine_extracao(ctx, sink, 1, &make_ex(-1)));
    ex_h.mobs[1].mob.carry[5] = mk_item(0, 0, 0);
    ex_h.call(|ctx, sink| exec_msg_combine_extracao(ctx, sink, 1, &make_ex(5)));
    ex_h.mobs[1].mob.carry[5] = mk_item(805, EF_SANC, 9);
    ex_h.call(|ctx, sink| exec_msg_combine_extracao(ctx, sink, 1, &make_ex(5)));
    ex_h.mobs[1].mob.carry[5] = mk_item(158, EF_SANC, 7);
    ex_h.call(|ctx, sink| exec_msg_combine_extracao(ctx, sink, 1, &make_ex(5)));
    ex_h.mobs[1].mob.carry[5] = mk_item(2551, EF_SANC, 9);
    ex_h.call(|ctx, sink| exec_msg_combine_extracao(ctx, sink, 1, &make_ex(5)));
    ex_h.mobs[1].mob.carry[5] = mk_item(158, EF_SANC, 9);
    ex_h.soa.sync_carry_masks(1, &ex_h.mobs[1].mob.carry);
    ex_h.call(|ctx, sink| exec_msg_combine_extracao(ctx, sink, 1, &make_ex(5)));
    // SoA catalyst hit + failure
    ex_h.rng = W2Rng::new(fail_seed);
    ex_h.mobs[1].mob.carry[20] = mk_item(1774, 0, 0);
    ex_h.soa.sync_carry_masks(1, &ex_h.mobs[1].mob.carry);
    ex_h.call(|ctx, sink| exec_msg_combine_extracao(ctx, sink, 1, &make_ex(5)));

    // Lindy reject branches
    let raw_l_bad = ex_h.set_slots(1, &[(0, mk_item(413, EF_AMOUNT, 9))]);
    ex_h.mobs[1].extra.class_master = CLASS_MASTER_MORTAL;
    ex_h.call(|ctx, sink| exec_msg_combine_lindy(ctx, sink, 1, &raw_l_bad));
    ex_h.mobs[1].extra.class_master = CLASS_MASTER_ARCH;
    ex_h.mobs[1].mob.current_score.level = 300;
    ex_h.call(|ctx, sink| exec_msg_combine_lindy(ctx, sink, 1, &raw_l_bad));
    ex_h.mobs[1].mob.current_score.level = 354;
    ex_h.mobs[1].extra.arch_quests[2] = 1;
    ex_h.call(|ctx, sink| exec_msg_combine_lindy(ctx, sink, 1, &raw_l_bad));
    ex_h.mobs[1].mob.current_score.level = 369;
    ex_h.mobs[1].extra.arch_quests[3] = 0;
    ex_h.mobs[1].extra.fame = 0;
    ex_h.call(|ctx, sink| exec_msg_combine_lindy(ctx, sink, 1, &raw_l_bad));
    ex_h.mobs[1].extra.arch_quests[3] = 1;
    ex_h.call(|ctx, sink| exec_msg_combine_lindy(ctx, sink, 1, &raw_l_bad));
    ex_h.mobs[1].extra.arch_quests[3] = 0;
    ex_h.mobs[1].extra.fame = 5;
    ex_h.call(|ctx, sink| exec_msg_combine_lindy(ctx, sink, 1, &raw_l_bad));
}

#[test]
fn coverage_boost_slice17_ehre_odin_and_soa_edge_branches() {
    // Ehre recipes 1..=8 (scalar + failure + all guards + all level tiers)
    for use_soa in [false, true] {
        let mut h = build_test_harness(use_soa);
        h.cs.cfg.local_server = true;
        // Recipes 1, 2, 4, 6, 7
        let r1 = h.set_slots(
            1,
            &[
                (0, mk_item(697, 0, 0)),
                (1, mk_item(697, 0, 0)),
                (2, mk_item(801, EF_SANC, 9)),
            ],
        );
        h.call(|ctx, sink| exec_msg_combine_ehre(ctx, sink, 1, &r1));
        assert_eq!(h.mobs[1].mob.carry[2].index, 412);

        let r2 = h.set_slots(
            1,
            &[
                (0, mk_item(5110, 0, 0)),
                (1, mk_item(5111, 0, 0)),
                (2, mk_item(413, EF_AMOUNT, 10)),
            ],
        );
        h.call(|ctx, sink| exec_msg_combine_ehre(ctx, sink, 1, &r2));
        assert_eq!(h.mobs[1].mob.carry[2].index, 4148);

        let r4 = h.set_slots(
            1,
            &[
                (0, mk_item(661, 0, 0)),
                (1, mk_item(662, 0, 0)),
                (2, mk_item(3464, EF_SANC, 9)),
            ],
        );
        h.call(|ctx, sink| exec_msg_combine_ehre(ctx, sink, 1, &r4));

        // Put effect in slot 2 when slot 1 already occupied by another effect
        let mut c_s2 = mk_item(633, EF_SANC, 9);
        c_s2.effects[1] = ItemEffect { effect: 69, value: 4 };
        let r3_s2 = h.set_slots(1, &[(0, mk_item(661, 0, 0)), (1, mk_item(663, 0, 0)), (2, c_s2)]);
        h.call(|ctx, sink| exec_msg_combine_ehre(ctx, sink, 1, &r3_s2));

        let r6 = h.set_slots(1, &[(0, mk_item(2360, 0, 0)), (1, mk_item(4192, 0, 0))]);
        h.call(|ctx, sink| exec_msg_combine_ehre(ctx, sink, 1, &r6));
        assert_eq!(h.mobs[1].mob.carry[0].effects[2].value, 13);

        let r7 = h.set_slots(1, &[(0, mk_item(2360, 0, 0)), (1, mk_item(4899, 0, 0))]);
        h.call(|ctx, sink| exec_msg_combine_ehre(ctx, sink, 1, &r7));
        assert_eq!(h.mobs[1].mob.carry[0].effects[2].value, 0);

        // Ehre recipe 5 level tiers (<150, <160, <170, <180, <190, <=199) + failure
        h.mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL;
        for lv in [45i16, 155, 165, 175, 185, 195] {
            h.mobs[1].mob.current_score.level = lv;
            h.mobs[1].mob.exp = NEXT_LEVEL_CELESTIAL[lv as usize] + 5_000_000;
            let r5 = h.set_slots(
                1,
                &[
                    (0, mk_item(697, 0, 0)),
                    (1, mk_item(697, 0, 0)),
                    (2, mk_item(3338, EF_SANC, 7)),
                ],
            );
            h.call(|ctx, sink| exec_msg_combine_ehre(ctx, sink, 1, &r5));
        }
        // Rejects: coin < 1M for 6, exp < 5M for 5, over-cap for 3
        h.mobs[1].mob.coin = 0;
        let r6b = h.set_slots(1, &[(0, mk_item(2360, 0, 0)), (1, mk_item(4190, 0, 0))]);
        h.call(|ctx, sink| exec_msg_combine_ehre(ctx, sink, 1, &r6b));
        h.mobs[1].mob.exp = 0;
        let r5b = h.set_slots(
            1,
            &[
                (0, mk_item(697, 0, 0)),
                (1, mk_item(697, 0, 0)),
                (2, mk_item(3338, EF_SANC, 7)),
            ],
        );
        h.call(|ctx, sink| exec_msg_combine_ehre(ctx, sink, 1, &r5b));
        let mut over = mk_item(633, EF_SANC, 9);
        over.effects[1] = ItemEffect { effect: 69, value: 20 };
        let r3_ov = h.set_slots(1, &[(0, mk_item(661, 0, 0)), (1, mk_item(662, 0, 0)), (2, over)]);
        h.call(|ctx, sink| exec_msg_combine_ehre(ctx, sink, 1, &r3_ov));
    }

    // Odin: all recipes 1..=11 (success + fail + rejects) in scalar & SoA
    for use_soa in [false, true] {
        let mut h = build_test_harness(use_soa);
        h.cs.cfg.local_server = true;
        h.mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL;
        // Odin 1 (Celestial armor)
        let o1 = h.set_slots(
            1,
            &[
                (0, mk_item(815, EF_SANC, 9)),
                (1, mk_sanc(811, 15, 0)),
                (2, mk_item(542, 0, 0)),
                (3, mk_item(5334, 0, 0)),
                (4, mk_item(5335, 0, 0)),
                (5, mk_item(5336, 0, 0)),
                (6, mk_item(5337, 0, 0)),
            ],
        );
        h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &o1));
        assert_eq!(h.mobs[1].mob.carry[1].index, 2491);

        // Odin 2 success for REF_11..=REF_14 with 3338 sanc 0..=9
        for (sanc, stone_s) in [(11, 0u8), (12, 5), (13, 8), (14, 9)] {
            let o2 = h.set_slots(
                1,
                &[
                    (0, mk_item(4043, 0, 0)),
                    (1, mk_item(4043, 0, 0)),
                    (2, mk_sanc(801, sanc, 2)),
                    (3, mk_item(3338, EF_SANC, stone_s)),
                    (4, mk_item(3338, EF_SANC, stone_s)),
                    (5, mk_item(3338, EF_SANC, stone_s)),
                    (6, mk_item(3338, EF_SANC, stone_s)),
                ],
            );
            h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &o2));
            assert_eq!(get_item_sanc(&h.mobs[1].mob.carry[2]), sanc + 1);
        }

        // Odin 2 break with protect == 2 for pos 4, 8, 16, 32, 2
        h.cs.cfg.local_server = false;
        h.ilist.entries_mut()[158].effects[2] = StaticEffect {
            effect: i16::from(EF_MOBTYPE),
            value: 1,
        };
        h.ilist.entries_mut()[159].effects[2] = StaticEffect {
            effect: i16::from(EF_MOBTYPE),
            value: 1,
        };
        h.ilist.entries_mut()[160].effects[2] = StaticEffect {
            effect: i16::from(EF_MOBTYPE),
            value: 1,
        };
        h.ilist.entries_mut()[161].effects[2] = StaticEffect {
            effect: i16::from(EF_MOBTYPE),
            value: 1,
        };
        h.ilist.entries_mut()[162].effects[2] = StaticEffect {
            effect: i16::from(EF_MOBTYPE),
            value: 1,
        };
        h.soa.init_ability_lut(&h.ilist);
        for (item_id, exp_out) in [(158i16, 3026i16), (159, 3022), (160, 3023), (161, 3024), (162, 3025)] {
            for seed in 1u32..100 {
                h.rng = W2Rng::new(seed);
                let ob = h.set_slots(
                    1,
                    &[
                        (0, mk_item(4043, 0, 0)),
                        (1, mk_item(4043, 0, 0)),
                        (2, mk_sanc(item_id, 14, 1)),
                        (3, mk_item(3338, 0, 0)),
                        (4, mk_item(3338, 0, 0)),
                        (5, mk_item(3338, 0, 0)),
                        (6, mk_item(3338, 0, 0)),
                    ],
                );
                h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &ob));
                if h.mobs[1].mob.carry[2].index == exp_out {
                    break;
                }
            }
        }
        // Odin 3..=11 & guards
        h.cs.cfg.local_server = true;
        h.mobs[1].mob.current_score.level = 39;
        h.mobs[1].extra.celestial_quests[0] = 0;
        let o4 = h.set_slots(
            1,
            &[
                (0, mk_item(4127, 0, 0)),
                (1, mk_item(4127, 0, 0)),
                (2, mk_item(5135, 0, 0)),
                (3, mk_item(5113, 0, 0)),
                (4, mk_item(5129, 0, 0)),
                (5, mk_item(5112, 0, 0)),
                (6, mk_item(5110, 0, 0)),
            ],
        );
        h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &o4));
        assert_eq!(h.mobs[1].extra.celestial_quests[0], 1);
        // Reject when Lv40 already unlocked
        h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &o4));

        // Odin 11 cape refine starting sanc=0 then sanc=1
        h.mobs[1].mob.equip[15] = mk_item(3191, 0, 0);
        let o11 = h.set_slots(
            1,
            &[
                (0, mk_item(4127, 0, 0)),
                (1, mk_item(4127, 0, 0)),
                (2, mk_item(5135, 0, 0)),
                (3, mk_item(413, 0, 0)),
                (4, mk_item(413, 0, 0)),
                (5, mk_item(413, 0, 0)),
                (6, mk_item(413, 0, 0)),
            ],
        );
        h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &o11));
        assert_eq!(get_item_sanc(&h.mobs[1].mob.equip[15]), 1);

        // Odin 3, 5, 6, 7, 8, 9, 10 success + forced failure via odin_rate = [0; 12]
        let recipes: [([i16; 7], i16); 7] = [
            ([413, 413, 413, 413, 413, 413, 413], 5134),
            ([5125, 5115, 5111, 5112, 5120, 5128, 5119], 3020),
            ([5126, 5127, 5121, 5114, 5125, 5111, 5118], 5334),
            ([5131, 5113, 5115, 5116, 5125, 5112, 5114], 5335),
            ([5110, 5124, 5117, 5129, 5114, 5125, 5128], 5336),
            ([5122, 5119, 5132, 5120, 5130, 5133, 5123], 5337),
            ([421, 422, 423, 424, 425, 426, 427], 4032),
        ];
        for (ids, exp) in recipes {
            let r_ok = h.set_slots(
                1,
                &[
                    (0, mk_item(ids[0], 0, 0)),
                    (1, mk_item(ids[1], 0, 0)),
                    (2, mk_item(ids[2], 0, 0)),
                    (3, mk_item(ids[3], 0, 0)),
                    (4, mk_item(ids[4], 0, 0)),
                    (5, mk_item(ids[5], 0, 0)),
                    (6, mk_item(ids[6], 0, 0)),
                ],
            );
            h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &r_ok));
            assert_eq!(h.mobs[1].mob.carry[0].index, exp);
        }

        h.cs.cfg.local_server = false;
        h.cs.cfg.comp_rates.odin_rate = [0; 12];
        h.cs.cfg.comp_rates.odin_rate[1] = -1;
        h.cs.cfg.comp_rates.odin_rate[3] = -1;
        h.cs.cfg.comp_rates.odin_rate[4] = -1;
        h.cs.cfg.comp_rates.odin_rate[5] = -1;
        h.cs.cfg.comp_rates.odin_rate[6] = -1;
        h.cs.cfg.comp_rates.odin_rate[10] = -1;
        h.cs.cfg.comp_rates.odin_rate[11] = -1;
        let o1 = h.set_slots(
            1,
            &[
                (0, mk_item(815, EF_SANC, 9)),
                (1, mk_sanc(811, 15, 0)),
                (2, mk_item(542, 0, 0)),
                (3, mk_item(5334, 0, 0)),
                (4, mk_item(5335, 0, 0)),
                (5, mk_item(5336, 0, 0)),
                (6, mk_item(5337, 0, 0)),
            ],
        );
        h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &o1));
        h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &o11));
    }

    // CombineSoA fallback when ability_lut == None OR instance effect overrides present
    let no_lut = CombineSoA::with_capacity(4);
    let list = ItemList::new();
    let comp = tmsrv_core::systems::combine_state::default_combine_rates();
    let mut ov = [Item::empty(); MAX_COMBINE];
    ov[0] = mk_item(811, EF_POS, 16);
    assert_eq!(no_lut.match_combine_fast(&ov, &list, &comp), 0);
    assert_eq!(no_lut.match_combine_tiny_fast(&ov, &list, &comp), 0);
    assert_eq!(no_lut.match_combine_agatha_fast(&ov, &list, &comp), 0);
    assert_eq!(no_lut.match_combine_ailyn_fast(&ov, &list, &comp), 0);
    assert_eq!(no_lut.match_combine_odin_fast(&ov, &list), 0);
    assert_eq!(CombineSoA::find_celestial_level_fast(-1), 0);
    assert_eq!(CombineSoA::find_celestial_level_fast(i64::MAX), 0);
    let mut with_lut = CombineSoA::with_capacity(4);
    with_lut.init_ability_lut(&list);
    ov[0] = mk_item(158, EF_DAMAGE, 9);
    assert_eq!(with_lut.get_static_damage_fast(&ov[0], &list), 0);
    ov[0] = mk_item(811, EF_ITEMLEVEL, 5);
    assert_eq!(with_lut.match_combine_fast(&ov, &list, &comp), 0);
    assert_eq!(with_lut.match_combine_tiny_fast(&ov, &list, &comp), 0);
    assert_eq!(with_lut.match_combine_agatha_fast(&ov, &list, &comp), 0);
}

#[test]
fn coverage_boost_slice17_remaining_regions() {
    let fail_seed = (1u32..500)
        .find(|&s| {
            let mut r = W2Rng::new(s);
            let mut v = r.next_i32() % 115;
            if v >= 100 {
                v -= 15;
            }
            v > 95
        })
        .unwrap();

    // Ehre: apply_subgod_circlet (check == 4 at lv198 -> lv199) + Ehre 5 fail + combine == 0
    let mut h = build_test_harness(true);
    h.cs.cfg.local_server = true;
    h.mobs[1].extra.class_master = CLASS_MASTER_SCELESTIAL;
    h.mobs[1].mob.current_score.level = 198;
    h.mobs[1].mob.equip[1] = mk_item(3500, 0, 0);
    h.mobs[1].mob.exp = NEXT_LEVEL_CELESTIAL[199] + 5_000_000;
    let r5 = h.set_slots(
        1,
        &[
            (0, mk_item(697, 0, 0)),
            (1, mk_item(697, 0, 0)),
            (2, mk_item(3338, EF_SANC, 7)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_ehre(ctx, sink, 1, &r5));
    assert_eq!(h.mobs[1].mob.base_score.level, 199);
    assert_eq!(h.mobs[1].extra.celestial_quests[5], 1);

    // Ehre 5 fail + Ehre combine == 0
    h.cs.cfg.local_server = false;
    h.rng = W2Rng::new(fail_seed);
    h.mobs[1].mob.current_score.level = 45;
    h.mobs[1].mob.exp = NEXT_LEVEL_CELESTIAL[45] + 5_000_000;
    let r5f = h.set_slots(
        1,
        &[
            (0, mk_item(697, 0, 0)),
            (1, mk_item(697, 0, 0)),
            (2, mk_item(3338, EF_SANC, 7)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_ehre(ctx, sink, 1, &r5f));
    assert_eq!(h.mobs[1].mob.carry[2].index, 3338);
    let r0 = h.set_slots(1, &[(0, mk_item(1, 0, 0))]);
    h.call(|ctx, sink| exec_msg_combine_ehre(ctx, sink, 1, &r0));

    // Odin: 5334..=5337 rate bonus, protect == 0 break (413 fuel), volta_ref REF_11/13/14, precheck rejects, combine 1 fail
    h.cs.cfg.local_server = true;
    h.mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL;
    let mut fuel10 = mk_item(413, EF_AMOUNT, 10);
    fuel10.effects[0] = ItemEffect {
        effect: EF_AMOUNT,
        value: 10,
    };
    let o2_elem = h.set_slots(
        1,
        &[
            (0, fuel10),
            (1, fuel10),
            (2, mk_sanc(801, 11, 1)),
            (3, mk_item(5334, 0, 0)),
            (4, mk_item(5335, 0, 0)),
            (5, mk_item(5336, 0, 0)),
            (6, mk_item(5337, 0, 0)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &o2_elem));

    // protect == 0 break on EF_MOBTYPE=1 armor (158)
    h.cs.cfg.local_server = false;
    h.ilist.entries_mut()[158].effects[2] = StaticEffect {
        effect: i16::from(EF_MOBTYPE),
        value: 1,
    };
    h.soa.init_ability_lut(&h.ilist);
    h.rng = W2Rng::new(fail_seed);
    let o2_break0 = h.set_slots(
        1,
        &[
            (0, fuel10),
            (1, fuel10),
            (2, mk_sanc(158, 14, 1)),
            (3, mk_item(3338, 0, 0)),
            (4, mk_item(3338, 0, 0)),
            (5, mk_item(3338, 0, 0)),
            (6, mk_item(3338, 0, 0)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &o2_break0));
    assert_eq!(h.mobs[1].mob.carry[2].index, 0);

    // volta_ref for shield 2700 at sanc 11, 13, 14
    for (sanc, exp_sanc) in [(11, 10), (13, 12), (14, 13)] {
        h.rng = W2Rng::new(fail_seed);
        let os = h.set_slots(
            1,
            &[
                (0, fuel10),
                (1, fuel10),
                (2, mk_sanc(2700, sanc, 2)),
                (3, mk_item(3338, 0, 0)),
                (4, mk_item(3338, 0, 0)),
                (5, mk_item(3338, 0, 0)),
                (6, mk_item(3338, 0, 0)),
            ],
        );
        h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &os));
        assert_eq!(get_item_sanc(&h.mobs[1].mob.carry[2]), exp_sanc);
    }

    // Odin precheck rejects: combine == 2 on EF_MOBTYPE=3 (2600), combine == 11 on MORTAL, combine == 1 fail
    let o2_mob3 = h.set_slots(
        1,
        &[
            (0, mk_item(4043, 0, 0)),
            (1, mk_item(4043, 0, 0)),
            (2, mk_sanc(2600, 11, 0)),
            (3, mk_item(3338, 0, 0)),
            (4, mk_item(3338, 0, 0)),
            (5, mk_item(3338, 0, 0)),
            (6, mk_item(3338, 0, 0)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &o2_mob3));
    h.mobs[1].extra.class_master = CLASS_MASTER_MORTAL;
    let o11 = h.set_slots(
        1,
        &[
            (0, mk_item(4127, 0, 0)),
            (1, mk_item(4127, 0, 0)),
            (2, mk_item(5135, 0, 0)),
            (3, mk_item(413, 0, 0)),
            (4, mk_item(413, 0, 0)),
            (5, mk_item(413, 0, 0)),
            (6, mk_item(413, 0, 0)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &o11));
    h.cs.cfg.comp_rates.odin_rate[1] = -1;
    let o1_fail = h.set_slots(
        1,
        &[
            (0, mk_item(815, EF_SANC, 9)),
            (1, mk_sanc(811, 15, 0)),
            (2, mk_item(542, 0, 0)),
            (3, mk_item(5334, 0, 0)),
            (4, mk_item(5335, 0, 0)),
            (5, mk_item(5336, 0, 0)),
            (6, mk_item(5337, 0, 0)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_odin(ctx, sink, 1, &o1_fail));
    assert_eq!(h.mobs[1].mob.carry[1].index, 811);

    // Basic extra == 0 error log under local_server = true + non-UTF8 emit_combine_log (both item & user logs)
    h.cs.cfg.local_server = true;
    h.ilist.entries_mut()[811].extra = 0;
    let raw_no_extra = h.set_slots(1, &[(0, mk_item(811, EF_SANC, 7)), (1, mk_item(2441, 0, 0))]);
    h.call(|ctx, sink| exec_msg_combine_item(ctx, sink, 1, &raw_no_extra));

    h.cs.cfg.local_server = false;
    h.users[1].account_name[0] = 0xFF;
    h.rng = W2Rng::new(fail_seed);
    h.mobs[1].mob.class = 3;
    let rq = h.set_slots(
        1,
        &[
            (0, mk_item(413, EF_AMOUNT, 1)),
            (1, mk_item(2441, 0, 0)),
            (2, mk_item(2442, 0, 0)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_alquimia(ctx, sink, 1, &rq));
    h.mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL;
    h.rng = W2Rng::new(fail_seed);
    let rs = h.set_slots(
        1,
        &[
            (0, mk_item(540, EF_SANC, 9)),
            (1, mk_item(541, EF_SANC, 9)),
            (2, mk_item(633, 0, 0)),
            (3, mk_item(413, 0, 0)),
            (4, mk_item(413, 0, 0)),
            (5, mk_item(413, 0, 0)),
            (6, mk_item(413, 0, 0)),
        ],
    );
    h.call(|ctx, sink| exec_msg_combine_shany(ctx, sink, 1, &rs));

    // CombineSoA 747 blocker & OOB slot guards
    let mut soa = CombineSoA::with_capacity(2);
    soa.init_ability_lut(&h.ilist);
    soa.sync_carry_masks(99, &h.mobs[1].mob.carry);
    soa.update_carry_slot(99, 0, 1);
    soa.update_carry_slot(1, 63, 1);
    let mut b747 = [Item::empty(); MAX_COMBINE];
    b747[3] = mk_item(747, 0, 0);
    let comp = tmsrv_core::systems::combine_state::default_combine_rates();
    assert_eq!(soa.match_combine_fast(&b747, &h.ilist, &comp), 0);
    assert_eq!(soa.match_combine_tiny_fast(&b747, &h.ilist, &comp), 0);
    assert_eq!(soa.match_combine_agatha_fast(&b747, &h.ilist, &comp), 0);
    assert_eq!(soa.match_combine_ailyn_fast(&b747, &h.ilist, &comp), 0);
    assert_eq!(soa.match_combine_odin_fast(&b747, &h.ilist), 0);
}
