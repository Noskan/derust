//! Comprehensive integration & parity tests for TMSrv Slice 15 (`handlers/items/*.cpp`).

use std::path::Path;

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::Item;
use tmsrv_core::dispatch::{BroadcastSoA, DispatchSink};
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::loaders::runtime_files::MobMercEntry;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::packets::item_shop_wire::{
    MSG_BUY_SIZE, MSG_CNF_DROP_ITEM_SIZE, MSG_CNF_GET_ITEM_SIZE, MSG_DECAY_ITEM_SIZE, MSG_DROP_ITEM_SIZE,
    MSG_GET_ITEM_SIZE, MSG_SELL_SIZE, MsgBuyWire, MsgDropItemWire, MsgGetItemWire, MsgSellWire, encode_cnf_drop_item,
    encode_cnf_get_item, encode_decay_item,
};
use tmsrv_core::packets::item_wire::{
    MSG_CAPSULE_INFO_OPCODE, MSG_DB_OUT_CAPSULE_SIZE, MSG_DELETE_ITEM_SIZE, MSG_DEPOSIT_OPCODE, MSG_PUTOUT_SEAL_SIZE,
    MSG_SPLIT_ITEM_SIZE, MSG_UPDATE_ITEM_SIZE, MSG_WITHDRAW_OPCODE, MsgDbOutCapsuleWire, MsgDeleteItemWire,
    MsgPutoutSealWire, MsgSplitItemWire, MsgStandardParmWire, MsgUpdateItemWire,
};
use tmsrv_core::systems::item_bank_inv::{
    exec_msg_capsule_info, exec_msg_delete_item, exec_msg_deposit, exec_msg_putout_seal, exec_msg_split_item,
    exec_msg_withdraw,
};
use tmsrv_core::systems::item_buy::exec_msg_buy;
use tmsrv_core::systems::item_handlers_state::{
    EF_DONATE, EF_HWORDCOIN, EF_LWORDCOIN, ItemHandlerConfig, ItemHandlerContext, ItemHandlerRuntimeState,
    ItemHandlerSink, MobMercSoA, get_item_pointer, get_item_pointer_mut,
};
use tmsrv_core::systems::item_pickup::exec_msg_get_item;
use tmsrv_core::systems::item_sell::exec_msg_sell;
use tmsrv_core::systems::item_spawn_soa::{GroundItemSoA, ItemSpawnSink};
use tmsrv_core::systems::item_world::{exec_msg_drop_item, exec_msg_update_item};
use tmsrv_core::systems::session_state::{SessionContext, SessionRuntimeState, SessionSink};
use tmsrv_core::systems::world_event_state::{WorldEventContext, WorldEventSink, WorldEventState, WorldEventTime};
use tmsrv_core::tables::effects::{EF_AMOUNT, EF_KEYID, EF_VOLATILE};
use tmsrv_core::tables::item_list::{ItemList, StaticEffect};
use tmsrv_core::tables::item_spawn_tables::{ITEM_PLACE_CARGO, LevelItemTable, USER_SELCHAR};
use tmsrv_core::tables::mob_killed_tables::PistaRoom;
use tmsrv_core::tables::spawn_tables::ITEM_PLACE_CARRY;
use tmsrv_core::tables::spell::SpellTable;
use tmsrv_core::tables::world_event_tables::STATE_LOCKED;
use tmsrv_core::tables::{
    ITEM_PLACE_EQUIP, MAX_GUILDZONE, MAX_MOB_MERC, MAX_SERVER, MAX_USER, MOB_EMPTY, NAME_LENGTH, USER_PLAY,
};
use tmsrv_core::workload_slice15::{Slice15GameData, run_workload_slice15};
use tmsrv_core::world::grid::MobGrid;
use tmsrv_core::world::item_grid::ItemGrid;
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

#[derive(Default)]
struct TestItemSink {
    packets: Vec<(usize, Vec<u8>)>,
    db_packets: Vec<Vec<u8>>,
    logs: Vec<String>,
    rejects: Vec<String>,
    saves: Vec<(usize, i32)>,
    closed: Vec<usize>,
    deleted: Vec<(usize, i32)>,
    put_items: Vec<(usize, i16)>,
    gate_ret: bool,
    gates_opened: Vec<(usize, usize)>,
}

impl DispatchSink for TestItemSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], _: bool) -> bool {
        self.packets.push((conn, msg.to_vec()));
        true
    }
    fn on_close_user(&mut self, conn: usize) {
        self.closed.push(conn);
    }
    fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
    fn on_set_req_hp(&mut self, _: &mut [UserSessionView], _: &[ServerMob], _: usize) {}
    fn on_set_req_mp(&mut self, _: &mut [UserSessionView], _: &[ServerMob], _: usize) {}
    fn on_set_circlet_sub_god(&mut self, _: usize) {}
    fn on_do_item_level(&mut self, _: usize) {}
    fn on_delete_mob(&mut self, mob: usize, reason: i32) {
        self.deleted.push((mob, reason));
    }
    fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
}

impl WorldEventSink for TestItemSink {
    fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
    fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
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
    fn on_user_log(&mut self, msg: &str, tag: &str, _: u32) {
        self.logs.push(format!("{tag}:{msg}"));
    }
    fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
    fn on_write_challanger(&mut self) {}
    fn on_write_guild(&mut self) {}
    fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
    fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
}

impl SessionSink for TestItemSink {
    fn on_crack_log(&mut self, _: usize, msg: &str) {
        self.logs.push(format!("crack:{msg}"));
    }
    fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 {
        1
    }
    fn on_put_item(&mut self, conn: usize, item: &Item, _: bool) -> bool {
        self.put_items.push((conn, item.index));
        true
    }
    fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
    fn on_close_socket(&mut self, conn: usize) {
        self.closed.push(conn);
    }
    fn on_flush_socket(&mut self, _: usize) {}
}

impl ItemSpawnSink for TestItemSink {
    fn on_save_user(&mut self, conn: usize, export: i32) {
        self.saves.push((conn, export));
    }
    fn on_db_send_packet(&mut self, pkt: &[u8]) {
        self.db_packets.push(pkt.to_vec());
    }
    fn on_user_log(&mut self, msg: &str, tag: &str, _: u32) {
        self.logs.push(format!("{tag}:{msg}"));
    }
}

impl ItemHandlerSink for TestItemSink {
    fn on_item_log(&mut self, msg: &str, tag: &str, _: u32) {
        self.logs.push(format!("{tag}:{msg}"));
    }
    fn on_tm_reject(&mut self, reason: &str) {
        self.rejects.push(reason.to_string());
    }
    fn on_open_castle_gate(&mut self, conn: usize, gate_id: usize, _: &[u8]) -> bool {
        self.gates_opened.push((conn, gate_id));
        self.gate_ret
    }
    fn on_item_delete_mob(&mut self, mob: usize, reason: i32) {
        self.deleted.push((mob, reason));
    }
}

struct Harness {
    mobs: Vec<ServerMob>,
    users: Vec<UserSessionView>,
    ground: Vec<GroundItem>,
    mob_grid: MobGrid,
    item_grid: ItemGrid,
    heights: HeightMap,
    attr: AttributeMap,
    spells: SpellTable,
    items: ItemList,
    lang: LanguageTable,
    guild_names: GuildNameTable,
    rejects: TmRejects,
    guild_info: Vec<GuildInfo>,
    guild_war: Vec<u16>,
    guild_ally: Vec<u16>,
    pista: [PistaRoom; 7],
    charged_guild_list: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    mob_merc: Vec<MobMercEntry>,
    level_items: Box<LevelItemTable>,
    guild_imposto_id: [usize; MAX_GUILDZONE],
    world_state: WorldEventState,
    session_state: SessionRuntimeState,
    item_state: ItemHandlerRuntimeState,
    broadcast_soa: BroadcastSoA,
    ground_soa: GroundItemSoA,
    merc_soa: MobMercSoA,
    rng: W2Rng,
}

impl Harness {
    fn new() -> Self {
        let mut hm = HeightMap::new(0, 0, 4096, 4096);
        hm.cells_mut().fill(2);
        let lang = LanguageTable::from_txt_bytes(b"198 %s got %s\n521 Need %d donate\n527 No stock\n");
        let mut h = Self {
            mobs: vec![ServerMob::default(); MAX_USER + 64],
            users: vec![UserSessionView::default(); 16],
            ground: vec![GroundItem::default(); 128],
            mob_grid: MobGrid::new(0, 0, 4096, 4096),
            item_grid: ItemGrid::new(0, 0, 4096, 4096),
            heights: hm,
            attr: AttributeMap::new(),
            spells: SpellTable::default(),
            items: ItemList::new(),
            lang,
            guild_names: GuildNameTable::new(),
            rejects: TmRejects::default(),
            guild_info: vec![GuildInfo::default(); 16],
            guild_war: vec![0; 16],
            guild_ally: vec![0; 16],
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            mob_merc: vec![
                MobMercEntry {
                    generate_index: -1,
                    ..MobMercEntry::default()
                };
                MAX_MOB_MERC
            ],
            level_items: Box::new(LevelItemTable::default()),
            guild_imposto_id: [0; MAX_GUILDZONE],
            world_state: WorldEventState::default(),
            session_state: SessionRuntimeState::default(),
            item_state: ItemHandlerRuntimeState::default(),
            broadcast_soa: BroadcastSoA::with_capacity(16),
            ground_soa: GroundItemSoA::with_capacity(128),
            merc_soa: MobMercSoA::new(),
            rng: W2Rng::new(42),
        };
        h.world_state.current_time = 5_000;
        h.world_state.guild_zones[0].charge_guild = 5;
        h.world_state.guild_zones[0].tax = 10;
        for c in 1..4 {
            h.setup_player(c, 2100 + (c as i32) * 2, 2100);
        }
        h
    }

    fn setup_player(&mut self, c: usize, x: i32, y: i32) {
        self.users[c].mode = USER_PLAY;
        self.users[c].sock_active = true;
        self.users[c].account_name[..4].copy_from_slice(b"acc1");
        self.users[c].trade_mode = 0;
        self.users[c].ip = 0x7f00_0001;
        self.mobs[c].mode = 2;
        self.mobs[c].target_x = x;
        self.mobs[c].target_y = y;
        self.mobs[c].mob.mob_name[..5].copy_from_slice(b"Hero1");
        self.mobs[c].mob.coin = 1_000_000;
        self.mobs[c].mob.current_score.level = 100;
        self.mobs[c].mob.current_score.hp = 1_000;
        self.mobs[c].mob.current_score.max_hp = 1_000;
        self.mobs[c].mob.current_score.mp = 500;
        self.mobs[c].mob.current_score.max_mp = 500;
        self.mob_grid.set(x, y, c as u16);
        self.broadcast_soa.update_slot(c, &self.users[c], &self.mobs[c]);
    }

    fn run<R>(&mut self, use_soa: bool, f: impl FnOnce(&mut ItemHandlerContext<'_, '_, '_>) -> R) -> R {
        self.merc_soa.rebuild(&self.mob_merc);
        self.ground_soa.sync_from_world(&self.ground);
        let guild_imposto_id = self.guild_imposto_id;
        let mut wctx = WorldEventContext {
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
            charged_guild_list: &self.charged_guild_list,
            tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
            state: &mut self.world_state,
            broadcast_soa: use_soa.then_some(&mut self.broadcast_soa),
            event_soa: None,
            rng: &mut self.rng,
            use_soa,
        };
        let mut sctx = SessionContext {
            world: &mut wctx,
            attr: &self.attr,
            spells: &self.spells,
            session: &mut self.session_state,
            soa: None,
        };
        let mut ictx = ItemHandlerContext {
            sess: &mut sctx,
            mob_merc: &mut self.mob_merc,
            level_items: &self.level_items,
            guild_imposto_id: &guild_imposto_id,
            state: &mut self.item_state,
            item_soa: use_soa.then_some(&mut self.ground_soa),
            merc_soa: use_soa.then_some(&self.merc_soa),
        };
        f(&mut ictx)
    }
}

fn set_item_entry(items: &mut ItemList, idx: usize, price: i32, unique: i16, pos: i16, eff: (i16, i16)) {
    let e = &mut items.entries_mut()[idx];
    e.name[..4].copy_from_slice(b"Item");
    e.price = price;
    e.unique = unique;
    e.pos = pos;
    e.effects[0] = StaticEffect {
        effect: eff.0,
        value: eff.1,
    };
}

#[test]
fn wire_codecs_roundtrip_and_truncated() {
    let p1 = MsgStandardParmWire {
        msg_type: MSG_CAPSULE_INFO_OPCODE,
        id: 1,
        client_tick: 123,
        parm: 45,
    };
    assert_eq!(MsgStandardParmWire::decode(&p1.encode()), Some(p1));
    assert_eq!(MsgStandardParmWire::decode(&[0u8; 4]), None);

    let d1 = MsgDeleteItemWire {
        slot: 3,
        item_index: 412,
    };
    assert_eq!(MsgDeleteItemWire::decode(&d1.encode(1, 9)), Some(d1));
    assert_eq!(MsgDeleteItemWire::decode(&[0u8; MSG_DELETE_ITEM_SIZE - 1]), None);

    let s1 = MsgSplitItemWire {
        slot: 2,
        item_index: 413,
        num: 5,
    };
    assert_eq!(MsgSplitItemWire::decode(&s1.encode(1, 9)), Some(s1));
    assert_eq!(MsgSplitItemWire::decode(&[0u8; MSG_SPLIT_ITEM_SIZE - 1]), None);

    let mut name = [0u8; NAME_LENGTH];
    name[..5].copy_from_slice(b"SealX");
    let put = MsgPutoutSealWire {
        sour_type: ITEM_PLACE_CARRY,
        sour_pos: 1,
        dest_type: ITEM_PLACE_CARGO,
        dest_pos: 2,
        grid_x: 3,
        grid_y: 4,
        warp_id: 5,
        mob_name: name,
    };
    assert_eq!(MsgPutoutSealWire::decode(&put.encode(1, 7)), Some(put));
    assert_eq!(MsgPutoutSealWire::decode(&[0u8; MSG_PUTOUT_SEAL_SIZE - 1]), None);

    let db_out = MsgDbOutCapsuleWire {
        slot: 1,
        sour_type: ITEM_PLACE_CARRY,
        sour_pos: 1,
        dest_type: 0,
        dest_pos: 0,
        grid_x: 0,
        grid_y: 0,
        warp_id: 0,
        mob_name: name,
    };
    assert_eq!(db_out.encode(1, 7).len(), MSG_DB_OUT_CAPSULE_SIZE);

    let upd = MsgUpdateItemWire {
        id: 1,
        client_tick: 88,
        item_id: 10_005,
        state: 3,
        height: 12,
        dummy: 0,
    };
    assert_eq!(MsgUpdateItemWire::decode(&upd.encode()), Some(upd));
    assert_eq!(MsgUpdateItemWire::decode(&[0u8; MSG_UPDATE_ITEM_SIZE - 1]), None);

    let drop_w = MsgDropItemWire {
        sour_type: ITEM_PLACE_CARRY,
        sour_pos: 0,
        rotate: 1,
        grid_x: 2101,
        grid_y: 2100,
        item_id: 400,
    };
    assert_eq!(MsgDropItemWire::decode(&drop_w.encode(1, 1)), Some(drop_w));
    assert_eq!(MsgDropItemWire::decode(&[0u8; MSG_DROP_ITEM_SIZE - 1]), None);
    assert_eq!(
        encode_cnf_drop_item(1, 1, 2, 0, 2100, 2100).len(),
        MSG_CNF_DROP_ITEM_SIZE
    );

    let get_w = MsgGetItemWire {
        dest_type: ITEM_PLACE_CARRY,
        dest_pos: 2,
        item_id: 10_005,
        grid_x: 2101,
        grid_y: 2100,
    };
    assert_eq!(MsgGetItemWire::decode(&get_w.encode(1, 1)), Some(get_w));
    assert_eq!(MsgGetItemWire::decode(&[0u8; MSG_GET_ITEM_SIZE - 1]), None);
    assert_eq!(encode_decay_item(1, 1, 10_005).len(), MSG_DECAY_ITEM_SIZE);
    assert_eq!(
        encode_cnf_get_item(1, 1, 1, 2, &Item::empty()).len(),
        MSG_CNF_GET_ITEM_SIZE
    );

    let buy = MsgBuyWire {
        raw_size: MSG_BUY_SIZE as u16,
        client_tick: 55,
        target_id: 10,
        target_carry_pos: 0,
        my_carry_pos: 1,
        coin: 0,
    };
    assert_eq!(MsgBuyWire::decode(&buy.encode(1)), Some(buy));
    assert_eq!(MsgBuyWire::decode(&[0u8; MSG_BUY_SIZE - 1]), None);

    let sell = MsgSellWire {
        id: 1,
        client_tick: 56,
        target_id: 10,
        my_type: ITEM_PLACE_CARRY as i16,
        my_pos: 1,
    };
    assert_eq!(MsgSellWire::decode(&sell.encode()), Some(sell));
    assert_eq!(MsgSellWire::decode(&[0u8; MSG_SELL_SIZE - 1]), None);
}

#[test]
fn mob_merc_soa_and_item_pointer_helpers() {
    let cfg = ItemHandlerConfig::default();
    assert_eq!(cfg.is_drop_item, 1);
    let _rt = ItemHandlerRuntimeState::default();

    let mut mercs = vec![MobMercEntry::default(); MAX_MOB_MERC];
    mercs[25].generate_index = 9001;
    mercs[125].generate_index = 9002;
    let mut soa = MobMercSoA::default();
    soa.rebuild(&mercs);
    assert_eq!(soa.find_by_generate_index_soa(9001, MAX_MOB_MERC), Some(25));
    assert_eq!(soa.find_by_generate_index_soa(9002, MAX_MOB_MERC), Some(125));
    assert_eq!(soa.find_by_generate_index_soa(7777, MAX_MOB_MERC), None);

    let mut mobs = vec![ServerMob::default(); 2];
    let mut users = vec![UserSessionView::default(); 2];
    mobs[0].mob.equip[1].index = 11;
    mobs[0].mob.carry[2].index = 22;
    users[0].cargo[3].index = 33;
    assert_eq!(
        get_item_pointer(&mobs, &users, 0, ITEM_PLACE_EQUIP, 1).map(|i| i.index),
        Some(11)
    );
    assert_eq!(
        get_item_pointer(&mobs, &users, 0, ITEM_PLACE_CARRY, 2).map(|i| i.index),
        Some(22)
    );
    assert_eq!(
        get_item_pointer(&mobs, &users, 0, ITEM_PLACE_CARGO, 3).map(|i| i.index),
        Some(33)
    );
    assert!(get_item_pointer(&mobs, &users, 0, 99, 0).is_none());
    assert!(get_item_pointer_mut(&mut mobs, &mut users, 0, ITEM_PLACE_CARGO, 999).is_none());
    assert!(get_item_pointer_mut(&mut mobs, &mut users, 0, ITEM_PLACE_CARRY, 1).is_some());
}

#[test]
fn bank_inv_handlers_all_paths() {
    let mut h = Harness::new();
    let mut sink = TestItemSink::default();

    // CapsuleInfo valid + trade_mode guard
    h.mobs[1].mob.carry[0].index = 3443;
    let cap_pkt = MsgStandardParmWire {
        msg_type: MSG_CAPSULE_INFO_OPCODE,
        id: 1,
        client_tick: 1,
        parm: 0,
    }
    .encode();
    h.run(false, |ctx| exec_msg_capsule_info(ctx, &mut sink, 1, &cap_pkt));
    assert_eq!(sink.db_packets.len(), 1);
    h.users[1].trade_mode = 1;
    h.run(false, |ctx| exec_msg_capsule_info(ctx, &mut sink, 1, &cap_pkt));
    h.users[1].trade_mode = 0;

    // Deposit + Withdraw coin conservation & cap
    let dep = MsgStandardParmWire {
        msg_type: MSG_DEPOSIT_OPCODE,
        id: 1,
        client_tick: 2,
        parm: 250_000,
    }
    .encode();
    h.run(false, |ctx| exec_msg_deposit(ctx, &mut sink, 1, &dep));
    assert_eq!(h.mobs[1].mob.coin, 750_000);
    assert_eq!(h.users[1].coin, 250_000);

    let bad_dep = MsgStandardParmWire {
        msg_type: MSG_DEPOSIT_OPCODE,
        id: 1,
        client_tick: 2,
        parm: 1_900_000_000,
    }
    .encode();
    h.run(false, |ctx| exec_msg_deposit(ctx, &mut sink, 1, &bad_dep));

    let wit = MsgStandardParmWire {
        msg_type: MSG_WITHDRAW_OPCODE,
        id: 1,
        client_tick: 3,
        parm: 100_000,
    }
    .encode();
    h.run(false, |ctx| exec_msg_withdraw(ctx, &mut sink, 1, &wit));
    assert_eq!(h.mobs[1].mob.coin, 850_000);
    assert_eq!(h.users[1].coin, 150_000);

    // DeleteItem (slot 2 -> cleared)
    h.mobs[1].mob.carry[2].index = 412;
    let del = MsgDeleteItemWire {
        slot: 2,
        item_index: 412,
    }
    .encode(1, 4);
    h.run(false, |ctx| exec_msg_delete_item(ctx, &mut sink, 1, &del));
    assert_eq!(h.mobs[1].mob.carry[2].index, 0);

    // SplitItem (20 -> 5 + 15)
    h.mobs[1].mob.carry[1].index = 413;
    h.mobs[1].mob.carry[1].effects[0].effect = EF_AMOUNT;
    h.mobs[1].mob.carry[1].effects[0].value = 20;
    let spl = MsgSplitItemWire {
        slot: 1,
        item_index: 413,
        num: 5,
    }
    .encode(1, 5);
    h.run(false, |ctx| exec_msg_split_item(ctx, &mut sink, 1, &spl));
    assert_eq!(h.mobs[1].mob.carry[1].effects[0].value, 15);
    assert_eq!(h.mobs[1].mob.carry[2].index, 413);
    assert_eq!(h.mobs[1].mob.carry[2].effects[0].value, 5);

    // PutoutSeal valid -> logs out player & emits DB outcapsule (and syncs SoA)
    h.mobs[1].mob.carry[4].index = 3443;
    h.mobs[1].mob.carry[4].effects[0].effect = 1;
    h.mobs[1].mob.carry[4].effects[0].value = 1;
    let mut put = MsgPutoutSealWire {
        sour_type: ITEM_PLACE_CARRY,
        sour_pos: 4,
        dest_type: ITEM_PLACE_CARGO,
        dest_pos: 0,
        grid_x: 0,
        grid_y: 0,
        warp_id: 0,
        mob_name: [0; NAME_LENGTH],
    };
    put.mob_name[..4].copy_from_slice(b"Char");
    let before_db = sink.db_packets.len();
    h.run(true, |ctx| exec_msg_putout_seal(ctx, &mut sink, 1, &put.encode(1, 6)));
    assert_eq!(h.users[1].mode, USER_SELCHAR);
    assert!(sink.db_packets.len() > before_db);
}

#[test]
fn drop_update_pickup_sell_and_buy_handlers() {
    let mut h = Harness::new();
    let mut sink = TestItemSink::default();

    // Item catalog setup
    set_item_entry(&mut h.items, 412, 1000, 1, 0, (0, 0));
    set_item_entry(&mut h.items, 415, 0, 0, 0, (i16::from(EF_VOLATILE), 2));
    set_item_entry(&mut h.items, 495, 100, 0, 0, (0, 0));
    set_item_entry(&mut h.items, 3172, 50, 0, 0, (0, 0));
    set_item_entry(&mut h.items, 550, 100, 0, 0, (EF_DONATE as i16, 10));
    set_item_entry(&mut h.items, 481, 10, 0, 0, (0, 0));

    // DropItem (carry[0] = 412) + UpdateItem gate & item state update
    h.mobs[1].mob.carry[0].index = 412;
    let drop_pkt = MsgDropItemWire {
        sour_type: ITEM_PLACE_CARRY,
        sour_pos: 0,
        rotate: 1,
        grid_x: 2103,
        grid_y: 2100,
        item_id: 412,
    }
    .encode(1, 10);
    h.run(true, |ctx| exec_msg_drop_item(ctx, &mut sink, 1, &drop_pkt));
    assert_eq!(h.mobs[1].mob.carry[0].index, 0);
    let gslot = h.item_grid.get(2103, 2100) as usize;
    assert!(gslot > 0);
    assert_eq!(h.ground[gslot].item.index, 412);

    // UpdateItem non-gate (mode != 0 -> updates ground item state)
    h.ground[gslot].state = STATE_LOCKED;
    let upd_pkt = MsgUpdateItemWire {
        id: 1,
        client_tick: 11,
        item_id: (10_000 + gslot) as i32,
        state: 3,
        height: 4,
        dummy: 0,
    }
    .encode();
    h.run(true, |ctx| exec_msg_update_item(ctx, &mut sink, 1, &upd_pkt));

    // UpdateItem castle gate path (needs key item)
    h.ground[gslot].item.index = 3145;
    h.ground[gslot].state = STATE_LOCKED;
    h.ground[gslot].item.effects[0].effect = EF_KEYID;
    h.ground[gslot].item.effects[0].value = 9;
    h.mobs[1].mob.carry[1].index = 500;
    h.mobs[1].mob.carry[1].effects[0].effect = EF_KEYID;
    h.mobs[1].mob.carry[1].effects[0].value = 9;
    sink.gate_ret = true;
    h.run(true, |ctx| exec_msg_update_item(ctx, &mut sink, 1, &upd_pkt));
    assert!(!sink.gates_opened.is_empty());

    // GetItem coin drop (vol==2 -> coin +250), 470 skill quest, and 495 notice band
    let mut g2 = GroundItem {
        mode: 1,
        pos_x: 2102,
        pos_y: 2101,
        ..GroundItem::default()
    };
    g2.item.index = 415;
    g2.item.effects[0].effect = EF_HWORDCOIN;
    g2.item.effects[0].value = 0;
    g2.item.effects[1].effect = EF_LWORDCOIN;
    g2.item.effects[1].value = 250;
    h.ground[5] = g2;
    h.item_grid.set(2102, 2101, 5);
    let get_coin = MsgGetItemWire {
        dest_type: ITEM_PLACE_CARRY,
        dest_pos: 3,
        item_id: 10_005,
        grid_x: 2102,
        grid_y: 2101,
    }
    .encode(1, 12);
    h.run(true, |ctx| exec_msg_get_item(ctx, &mut sink, 1, &get_coin));
    assert_eq!(h.mobs[1].mob.coin, 1_000_250);

    h.ground[7] = GroundItem {
        mode: 1,
        pos_x: 2103,
        pos_y: 2101,
        item: Item {
            index: 470,
            ..Item::empty()
        },
        ..GroundItem::default()
    };
    h.item_grid.set(2103, 2101, 7);
    let get_quest = MsgGetItemWire {
        dest_type: ITEM_PLACE_CARRY,
        dest_pos: 4,
        item_id: 10_007,
        grid_x: 2103,
        grid_y: 2101,
    }
    .encode(1, 12);
    h.run(true, |ctx| exec_msg_get_item(ctx, &mut sink, 1, &get_quest));
    assert_eq!(h.mobs[1].extra.mortal_quests[3], 1);

    h.ground[6] = GroundItem {
        mode: 1,
        pos_x: 2102,
        pos_y: 2102,
        item: Item {
            index: 495,
            ..Item::empty()
        },
        ..GroundItem::default()
    };
    h.item_grid.set(2102, 2102, 6);
    let get_notice = MsgGetItemWire {
        dest_type: ITEM_PLACE_CARRY,
        dest_pos: 5,
        item_id: 10_006,
        grid_x: 2102,
        grid_y: 2102,
    }
    .encode(1, 13);
    h.run(true, |ctx| exec_msg_get_item(ctx, &mut sink, 1, &get_notice));
    assert_eq!(h.mobs[1].mob.carry[5].index, 495);

    // Merchant NPC + Sell + Buy (normal coin, donate fallthrough, 259 deletion)
    let npc = MAX_USER + 20;
    h.mobs[npc].mode = 2;
    h.mobs[npc].mob.merchant = 1;
    h.mobs[npc].target_x = 2103;
    h.mobs[npc].target_y = 2100;
    h.mobs[npc].mob.carry[0].index = 412;
    h.mobs[npc].mob.carry[1].index = 550;
    h.mobs[npc].mob.carry[2].index = 481;
    h.mobs[npc].generate_index = 500;

    // Normal buy
    let buy1 = MsgBuyWire {
        raw_size: MSG_BUY_SIZE as u16,
        client_tick: 14,
        target_id: npc as u16,
        target_carry_pos: 0,
        my_carry_pos: 6,
        coin: 0,
    }
    .encode(1);
    h.run(true, |ctx| exec_msg_buy(ctx, &mut sink, 1, &buy1));
    assert_eq!(h.mobs[1].mob.carry[6].index, 412);

    // Sell it back
    let sell1 = MsgSellWire {
        id: 1,
        client_tick: 15,
        target_id: npc as u16,
        my_type: ITEM_PLACE_CARRY as i16,
        my_pos: 6,
    }
    .encode();
    h.run(true, |ctx| exec_msg_sell(ctx, &mut sink, 1, &sell1));
    assert_eq!(h.mobs[1].mob.carry[6].index, 0);

    // Non-merchant guard check
    h.mobs[npc].mob.merchant = 19;
    h.run(true, |ctx| exec_msg_buy(ctx, &mut sink, 1, &buy1));
    h.mobs[npc].mob.merchant = 1;

    // DonateBuy fallthrough with FREEEXP == -2 and equip[0] == 259 merchant deletion
    h.mobs[npc].mob.equip[0].index = 259;
    h.session_state.ext[1].donate = 100;
    h.item_state.cfg.free_exp = -2;
    h.mobs[1].mob.mob_name[0] = b'B';
    let buy_don = MsgBuyWire {
        raw_size: MSG_BUY_SIZE as u16,
        client_tick: 16,
        target_id: npc as u16,
        target_carry_pos: 1,
        my_carry_pos: 7,
        coin: 0,
    }
    .encode(1);
    h.run(true, |ctx| exec_msg_buy(ctx, &mut sink, 1, &buy_don));
    assert_eq!(h.mobs[1].mob.carry[7].index, 550);
    assert_eq!(h.session_state.ext[1].donate, 90);
    assert_eq!(h.mobs[npc].mode, MOB_EMPTY);
}

#[test]
fn all_remaining_item_handler_guards_and_branches() {
    let mut h = Harness::new();
    let mut sink = TestItemSink::default();

    // State helpers: non-UTF8 emit_lossy_user + push_i negative
    let mut mobs = vec![ServerMob::default(); 2];
    let mut users = vec![UserSessionView::default(); 2];
    assert!(get_item_pointer(&mobs, &users, 0, ITEM_PLACE_CARRY, -1).is_none());
    assert!(get_item_pointer_mut(&mut mobs, &mut users, 0, ITEM_PLACE_CARRY, -1).is_none());
    assert!(get_item_pointer_mut(&mut mobs, &mut users, 0, ITEM_PLACE_EQUIP, 1).is_some());
    assert!(get_item_pointer_mut(&mut mobs, &mut users, 0, 99, 0).is_none());

    set_item_entry(&mut h.items, 412, 1000, 1, 0, (0, 0));
    set_item_entry(&mut h.items, 415, 0, 0, 0, (i16::from(EF_VOLATILE), 2));
    set_item_entry(&mut h.items, 508, 1000, 0, 0, (0, 0));
    set_item_entry(&mut h.items, 509, 1000, 0, 0, (0, 0));
    set_item_entry(&mut h.items, 600, 100_000, 0, 0, (0, 0));
    set_item_entry(&mut h.items, 601, 20_000, 0, 0, (i16::from(EF_VOLATILE), 1));
    set_item_entry(&mut h.items, 481, 10, 0, 0, (0, 0));

    // CapsuleInfo guards
    let cap = MsgStandardParmWire {
        msg_type: MSG_CAPSULE_INFO_OPCODE,
        id: 1,
        client_tick: 1,
        parm: 0,
    }
    .encode();
    h.run(false, |ctx| exec_msg_capsule_info(ctx, &mut sink, 0, &cap));
    h.run(false, |ctx| exec_msg_capsule_info(ctx, &mut sink, 1, &[0u8; 4]));
    h.mobs[1].mob.current_score.hp = 0;
    h.run(false, |ctx| exec_msg_capsule_info(ctx, &mut sink, 1, &cap));
    h.mobs[1].mob.current_score.hp = 1000;
    h.session_state.ext[1].trade_opponent_id = 2;
    h.run(false, |ctx| exec_msg_capsule_info(ctx, &mut sink, 1, &cap));
    h.session_state.ext[1].trade_opponent_id = 0;

    // DeleteItem guards + Withdraw/Deposit 2G caps
    let del = MsgDeleteItemWire {
        slot: 0,
        item_index: 412,
    }
    .encode(1, 1);
    h.run(false, |ctx| exec_msg_delete_item(ctx, &mut sink, 0, &del));
    h.run(false, |ctx| exec_msg_delete_item(ctx, &mut sink, 1, &[0u8; 4]));
    h.run(false, |ctx| {
        exec_msg_delete_item(
            ctx,
            &mut sink,
            1,
            &MsgDeleteItemWire {
                slot: -1,
                item_index: 412,
            }
            .encode(1, 1),
        );
        exec_msg_delete_item(
            ctx,
            &mut sink,
            1,
            &MsgDeleteItemWire { slot: 0, item_index: 0 }.encode(1, 1),
        );
    });
    h.users[1].mode = USER_SELCHAR;
    h.run(false, |ctx| exec_msg_delete_item(ctx, &mut sink, 1, &del));
    h.users[1].mode = USER_PLAY;
    h.session_state.ext[1].trade_opponent_id = 2;
    h.run(false, |ctx| exec_msg_delete_item(ctx, &mut sink, 1, &del));
    h.session_state.ext[1].trade_opponent_id = 0;

    let dep_huge = MsgStandardParmWire {
        msg_type: MSG_DEPOSIT_OPCODE,
        id: 1,
        client_tick: 1,
        parm: 1_500_000_000,
    }
    .encode();
    let wit_huge = MsgStandardParmWire {
        msg_type: MSG_WITHDRAW_OPCODE,
        id: 1,
        client_tick: 1,
        parm: 1_500_000_000,
    }
    .encode();
    h.mobs[1].mob.coin = 1_600_000_000;
    h.users[1].coin = 1_600_000_000;
    h.run(false, |ctx| exec_msg_deposit(ctx, &mut sink, 1, &dep_huge));
    h.run(false, |ctx| exec_msg_withdraw(ctx, &mut sink, 1, &wit_huge));
    h.users[1].coin = 100;
    h.run(false, |ctx| exec_msg_withdraw(ctx, &mut sink, 1, &wit_huge));
    h.run(false, |ctx| {
        exec_msg_deposit(ctx, &mut sink, 0, &dep_huge);
        exec_msg_deposit(ctx, &mut sink, 1, &[0u8; 4]);
        exec_msg_withdraw(ctx, &mut sink, 0, &wit_huge);
        exec_msg_withdraw(ctx, &mut sink, 1, &[0u8; 4]);
    });

    // SplitItem guards + PutoutSeal all error guards
    let spl = MsgSplitItemWire {
        slot: 0,
        item_index: 412,
        num: 1,
    }
    .encode(1, 1);
    h.run(false, |ctx| {
        exec_msg_split_item(ctx, &mut sink, 0, &spl);
        exec_msg_split_item(ctx, &mut sink, 1, &[0u8; 4]);
        exec_msg_split_item(
            ctx,
            &mut sink,
            1,
            &MsgSplitItemWire {
                slot: -1,
                item_index: 412,
                num: 1,
            }
            .encode(1, 1),
        );
        exec_msg_split_item(
            ctx,
            &mut sink,
            1,
            &MsgSplitItemWire {
                slot: 0,
                item_index: 0,
                num: 1,
            }
            .encode(1, 1),
        );
        exec_msg_split_item(
            ctx,
            &mut sink,
            1,
            &MsgSplitItemWire {
                slot: 0,
                item_index: 412,
                num: 0,
            }
            .encode(1, 1),
        );
    });
    h.session_state.ext[1].trade_opponent_id = 2;
    h.run(false, |ctx| exec_msg_split_item(ctx, &mut sink, 1, &spl));
    h.session_state.ext[1].trade_opponent_id = 0;

    let mut put = MsgPutoutSealWire {
        sour_type: ITEM_PLACE_CARRY,
        sour_pos: 0,
        dest_type: ITEM_PLACE_CARGO,
        dest_pos: 0,
        grid_x: 0,
        grid_y: 0,
        warp_id: 0,
        mob_name: [0; NAME_LENGTH],
    };
    h.run(false, |ctx| {
        exec_msg_putout_seal(ctx, &mut sink, 0, &put.encode(1, 1));
        exec_msg_putout_seal(ctx, &mut sink, 1, &[0u8; 4]);
    });
    h.users[1].mode = USER_SELCHAR;
    h.run(false, |ctx| exec_msg_putout_seal(ctx, &mut sink, 1, &put.encode(1, 1)));
    h.users[1].mode = USER_PLAY;
    h.session_state.ext[1].trade_opponent_id = 2;
    h.run(false, |ctx| exec_msg_putout_seal(ctx, &mut sink, 1, &put.encode(1, 1)));
    h.session_state.ext[1].trade_opponent_id = 0;
    h.mobs[1].mob.current_score.hp = 0;
    h.mobs[1].mob.carry[0].index = 3443;
    h.run(false, |ctx| exec_msg_putout_seal(ctx, &mut sink, 1, &put.encode(1, 1)));
    h.mobs[1].mob.current_score.hp = 1000;
    put.grid_x = 5000;
    h.run(false, |ctx| exec_msg_putout_seal(ctx, &mut sink, 1, &put.encode(1, 1)));
    put.grid_x = 0;
    put.sour_pos = 99;
    h.run(false, |ctx| exec_msg_putout_seal(ctx, &mut sink, 1, &put.encode(1, 1)));
    put.sour_pos = 0;
    h.mobs[1].mob.carry[0].index = 412;
    h.run(false, |ctx| exec_msg_putout_seal(ctx, &mut sink, 1, &put.encode(1, 1)));
    h.mobs[1].mob.carry[0].index = 3443;
    h.mobs[1].mob.carry[0].effects[0].effect = 0;
    h.run(false, |ctx| exec_msg_putout_seal(ctx, &mut sink, 1, &put.encode(1, 1)));
    h.mobs[1].mob.carry[0].effects[0].effect = 1;
    put.mob_name[..3].copy_from_slice(b"   ");
    h.run(false, |ctx| exec_msg_putout_seal(ctx, &mut sink, 1, &put.encode(1, 1)));

    // UpdateItem + DropItem guards
    h.ground[2] = GroundItem {
        mode: 1,
        pos_x: 2102,
        pos_y: 2100,
        state: STATE_LOCKED,
        item: Item {
            index: 3145,
            effects: [
                dbsrv_core::protocol::types::ItemEffect {
                    effect: EF_KEYID,
                    value: 9,
                },
                dbsrv_core::protocol::types::ItemEffect::default(),
                dbsrv_core::protocol::types::ItemEffect::default(),
            ],
        },
        ..GroundItem::default()
    };
    let upd_bad_state = MsgUpdateItemWire {
        id: 1,
        client_tick: 1,
        item_id: 10_002,
        state: 9,
        height: 1,
        dummy: 0,
    }
    .encode();
    let upd_bad_gid = MsgUpdateItemWire {
        id: 1,
        client_tick: 1,
        item_id: 10_500,
        state: 1,
        height: 1,
        dummy: 0,
    }
    .encode();
    let upd_ok = MsgUpdateItemWire {
        id: 1,
        client_tick: 1,
        item_id: 10_002,
        state: 1,
        height: 1,
        dummy: 0,
    }
    .encode();
    h.run(false, |ctx| {
        exec_msg_update_item(ctx, &mut sink, 0, &upd_ok);
        exec_msg_update_item(ctx, &mut sink, 1, &[0u8; 4]);
    });
    h.mobs[1].mob.current_score.hp = 0;
    h.run(false, |ctx| exec_msg_update_item(ctx, &mut sink, 1, &upd_ok));
    h.mobs[1].mob.current_score.hp = 1000;
    h.run(false, |ctx| {
        exec_msg_update_item(ctx, &mut sink, 1, &upd_bad_state);
        exec_msg_update_item(ctx, &mut sink, 1, &upd_bad_gid);
    });
    h.ground[2].pos_x = 100;
    h.run(false, |ctx| exec_msg_update_item(ctx, &mut sink, 1, &upd_ok)); // far gate
    h.ground[2].pos_x = 2102;
    sink.gate_ret = false;
    h.mobs[1].mob.carry.iter_mut().for_each(|i| *i = Item::empty());
    h.run(false, |ctx| exec_msg_update_item(ctx, &mut sink, 1, &upd_ok)); // NN_NO_KEY
    h.mobs[1].mob.carry[2].index = 500;
    h.mobs[1].mob.carry[2].effects[0].effect = EF_KEYID;
    h.mobs[1].mob.carry[2].effects[0].value = 9;
    h.run(true, |ctx| exec_msg_update_item(ctx, &mut sink, 1, &upd_ok)); // key unlock

    // DropItem guards (is_drop_item==0, cargo drop, medal 508, invalid sour_type, trade)
    let dr_ok = MsgDropItemWire {
        sour_type: ITEM_PLACE_CARGO,
        sour_pos: 0,
        rotate: 0,
        grid_x: 2102,
        grid_y: 2102,
        item_id: 412,
    }
    .encode(1, 1);
    h.users[1].cargo[0].index = 412;
    h.run(false, |ctx| {
        exec_msg_drop_item(ctx, &mut sink, 0, &dr_ok);
        exec_msg_drop_item(ctx, &mut sink, 1, &[0u8; 4]);
    });
    h.session_state.ext[1].trade_opponent_id = 2;
    h.run(false, |ctx| exec_msg_drop_item(ctx, &mut sink, 1, &dr_ok));
    h.session_state.ext[1].trade_opponent_id = 0;
    h.users[1].trade_mode = 1;
    h.run(false, |ctx| exec_msg_drop_item(ctx, &mut sink, 1, &dr_ok));
    h.users[1].trade_mode = 0;
    h.item_state.cfg.is_drop_item = 0;
    h.run(false, |ctx| exec_msg_drop_item(ctx, &mut sink, 1, &dr_ok));
    h.item_state.cfg.is_drop_item = 1;
    h.run(true, |ctx| {
        exec_msg_drop_item(
            ctx,
            &mut sink,
            1,
            &MsgDropItemWire {
                sour_type: ITEM_PLACE_EQUIP,
                sour_pos: 0,
                rotate: 0,
                grid_x: 2102,
                grid_y: 2102,
                item_id: 412,
            }
            .encode(1, 1),
        );
        exec_msg_drop_item(
            ctx,
            &mut sink,
            1,
            &MsgDropItemWire {
                sour_type: 99,
                sour_pos: 0,
                rotate: 0,
                grid_x: 2102,
                grid_y: 2102,
                item_id: 412,
            }
            .encode(1, 1),
        );
        exec_msg_drop_item(
            ctx,
            &mut sink,
            1,
            &MsgDropItemWire {
                sour_type: ITEM_PLACE_CARGO,
                sour_pos: -1,
                rotate: 0,
                grid_x: 2102,
                grid_y: 2102,
                item_id: 412,
            }
            .encode(1, 1),
        );
        exec_msg_drop_item(
            ctx,
            &mut sink,
            1,
            &MsgDropItemWire {
                sour_type: ITEM_PLACE_CARGO,
                sour_pos: 0,
                rotate: 0,
                grid_x: 5000,
                grid_y: 2102,
                item_id: 412,
            }
            .encode(1, 1),
        );
        exec_msg_drop_item(ctx, &mut sink, 1, &dr_ok);
    });
    h.mobs[1].mob.carry[0].index = 508;
    h.run(false, |ctx| {
        exec_msg_drop_item(
            ctx,
            &mut sink,
            1,
            &MsgDropItemWire {
                sour_type: ITEM_PLACE_CARRY,
                sour_pos: 0,
                rotate: 0,
                grid_x: 2103,
                grid_y: 2103,
                item_id: 508,
            }
            .encode(1, 1),
        )
    });

    // GetItem guards (wrong dest_type, empty ground, far, grid mismatch, coin overflow, dest occupied)
    let gt = MsgGetItemWire {
        dest_type: ITEM_PLACE_CARRY,
        dest_pos: 0,
        item_id: 10_005,
        grid_x: 2102,
        grid_y: 2101,
    }
    .encode(1, 1);
    h.run(false, |ctx| {
        exec_msg_get_item(ctx, &mut sink, 0, &gt);
        exec_msg_get_item(ctx, &mut sink, 1, &[0u8; 4]);
        exec_msg_get_item(
            ctx,
            &mut sink,
            1,
            &MsgGetItemWire {
                dest_type: ITEM_PLACE_CARGO,
                dest_pos: 0,
                item_id: 10_005,
                grid_x: 2102,
                grid_y: 2101,
            }
            .encode(1, 1),
        );
        exec_msg_get_item(
            ctx,
            &mut sink,
            1,
            &MsgGetItemWire {
                dest_type: ITEM_PLACE_CARRY,
                dest_pos: 0,
                item_id: 99,
                grid_x: 2102,
                grid_y: 2101,
            }
            .encode(1, 1),
        );
    });
    h.ground[5] = GroundItem {
        mode: 0,
        pos_x: 2102,
        pos_y: 2101,
        ..GroundItem::default()
    };
    h.run(false, |ctx| exec_msg_get_item(ctx, &mut sink, 1, &gt));
    h.ground[5].mode = 1;
    h.ground[5].item.index = 415;
    h.ground[5].item.effects[0].effect = EF_HWORDCOIN;
    h.ground[5].item.effects[0].value = 200;
    h.item_grid.set(2102, 2101, 5);
    h.mobs[1].mob.coin = 1_999_999_999;
    h.run(false, |ctx| exec_msg_get_item(ctx, &mut sink, 1, &gt)); // 2G overflow
    h.ground[5].pos_x = 100;
    h.run(false, |ctx| exec_msg_get_item(ctx, &mut sink, 1, &gt)); // far
    h.ground[5].pos_x = 2102;
    h.ground[5].item.index = 470;
    h.mobs[1].extra.mortal_quests[3] = 1;
    h.run(false, |ctx| exec_msg_get_item(ctx, &mut sink, 1, &gt)); // already done 470
    h.ground[5].item.index = 412;
    h.run(false, |ctx| {
        exec_msg_get_item(
            ctx,
            &mut sink,
            1,
            &MsgGetItemWire {
                dest_type: ITEM_PLACE_CARRY,
                dest_pos: -1,
                item_id: 10_005,
                grid_x: 2102,
                grid_y: 2101,
            }
            .encode(1, 1),
        );
        exec_msg_get_item(ctx, &mut sink, 1, &gt); // occupied slot 0 (508)
    });

    // Sell & Buy remaining branches (guild medals, discounts, tax impostos, HT remote sell, PotionCount)
    let npc = MAX_USER + 21;
    let imp = MAX_USER + 22;
    h.mobs[npc].mode = 2;
    h.mobs[npc].mob.merchant = 1;
    h.mobs[npc].target_x = 2102;
    h.mobs[npc].target_y = 2100;
    h.mobs[npc].mob.carry[0].index = 508;
    h.mobs[npc].mob.carry[1].index = 509;
    h.mobs[npc].mob.carry[2].index = 481;
    h.mobs[npc].mob.carry[3].index = 600;
    h.mobs[imp].mode = 2;
    h.guild_imposto_id[0] = imp;
    h.guild_imposto_id[4] = imp;

    // Player setup for discounts, HT skills, guild level
    h.mobs[1].mob.coin = 500_000_000;
    h.mobs[1].mob.class = 3;
    h.mobs[1].mob.learned_skill[0] = 0x1000 | 0x800 | 0x200;
    h.mobs[1].mob.guild = 7;
    h.mobs[1].mob.guild_level = 3;
    h.world_state.guild_zones[0].charge_guild = 7;
    h.mobs[1].mob.carry[10].index = 600;
    h.mobs[1].mob.carry[11].index = 601;

    // Sell HT remote, volatile potion, equip slot error, blocked item 747
    h.run(false, |ctx| {
        exec_msg_sell(ctx, &mut sink, 0, &[]);
        exec_msg_sell(
            ctx,
            &mut sink,
            1,
            &MsgSellWire {
                id: 1,
                client_tick: 1,
                target_id: npc as u16,
                my_type: ITEM_PLACE_EQUIP as i16,
                my_pos: 0,
            }
            .encode(),
        );
        exec_msg_sell(
            ctx,
            &mut sink,
            1,
            &MsgSellWire {
                id: 1,
                client_tick: 1,
                target_id: npc as u16,
                my_type: ITEM_PLACE_CARRY as i16,
                my_pos: 10,
            }
            .encode(),
        );
        exec_msg_sell(
            ctx,
            &mut sink,
            1,
            &MsgSellWire {
                id: 1,
                client_tick: 1,
                target_id: npc as u16,
                my_type: ITEM_PLACE_CARRY as i16,
                my_pos: 11,
            }
            .encode(),
        );
    });

    // Buy guild medal errors (server_index==-1, guild_counter==0, guild_level==0) then successes + PotionCount delete
    h.mobs[1].mob.carry.iter_mut().for_each(|i| *i = Item::empty());
    h.world_state.server_index = -1;
    let buy508 = MsgBuyWire {
        raw_size: MSG_BUY_SIZE as u16,
        client_tick: 1,
        target_id: npc as u16,
        target_carry_pos: 0,
        my_carry_pos: 0,
        coin: 0,
    }
    .encode(1);
    let buy509 = MsgBuyWire {
        raw_size: MSG_BUY_SIZE as u16,
        client_tick: 1,
        target_id: npc as u16,
        target_carry_pos: 1,
        my_carry_pos: 1,
        coin: 0,
    }
    .encode(1);
    let buy481 = MsgBuyWire {
        raw_size: MSG_BUY_SIZE as u16,
        client_tick: 1,
        target_id: npc as u16,
        target_carry_pos: 2,
        my_carry_pos: 2,
        coin: 0,
    }
    .encode(1);
    h.run(false, |ctx| exec_msg_buy(ctx, &mut sink, 1, &buy508));
    h.world_state.server_index = 0;
    h.item_state.cfg.guild_counter = 0;
    h.run(false, |ctx| exec_msg_buy(ctx, &mut sink, 1, &buy509));
    h.item_state.cfg.guild_counter = 4095;
    h.mobs[1].mob.guild_level = 0;
    h.run(false, |ctx| exec_msg_buy(ctx, &mut sink, 1, &buy508));
    h.mobs[1].mob.guild_level = 3;
    h.item_state.cfg.potion_count = 0;
    h.run(false, |ctx| {
        exec_msg_buy(ctx, &mut sink, 1, &buy508);
        exec_msg_buy(ctx, &mut sink, 1, &buy509);
        exec_msg_buy(ctx, &mut sink, 1, &buy481);
    });
    assert_eq!(h.mobs[npc].mode, MOB_EMPTY);
}

#[test]
fn sell_and_buy_remaining_guards_for_full_coverage() {
    let mut h = Harness::new();
    let mut sink = TestItemSink::default();

    set_item_entry(&mut h.items, 412, 1000, 1, 0, (0, 0));
    set_item_entry(&mut h.items, 550, 100, 0, 0, (EF_DONATE as i16, 10));
    set_item_entry(&mut h.items, 602, 24_000, 0, 0, (0, 0));

    let npc = MAX_USER + 25;
    h.mobs[npc].mode = 2;
    h.mobs[npc].mob.merchant = 1;
    h.mobs[npc].target_x = 2102;
    h.mobs[npc].target_y = 2100;
    h.mobs[npc].mob.carry[0].index = 550;
    h.mobs[npc].mob.carry[1].index = 412;
    h.mobs[npc].generate_index = 9001;
    h.mob_merc[25].generate_index = 9001;

    // Buy guards: hp==0, trade_mode, trade_opponent, out of range, out of view, empty npc slot
    h.mobs[1].mob.current_score.hp = 0;
    let b_ok = MsgBuyWire {
        raw_size: MSG_BUY_SIZE as u16,
        client_tick: 1,
        target_id: npc as u16,
        target_carry_pos: 1,
        my_carry_pos: 0,
        coin: 0,
    }
    .encode(1);
    h.run(false, |ctx| exec_msg_buy(ctx, &mut sink, 1, &b_ok));
    h.mobs[1].mob.current_score.hp = 1000;
    h.users[1].trade_mode = 1;
    h.run(false, |ctx| exec_msg_buy(ctx, &mut sink, 1, &b_ok));
    h.users[1].trade_mode = 0;
    h.session_state.ext[1].trade_opponent_id = 2;
    h.run(false, |ctx| exec_msg_buy(ctx, &mut sink, 1, &b_ok));
    h.session_state.ext[1].trade_opponent_id = 0;
    h.run(false, |ctx| {
        exec_msg_buy(
            ctx,
            &mut sink,
            1,
            &MsgBuyWire {
                raw_size: MSG_BUY_SIZE as u16,
                client_tick: 1,
                target_id: 5,
                target_carry_pos: 1,
                my_carry_pos: 0,
                coin: 0,
            }
            .encode(1),
        );
        exec_msg_buy(
            ctx,
            &mut sink,
            1,
            &MsgBuyWire {
                raw_size: MSG_BUY_SIZE as u16,
                client_tick: 1,
                target_id: npc as u16,
                target_carry_pos: 5,
                my_carry_pos: 0,
                coin: 0,
            }
            .encode(1),
        );
    });
    h.mobs[npc].target_x = 100;
    h.run(false, |ctx| exec_msg_buy(ctx, &mut sink, 1, &b_ok)); // !in_view
    h.mobs[npc].target_x = 2102;

    // Donate insufficient (triggers send_lang_fmt) + donate occupied + out-of-stock + in-stock decrement
    let b_don = MsgBuyWire {
        raw_size: MSG_BUY_SIZE as u16,
        client_tick: 1,
        target_id: npc as u16,
        target_carry_pos: 0,
        my_carry_pos: 0,
        coin: 0,
    }
    .encode(1);
    h.session_state.ext[1].donate = 1;
    h.run(false, |ctx| exec_msg_buy(ctx, &mut sink, 1, &b_don));
    h.session_state.ext[1].donate = 100;
    h.mobs[1].mob.carry[0].index = 412;
    h.run(false, |ctx| exec_msg_buy(ctx, &mut sink, 1, &b_don)); // donate occupied
    h.run(false, |ctx| exec_msg_buy(ctx, &mut sink, 1, &b_ok)); // normal occupied
    h.mobs[1].mob.carry[0] = Item::empty();
    h.run(true, |ctx| exec_msg_buy(ctx, &mut sink, 1, &b_ok)); // NN_NOSTOCK
    h.mob_merc[25].stock[1] = 2;
    h.mob_merc[25].max_stock[1] = 5;
    h.run(true, |ctx| exec_msg_buy(ctx, &mut sink, 1, &b_ok)); // stock decrements

    // Sell guards: hp==0, trade_opp, cargo trade_mode, bad cargo/carry slots, blocked 747, non-HT range/merchant/view, empty slot, 24000 price branch, 2G coin clamp
    let s_ok = MsgSellWire {
        id: 1,
        client_tick: 1,
        target_id: npc as u16,
        my_type: ITEM_PLACE_CARRY as i16,
        my_pos: 2,
    }
    .encode();
    h.mobs[1].mob.current_score.hp = 0;
    h.run(false, |ctx| exec_msg_sell(ctx, &mut sink, 1, &s_ok));
    h.mobs[1].mob.current_score.hp = 1000;
    h.session_state.ext[1].trade_opponent_id = 2;
    h.run(false, |ctx| exec_msg_sell(ctx, &mut sink, 1, &s_ok));
    h.session_state.ext[1].trade_opponent_id = 0;
    h.users[1].trade_mode = 1;
    h.run(false, |ctx| {
        exec_msg_sell(
            ctx,
            &mut sink,
            1,
            &MsgSellWire {
                id: 1,
                client_tick: 1,
                target_id: npc as u16,
                my_type: ITEM_PLACE_CARGO as i16,
                my_pos: 0,
            }
            .encode(),
        )
    });
    h.users[1].trade_mode = 0;
    h.run(false, |ctx| {
        exec_msg_sell(
            ctx,
            &mut sink,
            1,
            &MsgSellWire {
                id: 1,
                client_tick: 1,
                target_id: npc as u16,
                my_type: ITEM_PLACE_CARGO as i16,
                my_pos: -1,
            }
            .encode(),
        );
        exec_msg_sell(
            ctx,
            &mut sink,
            1,
            &MsgSellWire {
                id: 1,
                client_tick: 1,
                target_id: npc as u16,
                my_type: ITEM_PLACE_CARRY as i16,
                my_pos: -1,
            }
            .encode(),
        );
        exec_msg_sell(
            ctx,
            &mut sink,
            1,
            &MsgSellWire {
                id: 1,
                client_tick: 1,
                target_id: npc as u16,
                my_type: 99,
                my_pos: 0,
            }
            .encode(),
        );
    });
    h.mobs[1].mob.carry[2].index = 747;
    h.run(false, |ctx| exec_msg_sell(ctx, &mut sink, 1, &s_ok)); // blocked 747
    h.mobs[1].mob.carry[2] = Item::empty();
    h.run(false, |ctx| {
        exec_msg_sell(
            ctx,
            &mut sink,
            1,
            &MsgSellWire {
                id: 1,
                client_tick: 1,
                target_id: 5,
                my_type: ITEM_PLACE_CARRY as i16,
                my_pos: 2,
            }
            .encode(),
        );
        exec_msg_sell(ctx, &mut sink, 1, &s_ok); // empty carry slot
        exec_msg_sell(
            ctx,
            &mut sink,
            1,
            &MsgSellWire {
                id: 1,
                client_tick: 1,
                target_id: npc as u16,
                my_type: ITEM_PLACE_CARGO as i16,
                my_pos: 1,
            }
            .encode(),
        ); // empty cargo slot
    });
    h.mobs[npc].mob.merchant = 19;
    h.mobs[1].mob.carry[2].index = 602;
    h.run(false, |ctx| exec_msg_sell(ctx, &mut sink, 1, &s_ok)); // non-merchant
    h.mobs[npc].mob.merchant = 1;
    h.mobs[npc].target_x = 100;
    h.run(false, |ctx| exec_msg_sell(ctx, &mut sink, 1, &s_ok)); // !in_view
    h.mobs[npc].target_x = 2102;
    h.mobs[1].mob.coin = 1_999_999_999;
    h.run(false, |ctx| exec_msg_sell(ctx, &mut sink, 1, &s_ok)); // 6000 price branch + 2G coin clamp
    assert_eq!(h.mobs[1].mob.coin, 2_000_000_000);
}

#[test]
fn real_game_tree_workload_slice15_scalar_equals_soa() {
    let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/linux/game-tree");
    let data = Slice15GameData::load_game_tree(&tree).expect("game-tree Slice15 load");
    let (d_sc, c_sc) = run_workload_slice15(&data, 3, 1, false);
    let (d_so, c_so) = run_workload_slice15(&data, 3, 1, true);
    assert_eq!(d_sc, d_so, "Scalar vs SoA Slice15 per-seed digests must match");
    assert_eq!(c_sc, c_so, "Scalar vs SoA Slice15 combined digest must match");
}
