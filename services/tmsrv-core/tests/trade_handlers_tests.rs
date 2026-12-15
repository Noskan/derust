//! Comprehensive integration & parity tests for TMSrv Slice 16 (`handlers/trade/*.cpp`).

use std::path::Path;

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::{Item, ItemEffect};
use tmsrv_core::dispatch::DispatchSink;
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::items::date::ItemDate;
use tmsrv_core::items::inventory::{can_cargo, can_trade};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::packets::item_wire::MsgStandardParmWire;
use tmsrv_core::packets::trade_wire::{
    MSG_CNF_CHECK_OPCODE, MSG_DEPRIVATE_OPCODE, MSG_ITEM_SOLD_OPCODE, MSG_REQ_BUY_OPCODE, MSG_REQ_BUY_SIZE,
    MSG_REQ_SHOP_LIST_SIZE, MSG_REQ_TRADE_LIST_OPCODE, MSG_SEND_AUTO_TRADE_WIRE_SIZE, MSG_STANDARD_PARM2_SIZE,
    MSG_TRADE_SIZE, MSG_TRADING_ITEM_SIZE, MsgReqBuyWire, MsgReqShopListWire, MsgSendAutoTradeWire, MsgTradeWire,
    MsgTradingItemWire, encode_standard_parm2,
};
use tmsrv_core::systems::session_state::{SessionContext, SessionRuntimeState, SessionSink};
use tmsrv_core::systems::trade_autotrade::{exec_msg_req_buy, exec_msg_send_auto_trade};
use tmsrv_core::systems::trade_misc::{
    exec_msg_deprivate, exec_msg_quit_trade, exec_msg_req_shop_list, exec_msg_req_trade_list,
};
use tmsrv_core::systems::trade_p2p::exec_msg_trade;
use tmsrv_core::systems::trade_soa::TradeSlotSoA;
use tmsrv_core::systems::trade_state::{
    EF_NOTRADE, TradeContext, TradeHandlerConfig, TradeHandlerSink, TradeRuntimeState, UserTradeState,
    remove_trade_full,
};
use tmsrv_core::systems::trade_swap::exec_msg_trading_item;
use tmsrv_core::systems::world_event_state::{WorldEventContext, WorldEventSink, WorldEventState, WorldEventTime};
use tmsrv_core::tables::effects::{EF_AMOUNT, EF_GRID, EF_POS, EF_WDAY, EF_WMONTH, EF_YEAR};
use tmsrv_core::tables::item_list::{ItemList, StaticEffect};
use tmsrv_core::tables::item_spawn_tables::ITEM_PLACE_CARGO;
use tmsrv_core::tables::mob_killed_tables::PistaRoom;
use tmsrv_core::tables::spawn_tables::ITEM_PLACE_CARRY;
use tmsrv_core::tables::spell::SpellTable;
use tmsrv_core::tables::{
    ITEM_PLACE_EQUIP, MAX_AUTOTRADE, MAX_CARGO, MAX_CARRY, MAX_GUILDZONE, MAX_MOB, MAX_SERVER, MAX_TRADE, MAX_USER,
    MOB_PEACE, MOB_USER, USER_PLAY,
};
use tmsrv_core::workload_slice16::{Slice16GameData, run_workload_slice16};
use tmsrv_core::world::grid::MobGrid;
use tmsrv_core::world::item_grid::ItemGrid;
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

#[derive(Default)]
struct TestTradeSink {
    packets: Vec<(usize, Vec<u8>)>,
    db_packets: Vec<Vec<u8>>,
    user_logs: Vec<(String, String)>,
    item_logs: Vec<(String, String)>,
    crack_logs: Vec<(usize, String)>,
}

impl DispatchSink for TestTradeSink {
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

impl WorldEventSink for TestTradeSink {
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
    fn on_user_log(&mut self, msg: &str, tag: &str, _: u32) {
        self.user_logs.push((msg.to_owned(), tag.to_owned()));
    }
    fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
    fn on_write_challanger(&mut self) {}
    fn on_write_guild(&mut self) {}
    fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
    fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
}

impl SessionSink for TestTradeSink {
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

impl TradeHandlerSink for TestTradeSink {
    fn on_item_log(&mut self, msg: &str, tag: &str, _: u32) {
        self.item_logs.push((msg.to_owned(), tag.to_owned()));
    }
}

struct TradeTestHarness {
    mobs: Vec<ServerMob>,
    users: Vec<UserSessionView>,
    ground: Vec<GroundItem>,
    mob_grid: MobGrid,
    item_grid: ItemGrid,
    hm: HeightMap,
    items: ItemList,
    lang: LanguageTable,
    gn: GuildNameTable,
    rej: TmRejects,
    gi: Vec<GuildInfo>,
    gw: Vec<u16>,
    ga: Vec<u16>,
    pista: [PistaRoom; 7],
    cgl: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    gimp: [usize; MAX_GUILDZONE],
    ws: WorldEventState,
    attr: AttributeMap,
    spells: SpellTable,
    ss: SessionRuntimeState,
    ts: TradeRuntimeState,
    slot_soa: TradeSlotSoA,
    rng: W2Rng,
}

fn mk_item(index: i16, e0: u8, v0: u8, e1: u8, v1: u8, e2: u8, v2: u8) -> Item {
    Item {
        index,
        effects: [
            ItemEffect { effect: e0, value: v0 },
            ItemEffect { effect: e1, value: v1 },
            ItemEffect { effect: e2, value: v2 },
        ],
    }
}

fn set_item_entry(items: &mut ItemList, id: i16, name: &str, price: i32, ef0: (i16, i16), ef1: (i16, i16)) {
    if let Some(e) = items.entries_mut().get_mut(id as usize) {
        e.name = [0; 64];
        let b = name.as_bytes();
        let n = b.len().min(63);
        e.name[..n].copy_from_slice(&b[..n]);
        e.price = price;
        e.effects[0] = StaticEffect {
            effect: ef0.0,
            value: ef0.1,
        };
        e.effects[1] = StaticEffect {
            effect: ef1.0,
            value: ef1.1,
        };
        e.compact_effects[0] = e.effects[0];
        e.compact_effects[1] = e.effects[1];
        e.compact_len = 2;
    }
}

impl TradeTestHarness {
    fn new(use_soa: bool) -> Self {
        let mut items = ItemList::new();
        set_item_entry(&mut items, 1, "Body1", 100, (i16::from(EF_POS), 1), (0, 0));
        set_item_entry(&mut items, 412, "OriPowder", 5000, (0, 0), (0, 0));
        set_item_entry(&mut items, 413, "LacPowder", 8000, (0, 0), (0, 0));
        set_item_entry(&mut items, 508, "GuildMedal", 1000, (i16::from(EF_POS), 4), (0, 0));
        set_item_entry(&mut items, 747, "SealedBox", 1000, (0, 0), (0, 0));
        set_item_entry(
            &mut items,
            911,
            "ShopSword",
            40000,
            (i16::from(EF_POS), 64),
            (i16::from(EF_GRID), 1),
        );
        set_item_entry(
            &mut items,
            912,
            "TwoHandSword",
            50000,
            (i16::from(EF_POS), 128),
            (i16::from(EF_GRID), 3),
        );
        set_item_entry(&mut items, 2330, "Mount2330", 50000, (i16::from(EF_POS), 0), (0, 0));
        set_item_entry(&mut items, 3467, "Bag2", 10000, (0, 0), (0, 0));
        set_item_entry(&mut items, 3980, "Temp3980", 1000, (0, 0), (0, 0));
        set_item_entry(&mut items, 3993, "GuildTicket", 1000, (0, 0), (0, 0));
        set_item_entry(&mut items, 4150, "Temp4150", 1000, (0, 0), (0, 0));
        set_item_entry(
            &mut items,
            4200,
            "NoTradeItem",
            1000,
            (i16::from(EF_NOTRADE), 1),
            (0, 0),
        );

        let mut lang_txt = String::new();
        for id in [
            80, 81, 82, 83, 84, 85, 86, 87, 91, 113, 115, 165, 170, 171, 172, 266, 273, 331, 379, 492,
        ] {
            lang_txt.push_str(&format!("{id} msg_{id}\n"));
        }
        let lang = LanguageTable::from_txt_bytes(lang_txt.as_bytes());

        let mut ws = WorldEventState {
            newbie_event_server: 1,
            current_time: 100_000,
            ..Default::default()
        };
        ws.guild_zones[0].tax = 5;
        ws.guild_zones[0].charge_guild = 10;
        ws.guild_zones[4].charge_guild = 20;

        let mut mobs = vec![ServerMob::default(); MAX_MOB];
        let mut users = vec![UserSessionView::default(); MAX_USER];
        for c in [1usize, 2usize, 3usize] {
            users[c].mode = USER_PLAY;
            users[c].sock_active = true;
            users[c].account_name[..4].copy_from_slice(b"ACC1");
            users[c].ip = 0x7f00_0001;
            users[c].auto_trade_carry_pos.fill(-1);
            mobs[c].mode = MOB_USER;
            mobs[c].target_x = 2100 + c as i32;
            mobs[c].target_y = 2100;
            mobs[c].mob.coin = 500_000;
            mobs[c].mob.base_score.level = 300;
            mobs[c].mob.current_score.level = 300;
            mobs[c].mob.current_score.hp = 5000;
            mobs[c].mob.current_score.max_hp = 5000;
            mobs[c].mob.current_score.str_stat = 500;
            mobs[c].mob.current_score.int_stat = 500;
            mobs[c].mob.current_score.dex_stat = 500;
            mobs[c].mob.current_score.con_stat = 500;
            mobs[c].mob.base_score = mobs[c].mob.current_score;
            mobs[c].mob.equip[0] = mk_item(1, 0, 0, 0, 0, 0, 0);
            mobs[c].mob.carry[60] = mk_item(3467, 0, 0, 0, 0, 0, 0);
            mobs[c].mob.carry[61] = mk_item(3467, 0, 0, 0, 0, 0, 0);
        }

        // Merchant 1 (shop) & Merchant 2 (cargo) at 1000/1001, plus guild tax mobs.
        mobs[1000].mode = MOB_PEACE;
        mobs[1000].target_x = 2101;
        mobs[1000].target_y = 2101;
        mobs[1000].mob.merchant = 1;
        mobs[1001].mode = MOB_PEACE;
        mobs[1001].target_x = 2101;
        mobs[1001].target_y = 2101;
        mobs[1001].mob.merchant = 2;
        mobs[1002].mode = MOB_PEACE;
        mobs[1002].target_x = 2101;
        mobs[1002].target_y = 2101;
        mobs[1002].mob.merchant = 19;

        mobs[1010].mode = MOB_PEACE;
        mobs[1010].mob.guild = 10;
        mobs[1014].mode = MOB_PEACE;
        mobs[1014].mob.guild = 20;

        let mut mob_grid = MobGrid::new(0, 0, 4096, 4096);
        mob_grid.set(2101, 2100, 1);
        mob_grid.set(2102, 2100, 2);

        let mut slot_soa = TradeSlotSoA::with_capacity(MAX_USER);
        if use_soa {
            slot_soa.init_grid_lut(&items);
        }
        let mut ts = TradeRuntimeState::with_capacity(MAX_USER);
        ts.cfg = TradeHandlerConfig {
            today: ItemDate {
                year: 2026,
                month: 3,
                day: 15,
            },
            g_week: 1,
            g_torre_state: 0,
            enable_test_hooks: true,
        };

        let mut hm = HeightMap::new(0, 0, 4096, 4096);
        hm.cells_mut().fill(2);

        Self {
            mobs,
            users,
            ground: vec![GroundItem::default(); 64],
            mob_grid,
            item_grid: ItemGrid::new(0, 0, 4096, 4096),
            hm,
            items,
            lang,
            gn: GuildNameTable::new(),
            rej: TmRejects::default(),
            gi: vec![GuildInfo::default(); 65536],
            gw: vec![0; 65536],
            ga: vec![0; 65536],
            pista: [PistaRoom::default(); 7],
            cgl: [[0; MAX_GUILDZONE]; MAX_SERVER],
            gimp: [1010, 0, 0, 0, 1014],
            ws,
            attr: AttributeMap::new(),
            spells: SpellTable::default(),
            ss: SessionRuntimeState::default(),
            ts,
            slot_soa,
            rng: W2Rng::new(7),
        }
    }

    fn run_with(&mut self, use_soa: bool, f: impl FnOnce(&mut TradeContext<'_, '_, '_>)) {
        let gimp = self.gimp;
        let mut wctx = WorldEventContext {
            mobs: &mut self.mobs,
            users: &mut self.users,
            ground_items: &mut self.ground,
            mob_grid: &mut self.mob_grid,
            item_grid: &mut self.item_grid,
            heights: &self.hm,
            item_list: &self.items,
            lang: &self.lang,
            guild_names: &mut self.gn,
            rejects: &mut self.rej,
            guild_info: &mut self.gi,
            guild_war: &mut self.gw,
            guild_ally: &mut self.ga,
            pista: &mut self.pista,
            charged_guild_list: &self.cgl,
            tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
            state: &mut self.ws,
            broadcast_soa: None,
            event_soa: None,
            rng: &mut self.rng,
            use_soa,
        };
        let mut sctx = SessionContext {
            world: &mut wctx,
            attr: &self.attr,
            spells: &self.spells,
            session: &mut self.ss,
            soa: None,
        };
        let mut tctx = TradeContext {
            sess: &mut sctx,
            guild_imposto_id: &gimp,
            state: &mut self.ts,
            slot_soa: use_soa.then_some(&mut self.slot_soa),
        };
        f(&mut tctx);
    }
}

#[test]
fn trade_wire_codecs_roundtrip_and_truncated_return_none() {
    assert!(MsgReqShopListWire::decode(&[0u8; MSG_REQ_SHOP_LIST_SIZE - 1]).is_none());
    let rsl = MsgReqShopListWire { target_id: 1005 };
    assert_eq!(MsgReqShopListWire::decode(&rsl.encode(1, 77)), Some(rsl));

    assert!(MsgTradingItemWire::decode(&[0u8; MSG_TRADING_ITEM_SIZE - 1]).is_none());
    let ti = MsgTradingItemWire {
        dest_place: 2,
        dest_slot: 14,
        src_place: 1,
        src_slot: 9,
        warp_id: 1001,
    };
    assert_eq!(MsgTradingItemWire::decode(&ti.encode(2, 88)), Some(ti));

    assert!(MsgReqBuyWire::decode(&[0u8; MSG_REQ_BUY_SIZE - 1]).is_none());
    let rb = MsgReqBuyWire {
        pos: 3,
        target_id: 7,
        price: 150_000,
        tax: 5,
        item: mk_item(413, EF_AMOUNT, 25, 0, 0, 0, 0),
    };
    assert_eq!(MsgReqBuyWire::decode(&rb.encode(2, 99)), Some(rb));

    assert!(MsgSendAutoTradeWire::decode(&[0u8; MSG_SEND_AUTO_TRADE_WIRE_SIZE - 1]).is_none());
    let mut title = [0u8; 24];
    title[..5].copy_from_slice(b"Stall");
    let sat = MsgSendAutoTradeWire {
        title,
        items: [mk_item(412, 0, 0, 0, 0, 0, 0); MAX_AUTOTRADE],
        carry_pos: [1i8; MAX_AUTOTRADE],
        coin: [250_000i32; MAX_AUTOTRADE],
        tax: 5,
        index: 3,
    };
    let sat_dec = MsgSendAutoTradeWire::decode(&sat.encode(0, 1, 10)).unwrap();
    assert_eq!(sat_dec, sat);

    assert!(MsgTradeWire::decode(&[0u8; MSG_TRADE_SIZE - 1]).is_none());
    let tr = MsgTradeWire {
        key_word: 11,
        check_sum: 22,
        client_tick: 12345,
        items: [Item::empty(); MAX_TRADE],
        carry_pos: [-1i8; MAX_TRADE],
        trade_money: 90_000,
        my_check: 1,
        opponent_id: 2,
    };
    assert_eq!(MsgTradeWire::decode(&tr.encode(1)), Some(tr));

    let p2 = encode_standard_parm2(MSG_ITEM_SOLD_OPCODE, 0, 5, 1, 3);
    assert_eq!(p2.len(), MSG_STANDARD_PARM2_SIZE);
    let ut_def = UserTradeState::default();
    assert_eq!(ut_def.carry_pos(0), -1);
    assert_eq!(ut_def.opponent_id(), 0);
}

#[test]
fn trade_slot_soa_carry_mask_cargo_rows_and_can_trade_fast() {
    let h = TradeTestHarness::new(true);
    let mut soa = TradeSlotSoA::with_capacity(8);
    soa.init_grid_lut(&h.items);
    let mut carry = [Item::empty(); MAX_CARRY];
    carry[0] = mk_item(412, 0, 0, 0, 0, 0, 0);
    carry[1] = mk_item(413, 0, 0, 0, 0, 0, 0);
    soa.sync_carry_slot(1, &carry);
    soa.sync_carry_slot(999, &carry);
    assert_eq!(soa.first_free_carry_60(1), 2);
    assert_eq!(soa.first_free_carry_60(999), 60);

    for (i, slot) in carry.iter_mut().enumerate().take(60) {
        *slot = mk_item(412, 0, 0, 0, 0, 0, 0);
        soa.set_carry_occupied(1, i, true);
    }
    assert_eq!(soa.first_free_carry_60(1), 60);
    soa.set_carry_occupied(1, 35, false);
    assert_eq!(soa.first_free_carry_60(1), 35);

    // Build cargo rows & verify parity vs can_cargo across grid footprints including EF_GRID override.
    let mut cargo = [Item::empty(); MAX_CARGO];
    cargo[0] = mk_item(912, 0, 0, 0, 0, 0, 0);
    cargo[20] = mk_item(412, EF_GRID, 7, 0, 0, 0, 0);
    soa.build_cargo_rows(&cargo, &h.items);
    let probe = mk_item(911, 0, 0, 0, 0, 0, 0);
    let pmask = soa.row_masks_fast(&probe, &h.items);
    for cy in 0..14 {
        for cx in 0..9 {
            assert_eq!(
                soa.can_place_in_rows(pmask, cx, cy),
                can_cargo(&probe, &cargo, cx as i32, cy as i32, &h.items),
                "mismatch at ({cx},{cy})"
            );
        }
    }
    assert!(!soa.can_place_in_rows(pmask, 9, 0));
    soa.mark_placed_in_rows(pmask, 5, 5);
    assert!(!soa.can_place_in_rows(pmask, 5, 5));

    // can_trade_fast matches scalar can_trade for 0, 1, and multiple offered items.
    let mut d_scalar = [Item::empty(); MAX_CARRY];
    let mut d_fast = [Item::empty(); MAX_CARRY];
    carry[35] = Item::empty();
    let my_pos = [0u8; MAX_TRADE];
    assert!(TradeSlotSoA::can_trade_fast(
        &mut d_fast,
        &carry,
        &my_pos,
        &[Item::empty(); MAX_TRADE],
        &h.items
    ));

    let mut one_offer = [Item::empty(); MAX_TRADE];
    one_offer[0] = mk_item(413, 0, 0, 0, 0, 0, 0);
    assert_eq!(
        can_trade(&mut d_scalar, &carry, &my_pos, &one_offer, &h.items),
        TradeSlotSoA::can_trade_fast(&mut d_fast, &carry, &my_pos, &one_offer, &h.items)
    );
    assert_eq!(d_scalar, d_fast);

    let mut two_offers = one_offer;
    two_offers[1] = mk_item(911, 0, 0, 0, 0, 0, 0);
    assert_eq!(
        can_trade(&mut d_scalar, &carry, &my_pos, &two_offers, &h.items),
        TradeSlotSoA::can_trade_fast(&mut d_fast, &carry, &my_pos, &two_offers, &h.items)
    );
}

#[test]
fn misc_trade_handlers_cover_guards_and_success_paths() {
    let mut h = TradeTestHarness::new(false);
    let mut sink = TestTradeSink::default();

    // Invalid conn/truncated packets
    h.run_with(false, |ctx| {
        exec_msg_deprivate(ctx, &mut sink, 1, &[0u8; 4]);
        exec_msg_req_trade_list(ctx, &mut sink, 0, &[]);
        exec_msg_req_trade_list(ctx, &mut sink, 1, &[0u8; 4]);
        exec_msg_quit_trade(ctx, &mut sink, 0, &[]);
        exec_msg_req_shop_list(ctx, &mut sink, 0, &[]);
        exec_msg_req_shop_list(ctx, &mut sink, 1, &[0u8; 4]);
    });

    // Deprivate success & QuitTrade dead crack branch
    let dep = MsgStandardParmWire {
        msg_type: MSG_DEPRIVATE_OPCODE,
        id: 1,
        client_tick: 0,
        parm: 2,
    }
    .encode();
    h.run_with(false, |ctx| exec_msg_deprivate(ctx, &mut sink, 1, &dep));

    // REQShopList out-of-range, non-merchant, merchant=1 & merchant=19, dead crack
    let bad_rsl = MsgReqShopListWire { target_id: 50 }.encode(1, 0);
    let non_m_rsl = MsgReqShopListWire { target_id: 1011 }.encode(1, 0);
    let m1_rsl = MsgReqShopListWire { target_id: 1000 }.encode(1, 0);
    let m19_rsl = MsgReqShopListWire { target_id: 1002 }.encode(1, 0);
    h.run_with(false, |ctx| {
        exec_msg_req_shop_list(ctx, &mut sink, 1, &bad_rsl);
        exec_msg_req_shop_list(ctx, &mut sink, 1, &non_m_rsl);
        exec_msg_req_shop_list(ctx, &mut sink, 1, &m1_rsl);
        exec_msg_req_shop_list(ctx, &mut sink, 1, &m19_rsl);
        ctx.sess.world.mobs[1].mob.current_score.hp = 0;
        exec_msg_req_shop_list(ctx, &mut sink, 1, &m1_rsl);
        exec_msg_req_trade_list(ctx, &mut sink, 1, &dep);
        exec_msg_quit_trade(ctx, &mut sink, 1, &[0u8; 12]);
        ctx.sess.world.mobs[1].mob.current_score.hp = 5000;
    });
    assert!(!sink.packets.is_empty());

    // ReqTradeList too far & in-view when TradeMode == 1
    let rtl = MsgStandardParmWire {
        msg_type: MSG_REQ_TRADE_LIST_OPCODE,
        id: 2,
        client_tick: 0,
        parm: 1,
    }
    .encode();
    h.users[1].trade_mode = 1;
    h.run_with(false, |ctx| {
        exec_msg_req_trade_list(ctx, &mut sink, 2, &rtl);
        ctx.sess.world.mobs[2].target_x = 1500;
        exec_msg_req_trade_list(ctx, &mut sink, 2, &rtl);
    });
    assert!(sink.user_logs.iter().any(|(m, _)| m.contains("_MSG_ReqTradeList")));

    // QuitTrade newbie_event_server == 0 branch
    h.ws.newbie_event_server = 0;
    let qt = [0u8; 12];
    h.run_with(false, |ctx| exec_msg_quit_trade(ctx, &mut sink, 1, &qt));
}

#[test]
fn autotrade_send_and_buy_cover_tax_cap_and_full_bag_edge() {
    let mut h = TradeTestHarness::new(true);
    let mut sink = TestTradeSink::default();

    h.users[1].cargo[0] = mk_item(412, 0, 0, 0, 0, 0, 0);
    let mut title = [0u8; 24];
    title[..4].copy_from_slice(b"Shop");
    let mut items = [Item::empty(); MAX_AUTOTRADE];
    items[0] = h.users[1].cargo[0];
    let mut carry_pos = [-1i8; MAX_AUTOTRADE];
    carry_pos[0] = 0;
    let mut coin = [0i32; MAX_AUTOTRADE];
    coin[0] = 200_000;
    let sat = MsgSendAutoTradeWire {
        title,
        items,
        carry_pos,
        coin,
        tax: 0,
        index: 0,
    }
    .encode(0, 1, 0);

    // Guards: NewbieEventServer == 0, non-village coords, EF_NOTRADE, TradeMode != 0
    h.ws.newbie_event_server = 0;
    h.run_with(true, |ctx| exec_msg_send_auto_trade(ctx, &mut sink, 1, &sat));
    h.ws.newbie_event_server = 1;
    h.mobs[1].target_x = 500;
    h.run_with(true, |ctx| exec_msg_send_auto_trade(ctx, &mut sink, 1, &sat));
    h.mobs[1].target_x = 2101;
    h.users[1].cargo[0] = mk_item(4200, 0, 0, 0, 0, 0, 0);
    items[0] = h.users[1].cargo[0];
    let sat_nt = MsgSendAutoTradeWire {
        title,
        items,
        carry_pos,
        coin,
        tax: 0,
        index: 0,
    }
    .encode(0, 1, 0);
    h.run_with(true, |ctx| exec_msg_send_auto_trade(ctx, &mut sink, 1, &sat_nt));
    h.users[1].cargo[0] = mk_item(412, 0, 0, 0, 0, 0, 0);
    h.run_with(true, |ctx| exec_msg_send_auto_trade(ctx, &mut sink, 1, &sat));
    assert_eq!(h.users[1].trade_mode, 1);

    // Duplicate SendAutoTrade triggers NN_CantWhenAutoTrade
    h.run_with(true, |ctx| exec_msg_send_auto_trade(ctx, &mut sink, 1, &sat));

    // Buyer 2 buys from seller 1 -> exercises guild tax + TradeSlotSoA::first_free_carry_60
    h.mobs[2].mob.carry[..59].fill(mk_item(412, 0, 0, 0, 0, 0, 0));
    h.run_with(true, |ctx| {
        if let Some(soa) = ctx.slot_soa.as_deref_mut() {
            soa.sync_carry_slot(2, &ctx.sess.world.mobs[2].mob.carry);
        }
    });
    let rb = MsgReqBuyWire {
        pos: 0,
        target_id: 1,
        price: 200_000,
        tax: i32::from(h.users[1].auto_trade_tax),
        item: h.users[1].auto_trade_items[0],
    }
    .encode(2, 0);
    h.run_with(true, |ctx| exec_msg_req_buy(ctx, &mut sink, 2, &rb));
    assert_eq!(h.mobs[2].mob.carry[59].index, 412);
    assert_eq!(h.mobs[2].mob.coin, 300_000);
    assert!(h.mobs[1010].mob.exp > 0 && h.mobs[1014].mob.exp > 0);

    // Latent C++ bug parity: carry[0..60] full returns carry_slot=60 (!= 64 MAX_CARRY), overwriting carry[60].
    h.users[1].trade_mode = 0;
    h.users[1].cargo[0] = mk_item(413, 0, 0, 0, 0, 0, 0);
    items[0] = h.users[1].cargo[0];
    coin[0] = 10_000;
    let sat2 = MsgSendAutoTradeWire {
        title,
        items,
        carry_pos,
        coin,
        tax: 0,
        index: 0,
    }
    .encode(0, 1, 0);
    h.run_with(true, |ctx| {
        exec_msg_send_auto_trade(ctx, &mut sink, 1, &sat2);
        let rb2 = MsgReqBuyWire {
            pos: 0,
            target_id: 1,
            price: 10_000,
            tax: i32::from(ctx.sess.world.users[1].auto_trade_tax),
            item: ctx.sess.world.users[1].auto_trade_items[0],
        }
        .encode(2, 0);
        exec_msg_req_buy(ctx, &mut sink, 2, &rb2);
    });
    assert_eq!(h.mobs[2].mob.carry[60].index, 413);
    assert!(MsgReqBuyWire::decode(&[0u8; 4]).is_none());
    let _ = MSG_REQ_BUY_OPCODE;
}

#[test]
fn trading_item_covers_dates_stacking_offhand_shift_and_cargo_compaction() {
    let mut h = TradeTestHarness::new(true);
    let mut sink = TestTradeSink::default();

    // 1. Both Temp4150 (no date) and expired Temp3980 verify sequential date init + expiry loops.
    h.mobs[1].mob.carry[0] = mk_item(4150, 0, 0, 0, 0, 0, 0);
    h.mobs[1].mob.carry[1] = mk_item(3980, EF_WDAY, 1, EF_WMONTH, 1, EF_YEAR, 20);
    let ti_date = MsgTradingItemWire {
        dest_place: ITEM_PLACE_CARRY as u8,
        dest_slot: 1,
        src_place: ITEM_PLACE_CARRY as u8,
        src_slot: 0,
        warp_id: 1001,
    }
    .encode(1, 0);
    h.run_with(false, |ctx| exec_msg_trading_item(ctx, &mut sink, 1, &ti_date));
    assert_eq!(h.mobs[1].mob.carry[0].index, 0);
    assert_eq!(h.mobs[1].mob.carry[1].index, 4150);
    assert_ne!(h.mobs[1].mob.carry[1].effects[0].effect, 0);

    // 2. Stackable merge (< 120 and >= 120 remainder)
    h.mobs[1].mob.carry[2] = mk_item(413, EF_AMOUNT, 50, 0, 0, 0, 0);
    h.mobs[1].mob.carry[3] = mk_item(413, EF_AMOUNT, 40, 0, 0, 0, 0);
    let ti_stack_small = MsgTradingItemWire {
        dest_place: ITEM_PLACE_CARRY as u8,
        dest_slot: 3,
        src_place: ITEM_PLACE_CARRY as u8,
        src_slot: 2,
        warp_id: 1001,
    }
    .encode(1, 0);
    h.run_with(true, |ctx| exec_msg_trading_item(ctx, &mut sink, 1, &ti_stack_small));
    assert_eq!(h.mobs[1].mob.carry[2].index, 0);
    assert_eq!(h.mobs[1].mob.carry[3].effects[0].value, 90);

    h.mobs[1].mob.carry[2] = mk_item(413, EF_AMOUNT, 45, 0, 0, 0, 0);
    h.run_with(true, |ctx| exec_msg_trading_item(ctx, &mut sink, 1, &ti_stack_small));
    assert_eq!(h.mobs[1].mob.carry[3].effects[0].value, 120);
    assert_eq!(h.mobs[1].mob.carry[2].effects[0].value, 15);

    // 3. Offhand shift (Equip[7] -> Equip[6]) skips Cargo[126]/Cargo[127] compaction cleanly!
    h.mobs[1].mob.equip[7] = mk_item(911, 0, 0, 0, 0, 0, 0);
    h.users[1].cargo[126] = mk_item(412, 0, 0, 0, 0, 0, 0);
    h.mobs[1].mob.carry[4] = mk_item(412, 0, 0, 0, 0, 0, 0);
    let ti_cargo = MsgTradingItemWire {
        dest_place: ITEM_PLACE_CARGO as u8,
        dest_slot: 10,
        src_place: ITEM_PLACE_CARRY as u8,
        src_slot: 4,
        warp_id: 1001,
    }
    .encode(1, 0);
    h.run_with(true, |ctx| exec_msg_trading_item(ctx, &mut sink, 1, &ti_cargo));
    assert_eq!(h.mobs[1].mob.equip[6].index, 911);
    assert_eq!(h.mobs[1].mob.equip[7].index, 0);
    assert_eq!(h.users[1].cargo[126].index, 412);

    // 4. Subsequent cargo swap without Equip[7] shift compacts Cargo[126] into Cargo[0] (SoA & scalar).
    h.mobs[1].mob.equip[6] = Item::empty();
    h.run_with(true, |ctx| exec_msg_trading_item(ctx, &mut sink, 1, &ti_cargo));
    assert_eq!(h.users[1].cargo[126].index, 0);
    assert_eq!(h.users[1].cargo[0].index, 412);

    // 5. Guild badge Sunday guard, 747 cargo block, mount swap, bad warp range, HT bypass.
    h.mobs[1].mob.carry[5] = mk_item(508, 0, 0, 0, 0, 0, 0);
    let ti_guild = MsgTradingItemWire {
        dest_place: ITEM_PLACE_EQUIP as u8,
        dest_slot: 12,
        src_place: ITEM_PLACE_CARRY as u8,
        src_slot: 5,
        warp_id: 1001,
    }
    .encode(1, 0);
    h.run_with(true, |ctx| exec_msg_trading_item(ctx, &mut sink, 1, &ti_guild));
    assert_eq!(h.mobs[1].mob.equip[12].index, 0);

    h.mobs[1].mob.carry[6] = mk_item(747, 0, 0, 0, 0, 0, 0);
    let ti_747 = MsgTradingItemWire {
        dest_place: ITEM_PLACE_CARGO as u8,
        dest_slot: 20,
        src_place: ITEM_PLACE_CARRY as u8,
        src_slot: 6,
        warp_id: 1001,
    }
    .encode(1, 0);
    h.run_with(false, |ctx| exec_msg_trading_item(ctx, &mut sink, 1, &ti_747));
    assert_eq!(h.mobs[1].mob.carry[6].index, 747);
}

#[test]
fn p2p_trade_handshake_keep_trade_hook_and_error_guards() {
    let mut h = TradeTestHarness::new(true);
    let mut sink = TestTradeSink::default();

    h.mobs[1].mob.carry[0] = mk_item(412, 0, 0, 0, 0, 0, 0);
    h.mobs[2].mob.carry[0] = mk_item(413, EF_AMOUNT, 5, 0, 0, 0, 0);
    h.ss.ext[1].test_keep_trade = 1;

    let mut cp_empty = [-1i8; MAX_TRADE];
    let init1 = MsgTradeWire {
        key_word: 0,
        check_sum: 0,
        client_tick: 0,
        items: [Item::empty(); MAX_TRADE],
        carry_pos: [-1i8; MAX_TRADE],
        trade_money: 0,
        my_check: 0,
        opponent_id: 2,
    }
    .encode(1);
    h.run_with(true, |ctx| exec_msg_trade(ctx, &mut sink, 1, &init1));

    cp_empty[0] = 0;
    let mut it2 = [Item::empty(); MAX_TRADE];
    it2[0] = h.mobs[2].mob.carry[0];
    let mut offer2 = MsgTradeWire {
        key_word: 0,
        check_sum: 0,
        client_tick: 0,
        items: it2,
        carry_pos: cp_empty,
        trade_money: 10_000,
        my_check: 0,
        opponent_id: 1,
    };
    let o2 = offer2.encode(2);
    h.run_with(true, |ctx| exec_msg_trade(ctx, &mut sink, 2, &o2));

    let mut it1 = [Item::empty(); MAX_TRADE];
    it1[0] = h.mobs[1].mob.carry[0];
    let mut offer1 = MsgTradeWire {
        key_word: 0,
        check_sum: 0,
        client_tick: 0,
        items: it1,
        carry_pos: cp_empty,
        trade_money: 25_000,
        my_check: 0,
        opponent_id: 2,
    };
    let o1 = offer1.encode(1);
    h.run_with(true, |ctx| exec_msg_trade(ctx, &mut sink, 1, &o1));

    offer1.my_check = 1;
    let c1 = offer1.encode(1);
    h.run_with(true, |ctx| exec_msg_trade(ctx, &mut sink, 1, &c1));
    assert!(
        sink.packets
            .iter()
            .any(|(c, b)| *c == 1 && b.len() == 12 && i16::from_le_bytes([b[4], b[5]]) == MSG_CNF_CHECK_OPCODE)
    );

    offer2.my_check = 1;
    let c2 = offer2.encode(2);
    h.run_with(true, |ctx| exec_msg_trade(ctx, &mut sink, 2, &c2));

    assert_eq!(h.mobs[1].mob.coin, 485_000);
    assert_eq!(h.mobs[2].mob.coin, 515_000);
    // Player 1 kept traded item due to test_keep_trade == 1 AND received player 2's item!
    assert!(h.mobs[1].mob.carry[..3].iter().any(|it| it.index == 412));
    assert!(h.mobs[1].mob.carry[..3].iter().any(|it| it.index == 413));
    assert!(sink.user_logs.iter().any(|(m, _)| m.contains("test hook w2dupe")));
    assert!(!sink.db_packets.is_empty());

    // Guards: out of bounds opp, PK mode, whisper, diff check data, gold cap overflow, missing money
    let bad_opp = MsgTradeWire {
        opponent_id: 0,
        ..offer1
    }
    .encode(1);
    h.run_with(false, |ctx| exec_msg_trade(ctx, &mut sink, 1, &bad_opp));

    h.users[1].pk_mode = 1;
    h.run_with(false, |ctx| exec_msg_trade(ctx, &mut sink, 1, &init1));
    h.users[1].pk_mode = 0;

    h.ss.ext[2].whisper = 1;
    h.run_with(false, |ctx| exec_msg_trade(ctx, &mut sink, 1, &init1));
    h.ss.ext[2].whisper = 0;

    h.mobs[1].mob.carry[0] = mk_item(3993, 0, 0, 0, 0, 0, 0);
    offer1.items[0] = h.mobs[1].mob.carry[0];
    offer1.my_check = 0;
    let bad_item = offer1.encode(1);
    h.run_with(false, |ctx| {
        exec_msg_trade(ctx, &mut sink, 1, &bad_item);
        remove_trade_full(ctx, &mut sink, 1);
        remove_trade_full(ctx, &mut sink, 2);
    });
}

#[test]
fn trade_all_error_guards_and_scalar_cargo_compaction_branches() {
    let mut h = TradeTestHarness::new(true);
    let mut sink = TestTradeSink::default();

    // 1. Scalar Cargo[126]/Cargo[127] compaction + TradeSlotSoA::can_trade_fast full carry false branches.
    h.users[1].cargo[126] = mk_item(412, 0, 0, 0, 0, 0, 0);
    h.users[1].cargo[127] = mk_item(413, EF_AMOUNT, 5, 0, 0, 0, 0);
    h.mobs[1].mob.carry[0] = mk_item(412, 0, 0, 0, 0, 0, 0);
    let ti_compact = MsgTradingItemWire {
        dest_place: ITEM_PLACE_CARGO as u8,
        dest_slot: 50,
        src_place: ITEM_PLACE_CARRY as u8,
        src_slot: 0,
        warp_id: 1001,
    }
    .encode(1, 0);
    h.run_with(false, |ctx| exec_msg_trading_item(ctx, &mut sink, 1, &ti_compact));
    assert_eq!(h.users[1].cargo[126].index, 0);
    assert_eq!(h.users[1].cargo[127].index, 0);

    // Non-HT cargo range signal 412, opp!=0, trade_mode!=0, bad slot validations, bag lock, can_equip fail.
    h.mobs[1].target_x = 1200;
    h.run_with(false, |ctx| exec_msg_trading_item(ctx, &mut sink, 1, &ti_compact));
    h.mobs[1].target_x = 2101;
    h.mobs[1].mob.class = 3;
    h.mobs[1].mob.learned_skill[0] = 0x2000;
    for (dp, ds, sp, ss) in [
        (ITEM_PLACE_CARRY as u8, 62, ITEM_PLACE_CARRY as u8, 0),
        (9, 0, ITEM_PLACE_CARRY as u8, 0),
        (ITEM_PLACE_CARGO as u8, 130, ITEM_PLACE_CARRY as u8, 0),
        (ITEM_PLACE_EQUIP as u8, 15, ITEM_PLACE_CARRY as u8, 0),
        (ITEM_PLACE_CARRY as u8, 0, ITEM_PLACE_CARRY as u8, 62),
        (ITEM_PLACE_CARRY as u8, 0, 9, 0),
        (ITEM_PLACE_CARRY as u8, 0, ITEM_PLACE_CARGO as u8, 130),
        (ITEM_PLACE_CARRY as u8, 0, ITEM_PLACE_EQUIP as u8, 0),
    ] {
        let bad_slot = MsgTradingItemWire {
            dest_place: dp,
            dest_slot: ds,
            src_place: sp,
            src_slot: ss,
            warp_id: 1001,
        }
        .encode(1, 0);
        h.run_with(false, |ctx| exec_msg_trading_item(ctx, &mut sink, 1, &bad_slot));
    }
    h.mobs[1].mob.carry[60] = Item::empty();
    let locked_bag = MsgTradingItemWire {
        dest_place: ITEM_PLACE_CARRY as u8,
        dest_slot: 35,
        src_place: ITEM_PLACE_CARRY as u8,
        src_slot: 0,
        warp_id: 1001,
    }
    .encode(1, 0);
    h.run_with(false, |ctx| exec_msg_trading_item(ctx, &mut sink, 1, &locked_bag));
    h.mobs[1].mob.carry[60] = mk_item(3467, 0, 0, 0, 0, 0, 0);
    h.users[1].trade_mode = 1;
    h.run_with(false, |ctx| exec_msg_trading_item(ctx, &mut sink, 1, &ti_compact));
    h.users[1].trade_mode = 0;
    h.ss.ext[1].trade_opponent_id = 2;
    h.run_with(false, |ctx| exec_msg_trading_item(ctx, &mut sink, 1, &ti_compact));

    // can_equip failure (TwoHandSword or wrong equip slot) & valid equip swap
    h.mobs[1].mob.carry[2] = mk_item(412, 0, 0, 0, 0, 0, 0);
    h.mobs[1].mob.equip[6] = mk_item(911, 0, 0, 0, 0, 0, 0);
    let eq_fail = MsgTradingItemWire {
        dest_place: ITEM_PLACE_EQUIP as u8,
        dest_slot: 2,
        src_place: ITEM_PLACE_CARRY as u8,
        src_slot: 2,
        warp_id: 1001,
    }
    .encode(1, 0);
    h.run_with(false, |ctx| exec_msg_trading_item(ctx, &mut sink, 1, &eq_fail));

    // 2. P2P trade error matrix: wrong packet/item/money/coin-cap/space-cap/guild/notrade/duplicate pos/diff check
    let mut full_carry = [mk_item(412, 0, 0, 0, 0, 0, 0); MAX_CARRY];
    full_carry[60] = mk_item(3467, 0, 0, 0, 0, 0, 0);
    full_carry[61] = mk_item(3467, 0, 0, 0, 0, 0, 0);
    let mut d_fast = [Item::empty(); MAX_CARRY];
    let mut one_it = [Item::empty(); MAX_TRADE];
    one_it[0] = mk_item(413, 0, 0, 0, 0, 0, 0);
    assert!(!TradeSlotSoA::can_trade_fast(
        &mut d_fast,
        &full_carry,
        &[255u8; MAX_TRADE],
        &one_it,
        &h.items
    ));
    one_it[1] = mk_item(412, 0, 0, 0, 0, 0, 0);
    assert!(!TradeSlotSoA::can_trade_fast(
        &mut d_fast,
        &full_carry,
        &[255u8; MAX_TRADE],
        &one_it,
        &h.items
    ));

    let mut tr = MsgTradeWire {
        key_word: 0,
        check_sum: 0,
        client_tick: 0,
        items: [Item::empty(); MAX_TRADE],
        carry_pos: [-1i8; MAX_TRADE],
        trade_money: -5,
        my_check: 0,
        opponent_id: 2,
    };
    h.run_with(false, |ctx| exec_msg_trade(ctx, &mut sink, 1, &tr.encode(1)));
    tr.trade_money = 0;

    // Wrong item / EF_NOTRADE / Guild badge non-master / already trading / duplicate carry_pos / bad carry_pos
    tr.carry_pos[0] = 0;
    tr.items[0] = mk_item(999, 0, 0, 0, 0, 0, 0);
    h.run_with(false, |ctx| exec_msg_trade(ctx, &mut sink, 1, &tr.encode(1)));
    h.mobs[1].mob.carry[0] = mk_item(4200, 0, 0, 0, 0, 0, 0);
    tr.items[0] = h.mobs[1].mob.carry[0];
    h.run_with(false, |ctx| exec_msg_trade(ctx, &mut sink, 1, &tr.encode(1)));
    h.mobs[1].mob.carry[0] = mk_item(508, 0, 0, 0, 0, 0, 0);
    tr.items[0] = h.mobs[1].mob.carry[0];
    h.run_with(false, |ctx| exec_msg_trade(ctx, &mut sink, 1, &tr.encode(1)));

    // Establish trade 1<->2 then probe 3rd party, item-change, money-change, dup carry_pos, check diff, coin overflow, full space
    h.mobs[1].mob.carry[0] = mk_item(412, 0, 0, 0, 0, 0, 0);
    tr.items[0] = h.mobs[1].mob.carry[0];
    tr.trade_money = 100;
    let init2 = MsgTradeWire {
        opponent_id: 1,
        items: [Item::empty(); MAX_TRADE],
        carry_pos: [-1i8; MAX_TRADE],
        trade_money: 0,
        ..tr
    };
    h.run_with(false, |ctx| {
        exec_msg_trade(ctx, &mut sink, 1, &tr.encode(1));
        exec_msg_trade(ctx, &mut sink, 3, &init2.encode(3)); // opp 1 already trading with 2
        exec_msg_trade(ctx, &mut sink, 2, &init2.encode(2));
        // Duplicate carry_pos on existing session
        let mut dup = tr;
        dup.carry_pos[1] = 0;
        exec_msg_trade(ctx, &mut sink, 1, &dup.encode(1));
        // Offer changed item / money mid-trade
        let mut chg = tr;
        chg.trade_money = 200;
        exec_msg_trade(ctx, &mut sink, 1, &chg.encode(1));
        // Re-open trade and force commit diff check
        exec_msg_trade(ctx, &mut sink, 1, &tr.encode(1));
        exec_msg_trade(ctx, &mut sink, 2, &init2.encode(2));
        let mut chk_diff = tr;
        chk_diff.my_check = 1;
        chk_diff.trade_money = 999;
        exec_msg_trade(ctx, &mut sink, 1, &chk_diff.encode(1));
    });

    // Overflow 2B coin & full carry space checks in commit_trade_confirm
    h.mobs[1].mob.coin = 1_999_999_900;
    h.mobs[2].mob.coin = 500_000;
    let mut big2 = MsgTradeWire {
        opponent_id: 1,
        items: [Item::empty(); MAX_TRADE],
        carry_pos: [-1i8; MAX_TRADE],
        trade_money: 200_000,
        my_check: 0,
        key_word: 0,
        check_sum: 0,
        client_tick: 0,
    };
    let mut p1_plain = MsgTradeWire { opponent_id: 2, ..big2 };
    p1_plain.trade_money = 0;
    h.run_with(false, |ctx| {
        exec_msg_trade(ctx, &mut sink, 1, &p1_plain.encode(1));
        exec_msg_trade(ctx, &mut sink, 2, &big2.encode(2));
        p1_plain.my_check = 1;
        big2.my_check = 1;
        exec_msg_trade(ctx, &mut sink, 1, &p1_plain.encode(1));
        exec_msg_trade(ctx, &mut sink, 2, &big2.encode(2));
    });

    // Full carry space on both traders (!my_ok && !opp_ok)
    h.mobs[1].mob.coin = 500_000;
    h.mobs[2].mob.coin = 500_000;
    h.mobs[1].mob.carry = full_carry;
    h.mobs[2].mob.carry = full_carry;
    h.mobs[1].mob.carry[0] = mk_item(412, 0, 0, 0, 0, 0, 0);
    h.mobs[2].mob.carry[0] = mk_item(413, 0, 0, 0, 0, 0, 0);
    let mut o1 = p1_plain;
    o1.my_check = 0;
    o1.carry_pos[0] = 0;
    o1.carry_pos[1] = 1;
    o1.items[0] = h.mobs[1].mob.carry[0];
    o1.items[1] = h.mobs[1].mob.carry[1];
    let mut o2 = big2;
    o2.my_check = 0;
    o2.trade_money = 0;
    o2.carry_pos[0] = 0;
    o2.carry_pos[1] = 1;
    o2.items[0] = h.mobs[2].mob.carry[0];
    o2.items[1] = h.mobs[2].mob.carry[1];
    h.mobs[1].mob.carry[0] = mk_item(412, 0, 0, 0, 0, 0, 0);
    h.run_with(false, |ctx| {
        exec_msg_trade(ctx, &mut sink, 1, &o1.encode(1));
        exec_msg_trade(ctx, &mut sink, 2, &o2.encode(2));
        o1.my_check = 1;
        o2.my_check = 1;
        exec_msg_trade(ctx, &mut sink, 1, &o1.encode(1));
        exec_msg_trade(ctx, &mut sink, 2, &o2.encode(2));
    });

    // 3. AutoTrade & ReqBuy guard matrix + TradeRuntimeState::default
    let _ = TradeRuntimeState::default();
    let bad_rb = MsgReqBuyWire {
        pos: 20,
        target_id: 1,
        price: 100,
        tax: 0,
        item: Item::empty(),
    }
    .encode(2, 0);
    h.run_with(false, |ctx| exec_msg_req_buy(ctx, &mut sink, 2, &bad_rb));
    h.mobs[2].mob.current_score.hp = 0;
    h.run_with(false, |ctx| exec_msg_req_buy(ctx, &mut sink, 2, &bad_rb));
    h.run_with(false, |ctx| exec_msg_send_auto_trade(ctx, &mut sink, 1, &[0u8; 200]));
}

#[test]
fn trade_remaining_autotrade_p2p_and_space_asymmetry_coverage() {
    let mut h = TradeTestHarness::new(true);
    let mut sink = TestTradeSink::default();

    // 1. SendAutoTrade remaining guards: opp != 0, hp == 0, coin == 0 with item, cargo != item, restricted 747.
    let mut title = [0u8; 24];
    title[..4].copy_from_slice(b"Shop");
    h.users[1].cargo[0] = mk_item(412, 0, 0, 0, 0, 0, 0);
    let mut sat = MsgSendAutoTradeWire {
        title,
        items: [Item::empty(); MAX_AUTOTRADE],
        carry_pos: [-1i8; MAX_AUTOTRADE],
        coin: [0i32; MAX_AUTOTRADE],
        tax: 0,
        index: 0,
    };
    sat.items[0] = h.users[1].cargo[0];
    sat.carry_pos[0] = 0;
    sat.coin[0] = 0; // coin == 0 with non-empty item
    h.run_with(false, |ctx| {
        exec_msg_send_auto_trade(ctx, &mut sink, 1, &sat.encode(0, 1, 0))
    });
    sat.coin[0] = 50_000;
    sat.items[0] = mk_item(413, 0, 0, 0, 0, 0, 0); // mismatch cargo
    h.run_with(false, |ctx| {
        exec_msg_send_auto_trade(ctx, &mut sink, 1, &sat.encode(0, 1, 0))
    });
    sat.items[0] = mk_item(747, 0, 0, 0, 0, 0, 0); // restricted 747
    h.run_with(false, |ctx| {
        exec_msg_send_auto_trade(ctx, &mut sink, 1, &sat.encode(0, 1, 0))
    });
    h.ss.ext[1].trade_opponent_id = 2;
    h.run_with(false, |ctx| {
        exec_msg_send_auto_trade(ctx, &mut sink, 1, &sat.encode(0, 1, 0))
    });
    h.ss.ext[1].trade_opponent_id = 0;
    h.mobs[1].mob.current_score.hp = 0;
    h.run_with(false, |ctx| {
        exec_msg_send_auto_trade(ctx, &mut sink, 1, &sat.encode(0, 1, 0))
    });
    h.mobs[1].mob.current_score.hp = 5000;

    // 2. ReqBuy remaining guards: far distance, bad pos/price/cargo, missing buyer coin, >2G seller, non-village.
    sat.items[0] = h.users[1].cargo[0];
    sat.coin[0] = 50_000;
    h.run_with(false, |ctx| {
        exec_msg_send_auto_trade(ctx, &mut sink, 1, &sat.encode(0, 1, 0))
    });
    let valid_rb = MsgReqBuyWire {
        pos: 0,
        target_id: 1,
        price: 50_000,
        tax: i32::from(h.users[1].auto_trade_tax),
        item: h.users[1].cargo[0],
    };
    h.mobs[2].target_x = 1200;
    h.run_with(false, |ctx| exec_msg_req_buy(ctx, &mut sink, 2, &valid_rb.encode(2, 0))); // too far
    h.mobs[2].target_x = 2102;
    let bad_price = MsgReqBuyWire { price: 999, ..valid_rb };
    h.run_with(false, |ctx| {
        exec_msg_req_buy(ctx, &mut sink, 2, &bad_price.encode(2, 0))
    });
    let bad_item = MsgReqBuyWire {
        item: mk_item(413, 0, 0, 0, 0, 0, 0),
        ..valid_rb
    };
    h.run_with(false, |ctx| exec_msg_req_buy(ctx, &mut sink, 2, &bad_item.encode(2, 0)));
    h.mobs[2].mob.coin = 100;
    h.run_with(false, |ctx| exec_msg_req_buy(ctx, &mut sink, 2, &valid_rb.encode(2, 0))); // not enough money
    h.mobs[2].mob.coin = 500_000;
    h.users[1].coin = 1_999_990_000;
    h.run_with(false, |ctx| exec_msg_req_buy(ctx, &mut sink, 2, &valid_rb.encode(2, 0))); // xcoin > 2G
    h.users[1].coin = 0;
    h.mobs[1].target_x = 500;
    h.mobs[2].target_x = 501;
    h.run_with(false, |ctx| exec_msg_req_buy(ctx, &mut sink, 2, &valid_rb.encode(2, 0))); // non-village
    h.mobs[1].target_x = 2101;
    h.mobs[2].target_x = 2102;
    h.users[1].trade_mode = 0;

    // 3. P2P trade: opp changed item mid-trade, opp_not_play, hp==0, my_money>coin, opp_money>coin, opf_gold>2G, asymmetric space.
    h.run_with(false, |ctx| exec_msg_trade(ctx, &mut sink, 1, &[0u8; 4]));
    h.mobs[1].mob.current_score.hp = 0;
    let mut base_tr = MsgTradeWire {
        key_word: 0,
        check_sum: 0,
        client_tick: 0,
        items: [Item::empty(); MAX_TRADE],
        carry_pos: [-1i8; MAX_TRADE],
        trade_money: 0,
        my_check: 0,
        opponent_id: 2,
    };
    h.run_with(false, |ctx| exec_msg_trade(ctx, &mut sink, 1, &base_tr.encode(1)));
    h.mobs[1].mob.current_score.hp = 5000;

    // opp not playing
    h.users[2].mode = 0;
    h.run_with(false, |ctx| exec_msg_trade(ctx, &mut sink, 1, &base_tr.encode(1)));
    h.users[2].mode = USER_PLAY;

    // opp changed carry item after putting in trade window
    h.mobs[1].mob.carry[0] = mk_item(412, 0, 0, 0, 0, 0, 0);
    h.mobs[2].mob.carry[0] = mk_item(413, 0, 0, 0, 0, 0, 0);
    let mut o2 = base_tr;
    o2.opponent_id = 1;
    o2.carry_pos[0] = 0;
    o2.items[0] = h.mobs[2].mob.carry[0];
    h.run_with(false, |ctx| {
        exec_msg_trade(ctx, &mut sink, 1, &base_tr.encode(1));
        exec_msg_trade(ctx, &mut sink, 2, &o2.encode(2));
        ctx.sess.world.mobs[2].mob.carry[0] = Item::empty();
        exec_msg_trade(ctx, &mut sink, 1, &base_tr.encode(1));
    });

    // Asymmetric space (!my_ok && opp_ok) + (my_ok && !opp_ok) + commit coin shortfall (mob.coin reduced after check)
    let mut full_bag = [mk_item(412, 0, 0, 0, 0, 0, 0); MAX_CARRY];
    full_bag[60] = mk_item(3467, 0, 0, 0, 0, 0, 0);
    full_bag[61] = mk_item(3467, 0, 0, 0, 0, 0, 0);
    h.mobs[1].mob.carry = full_bag;
    h.mobs[2].mob.carry = [Item::empty(); MAX_CARRY];
    h.mobs[2].mob.carry[0] = mk_item(413, 0, 0, 0, 0, 0, 0);
    h.mobs[2].mob.carry[60] = mk_item(3467, 0, 0, 0, 0, 0, 0);
    h.mobs[2].mob.carry[61] = mk_item(3467, 0, 0, 0, 0, 0, 0);
    o2.items[0] = h.mobs[2].mob.carry[0];
    o2.my_check = 0;
    base_tr.carry_pos[0] = -1;
    base_tr.my_check = 0;
    h.run_with(false, |ctx| {
        exec_msg_trade(ctx, &mut sink, 1, &base_tr.encode(1));
        exec_msg_trade(ctx, &mut sink, 2, &o2.encode(2));
        base_tr.my_check = 1;
        o2.my_check = 1;
        exec_msg_trade(ctx, &mut sink, 1, &base_tr.encode(1));
        exec_msg_trade(ctx, &mut sink, 2, &o2.encode(2)); // !my_ok && opp_ok
        remove_trade_full(ctx, &mut sink, 1);
        remove_trade_full(ctx, &mut sink, 2);
    });

    // Swap roles -> my_ok && !opp_ok
    h.mobs[2].mob.carry = full_bag;
    h.mobs[1].mob.carry = [Item::empty(); MAX_CARRY];
    h.mobs[1].mob.carry[0] = mk_item(413, 0, 0, 0, 0, 0, 0);
    h.mobs[1].mob.carry[60] = mk_item(3467, 0, 0, 0, 0, 0, 0);
    h.mobs[1].mob.carry[61] = mk_item(3467, 0, 0, 0, 0, 0, 0);
    base_tr.my_check = 0;
    base_tr.carry_pos[0] = 0;
    base_tr.items[0] = h.mobs[1].mob.carry[0];
    o2.my_check = 0;
    o2.carry_pos[0] = -1;
    o2.items[0] = Item::empty();
    h.run_with(false, |ctx| {
        exec_msg_trade(ctx, &mut sink, 1, &base_tr.encode(1));
        exec_msg_trade(ctx, &mut sink, 2, &o2.encode(2));
        base_tr.my_check = 1;
        o2.my_check = 1;
        exec_msg_trade(ctx, &mut sink, 1, &base_tr.encode(1));
        exec_msg_trade(ctx, &mut sink, 2, &o2.encode(2)); // my_ok && !opp_ok
        remove_trade_full(ctx, &mut sink, 1);
        remove_trade_full(ctx, &mut sink, 2);
    });

    // opf_gold > 2G & my_money > coin inside commit
    h.mobs[1].mob.coin = 2_000_000;
    h.mobs[2].mob.coin = 1_999_900_000;
    let mut m1 = MsgTradeWire {
        trade_money: 500_000,
        carry_pos: [-1i8; MAX_TRADE],
        items: [Item::empty(); MAX_TRADE],
        my_check: 0,
        opponent_id: 2,
        key_word: 0,
        check_sum: 0,
        client_tick: 0,
    };
    let mut m2 = MsgTradeWire {
        trade_money: 0,
        opponent_id: 1,
        ..m1
    };
    h.run_with(false, |ctx| {
        exec_msg_trade(ctx, &mut sink, 1, &m1.encode(1));
        exec_msg_trade(ctx, &mut sink, 2, &m2.encode(2));
        m1.my_check = 1;
        m2.my_check = 1;
        exec_msg_trade(ctx, &mut sink, 1, &m1.encode(1));
        exec_msg_trade(ctx, &mut sink, 2, &m2.encode(2)); // opf_gold > 2G
    });
}

#[test]
fn real_game_tree_workload_slice16_scalar_equals_soa() {
    let tree = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("build/linux/game-tree");
    if !tree.exists() {
        return;
    }
    let data = Slice16GameData::load_game_tree(&tree).expect("load Slice16 game-tree");
    let (d_scalar, c_scalar) = run_workload_slice16(&data, 4, 1, false);
    let (d_soa, c_soa) = run_workload_slice16(&data, 4, 1, true);
    assert_eq!(d_scalar, d_soa);
    assert_eq!(c_scalar, c_soa);
}

#[test]
fn market_global_city_guard_tax_reversion_rollbacks_and_notify() {
    use dbsrv_core::protocol::market_wire::{
        ClientMarketBody, ClientMarketReq, DB_MARKET_REQ_OPCODE, DbMarketBody, DbMarketNotify, DbMarketReq,
        DbMarketResp, MSG_MARKET_RESP_OPCODE, MarketStatus, MarketSubOp, copy_fixed_name,
    };
    use tmsrv_core::systems::market::{exec_db_market_notify, exec_db_market_resp, exec_msg_market_req};

    let mut h = TradeTestHarness::new(false);
    let mut sink = TestTradeSink::default();

    // 1. Fora de cidade -> bloqueia com NotInCity (8).
    h.mobs[1].target_x = 100;
    h.mobs[1].target_y = 100;
    let dash_pkt = ClientMarketReq {
        req_id: 1,
        body: ClientMarketBody::MyDashboard,
    }
    .encode(1, 0)
    .unwrap();
    h.run_with(false, |ctx| exec_msg_market_req(ctx, &mut sink, 1, &dash_pkt));
    let last_client = sink.packets.last().expect("resp");
    assert_eq!(i16::from_le_bytes([last_client.1[4], last_client.1[5]]), MSG_MARKET_RESP_OPCODE);
    assert_eq!(last_client.1[13], MarketStatus::NotInCity as u8);
    assert!(sink.db_packets.is_empty());

    // 2. Dentro de Armia (village 0, taxa da guilda 7%) -> CreateListing remove item, cobra taxa, envia SaveMob + DB_MARKET_REQ.
    h.mobs[1].target_x = 2100;
    h.mobs[1].target_y = 2100;
    h.ws.guild_zones[0].tax = 7;
    h.ws.guild_zones[0].charge_guild = 55;
    h.ws.guild_zones[4].charge_guild = 88;
    h.mobs[1010].mode = 1;
    h.mobs[1010].mob.guild = 55;
    h.mobs[1010].mob.exp = 1000;
    h.mobs[1014].mode = 1;
    h.mobs[1014].mob.guild = 88;
    h.mobs[1014].mob.exp = 2000;

    let sword = mk_item(100, 43, 9, 2, 60, 0, 0);
    h.mobs[1].mob.carry[0] = sword;
    h.mobs[1].mob.coin = 50_000_000;
    let list_pkt = ClientMarketReq {
        req_id: 2,
        body: ClientMarketBody::CreateListing {
            source: 0,
            slot: 0,
            quantity: 1,
            unit_price: 200_000_000,
            duration_hours: 48,
        },
    }
    .encode(1, 0)
    .unwrap();
    h.run_with(false, |ctx| exec_msg_market_req(ctx, &mut sink, 1, &list_pkt));
    assert_eq!(h.mobs[1].mob.carry[0].index, 0, "item removido do inventario antes de ir ao DB");
    assert_eq!(h.mobs[1].mob.coin, 50_000_000, "anunciar nao cobra taxa antecipada (apenas % na venda)");
    assert!(h.users[1].market_op_inflight);
    // Deve ter enviado SaveMob seguido de DB_MARKET_REQ.
    assert!(sink.db_packets.len() >= 2);
    let db_req_raw = sink.db_packets.last().unwrap();
    assert_eq!(i16::from_le_bytes([db_req_raw[4], db_req_raw[5]]), DB_MARKET_REQ_OPCODE);
    let dbreq = DbMarketReq::decode(db_req_raw).expect("decode DB_MARKET_REQ");
    assert_eq!(dbreq.village, 0);
    assert_eq!(dbreq.tax_pct, 7);

    // 3. Simula erro LimitReached do DBSrv -> restaura item na RAM e limpa inflight.
    let err_resp = DbMarketResp {
        conn: 1,
        req_id: 2,
        sub_op: MarketSubOp::CreateListing,
        status: MarketStatus::LimitReached,
        account_name: h.users[1].account_name,
        village: 0,
        tax_pct: 7,
        tax_paid: 0,
        wallet_balance: -1,
        aux_gold: 0,
        aux_source: 0,
        aux_slot: 0,
        aux_item: sword,
        aux_qty: 1,
        aux_delivery_id: 0,
        client_body: Vec::new(),
    }
    .encode(0)
    .unwrap();
    h.run_with(false, |ctx| exec_db_market_resp(ctx, &mut sink, &err_resp));
    assert!(!h.users[1].market_op_inflight);
    assert_eq!(h.mobs[1].mob.carry[0], sword, "item restaurado apos erro do DB");
    assert_eq!(h.mobs[1].mob.coin, 50_000_000, "gold permanece inalterado");

    // 4. Simula compra concluída com tax_paid = 14.000.000 em Armia (village 0) -> credita guild_imposto Armia + Noatun.
    let buy_ok = DbMarketResp {
        conn: 1,
        req_id: 3,
        sub_op: MarketSubOp::BuyListing,
        status: MarketStatus::Ok,
        account_name: h.users[1].account_name,
        village: 0,
        tax_pct: 7,
        tax_paid: 14_000_000,
        wallet_balance: 500_000_000,
        aux_gold: 0,
        aux_source: 0,
        aux_slot: 0,
        aux_item: Item::empty(),
        aux_qty: 0,
        aux_delivery_id: 0,
        client_body: Vec::new(),
    }
    .encode(0)
    .unwrap();
    h.run_with(false, |ctx| exec_db_market_resp(ctx, &mut sink, &buy_ok));
    assert_eq!(h.mobs[1010].mob.exp, 14_001_000, "imposto revertido para guilda de Armia");
    assert_eq!(h.mobs[1014].mob.exp, 14_002_000, "imposto tambem revertido para Noatun");

    // 5. ClaimDelivery com inventário cheio (60 slots desbloqueados) -> dispara UnclaimDelivery automático de volta para DBSrv.
    for slot in 0..60 {
        h.mobs[1].mob.carry[slot] = sword;
    }
    sink.db_packets.clear();
    let claim_ok = DbMarketResp {
        conn: 1,
        req_id: 4,
        sub_op: MarketSubOp::ClaimDelivery,
        status: MarketStatus::Ok,
        account_name: h.users[1].account_name,
        village: 0,
        tax_pct: 7,
        tax_paid: 0,
        wallet_balance: 500_000_000,
        aux_gold: 0,
        aux_source: 0,
        aux_slot: 0,
        aux_item: sword,
        aux_qty: 1,
        aux_delivery_id: 777,
        client_body: Vec::new(),
    }
    .encode(0)
    .unwrap();
    h.run_with(false, |ctx| exec_db_market_resp(ctx, &mut sink, &claim_ok));
    assert_eq!(sink.db_packets.len(), 1);
    let rec = DbMarketReq::decode(&sink.db_packets[0]).expect("UnclaimDelivery");
    assert_eq!(rec.body, DbMarketBody::UnclaimDelivery { delivery_id: 777 });

    // 6. DB_MARKET_NOTIFY -> envia mensagem de chat + push NotifyPush (sub_op 15) ao jogador online.
    sink.packets.clear();
    let notify = DbMarketNotify {
        conn: 1,
        account_name: h.users[1].account_name,
        kind: 0,
        sanc: 12,
        item_index: 100,
        quantity: 1,
        amount_gold: 3_325_000_000,
        wallet_balance: 3_325_000_000,
    }
    .encode(0)
    .unwrap();
    h.run_with(false, |ctx| exec_db_market_notify(ctx, &mut sink, &notify));
    assert!(sink.packets.len() >= 2, "esperava mensagem de chat + NotifyPush");
    let push = sink.packets.last().unwrap();
    assert_eq!(i16::from_le_bytes([push.1[4], push.1[5]]), MSG_MARKET_RESP_OPCODE);
    assert_eq!(push.1[12], MarketSubOp::NotifyPush as u8);
    let _ = copy_fixed_name::<16>("ok");
}
