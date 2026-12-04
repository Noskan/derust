//! Comprehensive integration & parity tests for TMSrv Slice 23 (`UseItem_Mithril` + `UseItem_Extractions`).

use std::path::Path;

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::{Item, ItemEffect};
use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL};
use tmsrv_core::dispatch::{BroadcastSoA, DispatchSink};
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::items::sanc::{get_item_sanc, set_item_sanc};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::packets::use_item_wire::{
    DN_SANCREQ, MSG_DB_PUT_IN_CAPSULE_OPCODE, MsgUseItemWire, NN_CANT_EAT_MORE, NN_CANT_GET_MORE_THAN_2G,
    NN_CANT_REFINE_MORE, NN_CASH_CHARGE_OK, NN_GOD2CHARONLY, NN_MAX_BAG, NN_MOUNT_GROWTH, NN_MOUNT_NOT_MATCH,
    NN_ONLY_TO_EQUIPS, NN_REFINE_SUCCESS,
};
use tmsrv_core::systems::item_handlers_state::EF_DONATE;
use tmsrv_core::systems::session_state::{SessionContext, SessionRuntimeState, SessionSink, SessionSoA};
use tmsrv_core::systems::use_item_extractions::handle_use_item_extractions_and_specials;
use tmsrv_core::systems::use_item_gems::handle_use_item_gems_and_mithril;
use tmsrv_core::systems::use_item_soa::UseItemSoA;
use tmsrv_core::systems::use_item_state::{UseItemConfig, UseItemContext, UseItemSink, exec_msg_use_item};
use tmsrv_core::systems::world_event_state::{WorldEventContext, WorldEventSink, WorldEventState, WorldEventTime};
use tmsrv_core::tables::effects::{
    EF_AC, EF_ACADD2, EF_CRITICAL, EF_CRITICAL2, EF_DAMAGE, EF_DAMAGE2, EF_ITEMLEVEL, EF_MAGIC, EF_MAGICADD,
    EF_MOBTYPE, EF_SANC, EF_VOLATILE,
};
use tmsrv_core::tables::item_list::{ItemList, StaticEffect};
use tmsrv_core::tables::mob_killed_tables::PistaRoom;
use tmsrv_core::tables::spawn_tables::ITEM_PLACE_CARRY;
use tmsrv_core::tables::spell::SpellTable;
use tmsrv_core::tables::{
    ITEM_PLACE_EQUIP, MAX_AFFECT, MAX_GUILDZONE, MAX_ITEM, MAX_SERVER, MAX_USER, MOB_USER, USER_PLAY,
};
use tmsrv_core::workload_slice23::{Slice23GameData, run_workload_slice23};
use tmsrv_core::world::grid::MobGrid;
use tmsrv_core::world::item_grid::ItemGrid;
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

#[derive(Default)]
struct TestS23Sink {
    packets: Vec<(usize, Vec<u8>)>,
    db_packets: Vec<Vec<u8>>,
    item_logs: Vec<(String, String, u32)>,
    teleports: Vec<(usize, i32, i32)>,
    logouts: Vec<usize>,
}

impl DispatchSink for TestS23Sink {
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

impl WorldEventSink for TestS23Sink {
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
    fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
    fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
    fn on_write_challanger(&mut self) {}
    fn on_write_guild(&mut self) {}
    fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
    fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
}

impl SessionSink for TestS23Sink {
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

impl UseItemSink for TestS23Sink {
    fn on_item_log(&mut self, msg: &str, tag: &str, ip: u32) {
        self.item_logs.push((msg.to_string(), tag.to_string(), ip));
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

struct S23Harness {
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

impl S23Harness {
    fn new(use_soa: bool) -> Self {
        let mut items = ItemList::new();
        let set =
            |items: &mut ItemList, idx: usize, vol: i16, pos: i16, grade: i16, ef1: u8, v1: i16, ef2: u8, v2: i16| {
                let e = &mut items.entries_mut()[idx];
                e.name[..4].copy_from_slice(b"Test");
                e.pos = pos;
                e.unique = 41;
                e.grade = grade;
                if vol > 0 {
                    e.effects[0] = StaticEffect {
                        effect: i16::from(EF_VOLATILE),
                        value: vol,
                    };
                }
                if ef1 > 0 {
                    e.effects[1] = StaticEffect {
                        effect: i16::from(ef1),
                        value: v1,
                    };
                }
                if ef2 > 0 {
                    e.effects[2] = StaticEffect {
                        effect: i16::from(ef2),
                        value: v2,
                    };
                }
                let mut clen = 0usize;
                for se in e.effects {
                    if se.effect != 0 {
                        e.compact_effects[clen] = se;
                        clen += 1;
                    }
                }
                e.compact_len = clen as u8;
            };

        for (i, id) in [3407usize, 3408, 3417].into_iter().enumerate() {
            let _ = i;
            set(&mut items, id, 186, 0, 0, 0, 0, 0, 0);
        }
        set(&mut items, 3343, 203, 0, 0, 0, 0, 0, 0);
        for g in 0..4usize {
            set(&mut items, 3386 + g, 180 + g as i16, 0, 0, 0, 0, 0, 0);
            set(&mut items, 6060 + g, 0, 4, 5 + g as i16, EF_MOBTYPE, 1, 0, 0);
        }
        for id in 4111..=4113usize {
            set(&mut items, id, 188, 0, 0, 0, 0, 0, 0);
        }
        for id in [4010usize, 4011, 4026, 4027, 4028, 4029] {
            set(&mut items, id, 185, 0, 0, 0, 0, 0, 0);
        }
        for id in [3200usize, 3201, 3202, 3204, 3205, 3206, 3208, 3209] {
            set(&mut items, id, 242, 0, 0, 0, 0, 0, 0);
        }
        set(&mut items, 3203, 243, 0, 0, 0, 0, 0, 0);
        set(&mut items, 3207, 243, 0, 0, 0, 0, 0, 0);
        set(&mut items, 6050, 235, 0, 0, 0, 0, 0, 0);
        set(&mut items, 6051, 236, 0, 0, 0, 0, 0, 0);
        set(&mut items, 6052, 237, 0, 0, 0, 0, 0, 0);
        set(&mut items, 6053, 238, 0, 0, 0, 0, 0, 0);
        set(&mut items, 4017, 190, 0, 0, 0, 0, 0, 0);
        set(&mut items, 4022, 190, 0, 0, 0, 0, 0, 0);
        for d in 0..7usize {
            set(&mut items, 3344 + d, 94, 0, 0, 0, 0, 0, 0);
            set(&mut items, 3351 + d, 93, 0, 0, 0, 0, 0, 0);
        }
        set(&mut items, 3500, 0, 2, 6, EF_AC, 80, EF_MOBTYPE, 3);
        set(&mut items, 6064, 0, 2, 6, EF_MOBTYPE, 1, EF_ITEMLEVEL, 6);
        set(&mut items, 6065, 0, 4, 6, EF_MOBTYPE, 1, 0, 0);
        set(&mut items, 6068, 0, 32, 6, EF_MOBTYPE, 1, EF_DAMAGE, 10);
        set(&mut items, 6069, 0, 64, 6, EF_MOBTYPE, 1, EF_DAMAGE, 45);
        set(&mut items, 6070, 0, 2, 2, EF_MOBTYPE, 0, EF_ITEMLEVEL, 2);
        set(&mut items, 6074, 0, 32, 2, EF_MOBTYPE, 0, EF_ITEMLEVEL, 2);
        set(&mut items, 6054, 206, 0, 0, 0, 0, 0, 0);
        set(&mut items, 6055, 184, 0, 0, EF_DONATE, 500, 0, 0);

        let mut mobs = vec![ServerMob::default(); 8];
        let mut users = vec![UserSessionView::default(); 8];
        let mut mob_grid = MobGrid::new(0, 0, 4096, 4096);
        for c in 1..=3usize {
            users[c].mode = USER_PLAY;
            users[c].sock_active = true;
            mobs[c].mode = MOB_USER;
            mobs[c].target_x = 2100 + c as i32;
            mobs[c].target_y = 2100;
            mob_grid.set(2100 + c as i32, 2100, c as u16);
            mobs[c].mob.mob_name[..4].copy_from_slice(b"Hero");
            mobs[c].mob.base_score.level = 120;
            mobs[c].mob.base_score.hp = 2000;
            mobs[c].mob.base_score.max_hp = 2000;
            mobs[c].mob.base_score.mp = 1000;
            mobs[c].mob.base_score.max_mp = 1000;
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

        let lang_txt = format!(
            "{NN_ONLY_TO_EQUIPS} _NN_Eq\tEqOnly\n\
             {NN_CANT_REFINE_MORE} _NN_NoRef\tNoRef\n\
             {NN_REFINE_SUCCESS} _NN_RefOk\tRefOk\n\
             {NN_MOUNT_GROWTH} _NN_MGr\tMGr\n\
             {NN_MOUNT_NOT_MATCH} _NN_MNM\tMNM\n\
             {NN_CANT_GET_MORE_THAN_2G} _NN_2G\tMax2G\n\
             {NN_CANT_EAT_MORE} _NN_Eat\tEat\n\
             {NN_CASH_CHARGE_OK} _NN_Cash\tCashOk\n\
             {NN_GOD2CHARONLY} _NN_God2\tGod2\n\
             {DN_SANCREQ} _DN_Sanc\tSanc %d\n\
             {NN_MAX_BAG} _NN_Bag\tMaxBag\n"
        );

        Self {
            mobs,
            users,
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid,
            item_grid: ItemGrid::new(0, 0, 4096, 4096),
            heights: HeightMap::new(0, 0, 4096, 4096),
            items,
            lang: LanguageTable::from_txt_bytes(lang_txt.as_bytes()),
            guild_names: GuildNameTable::new(),
            rejects: TmRejects::default(),
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            ws: WorldEventState::default(),
            attr: AttributeMap::new(),
            spells: SpellTable::default(),
            session_state: SessionRuntimeState::default(),
            cfg: UseItemConfig::default(),
            rng: W2Rng::new(7),
            broadcast_soa,
            session_soa,
            use_soa: use_soa_buf,
            msg_vec: Vec::with_capacity(128),
            log_buf: [0; 512],
        }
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

    fn run_pkt(&mut self, sink: &mut TestS23Sink, conn: usize, pkt: MsgUseItemWire) {
        let raw = pkt.encode(self.ws.current_time);
        self.with_ctx(|ctx| exec_msg_use_item(ctx, sink, conn, &raw));
    }
}

fn pkt(conn: usize, dest_type: i32, dest_pos: i32, item_id: i16) -> MsgUseItemWire {
    MsgUseItemWire {
        id: conn as i16,
        sour_type: ITEM_PLACE_CARRY,
        sour_pos: 0,
        dest_type,
        dest_pos,
        grid_x: 2101,
        grid_y: 2100,
        item_id: item_id as u16,
    }
}

#[test]
fn gems_enamel_perdao_territory_silver_pvp_and_recovery_cover_all_paths() {
    for use_soa in [false, true] {
        let mut h = S23Harness::new(use_soa);
        let mut s = TestS23Sink::default();

        // Missing source / dest guards directly on sub-handlers
        let bad_src = MsgUseItemWire {
            sour_type: 9,
            sour_pos: 99,
            ..pkt(1, 0, 2, 3407)
        };
        h.with_ctx(|ctx| {
            assert!(handle_use_item_gems_and_mithril(ctx, &mut s, 1, &bad_src, 186, 1));
            assert!(handle_use_item_gems_and_mithril(ctx, &mut s, 1, &bad_src, 235, 1));
            assert!(handle_use_item_extractions_and_specials(
                ctx, &mut s, 1, &bad_src, 190, 1
            ));
        });

        // Enamel (Vol 186): missing dest, bad slot, low sanc, full 3 attrs, paint ok, remover ok
        h.mobs[1].mob.carry[0] = Item::new(3407, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, 9, 99, 3407));
        h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, 0, 3407));
        h.mobs[1].mob.equip[2] = Item::new(6065, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, 2, 3407));
        h.mobs[1].mob.equip[2].effects = [
            ItemEffect {
                effect: EF_SANC,
                value: 4,
            },
            ItemEffect { effect: 0, value: 0 },
            ItemEffect { effect: 0, value: 0 },
        ];
        h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, 2, 3407));
        assert_eq!(h.mobs[1].mob.equip[2].effects[0].effect, 116);
        h.mobs[1].mob.carry[0] = Item::new(3417, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, 2, 3417));
        assert_eq!(h.mobs[1].mob.equip[2].effects[0].effect, EF_SANC);
        h.mobs[1].mob.carry[0] = Item::new(3408, Default::default());
        h.mobs[1].mob.equip[2].effects = [ItemEffect { effect: 2, value: 5 }; 3];
        h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, 2, 3408));
        h.mobs[1].mob.carry[0] = Item::new(3417, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, 2, 3417));

        // Perdao (Vol 203)
        h.mobs[1].mob.carry[0] = Item::new(3343, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, 2, 3343));
        assert_eq!(h.mobs[1].mob.carry[63].effects[0].effect, 150);

        // Gems (Vol 180..=183)
        h.mobs[1].mob.carry[0] = Item::new(3386, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, 9, 99, 3386));
        h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, 0, 3386));
        h.mobs[1].mob.equip[2] = Item::new(6070, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, 2, 3386));
        for g in 0..4usize {
            h.mobs[1].mob.equip[2] = Item::new(6060 + ((g + 1) % 4) as i16, Default::default());
            h.mobs[1].mob.equip[2].effects[0].effect = EF_SANC;
            set_item_sanc(&mut h.mobs[1].mob.equip[2], 10 + (g % 6) as i32, 0);
            h.mobs[1].mob.carry[0] = Item::new(3386 + g as i16, Default::default());
            h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, 2, 3386 + g as i16));
            assert_eq!(h.mobs[1].mob.equip[2].index, 6060 + g as i16);
        }

        // Territorio (Vol 188)
        for (cm, id, expect_tp) in [
            (CLASS_MASTER_MORTAL, 4111, true),
            (CLASS_MASTER_ARCH, 4112, true),
            (CLASS_MASTER_MORTAL, 4113, false),
            (CLASS_MASTER_CELESTIAL, 4113, true),
            (CLASS_MASTER_CELESTIAL, 4111, false),
        ] {
            let before = s.teleports.len();
            h.mobs[1].extra.class_master = cm;
            h.mobs[1].mob.carry[0] = Item::new(id, Default::default());
            h.run_pkt(&mut s, 1, pkt(1, 0, 2, id));
            assert_eq!(s.teleports.len() > before, expect_tp);
        }

        // Silver bar (Vol 185) + 2G overflow
        for id in [4010i16, 4011, 4026, 4027, 4028, 4029] {
            h.mobs[1].mob.coin = 100;
            h.mobs[1].mob.carry[0] = Item::new(id, Default::default());
            h.run_pkt(&mut s, 1, pkt(1, 0, 2, id));
            assert!(h.mobs[1].mob.coin > 100);
        }
        h.mobs[1].mob.coin = 1_950_000_000;
        h.mobs[1].mob.carry[0] = Item::new(4010, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, 0, 2, 4010));
        assert_eq!(h.mobs[1].mob.coin, 1_950_000_000);

        // PvP jewels (Vol 242) + Recovery (Vol 243) + SoA OOB checks
        for id in [3200i16, 3201, 3202, 3204, 3205, 3206, 3208, 3209] {
            h.mobs[1].mob.carry[0] = Item::new(id, Default::default());
            h.run_pkt(&mut s, 1, pkt(1, 0, 2, id));
        }
        assert_eq!(h.mobs[1].affect[0].kind, 8);
        assert_eq!(h.mobs[1].affect[0].value, 0xFF);
        h.mobs[1].affect = [Default::default(); MAX_AFFECT];
        for a in &mut h.mobs[1].affect {
            a.kind = 2;
        }
        if let Some(es) = h.use_soa.as_mut() {
            es.sync_affects(1, &h.mobs[1].affect);
            assert!(!es.clear_recovery_affects(MAX_USER + 5, &mut h.mobs[1].affect));
        }
        h.mobs[1].mob.carry[0] = Item::new(3200, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, 0, 2, 3200));

        h.mobs[1].affect[0].kind = 10;
        h.mobs[1].affect[1].kind = 4;
        if let Some(es) = h.use_soa.as_mut() {
            es.sync_affects(1, &h.mobs[1].affect);
        }
        h.mobs[1].mob.carry[0] = Item::new(3203, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, 0, 2, 3203));
        assert_eq!(h.mobs[1].affect[0].kind, 0);
        assert_eq!(h.mobs[1].affect[1].kind, 4);
        h.mobs[1].mob.carry[0] = Item::new(3207, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, 0, 2, 3207));
    }
}

#[test]
fn mithril_bars_and_extractions_cover_all_edge_cases() {
    for use_soa in [false, true] {
        let mut h = S23Harness::new(use_soa);
        let mut s = TestS23Sink::default();

        // Mithril dest guards + Cythera guard + bounds + success/fail
        for (bar, dp, gid, eff, val) in [
            (6050i16, 2i32, 6065i16, EF_DAMAGE, 18u8),
            (6050, 6, 6069, EF_DAMAGE2, 10),
            (6051, 2, 6065, EF_MAGIC, 8),
            (6051, 6, 6069, EF_MAGICADD, 28),
            (6052, 2, 6065, EF_AC, 25),
            (6052, 2, 6065, EF_ACADD2, 25),
            (6053, 2, 6065, EF_CRITICAL, 60),
            (6053, 4, 6065, EF_CRITICAL2, 60),
        ] {
            h.mobs[1].mob.carry[0] = Item::new(bar, Default::default());
            h.run_pkt(&mut s, 1, pkt(1, 9, 99, bar));
            h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, 0, bar));
            h.mobs[1].mob.equip[2] = Item::new(3500, Default::default());
            h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, 2, bar));
            h.mobs[1].mob.equip[dp as usize] = Item::new(gid, Default::default());
            h.mobs[1].mob.equip[dp as usize].effects[0] = ItemEffect {
                effect: EF_SANC,
                value: 230,
            };
            h.mobs[1].mob.equip[dp as usize].effects[1] = ItemEffect {
                effect: eff,
                value: val,
            };
            for iter in 0..32 {
                if iter % 2 == 0 {
                    h.mobs[1].mob.equip[dp as usize].effects[1] = ItemEffect {
                        effect: eff,
                        value: val,
                    };
                }
                h.mobs[1].mob.carry[0] = Item::new(bar, Default::default());
                h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, dp, bar));
            }
        }
        // Min/max rejections on Mithril
        h.mobs[1].mob.carry[0] = Item::new(6050, Default::default());
        h.mobs[1].mob.equip[2] = Item::new(6065, Default::default());
        h.mobs[1].mob.equip[2].effects[0] = ItemEffect {
            effect: EF_SANC,
            value: 230,
        };
        h.mobs[1].mob.equip[2].effects[1] = ItemEffect {
            effect: EF_DAMAGE,
            value: 5,
        };
        h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, 2, 6050));

        // Replation (Vol 190)
        h.mobs[1].mob.carry[0] = Item::new(4017, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, 9, 99, 4017));
        h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, 2, 4017));
        h.mobs[1].mob.carry[1] = Item::new(6070, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_CARRY, 1, 4017));
        h.mobs[1].mob.carry[1] = Item::new(6074, Default::default());
        h.mobs[1].mob.carry[1].effects[0] = ItemEffect {
            effect: EF_SANC,
            value: 10,
        };
        h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_CARRY, 1, 4017));

        // Mount Catalizador (94) & Restaurador (93)
        h.mobs[1].mob.carry[0] = Item::new(3344, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, 9, 99, 3344));
        h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, 2, 3344));
        h.mobs[1].mob.equip[14] = Item::new(2333, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, 14, 3344));
        assert_eq!(h.mobs[1].mob.equip[14].index, 2363);

        h.mobs[1].mob.carry[0] = Item::new(3351, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, 9, 99, 3351));
        h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, 14, 3351)); // sValue <= 0 rejected
        h.mobs[1].mob.equip[14].effects[0].value = 1;
        h.mobs[1].mob.equip[14].effects[1].value = 25;
        h.run_pkt(&mut s, 1, pkt(1, ITEM_PLACE_EQUIP, 14, 3351));
        assert!(h.mobs[1].mob.equip[14].effects[1].value >= 26);

        // Extractions 3021..=3026 (empty eq, bad sanc, Cythera, Mortal, Arch, Bota)
        h.mobs[1].mob.equip[5] = Item::empty();
        h.mobs[1].mob.carry[0] = Item::new(3025, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, 0, 5, 3025));

        h.mobs[1].mob.equip[5] = Item::new(6068, Default::default());
        h.mobs[1].mob.equip[5].effects[0].effect = EF_SANC;
        set_item_sanc(&mut h.mobs[1].mob.equip[5], 11, 0);
        h.mobs[1].mob.carry[0] = Item {
            index: 3025,
            effects: [
                ItemEffect {
                    effect: EF_ITEMLEVEL,
                    value: 6,
                },
                ItemEffect {
                    effect: EF_DAMAGE,
                    value: 35,
                },
                ItemEffect {
                    effect: EF_AC,
                    value: 4,
                },
            ],
        };
        h.run_pkt(&mut s, 1, pkt(1, 0, 5, 3025));
        assert_eq!(h.mobs[1].mob.equip[5].effects[1].value, 13);

        // Selo das Almas (206) -> DB packet & logout
        h.mobs[1].mob.carry[0] = Item::new(6054, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, 0, 2, 6054)); // MORTAL rejected
        h.mobs[1].extra.class_master = CLASS_MASTER_SCELESTIAL;
        h.session_state.ext[1].slot = 2;
        h.run_pkt(&mut s, 1, pkt(1, 0, 2, 6054));
        assert_eq!(s.logouts, vec![1]);
        assert!(
            s.db_packets
                .iter()
                .any(|p| { i16::from_le_bytes([p[4], p[5]]) == MSG_DB_PUT_IN_CAPSULE_OPCODE })
        );

        // Bolsa do Andarilho (3467) filling 60, 61, then MAX_BAG
        for expected_idx in [60usize, 61] {
            h.mobs[1].mob.carry[0] = Item::new(3467, Default::default());
            h.run_pkt(&mut s, 1, pkt(1, 0, 2, 3467));
            assert_eq!(h.mobs[1].mob.carry[expected_idx].index, 3467);
            assert!(get_item_sanc(&h.mobs[1].mob.carry[expected_idx]) >= 0);
        }
        h.mobs[1].mob.carry[0] = Item::new(3467, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, 0, 2, 3467));

        // War Pack (Vol 184)
        let prev_donate = h.session_state.ext[1].donate;
        h.mobs[1].mob.carry[0] = Item::new(6055, Default::default());
        h.run_pkt(&mut s, 1, pkt(1, 0, 2, 6055));
        assert_eq!(h.session_state.ext[1].donate, prev_donate + 500);
    }
}

#[test]
fn workload_slice23_scalar_matches_soa_deterministically() {
    let tree = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("build/linux/game-tree");
    if !tree.exists() {
        return;
    }
    let data = Slice23GameData::load_game_tree(&tree).expect("load Slice23GameData");
    let (d_sc, c_sc) = run_workload_slice23(&data, 6, 1, false);
    let (d_so, c_so) = run_workload_slice23(&data, 6, 1, true);
    assert_eq!(d_sc, d_so);
    assert_eq!(c_sc, c_so);
}
