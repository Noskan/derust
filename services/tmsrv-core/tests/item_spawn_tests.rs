//! Integration tests for TMSrv Slice 9 (`ItemSpawnSystem.cpp`, `LevelItem.txt`, `GetEmptyItem`).

use std::path::Path;

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::CLASS_MASTER_SCELESTIAL;
use dbsrv_core::protocol::types::{Item, ItemEffect};
use tmsrv_core::dispatch::{BroadcastSoA, DispatchSink, DispatchWorld};
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::items::stack::get_item_amount;
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::systems::item_bonus::{set_item_bonus, set_item_bonus2};
use tmsrv_core::systems::item_combine::{
    combine_items, combine_treasure_map, do_item_level, render_weapon_table_html, set_circlet_sub_god,
};
use tmsrv_core::systems::item_spawn::{
    create_item, create_treasure_box, get_empty_item, get_empty_item_scalar, process_decay_item, put_item,
    sync_ground_soa, update_world_item,
};
use tmsrv_core::systems::item_spawn_soa::{
    GroundItemSoA, ItemSpawnContext, ItemSpawnSink, ItemSpawnState, for_each_decay_segment,
};
use tmsrv_core::tables::effects::{EF_AC, EF_AMOUNT, EF_DAMAGE, EF_HP, EF_KEYID, EF_SANC, EF_UNIQUE};
use tmsrv_core::tables::item_list::{ItemList, StaticEffect};
use tmsrv_core::tables::item_spawn_tables::{
    EF_GRADE0, EF_GRADE5, MAX_LEVEL_ITEM_PER_LEVEL, USER_SELCHAR, parse_level_item_bytes, read_level_item_file,
};
use tmsrv_core::tables::{
    MAX_CARGO, MAX_CARRY, MAX_GUILDZONE, MAX_ITEM, MAX_SERVER, MAX_USER, MOB_USER, STATE_CLOSED, STATE_OPEN, USER_PLAY,
};
use tmsrv_core::workload_slice9::{Slice9GameData, run_workload_slice9};
use tmsrv_core::world::grid::{ItemGrid, MobGrid};
use tmsrv_core::world::terrain::HeightMap;

#[derive(Default)]
struct RecordingSink {
    packets: Vec<(usize, Vec<u8>)>,
    db_packets: Vec<Vec<u8>>,
    logs: Vec<(String, String, u32)>,
    saves: Vec<(usize, i32)>,
}

impl DispatchSink for RecordingSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], _flush: bool) -> bool {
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

impl ItemSpawnSink for RecordingSink {
    fn on_save_user(&mut self, conn: usize, export: i32) {
        self.saves.push((conn, export));
    }
    fn on_db_send_packet(&mut self, pkt: &[u8]) {
        self.db_packets.push(pkt.to_vec());
    }
    fn on_user_log(&mut self, msg: &str, user_tag: &str, ip: u32) {
        self.logs.push((msg.to_string(), user_tag.to_string(), ip));
    }
}

fn mk(index: i16, e0: u8, v0: u8) -> Item {
    Item::new(
        index,
        [
            ItemEffect { effect: e0, value: v0 },
            ItemEffect::default(),
            ItemEffect::default(),
        ],
    )
}

struct TestRig {
    mobs: Vec<ServerMob>,
    users: Vec<UserSessionView>,
    ground_items: Vec<GroundItem>,
    mob_grid: MobGrid,
    item_grid: ItemGrid,
    heights: HeightMap,
    item_list: ItemList,
    lang: LanguageTable,
    guild_names: GuildNameTable,
    rejects: TmRejects,
    guild_zones: [(i32, i32, i32); MAX_GUILDZONE],
    charged_guild_list: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    guild_war: Vec<u16>,
    guild_ally: Vec<u16>,
    level_items: tmsrv_core::tables::item_spawn_tables::LevelItemTable,
    state: ItemSpawnState,
    item_soa: Option<GroundItemSoA>,
    broadcast_soa: Option<BroadcastSoA>,
    rng: W2Rng,
}

impl TestRig {
    fn new(use_soa: bool) -> Self {
        let mut item_list = ItemList::new();
        for (id, pos, unique, req_lvl) in [
            (62usize, 2i16, 0i16, 10i16),
            (101, 4, 0, 20),
            (102, 8, 0, 20),
            (103, 16, 0, 20),
            (104, 32, 0, 20),
            (701, 64, 0, 40),
            (702, 64, 44, 40),
            (703, 192, 47, 40),
            (725, 128, 0, 40),
            (412, 0, 0, 0),
            (413, 0, 0, 0),
            (420, 0, 0, 0),
            (447, 0, 0, 0),
            (692, 0, 0, 0),
            (753, 0, 0, 0),
            (1727, 0, 0, 0),
        ] {
            let e = &mut item_list.entries_mut()[id];
            e.name[..4].copy_from_slice(b"Item");
            e.pos = pos;
            e.unique = unique;
            e.req_lvl = req_lvl;
        }
        // Static effects 0x2B, 0x3D, 0x4E coverage
        item_list.entries_mut()[1100].name[..4].copy_from_slice(b"Stat");
        item_list.entries_mut()[1100].effects[0] = StaticEffect { effect: 0x2B, value: 5 };
        item_list.entries_mut()[1100].compact_effects[0] = StaticEffect { effect: 0x2B, value: 5 };
        item_list.entries_mut()[1100].compact_len = 1;
        item_list.entries_mut()[1101].name[..5].copy_from_slice(b"Stat2");
        item_list.entries_mut()[1101].effects[0] = StaticEffect {
            effect: 0x3D,
            value: 10,
        };
        item_list.entries_mut()[1101].effects[1] = StaticEffect { effect: 0x4E, value: 8 };
        item_list.entries_mut()[1101].compact_effects[0] = StaticEffect {
            effect: 0x3D,
            value: 10,
        };
        item_list.entries_mut()[1101].compact_effects[1] = StaticEffect { effect: 0x4E, value: 8 };
        item_list.entries_mut()[1101].compact_len = 2;

        let mut mobs = vec![ServerMob::default(); MAX_USER];
        let mut users = vec![UserSessionView::default(); MAX_USER];
        users[1].mode = USER_PLAY;
        users[1].sock_active = true;
        users[1].ip = 0x7F00_0001;
        users[1].account_name[..4].copy_from_slice(b"acc1");
        mobs[1].mode = MOB_USER;
        mobs[1].mob.mob_name[..5].copy_from_slice(b"Hero1");
        mobs[1].target_x = 2200;
        mobs[1].target_y = 1800;

        let mut heights = HeightMap::new(0, 0, 2400, 2000);
        for y in 1790..1830 {
            let w = heights.width as usize;
            heights.cells_mut()[y * w + 2190..y * w + 2230].fill(2);
        }
        let lang = LanguageTable::from_txt_bytes(
            b"86 _NN_NoSpace\tNo space\n201 _NN_Congrats\tCongrats\n267 _NN_Map\tMap done\n272 _NN_Arrived\tArrived\n",
        );

        Self {
            mobs,
            users,
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid: MobGrid::new(0, 0, 2400, 2000),
            item_grid: ItemGrid::new(0, 0, 2400, 2000),
            heights,
            item_list,
            lang,
            guild_names: GuildNameTable::default(),
            rejects: TmRejects::default(),
            guild_zones: [(0, 0, 0); MAX_GUILDZONE],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            guild_war: vec![0; 128],
            guild_ally: vec![0; 128],
            level_items: parse_level_item_bytes(
                b"# comment\nbadline\n9 1 1 62\n0 4 10 62 43 3 0 0 0 0\n0 0 11 412 61 5 0 0 0 0\n4 4 20 101\n",
            ),
            state: ItemSpawnState::default(),
            item_soa: use_soa.then(|| GroundItemSoA::with_capacity(MAX_ITEM)),
            broadcast_soa: use_soa.then(|| BroadcastSoA::with_capacity(MAX_USER)),
            rng: W2Rng::new(42),
        }
    }

    fn run<R>(&mut self, use_soa: bool, f: impl FnOnce(&mut ItemSpawnContext<'_, '_>) -> R) -> R {
        if use_soa {
            if let Some(s) = self.item_soa.as_mut() {
                sync_ground_soa(s, &self.ground_items);
            }
            if let Some(b) = self.broadcast_soa.as_mut() {
                b.sync_from_world(&self.users, &self.mobs);
            }
        }
        let mut world = DispatchWorld {
            mobs: &mut self.mobs,
            users: &mut self.users,
            ground_items: &mut self.ground_items,
            mob_grid: &mut self.mob_grid,
            item_grid: &mut self.item_grid,
            heights: &self.heights,
            soa: if use_soa { self.broadcast_soa.as_mut() } else { None },
            item_list: &self.item_list,
            lang: &self.lang,
            guild_names: &self.guild_names,
            rejects: &mut self.rejects,
            guild_zones_tax_charge: &self.guild_zones,
            charged_guild_list: &self.charged_guild_list,
            guild_war: &self.guild_war,
            guild_ally: &self.guild_ally,
            pista4_leaders: [0; 3],
            summon_max_hp: &[],
            npc_gen_resists: &[],
            current_time: 1000,
            now_secs: 1000,
            server_index: 0,
            server_group: 0,
            br_state: 0,
            rvr_state: 0,
            castle_state: 0,
            g_torre_state: 0,
            current_weather: 0,
            newbie_event_server: 0,
        };
        let mut ctx = ItemSpawnContext {
            world: &mut world,
            level_items: &self.level_items,
            state: &mut self.state,
            item_soa: if use_soa { self.item_soa.as_mut() } else { None },
            rng: &mut self.rng,
            use_soa,
        };
        f(&mut ctx)
    }
}

#[test]
fn level_item_parser_handles_wildcards_malformed_and_missing_file() {
    let missing = read_level_item_file(Path::new("/nonexistent/LevelItem_missing_999.txt"));
    assert_eq!(missing.slots[0][0][0][0].index, 0);

    let mut raw =
        b"\xff\xfe nonutf8\n\r\n# header\n4 4 50 62 43 7\n0 1 50 101\n0 1 50 102\n0 1 50 103\n0 1 50 104\n".to_vec();
    raw.extend_from_slice(b"-1 0 10 62\n0 0 400 62\n0 0 10 99999\n");
    let tbl = parse_level_item_bytes(&raw);
    for cls_slots in &tbl.slots[..4] {
        for type_slots in &cls_slots[..4] {
            assert_eq!(type_slots[50][0].index, 62);
            assert_eq!(type_slots[50][0].effects[0].value, 7);
        }
    }
    assert_eq!(tbl.slots[0][1][50][MAX_LEVEL_ITEM_PER_LEVEL - 1].index, 103);
}

#[test]
fn set_item_bonus_and_bonus2_cover_all_positions_grades_and_clamps() {
    let rig = TestRig::new(true);
    let mut rng = W2Rng::new(777);

    // Unknown ID early return
    let mut bad = mk(9999, 0, 0);
    let d_bad = set_item_bonus(&mut bad, 50, 0, 0, &rig.item_list, &mut rng, false);
    assert_eq!(d_bad.d_level, 0);

    for use_soa in [false, true] {
        let mut r = W2Rng::new(12345);
        for id in [
            62i16, 101, 102, 103, 104, 701, 702, 703, 725, 412, 447, 692, 753, 1100, 1101,
        ] {
            for grade in 0u8..=7 {
                let mut it = if grade <= 5 {
                    mk(id, EF_GRADE0 + grade, 7)
                } else {
                    mk(id, 0, 0)
                };
                let _ = set_item_bonus(&mut it, 220, i32::from(grade % 2), 16, &rig.item_list, &mut r, use_soa);
            }
        }
        // Explicitly exercise all upgrade_sanc_by_grade branches (add2 = 3..=7) + lvdif 1..=3
        for add2 in 2u8..=7 {
            for seed in 0u32..40 {
                let mut rr = W2Rng::new(seed);
                let mut it = Item::new(
                    101,
                    [
                        ItemEffect {
                            effect: EF_GRADE5,
                            value: add2,
                        },
                        ItemEffect::default(),
                        ItemEffect::default(),
                    ],
                );
                let _ = set_item_bonus(&mut it, 250, 0, 16, &rig.item_list, &mut rr, use_soa);
            }
        }
        let mut boot = mk(104, EF_DAMAGE, 40);
        set_item_bonus2(&mut boot, &rig.item_list, &mut r, use_soa);
        for eff in &boot.effects[1..=2] {
            if eff.effect == EF_DAMAGE {
                assert!(eff.value <= 30);
            }
        }
        // Explicitly test set_item_bonus2 across nPos = 2,4,8,16,32 with SANC=0, SANC=3, SANC=6, and none
        for pos_id in [62i16, 101, 102, 103, 104] {
            for e in [(0u8, 0u8), (EF_SANC, 0), (EF_SANC, 3), (EF_SANC, 7)] {
                let mut it = mk(pos_id, e.0, e.1);
                set_item_bonus2(&mut it, &rig.item_list, &mut r, use_soa);
            }
        }
    }
    let mut invalid = mk(-5, 0, 0);
    set_item_bonus2(&mut invalid, &rig.item_list, &mut rng, false);
    assert_eq!(invalid.index, -5);
}

#[test]
fn ground_item_soa_empty_scan_decay_segments_and_update_world_item() {
    let mut soa = GroundItemSoA::with_capacity(MAX_ITEM);
    assert_eq!(soa.limit(), MAX_ITEM);
    assert_eq!(soa.find_empty_item(MAX_ITEM), 1);
    soa.sync_slot(0, &GroundItem::default());
    soa.sync_slot(MAX_ITEM, &GroundItem::default());

    let mut rig = TestRig::new(true);
    for gi in &mut rig.ground_items[1..200] {
        gi.mode = 1;
        gi.item = mk(412, 0, 0);
        gi.delay = 0;
    }
    rig.ground_items[65].mode = 2;
    rig.ground_items[66].item = mk(1727, 0, 0);
    soa.sync_from_world(&rig.ground_items);
    assert_eq!(soa.find_empty_item(MAX_ITEM), 200);
    assert_ne!(soa.masked_decay_word(1, 64, 199), 0);
    let mut decay_hits = Vec::new();
    soa.for_each_decay_in_range(1, 200, |s| decay_hits.push(s));
    assert!(!decay_hits.is_empty());
    soa.for_each_decay_in_range(200, 100, |_| panic!("invalid range"));
    soa.for_each_decay_in_range(MAX_ITEM + 1, MAX_ITEM + 5, |_| panic!("oob range"));
    for g in &mut rig.ground_items {
        g.mode = 1;
    }
    soa.sync_from_world(&rig.ground_items);
    assert_eq!(soa.find_empty_item(MAX_ITEM), 0);
    soa.reset_empty(0);
    soa.for_each_decay_in_range(1, 5, |_| panic!("empty limit"));
    assert_eq!(soa.find_empty_item(1), 0);
    soa.reset_empty(100);
    assert_eq!(soa.find_empty_item(100), 1);

    // Double-wrap near MAX_ITEM - 1
    let mut segs = Vec::new();
    let end_cnt = for_each_decay_segment(MAX_ITEM as i32 - 1, 10, MAX_ITEM, |lo, hi| segs.push((lo, hi)));
    assert_eq!(end_cnt, 11);
    assert_eq!(segs.len(), 3);

    // update_world_item + OOB + illegal grid_charge
    let mut sink = RecordingSink::default();
    let mut out_h = 0;
    assert_eq!(
        update_world_item(
            &mut [],
            &mut rig.heights,
            &rig.item_list,
            &mut sink,
            5,
            STATE_OPEN,
            &mut out_h
        ),
        0
    );
    rig.ground_items[1] = GroundItem {
        mode: 2,
        pos_x: 2205,
        pos_y: 1805,
        state: STATE_OPEN,
        grid_charge: 1,
        rotate: 0,
        item: Item::new(
            420,
            [
                ItemEffect {
                    effect: EF_KEYID,
                    value: 15,
                },
                ItemEffect::default(),
                ItemEffect::default(),
            ],
        ),
        ..GroundItem::default()
    };
    assert_eq!(
        update_world_item(
            &mut rig.ground_items,
            &mut rig.heights,
            &rig.item_list,
            &mut sink,
            1,
            STATE_CLOSED,
            &mut out_h
        ),
        1
    );
    rig.ground_items[2] = GroundItem {
        mode: 2,
        pos_x: 2205,
        pos_y: 1805,
        state: STATE_OPEN,
        grid_charge: 12,
        ..GroundItem::default()
    };
    assert_eq!(
        update_world_item(
            &mut rig.ground_items,
            &mut rig.heights,
            &rig.item_list,
            &mut sink,
            2,
            STATE_CLOSED,
            &mut out_h
        ),
        0
    );
}

#[test]
fn put_create_decay_treasure_combine_level_circlet_and_html_work() {
    let mut rig = TestRig::new(true);
    let mut sink = RecordingSink::default();

    rig.run(true, |ctx| {
        assert!(!put_item(ctx, &mut sink, 0, &mk(412, 0, 0), false));
        assert!(!create_item(ctx, &mut sink, 2200, 1800, &mk(0, 0, 0), 0, 1));
        assert!(create_item(ctx, &mut sink, 2200, 1800, &mk(412, 0, 0), 0, 2));
        assert!(create_treasure_box(
            ctx,
            &mut sink,
            2205,
            1800,
            &mk(420, 0, 0),
            1,
            STATE_CLOSED
        ));
        ctx.world.ground_items[1].delay = 0;
        ctx.world.ground_items[1].decay = 0;
        ctx.state.item_count = MAX_ITEM as i32 - 2;
        process_decay_item(ctx, &mut sink);
        assert_eq!(ctx.world.ground_items[1].mode, 0);

        // PutItem full carry error
        ctx.world.mobs[1].mob.carry[..MAX_CARRY - 4].fill(mk(101, 0, 0));
        assert!(!put_item(ctx, &mut sink, 1, &mk(101, 0, 0), false));
        assert!(!put_item(ctx, &mut sink, 1, &mk(412, 61, 10), true));

        // CombineTreasureMap empty -> partial -> full 6-piece
        ctx.world.mobs[1].mob.carry.fill(Item::empty());
        assert_eq!(combine_treasure_map(ctx, &mut sink, 1), 0);
        ctx.world.mobs[1].mob.carry[0] = mk(788, 0, 0);
        assert_eq!(combine_treasure_map(ctx, &mut sink, 1), 1);
        assert_eq!(ctx.world.mobs[1].mob.carry[0].index, 485);
        for (off, id) in [(0, 788), (1, 789), (9, 790), (10, 791), (18, 792), (19, 793)] {
            ctx.world.mobs[1].mob.carry[off] = mk(id, 0, 0);
        }
        assert_eq!(combine_treasure_map(ctx, &mut sink, 1), 1);
        assert!(!sink.db_packets.is_empty());

        // Combine stacked >10 + unstacked full carry ground drop
        ctx.world.mobs[1].mob.carry.fill(Item::empty());
        ctx.world.mobs[1].mob.carry[0] = mk(412, 61, 12);
        combine_items(ctx, &mut sink, 1, 412, 413);
        assert_eq!(ctx.world.mobs[1].mob.carry[0].effects[0].value, 2);
        ctx.world.mobs[1].mob.carry.fill(mk(101, 0, 0));
        ctx.world.mobs[1].mob.carry[..10].fill(mk(412, 0, 0));
        combine_items(ctx, &mut sink, 1, 412, 413);

        // DoItemLevel: invalid conn/class/level + no entry + build ties -> default fallback + USER_SELCHAR save
        do_item_level(ctx, &mut sink, 0);
        ctx.world.mobs[1].mob.class = 9;
        do_item_level(ctx, &mut sink, 1);
        ctx.world.mobs[1].mob.class = 0;
        ctx.world.mobs[1].mob.base_score.level = 399;
        do_item_level(ctx, &mut sink, 1);
        ctx.world.mobs[1].mob.carry.fill(Item::empty());
        ctx.world.mobs[1].mob.base_score.str_stat = 100;
        ctx.world.mobs[1].mob.base_score.int_stat = 100;
        ctx.world.mobs[1].mob.base_score.dex_stat = 200;
        ctx.world.mobs[1].mob.base_score.level = 11;
        ctx.world.users[1].cargo[..MAX_CARGO].fill(mk(400, 0, 0));
        ctx.world.users[1].mode = USER_PLAY;
        do_item_level(ctx, &mut sink, 1);
        assert_eq!(ctx.world.mobs[1].mob.carry[0].index, 412);

        ctx.world.users[1].cargo.fill(Item::empty());
        ctx.world.users[1].mode = USER_SELCHAR;
        do_item_level(ctx, &mut sink, 1);
        assert_eq!(sink.saves, vec![(1, 0)]);

        // CreateItem on occupied grid + full pool
        let occupied_x = ctx.world.ground_items[1].pos_x;
        let occupied_y = ctx.world.ground_items[1].pos_y;
        let _ = create_item(ctx, &mut sink, occupied_x, occupied_y, &mk(412, 0, 0), 0, 1);
        ctx.world.ground_items.iter_mut().for_each(|g| g.mode = 1);
        if let Some(s) = ctx.item_soa.as_deref_mut() {
            sync_ground_soa(s, ctx.world.ground_items);
        }
        assert!(!create_item(ctx, &mut sink, 2210, 1810, &mk(412, 0, 0), 0, 1));
        ctx.world.ground_items.fill(GroundItem::default());
        if let Some(s) = ctx.item_soa.as_deref_mut() {
            sync_ground_soa(s, ctx.world.ground_items);
        }

        // SetCircletSubGod non-SCELESTIAL early return + SCELESTIAL tiers
        ctx.world.mobs[1].extra.class_master = 0;
        set_circlet_sub_god(ctx, &mut sink, 1);
        ctx.world.mobs[1].extra.class_master = CLASS_MASTER_SCELESTIAL;
        ctx.world.mobs[1].mob.equip[1] = mk(62, EF_SANC, 3);
        for (lv, ac, hp) in [(120i16, 30u8, 40u8), (150, 35, 50), (180, 45, 60), (199, 50, 70)] {
            ctx.world.mobs[1].mob.base_score.level = lv;
            set_circlet_sub_god(ctx, &mut sink, 1);
            assert_eq!(ctx.world.mobs[1].mob.equip[1].effects[1].effect, EF_AC);
            assert_eq!(ctx.world.mobs[1].mob.equip[1].effects[1].value, ac);
            assert_eq!(ctx.world.mobs[1].mob.equip[1].effects[2].effect, EF_HP);
            assert_eq!(ctx.world.mobs[1].mob.equip[1].effects[2].value, hp);
        }
    });

    // Get empty item scalar vs SoA parity + full slice -> 0
    let mut full_ground = vec![GroundItem::default(); 8];
    assert_eq!(get_empty_item_scalar(&full_ground), 1);
    for g in &mut full_ground {
        g.mode = 1;
    }
    assert_eq!(get_empty_item_scalar(&full_ground), 0);
    assert_eq!(
        get_empty_item_scalar(&rig.ground_items),
        rig.run(false, |ctx| get_empty_item(ctx))
    );

    // Render HTML weapon table covering #000000, #00BF00, and #FF00FF foreground colors
    rig.item_list.entries_mut()[1102].req_lvl = 0;
    rig.item_list.entries_mut()[1102].req_str = 50;
    rig.item_list.entries_mut()[1103].req_lvl = 0;
    rig.item_list.entries_mut()[1103].req_str = 100;
    let mut grid = [[0i16; 9]; 32];
    grid[0][0] = 62;
    grid[0][1] = 412;
    grid[0][2] = 1102;
    grid[0][3] = 1103;
    let html = render_weapon_table_html(&grid, &rig.item_list);
    assert!(html.contains("#000000"));
    assert!(html.contains("#00BF00"));
    assert!(html.contains("#FF00FF"));
    assert!(html.contains("f_show(62)"));
}

#[test]
fn slice9_game_tree_smoke_parity_scalar_and_soa() {
    let tree = [
        Path::new("../../build/linux/game-tree"),
        Path::new("../build/linux/game-tree"),
        Path::new("build/linux/game-tree"),
    ]
    .into_iter()
    .find(|p| p.join("Common/itemlist.csv").exists())
    .expect("real game-tree directory missing");
    let data = Slice9GameData::load_game_tree(tree).expect("load Slice9 game tree");
    let (d_sc, c_sc) = run_workload_slice9(&data, 3, 1, false);
    let (d_so, c_so) = run_workload_slice9(&data, 3, 1, true);
    assert_eq!(d_sc, d_so);
    assert_eq!(c_sc, c_so);
}

#[test]
fn put_item_auto_stacks_all_stackable_drop_items_and_respects_unstacked_flag() {
    let mut rig = TestRig::new(true);
    let mut sink = RecordingSink::default();

    rig.run(true, |ctx| {
        ctx.world.mobs[1].mob.carry.fill(Item::empty());

        // Powders (412, 413), scraps (419, 420), mount essences (2390..=2419), and quest items (4038, 4117, 4127)
        // dropped with 3x EF_UNIQUE (59) serial bytes must auto-stack into a single slot per item ID.
        let stackable_ids = [412i16, 413, 419, 420, 2390, 2418, 2419, 4038, 4117, 4127];
        for (expected_slot, &id) in stackable_ids.iter().enumerate() {
            let drop_one = Item::new(
                id,
                [
                    ItemEffect {
                        effect: EF_UNIQUE,
                        value: 11,
                    },
                    ItemEffect {
                        effect: EF_UNIQUE,
                        value: 22,
                    },
                    ItemEffect {
                        effect: EF_UNIQUE,
                        value: 33,
                    },
                ],
            );
            assert!(put_item(ctx, &mut sink, 1, &drop_one, true));
            assert!(put_item(ctx, &mut sink, 1, &drop_one, true));
            assert!(put_item(ctx, &mut sink, 1, &drop_one, true));

            assert_eq!(ctx.world.mobs[1].mob.carry[expected_slot].index, id);
            assert_eq!(get_item_amount(&ctx.world.mobs[1].mob.carry[expected_slot]), 3);
        }
        // Only one slot per distinct stackable ID was consumed.
        assert_eq!(ctx.world.mobs[1].mob.carry[stackable_ids.len()].index, 0);

        // Overflow past 120 opens a new slot cleanly, and b_stack = false (e.g. SplitItem) never merges back.
        ctx.world.mobs[1].mob.carry.fill(Item::empty());
        ctx.world.mobs[1].mob.carry[0] = mk(419, EF_AMOUNT, 119);
        let scrap_drop = Item::new(
            419,
            [
                ItemEffect {
                    effect: EF_UNIQUE,
                    value: 99,
                },
                ItemEffect {
                    effect: EF_UNIQUE,
                    value: 88,
                },
                ItemEffect {
                    effect: EF_UNIQUE,
                    value: 77,
                },
            ],
        );
        assert!(put_item(ctx, &mut sink, 1, &scrap_drop, true));
        assert_eq!(get_item_amount(&ctx.world.mobs[1].mob.carry[0]), 120);
        assert_eq!(ctx.world.mobs[1].mob.carry[1].index, 0);

        assert!(put_item(ctx, &mut sink, 1, &scrap_drop, true));
        assert_eq!(get_item_amount(&ctx.world.mobs[1].mob.carry[0]), 120);
        assert_eq!(ctx.world.mobs[1].mob.carry[1].index, 419);

        // Verify quest item with EF_SANC (e.g. 4038 Grave_Keeper's_Candle 43.9) preserves EF_SANC while stacking.
        ctx.world.mobs[1].mob.carry.fill(Item::empty());
        let candle = mk(4038, EF_SANC, 9);
        assert!(put_item(ctx, &mut sink, 1, &candle, true));
        assert!(put_item(ctx, &mut sink, 1, &candle, true));
        assert_eq!(ctx.world.mobs[1].mob.carry[0].effects[0].effect, EF_SANC);
        assert_eq!(ctx.world.mobs[1].mob.carry[0].effects[0].value, 9);
        assert_eq!(get_item_amount(&ctx.world.mobs[1].mob.carry[0]), 2);

        // b_stack = false (used by SplitItem) must allocate a separate slot instead of re-merging.
        ctx.world.mobs[1].mob.carry.fill(Item::empty());
        ctx.world.mobs[1].mob.carry[0] = mk(419, EF_AMOUNT, 10);
        assert!(put_item(ctx, &mut sink, 1, &mk(419, EF_AMOUNT, 5), false));
        assert_eq!(ctx.world.mobs[1].mob.carry[1].index, 419);
        assert_eq!(get_item_amount(&ctx.world.mobs[1].mob.carry[1]), 5);
    });
}
