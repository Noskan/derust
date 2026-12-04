//! Unit & integration tests for TMSrv Slice 4 (`entities`, `combine`, `world::grid`, `world::teleport`, `packets`).

use std::path::PathBuf;

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::{Affect, Item, ItemEffect};
use tmsrv_core::combine::{
    match_combine, match_combine_agatha, match_combine_ailyn, match_combine_alquimia, match_combine_ehre,
    match_combine_odin, match_combine_shany, match_combine_tiny,
};
use tmsrv_core::entities::ai::{
    get_enemy_from_view_scalar, get_enemy_from_view_soa, select_target_from_enemy_list, set_segment,
};
use tmsrv_core::entities::movement::{get_next_pos, get_random_pos, get_target_pos, get_target_pos_distance};
use tmsrv_core::entities::processors::{battle_processor, standing_by_processor};
use tmsrv_core::entities::progression::{check_get_level, compute_mob_current_score, get_exp_apply, get_parry_rate};
use tmsrv_core::entities::{
    GroundItem, MobPosSoA, ServerMob, UserSessionView, add_enemy_list, get_cur_kill, get_empty_affect, get_guilty,
    get_hide, get_pk_point, get_tot_kill, remove_enemy_list, set_cur_kill, set_guilty, set_pk_point, set_tot_kill,
};
use tmsrv_core::loaders::settings::CompRateConfig;
use tmsrv_core::packets::attack::{build_attack_area, build_attack_one};
use tmsrv_core::packets::builders::{
    build_action, build_create_item, build_create_mob, build_create_mob_trade, encode_affects,
};
use tmsrv_core::packets::{
    MSG_ACTION_SIZE, MSG_ATTACK_ONE_SIZE, MSG_ATTACK_SIZE, MSG_CREATE_ITEM_SIZE, MSG_CREATE_MOB_SIZE,
    MSG_CREATE_MOB_TRADE_SIZE, STRUCT_DAM_SIZE,
};
use tmsrv_core::tables::effects::{
    EF_AC, EF_DAMAGE, EF_HWORDGUILD, EF_ITEMLEVEL, EF_ITEMTYPE, EF_LWORDGUILD, EF_MOBTYPE, EF_POS, EF_RESIST1, EF_SANC,
};
use tmsrv_core::tables::item_list::{ItemList, StaticEffect};
use tmsrv_core::tables::item_tables::{
    CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL, RSV_HIDE,
};
use tmsrv_core::tables::spell::{Spell, SpellTable};
use tmsrv_core::tables::world_tables::NEXT_LEVEL_CELESTIAL;
use tmsrv_core::tables::{
    KEFRA_BOSS, MAX_AFFECT, MAX_COMBINE, MAX_GRIDX, MAX_GRIDY, MAX_GUILDZONE, MAX_USER, MOB_PEACE, MOB_USER,
    MSG_ACTION_OPCODE, MSG_ATTACK_ONE_OPCODE, MSG_ATTACK_OPCODE, MSG_CREATE_ITEM_OPCODE, MSG_CREATE_MOB_OPCODE,
    MSG_CREATE_MOB_TRADE_OPCODE, REF_14, REF_15, STATE_CLOSED, STATE_OPEN, USER_PLAY,
};
use tmsrv_core::workload_slice4::{Slice4GameData, run_workload_slice4};
use tmsrv_core::world::grid::{ItemGrid, MobGrid, get_attribute, in_half, in_view};
use tmsrv_core::world::teleport::{TeleportContext, get_teleport_position};
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

fn mk_item(index: i16, e0: u8, v0: u8, e1: u8, v1: u8) -> Item {
    Item {
        index,
        effects: [
            ItemEffect { effect: e0, value: v0 },
            ItemEffect { effect: e1, value: v1 },
            ItemEffect::default(),
        ],
    }
}

fn game_tree_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/linux/game-tree")
}

fn set_list_entry(list: &mut ItemList, idx: usize, unique: i16, pos: i16, extra: i16, grade: i16, effs: &[(i16, i16)]) {
    let e = &mut list.entries_mut()[idx];
    e.unique = unique;
    e.pos = pos;
    e.extra = extra;
    e.grade = grade;
    for (slot, &(effect, value)) in effs.iter().enumerate() {
        let se = StaticEffect { effect, value };
        e.effects[slot] = se;
        e.compact_effects[slot] = se;
    }
    e.compact_len = effs.len() as u8;
}

#[test]
fn combine_matchers_cover_all_recipes_and_guards() {
    let mut list = ItemList::new();
    let comp = CompRateConfig {
        anct_chance: [2, 4, 10],
        tiny_base: 15,
        ailyn_base: 10,
        agatha_base: 15,
        ..CompRateConfig::default()
    };

    // Ancient weapon/armor combine.
    set_list_entry(
        &mut list,
        810,
        45,
        64,
        1,
        5,
        &[(EF_ITEMLEVEL as i16, 4), (EF_POS as i16, 64), (EF_MOBTYPE as i16, 1)],
    );
    set_list_entry(
        &mut list,
        811,
        45,
        64,
        1,
        5,
        &[(EF_ITEMLEVEL as i16, 5), (EF_POS as i16, 64)],
    );
    set_list_entry(&mut list, 812, 45, 0, 1, 5, &[(EF_ITEMLEVEL as i16, 6)]);

    let mut arr = [Item::empty(); MAX_COMBINE];
    arr[0] = mk_item(810, EF_SANC, 9, 0, 0);
    arr[1] = mk_item(697, 0, 0, 0, 0);
    arr[2] = mk_item(811, EF_SANC, 7, 0, 0);
    arr[3] = mk_item(811, EF_SANC, 8, 0, 0);
    arr[4] = mk_item(811, EF_SANC, 9, 0, 0);
    assert_eq!(match_combine(&arr, &list, &comp), 1 + 2 + 4 + 10);

    arr[5] = mk_item(812, EF_SANC, 9, 0, 0); // pos == 0 -> 0
    assert_eq!(match_combine(&arr, &list, &comp), 0);
    arr[5] = mk_item(810, EF_SANC, 5, 0, 0); // sanc < 7 -> 0
    assert_eq!(match_combine(&arr, &list, &comp), 0);
    arr[5] = mk_item(747, 0, 0, 0, 0); // blocker item 747
    assert_eq!(match_combine(&arr, &list, &comp), 0);

    // Ehre recipes 1..=8.
    let mut ehre = [Item::empty(); MAX_COMBINE];
    ehre[0] = mk_item(697, 0, 0, 0, 0);
    ehre[1] = mk_item(697, 0, 0, 0, 0);
    ehre[2] = mk_item(810, EF_SANC, 9, 0, 0);
    assert_eq!(match_combine_ehre(&ehre), 1);
    ehre[2] = mk_item(3338, EF_SANC, 7, 0, 0);
    assert_eq!(match_combine_ehre(&ehre), 5);
    ehre = [
        mk_item(5110, 0, 0, 0, 0),
        mk_item(5133, 0, 0, 0, 0),
        mk_item(413, 61, 10, 0, 0),
        Item::empty(),
        Item::empty(),
        Item::empty(),
        Item::empty(),
        Item::empty(),
    ];
    assert_eq!(match_combine_ehre(&ehre), 2);
    ehre[0] = mk_item(661, 0, 0, 0, 0);
    ehre[1] = mk_item(663, 0, 0, 0, 0);
    ehre[2] = mk_item(633, EF_SANC, 9, 0, 0);
    assert_eq!(match_combine_ehre(&ehre), 3);
    ehre[2] = mk_item(3464, EF_SANC, 9, 0, 0);
    assert_eq!(match_combine_ehre(&ehre), 4);
    ehre = [
        mk_item(2360, 0, 0, 0, 0),
        mk_item(4195, 0, 0, 0, 0),
        Item::empty(),
        Item::empty(),
        Item::empty(),
        Item::empty(),
        Item::empty(),
        Item::empty(),
    ];
    assert_eq!(match_combine_ehre(&ehre), 6);
    ehre[1] = mk_item(4899, 0, 0, 0, 0);
    assert_eq!(match_combine_ehre(&ehre), 7);
    ehre = [
        mk_item(2441, 0, 0, 0, 0),
        mk_item(2442, 0, 0, 0, 0),
        mk_item(2444, 0, 0, 0, 0),
        Item::empty(),
        Item::empty(),
        Item::empty(),
        Item::empty(),
        Item::empty(),
    ];
    assert_eq!(match_combine_ehre(&ehre), 8);

    // Tiny & Agatha.
    set_list_entry(
        &mut list,
        1200,
        45,
        64,
        1,
        5,
        &[(EF_MOBTYPE as i16, CLASS_MASTER_ARCH), (EF_ITEMLEVEL as i16, 6)],
    );
    set_list_entry(
        &mut list,
        1201,
        48,
        64,
        1,
        6,
        &[(EF_ITEMLEVEL as i16, 6), (EF_ITEMTYPE as i16, 0)],
    );
    let mut tiny = [Item::empty(); MAX_COMBINE];
    tiny[0] = mk_item(1200, EF_SANC, 9, 0, 0);
    tiny[1] = mk_item(1201, EF_SANC, 9, 0, 0);
    tiny[2] = mk_item(811, EF_SANC, 9, 0, 0);
    assert_eq!(match_combine_tiny(&tiny, &list, &comp), 15 + 30);

    set_list_entry(
        &mut list,
        1202,
        45,
        64,
        1,
        7,
        &[(EF_ITEMLEVEL as i16, 5), (EF_ITEMTYPE as i16, CLASS_MASTER_MORTAL)],
    );
    let mut agatha = [Item::empty(); MAX_COMBINE];
    agatha[0] = mk_item(1200, EF_SANC, 9, 0, 0);
    agatha[1] = mk_item(1202, EF_SANC, 9, 0, 0);
    agatha[2..6].fill(mk_item(3140, 0, 0, 0, 0));
    assert_eq!(match_combine_agatha(&agatha, &list, &comp), 15 + 7 * 5 + 30);

    // Shany, Ailyn, Odin, Alquimia.
    let mut shany = [Item::empty(); MAX_COMBINE];
    shany[0] = mk_item(540, EF_SANC, 9, 0, 0);
    shany[1] = mk_item(541, EF_SANC, 9, 0, 0);
    shany[2] = mk_item(633, 0, 0, 0, 0);
    shany[3..7].fill(mk_item(413, 0, 0, 0, 0));
    assert_eq!(match_combine_shany(&shany), 1);

    let mut ailyn = [Item::empty(); MAX_COMBINE];
    ailyn[0] = mk_item(810, 0, 0, 0, 0);
    ailyn[1] = mk_item(810, 0, 0, 0, 0);
    ailyn[2] = mk_item(1774, 0, 0, 0, 0);
    ailyn[3..7].fill(mk_item(2441, 0, 0, 0, 0));
    assert_eq!(match_combine_ailyn(&ailyn, &list, &comp), 41);

    set_list_entry(&mut list, 1301, 41, 64, 1300, 5, &[]);
    let mut odin = [Item::empty(); MAX_COMBINE];
    odin[0] = mk_item(1300, EF_SANC, 9, 0, 0);
    odin[1] = mk_item(1301, EF_SANC, 250, 0, 0);
    odin[2] = mk_item(542, 0, 0, 0, 0);
    odin[3] = mk_item(5334, 0, 0, 0, 0);
    odin[4] = mk_item(5335, 0, 0, 0, 0);
    odin[5] = mk_item(5336, 0, 0, 0, 0);
    odin[6] = mk_item(5337, 0, 0, 0, 0);
    assert_eq!(match_combine_odin(&odin, &list), 1);

    odin[0] = mk_item(4043, 0, 0, 0, 0);
    odin[1] = mk_item(4043, 0, 0, 0, 0);
    odin[2] = mk_item(810, EF_SANC, 238, 0, 0);
    assert_eq!(match_combine_odin(&odin, &list), 2);
    assert_eq!(
        match_combine_odin(
            &[
                mk_item(413, 0, 0, 0, 0),
                mk_item(413, 0, 0, 0, 0),
                mk_item(413, 0, 0, 0, 0),
                mk_item(413, 0, 0, 0, 0),
                mk_item(413, 0, 0, 0, 0),
                mk_item(413, 0, 0, 0, 0),
                mk_item(413, 0, 0, 0, 0),
                Item::empty()
            ],
            &list
        ),
        3
    );

    let alq = [
        mk_item(615, EF_SANC, 9, 0, 0),
        mk_item(697, 0, 0, 0, 0),
        mk_item(697, 0, 0, 0, 0),
        mk_item(697, 0, 0, 0, 0),
        Item::empty(),
        Item::empty(),
        Item::empty(),
        Item::empty(),
    ];
    assert_eq!(match_combine_alquimia(&alq), 9);
    assert_eq!(match_combine_alquimia(&[mk_item(-1, 0, 0, 0, 0); MAX_COMBINE]), -1);
}

#[test]
fn mob_helpers_pk_kills_and_enemy_list_kefra_fix() {
    let mut mobs = vec![ServerMob::default(); 1050];
    let mut users = vec![UserSessionView::default(); MAX_USER];
    for u in 1..=3usize {
        users[u].mode = USER_PLAY;
        mobs[u].mode = MOB_USER;
        mobs[u].target_x = 2100 + u as i32;
        mobs[u].target_y = 2100;
    }
    mobs[3].mob.rsv = RSV_HIDE; // hidden player ignored by add_enemy_list
    mobs[1001].generate_index = KEFRA_BOSS;
    mobs[1001].target_x = 2101;
    mobs[1001].target_y = 2100;

    add_enemy_list(&mut mobs, &users, 1001, 1);
    assert_eq!(mobs[1001].enemy_list[0], 1);
    assert_eq!(mobs[1001].enemy_list[1], 2);
    add_enemy_list(&mut mobs, &users, 1002, 3);
    assert!(!mobs[1002].enemy_list.contains(&3));

    remove_enemy_list(&mut mobs[1001], 2);
    assert_eq!(mobs[1001].enemy_list[1], 0);
    remove_enemy_list(&mut mobs[1001], -1);

    mobs[1].affect[5].kind = 28;
    assert!(get_hide(&mobs, 1));
    assert!(!get_hide(&mobs, 0));
    assert_eq!(get_empty_affect(&mobs[1], 28), 5);
    assert_eq!(get_empty_affect(&mobs[1], 42), 0);
    mobs[1].affect = [Affect {
        kind: 1,
        ..Affect::default()
    }; MAX_AFFECT];
    assert_eq!(get_empty_affect(&mobs[1], 42), -1);

    // Note SetPKPoint / SetGuilty store raw carry effect indices matching GetFunc.cpp.
    set_cur_kill(&mut mobs, 1, 999);
    assert_eq!(get_cur_kill(&mobs, 1), 200);
    set_tot_kill(&mut mobs, 1, 50_000);
    assert_eq!(get_tot_kill(&mobs, 1), 32_767);
    set_pk_point(&mut mobs, 1, 200);
    assert_eq!(get_pk_point(&mobs, 1), 150);
    set_guilty(&mut mobs, 1, 100);
    assert_eq!(get_guilty(&mut mobs, 1), 50);

    // Out-of-bounds player indices safely no-op / return 0.
    assert_eq!(get_cur_kill(&mobs, MAX_USER), 0);
    assert_eq!(get_tot_kill(&mobs, 0), 0);
    assert_eq!(get_pk_point(&mobs, MAX_USER), 0);
    assert_eq!(get_guilty(&mut mobs, 0), 0);

    let mut soa = MobPosSoA::from_mobs(&mobs);
    soa.sync_range(&[], 1..=2);
    let hi = 2usize;
    soa.sync_range(&mobs, (hi + 3)..=hi);
    soa.sync_range(&mobs, 1..=2);
    assert_eq!(soa.pos_x[1], 2101);
}

#[test]
fn grid_searches_view_and_teleports() {
    let mut grid = MobGrid::new(2080, 2080, 40, 40);
    let mut hm = HeightMap::new(2080, 2080, 40, 40);
    hm.cells_mut()[0] = 127;
    grid.set(2100, 2100, 7);

    let (mut sx, mut sy) = (2100, 2100);
    let (mut ax, mut ay) = (2100, 2100);
    assert!(grid.find_empty(1, &mut sx, &mut sy, &hm));
    assert!(grid.find_empty_soa(1, &mut ax, &mut ay, &hm));
    assert_eq!((sx, sy), (ax, ay));

    // Edge coordinates trigger bounds-clipped fallback in both scalar & SoA.
    let edge_grid = MobGrid::new(0, 0, 8, 8);
    let edge_hm = HeightMap::new(0, 0, 8, 8);
    let mut g1 = edge_grid.clone();
    g1.set(0, 0, 9);
    let (mut ex1, mut ey1) = (0, 0);
    let (mut ex2, mut ey2) = (0, 0);
    assert!(g1.find_empty_great_scalar(1, &mut ex1, &mut ey1, &edge_hm));
    assert!(g1.find_empty_great_soa(1, &mut ex2, &mut ey2, &edge_hm));
    assert_eq!((ex1, ey1), (ex2, ey2));

    let (mut mx, mut my) = (MAX_GRIDX as i32 - 1, MAX_GRIDY as i32 - 1);
    assert!(!g1.find_empty_great_soa(1, &mut mx, &mut my, &edge_hm));

    let mut ig = ItemGrid::new(2090, 2090, 20, 20);
    ig.set(2100, 2100, 10_000);
    let (mut ix, mut iy) = (2100, 2100);
    assert!(ig.find_empty(&mut ix, &mut iy, &hm));
    assert!(in_view(2100, 2100, 2110, 2110));
    assert!(in_half(2100, 2100, 2105, 2105));
    let mut attr = AttributeMap::new();
    attr.set_cell(2100 >> 2, 2100 >> 2, 0x42);
    assert_eq!(get_attribute(&attr, 2100, 2100), 0x42);
    assert_eq!(get_attribute(&attr, -1, 0), 0);

    // Teleport portal coverage.
    let mut rng = W2Rng::new(42);
    let ctx_rvr = TeleportContext {
        rvr_state: 2,
        clan: 7,
        equip13_index: 3916,
        kefra_live: 1,
        kefra_ticket: 2,
    };
    let t1 = get_teleport_position(1056, 1724, ctx_rvr, &mut rng);
    assert!((1061..=1063).contains(&t1.x));
    let t2 = get_teleport_position(2364, 3892, ctx_rvr, &mut rng);
    assert!(t2.consumed_kefra_ticket && t2.new_kefra_ticket == 1);
    let t3 = get_teleport_position(2364, 3924, ctx_rvr, &mut rng);
    assert!((3250..=3252).contains(&t3.x));
    let t4 = get_teleport_position(2548, 1740, ctx_rvr, &mut rng);
    assert!((2281..=2283).contains(&t4.x));
    let t5 = get_teleport_position(2116, 2100, ctx_rvr, &mut rng);
    assert_eq!(t5.charge, 700);
    let t6 = get_teleport_position(100, 100, ctx_rvr, &mut rng);
    assert_eq!((t6.x, t6.y, t6.charge), (100, 100, 0));
}

#[test]
fn ai_processors_movement_and_progression_cover_branches() {
    let mut mobs = vec![ServerMob::default(); 1020];
    let mut users = vec![UserSessionView::default(); MAX_USER];
    users[1].mode = USER_PLAY;
    mobs[1].mode = MOB_USER;
    mobs[1].mob.current_score.hp = 500;
    mobs[1].mob.clan = 8;
    mobs[1].target_x = 2106;
    mobs[1].target_y = 2100;
    mobs[1].party_list[0] = 1;

    // Patrol & set_segment branches (0, 1, 2, 3, 4, 5 bug fix, 6).
    for rt in 0..=6 {
        mobs[1005].route_type = rt;
        mobs[1005].segment_progress = 4;
        mobs[1005].segment_direction = 0;
        mobs[1005].segment_list_x = [2100, 2103, 0, 2106, 2109];
        mobs[1005].segment_list_y = [2100; 5];
        let res = set_segment(&mut mobs, 1005);
        if rt == 5 {
            assert_eq!(res, 0);
        }
    }

    let mut grid = MobGrid::new(2080, 2080, 40, 40);
    grid.set(2106, 2100, 1);
    let hm = HeightMap::new(2080, 2080, 40, 40);
    mobs[1005].mode = MOB_PEACE;
    mobs[1005].mob.clan = 7;
    mobs[1005].target_x = 2100;
    mobs[1005].target_y = 2100;
    mobs[1005].segment_x = 2100;
    mobs[1005].segment_y = 2100;
    mobs[1005].mob.base_score.attack_run = 0x24;
    mobs[1005].mob.base_score.int_stat = 100;
    mobs[1005].mob.current_score = mobs[1005].mob.base_score;
    mobs[1005].route_type = 5;
    mobs[1005].affect[0].kind = 24;
    mobs[1005].leader = 1;
    mobs[1005].summoner = 1;

    let mut soa = MobPosSoA::from_mobs(&mobs);
    soa.sync_all(&mobs);
    let mut rng = W2Rng::new(9);
    assert_eq!(
        standing_by_processor(&mut mobs, &users, 1005, &grid, &hm, &mut rng, Some(&soa)),
        1
    );
    mobs[1005].enemy_list[0] = 1;
    let list = ItemList::new();
    let bp = battle_processor(&mut mobs, 1005, &grid, &hm, &list, &mut rng, Some(&soa));
    assert!(bp > 0);
    select_target_from_enemy_list(&mut mobs, 1005, None);
    assert_eq!(mobs[1005].current_target, 1);
    assert_eq!(get_enemy_from_view_scalar(1005, &mobs, &grid), 1);
    assert_eq!(get_enemy_from_view_soa(1005, &mobs, &soa, &grid), 1);

    // Movement helpers including face 219 immobility & battle cap.
    get_target_pos_distance(&mut mobs, 1005, 1, &grid, &hm, &mut rng, true);
    get_random_pos(&mut mobs[1005], &grid, &hm, &mut rng, false);
    get_target_pos(&mut mobs, 1005, 1, &grid, &hm, &mut rng, true);
    get_next_pos(&mut mobs, 1005, false, &grid, &hm, &mut rng, false);
    mobs[1005].mob.equip[0].index = 219;
    get_target_pos(&mut mobs, 1005, 1, &grid, &hm, &mut rng, false);
    get_next_pos(&mut mobs, 1005, true, &grid, &hm, &mut rng, true);
    assert_eq!(
        (mobs[1005].next_x, mobs[1005].next_y),
        (mobs[1005].target_x, mobs[1005].target_y)
    );

    // Progression: CheckGetLevel (Arch, Celestial, XP segments) + GetExpApply + GetParryRate.
    let mut p_list = ItemList::new();
    set_list_entry(
        &mut p_list,
        810,
        45,
        64,
        1,
        8,
        &[(EF_DAMAGE as i16, 40), (EF_RESIST1 as i16, 20)],
    );
    set_list_entry(
        &mut p_list,
        910,
        45,
        128,
        1,
        6,
        &[
            (EF_AC as i16, 28),
            (EF_HWORDGUILD as i16, 30),
            (EF_LWORDGUILD as i16, 20),
        ],
    );
    mobs[1].mob.class = 2;
    mobs[1].mob.learned_skill[0] = (1 << 17) | (1 << 19) | (1 << 28);
    mobs[1].mob.equip[6] = mk_item(810, EF_SANC, REF_14 as u8, 0, 0);
    mobs[1].mob.equip[7] = mk_item(910, EF_SANC, REF_15 as u8, 0, 0);
    mobs[1].mob.base_score.level = 10;
    mobs[1].extra.class_master = CLASS_MASTER_CELESTIAL;
    mobs[1].mob.exp = NEXT_LEVEL_CELESTIAL[11];
    compute_mob_current_score(&mut mobs[1005], 1005, &mut users, &[[10, 20, 30, 120]], &p_list, false);
    assert_eq!(
        check_get_level(&mut mobs[1], 1, &mut users, &[[10, 20, 30, 40]], &p_list, true),
        4
    );

    assert_eq!(get_exp_apply(&mobs[1].extra, 1000, 39, 100), 0); // quest gate closed
    mobs[1].extra.class_master = CLASS_MASTER_SCELESTIAL;
    assert!(get_exp_apply(&mobs[1].extra, 1000, 10, 350) > 0);
    mobs[1].mob.current_score.dex_stat = 3500;
    assert_eq!(get_parry_rate(&mobs[1].mob, 250, -5000, 0x2A0), 650);
}

#[test]
fn wire_packet_sizes_and_builders_exact() {
    let mut mobs = vec![ServerMob::default(); 1005];
    let mut users = vec![UserSessionView::default(); 5];
    users[1].auto_trade_title[..4].copy_from_slice(b"Shop");
    mobs[1].tab[..3].copy_from_slice(b"Tag");
    mobs[1].mob.mob_name[..4].copy_from_slice(b"Hero");
    mobs[1].mob.guild_level = 9;
    mobs[1].mob.current_score.hp = 1000;
    mobs[1].mob.current_score.max_hp = 1000;
    mobs[1].target_x = 2610;
    mobs[1].target_y = 1720;
    mobs[1].affect[0] = Affect {
        kind: 4,
        level: 1,
        value: 0,
        time: 3_000_000,
    };
    mobs[1].mob.equip[14] = mk_item(2365, 0, 0, 130, 0); // dead mount (hp == 0)

    let aff = encode_affects(&mobs[1].affect);
    assert_eq!(aff[0], (4 << 8) + ((2_550_000u32 & 0xFF) as u16));

    let (cm, _) = build_create_mob(&mut mobs, 1, 999, 1);
    assert_eq!(cm.equip[14], 0);
    mobs[1].mob.equip[14] = mk_item(2365, 50, 0, 30, 0); // alive mount
    let (cm_alive, _) = build_create_mob(&mut mobs, 1, 999, 1);
    assert_eq!(cm_alive.equip[14], 2365 + (3 << 12));
    assert_eq!(&cm.mob_name[..6], b"??????"); // Battle Royale anonymization
    assert_eq!(cm.encode(MSG_CREATE_MOB_OPCODE).len(), MSG_CREATE_MOB_SIZE);

    let (cmt, _) = build_create_mob_trade(&mobs, &users, 1, 999);
    assert_eq!(cmt.encode(MSG_CREATE_MOB_TRADE_OPCODE).len(), MSG_CREATE_MOB_TRADE_SIZE);
    assert_eq!(build_create_mob_trade(&mobs, &users, MAX_USER, 999).1, 0);

    let mut items = vec![GroundItem::default(); 2];
    items[0] = GroundItem {
        item: mk_item(3145, 0, 0, 0, 0),
        pos_x: 2100,
        pos_y: 2100,
        state: STATE_CLOSED,
        rotate: 2,
        ..GroundItem::default()
    };
    items[1] = GroundItem {
        item: mk_item(5700, 0, 0, 0, 0),
        pos_x: 2101,
        pos_y: 2101,
        state: STATE_OPEN,
        height: 15,
        ..GroundItem::default()
    };
    let gz = [(2, 123); MAX_GUILDZONE];
    let ci0 = build_create_item(&items, 0, &gz, 1);
    assert_eq!(ci0.encode(MSG_CREATE_ITEM_OPCODE).len(), MSG_CREATE_ITEM_SIZE);
    assert_eq!(ci0.item.effects[0].effect, 56);
    assert_eq!(
        build_create_item(&items, 1, &gz, 0).height,
        256u16.wrapping_sub(204) as u8
    );

    let act = build_action(&mobs[1], 1, 2110, 2115, 999);
    assert_eq!(act.encode(MSG_ACTION_OPCODE).len(), MSG_ACTION_SIZE);

    let mut spells = SpellTable::default();
    spells.as_mut_slice()[29] = Spell {
        instance_type: 6,
        ..Spell::default()
    };
    let mut attr = AttributeMap::new();
    attr.set_cell(2610 >> 2, 1720 >> 2, 0x40);
    mobs[1002].target_x = 2610;
    mobs[1002].target_y = 1720;
    mobs[1002].mob.current_score.damage = 300;
    mobs[1002].mob.current_score.hp = 500;
    mobs[1002].mob.current_score.max_hp = 2000;
    mobs[1002].mob.short_skill = [121, 15, 128, 29];
    mobs[1002].enemy_list[0] = 1;
    let mut rng = W2Rng::new(11);
    let ao = build_attack_one(&mut mobs, 1002, 1, 999, &spells, &attr, &mut rng);
    assert_eq!(ao.encode_one(MSG_ATTACK_ONE_OPCODE).len(), MSG_ATTACK_ONE_SIZE);
    let atk = build_attack_area(&mut mobs, 1002, 999, &spells, &attr, &mut rng);
    assert_eq!(atk.encode_area(MSG_ATTACK_OPCODE).len(), MSG_ATTACK_SIZE);
    assert_eq!(STRUCT_DAM_SIZE, 8);
}

#[test]
fn real_game_tree_workload_slice4_scalar_equals_soa() {
    let data = Slice4GameData::load_game_tree(&game_tree_path()).expect("load game-tree");
    let (d_scalar, c_scalar) = run_workload_slice4(2, 1, &data, false);
    let (d_soa, c_soa) = run_workload_slice4(2, 1, &data, true);
    assert_eq!(d_scalar, d_soa);
    assert_eq!(c_scalar, c_soa);
}

#[test]
fn coverage_boost_processors_attack_and_progression() {
    let mut mobs = vec![ServerMob::default(); 1020];
    let mut users = vec![UserSessionView::default(); MAX_USER];
    users[1].mode = USER_PLAY;
    mobs[1].mode = MOB_USER;
    mobs[1].mob.current_score.hp = 1000;
    mobs[1].mob.current_score.max_hp = 1000;
    mobs[1].mob.current_score.damage = 300;
    mobs[1].mob.guild = 77;
    mobs[1].party_list[1] = 2;
    users[2].mode = USER_PLAY;
    mobs[2].mode = MOB_USER;
    mobs[2].target_x = 2120;
    mobs[2].target_y = 2120;

    let grid = MobGrid::new(2080, 2080, 50, 50);
    let mut hm = HeightMap::new(2080, 2080, 50, 50);
    let mut rng = W2Rng::new(123);
    let list = ItemList::new();

    // standing_by_processor summon branches: leader == 0, invalid leader, non-party summoner, offline, >= 13, <= 4, non-summon face.
    mobs[1001].route_type = 5;
    mobs[1001].affect[0].kind = 24;
    mobs[1001].leader = 0;
    assert_eq!(
        standing_by_processor(&mut mobs, &users, 1001, &grid, &hm, &mut rng, None),
        0x100
    );
    mobs[1001].leader = MAX_USER as i32;
    assert_eq!(
        standing_by_processor(&mut mobs, &users, 1001, &grid, &hm, &mut rng, None),
        1
    );
    mobs[1001].leader = 1;
    mobs[1001].summoner = 0;
    assert_eq!(
        standing_by_processor(&mut mobs, &users, 1001, &grid, &hm, &mut rng, None),
        1
    );
    mobs[1001].summoner = 3; // offline / not in party
    assert_eq!(
        standing_by_processor(&mut mobs, &users, 1001, &grid, &hm, &mut rng, None),
        1
    );
    mobs[1001].summoner = 2; // via party_list[1]
    mobs[1001].target_x = 2100;
    mobs[1001].target_y = 2100;
    assert_eq!(
        standing_by_processor(&mut mobs, &users, 1001, &grid, &hm, &mut rng, None),
        2
    ); // distance >= 13
    mobs[1001].target_x = 2119;
    mobs[1001].target_y = 2120;
    assert_eq!(
        standing_by_processor(&mut mobs, &users, 1001, &grid, &hm, &mut rng, None),
        0
    ); // distance <= 4
    mobs[1001].affect[0].kind = 0;
    assert_eq!(
        standing_by_processor(&mut mobs, &users, 1001, &grid, &hm, &mut rng, None),
        1
    );

    // route_type == 6, 3, wait_sec countdown, and blocked movement -> set_segment fallback.
    mobs[1002].route_type = 6;
    mobs[1002].target_x = 2100;
    mobs[1002].segment_x = 2100;
    assert_eq!(
        standing_by_processor(&mut mobs, &users, 1002, &grid, &hm, &mut rng, None),
        0
    );

    mobs[1002].route_type = 3;
    mobs[1002].segment_progress = 4;
    mobs[1002].wait_sec = 0;
    assert_eq!(
        standing_by_processor(&mut mobs, &users, 1002, &grid, &hm, &mut rng, None),
        0x1_0000
    );
    mobs[1002].wait_sec = 10;
    assert_eq!(
        standing_by_processor(&mut mobs, &users, 1002, &grid, &hm, &mut rng, None),
        0
    );

    mobs[1002].route_type = 1;
    mobs[1002].wait_sec = 20;
    mobs[1002].mob.base_score.attack_run = 0x24;
    assert_eq!(
        standing_by_processor(&mut mobs, &users, 1002, &grid, &hm, &mut rng, None),
        0x10
    );
    mobs[1002].mob.base_score.attack_run = 0;
    assert_eq!(
        standing_by_processor(&mut mobs, &users, 1002, &grid, &hm, &mut rng, None),
        0
    );
    mobs[1002].wait_sec = 0;
    mobs[1002].segment_progress = -5;
    mobs[1002].segment_wait[0] = 6;
    assert_eq!(
        standing_by_processor(&mut mobs, &users, 1002, &grid, &hm, &mut rng, None),
        0
    );
    mobs[1002].wait_sec = 6;
    assert_eq!(
        standing_by_processor(&mut mobs, &users, 1002, &grid, &hm, &mut rng, None),
        1
    ); // triggers set_segment inside standing_by

    // battle_processor: summon owner checks, kefra range, ranged flee 256, chase, leash 0.
    mobs[1].target_x = 2100;
    mobs[1].target_y = 2100;
    mobs[2].mob.current_score.hp = 1000;
    mobs[1003].target_x = 2098;
    mobs[1003].target_y = 2098;
    mobs[1003].route_type = 5;
    mobs[1003].leader = 0;
    mobs[1003].enemy_list[0] = 1;
    assert_eq!(battle_processor(&mut mobs, 1003, &grid, &hm, &list, &mut rng, None), 32);
    mobs[1003].leader = 1;
    mobs[1003].summoner = 0;
    assert_eq!(
        battle_processor(&mut mobs, 1003, &grid, &hm, &list, &mut rng, None),
        256
    );
    mobs[1003].summoner = 3;
    assert_eq!(
        battle_processor(&mut mobs, 1003, &grid, &hm, &list, &mut rng, None),
        256
    );
    mobs[1003].summoner = 2;
    assert_eq!(battle_processor(&mut mobs, 1003, &grid, &hm, &list, &mut rng, None), 2);
    mobs[1003].route_type = 0;
    mobs[1003].generate_index = KEFRA_BOSS;
    mobs[1003].enemy_list[0] = 2;
    mobs[1003].target_x = 2118;
    mobs[1003].target_y = 2118;
    mobs[1003].segment_x = 2118;
    mobs[1003].segment_y = 2118;
    mobs[1003].mob.base_score.int_stat = 100;
    mobs[1003].mob.base_score.dex_stat = -1;
    assert_eq!(
        battle_processor(&mut mobs, 1003, &grid, &hm, &list, &mut rng, None),
        256
    );
    mobs[1003].segment_x = 2085;
    mobs[1003].mob.base_score.attack_run = 0;
    assert_eq!(battle_processor(&mut mobs, 1003, &grid, &hm, &list, &mut rng, None), 0);

    // Walled terrain & immobile movement branches + set_segment reverse / type 4.
    hm.cells_mut().fill(127);
    mobs[1003].mob.base_score.attack_run = 0x24;
    mobs[1003].mob.base_score.str_stat = 20;
    get_target_pos_distance(&mut mobs, 1003, 2, &grid, &hm, &mut rng, false);
    get_random_pos(&mut mobs[1003], &grid, &hm, &mut rng, false);
    get_target_pos(&mut mobs, 1003, 2, &grid, &hm, &mut rng, false);
    get_next_pos(&mut mobs, 1003, false, &grid, &hm, &mut rng, false);
    mobs[1003].mob.base_score.attack_run = 0;
    get_target_pos_distance(&mut mobs, 1003, 2, &grid, &hm, &mut rng, false);
    get_random_pos(&mut mobs[1003], &grid, &hm, &mut rng, false);
    get_target_pos(&mut mobs, 1003, 2, &grid, &hm, &mut rng, false);
    get_next_pos(&mut mobs, 1003, false, &grid, &hm, &mut rng, false);
    for rt in [-1, 0, 1, 2, 3, 4] {
        mobs[1003].route_type = rt;
        mobs[1003].segment_direction = 1;
        mobs[1003].segment_progress = 0;
        let _ = set_segment(&mut mobs, 1003);
    }

    // Progression: fairies 3901/3902/3904, gems 0..=3 with REF_10..REF_15, grades 5..=8, XP quarters 1..=3 & Arch/Max caps.
    let mut plist = ItemList::new();
    for (idx, grade) in [(701, 5i16), (702, 6), (703, 7), (704, 8)] {
        set_list_entry(&mut plist, idx, 45, 64, 1, grade, &[(EF_DAMAGE as i16, 10)]);
    }
    let mut u = ServerMob {
        mode: MOB_USER,
        ..ServerMob::default()
    };
    u.mob.base_score.level = 354;
    u.extra.class_master = CLASS_MASTER_ARCH;
    u.mob.exp = i64::MAX / 2;
    assert_eq!(check_get_level(&mut u, 1, &mut users, &[], &plist, false), 0); // Arch quest 355 blocked
    assert_eq!(get_exp_apply(&u.extra, 100, 354, 300), 0);
    assert_eq!(get_exp_apply(&u.extra, 100, -1, 500), 50);
    u.extra.arch_quests[2] = 1;
    assert!(get_exp_apply(&u.extra, 100, 10, 399) > 0);
    u.extra.class_master = CLASS_MASTER_MORTAL;
    u.mob.base_score.level = 10;
    for q in 1..=3 {
        let lo = tmsrv_core::tables::world_tables::NEXT_LEVEL[10];
        let hi = tmsrv_core::tables::world_tables::NEXT_LEVEL[11];
        u.mob.exp = lo + ((hi - lo) / 4) * q + 1;
        assert_eq!(check_get_level(&mut u, 1, &mut users, &[], &plist, false), q as i32);
    }
    u.mob.base_score.level = 399;
    assert_eq!(check_get_level(&mut u, 1, &mut users, &[], &plist, false), 0);
    u.mob.base_score.level = -1;
    assert_eq!(check_get_level(&mut u, 1, &mut users, &[], &plist, false), 0);
    for (idx, sanc, fairy) in [
        (701i16, 230u8, 3901i16),
        (702, 234, 3902),
        (703, 238, 3904),
        (704, 242, 3908),
    ] {
        u.mob.equip[13].index = fairy;
        u.mob.equip[6] = mk_item(idx, 116, sanc, 0, 0);
        u.mob.equip[7] = mk_item(idx, 117, 246, 0, 0);
        compute_mob_current_score(&mut u, 1, &mut users, &[], &plist, false);
    }

    // Packets: MsgAttack specializations 122..=127 & special2 3,6,7,15,23,24,27, reflect, guild match.
    let mut spells = SpellTable::default();
    spells.as_mut_slice()[10].instance_type = 4;
    let attr = AttributeMap::new();
    mobs[1004].mob.current_score.damage = 400;
    mobs[1004].target_x = 2100;
    mobs[1004].target_y = 2100;
    mobs[1].reflect_damage = 5000;
    for sp in [122u8, 123, 124, 125, 126, 127, 10] {
        for sp2 in [3u8, 6, 7, 15, 23, 24, 27] {
            mobs[1004].mob.short_skill = [sp, 10, sp, sp2];
            for s in 1..=6u32 {
                let mut r = W2Rng::new(s * 77);
                let _ = build_attack_one(&mut mobs, 1004, 1, 50, &spells, &attr, &mut r);
            }
        }
    }
    mobs[1004].mob.short_skill = [10, 10, 10, 0];
    mobs[1004].mob.guild = 77;
    mobs[1004].enemy_list[0] = 1;
    let same_guild = build_attack_area(&mut mobs, 1004, 50, &spells, &attr, &mut rng);
    assert_eq!(same_guild.dam[0].damage, 0);
}

#[test]
fn coverage_boost_combine_grids_teleports_and_packets() {
    let mut list = ItemList::new();
    let comp = CompRateConfig::default();
    set_list_entry(
        &mut list,
        810,
        45,
        64,
        1,
        6,
        &[(EF_ITEMLEVEL as i16, 4), (EF_POS as i16, 64), (EF_MOBTYPE as i16, 3)],
    );
    let mut bad = [Item::empty(); MAX_COMBINE];
    assert_eq!(match_combine(&bad, &list, &comp), 0);
    bad[0] = mk_item(810, EF_SANC, 9, 0, 0);
    bad[1] = mk_item(697, 0, 0, 0, 0);
    assert_eq!(match_combine(&bad, &list, &comp), 0); // EF_MOBTYPE == 3
    assert_eq!(match_combine_tiny(&bad, &list, &comp), 0);
    assert_eq!(match_combine_agatha(&bad, &list, &comp), 0);

    // Ailyn grades 6, 7, 8 + mismatch.
    for (grade, mat) in [(6i16, 2442i16), (7, 2443), (8, 2444)] {
        list.entries_mut()[810].grade = grade;
        let arr = [
            mk_item(810, 0, 0, 0, 0),
            mk_item(810, 0, 0, 0, 0),
            mk_item(1774, 0, 0, 0, 0),
            mk_item(mat, 0, 0, 0, 0),
            mk_item(mat, 0, 0, 0, 0),
            mk_item(mat, 0, 0, 0, 0),
            mk_item(mat, 0, 0, 0, 0),
            Item::empty(),
        ];
        assert_eq!(match_combine_ailyn(&arr, &list, &comp), 1);
        let mut bad_mat = arr;
        bad_mat[4].index = 2441;
        assert_eq!(match_combine_ailyn(&bad_mat, &list, &comp), 0);
    }

    // Odin tuple patterns & Alquimia patterns.
    for pat in [
        [5125, 5115, 5111, 5112, 5120, 5128, 5119],
        [5126, 5127, 5121, 5114, 5125, 5111, 5118],
        [5131, 5113, 5115, 5116, 5125, 5112, 5114],
        [5110, 5124, 5117, 5129, 5114, 5125, 5128],
        [5122, 5119, 5132, 5120, 5130, 5133, 5123],
        [421, 422, 423, 424, 425, 426, 427],
        [4127, 4127, 5135, 413, 413, 413, 413],
    ] {
        let items = [
            mk_item(pat[0], 0, 0, 0, 0),
            mk_item(pat[1], 0, 0, 0, 0),
            mk_item(pat[2], 0, 0, 0, 0),
            mk_item(pat[3], 0, 0, 0, 0),
            mk_item(pat[4], 0, 0, 0, 0),
            mk_item(pat[5], 0, 0, 0, 0),
            mk_item(pat[6], 0, 0, 0, 0),
            Item::empty(),
        ];
        assert!(match_combine_odin(&items, &list) >= 5);
    }
    for (p, res) in [
        ([413, 2441, 2442, 0], 0),
        ([413, 2443, 2442, 0], 1),
        ([4127, 4127, 4127, 0], 2),
        ([4127, 4127, 697, 0], 3),
        ([412, 2444, 2443, 0], 5),
        ([612, 2441, 2442, 0], 6),
        ([612, 613, 614, 615], 7),
        ([614, 2443, 2444, 0], 8),
    ] {
        let items = [
            mk_item(p[0], EF_SANC, 9, 0, 0),
            mk_item(p[1], 0, 0, 0, 0),
            mk_item(p[2], 0, 0, 0, 0),
            mk_item(p[3], 0, 0, 0, 0),
            Item::empty(),
            Item::empty(),
            Item::empty(),
            Item::empty(),
        ];
        assert_eq!(match_combine_alquimia(&items), res);
    }

    // Remaining portals + Grid OOB + MsgAction::default + Banner outside town.
    let mut rng = W2Rng::new(1);
    for (x, y) in [
        (1172, 4080),
        (1516, 3996),
        (1304, 3816),
        (2452, 1716),
        (2452, 1988),
        (3648, 3108),
    ] {
        let _ = get_teleport_position(x, y, TeleportContext::default(), &mut rng);
    }
    let tp_clan8 = get_teleport_position(
        1056,
        1724,
        TeleportContext {
            rvr_state: 2,
            clan: 8,
            ..TeleportContext::default()
        },
        &mut rng,
    );
    assert!((1237..=1239).contains(&tp_clan8.x));
    let tp_off = get_teleport_position(
        1056,
        1724,
        TeleportContext {
            rvr_state: 0,
            ..TeleportContext::default()
        },
        &mut rng,
    );
    assert!((1720..=1722).contains(&tp_off.y));

    let grid = MobGrid::new(10, 10, 10, 10);
    let hm = HeightMap::new(10, 10, 10, 10);
    assert!(grid.row_slice(10, 5, 12).is_none());
    let (mut gx, mut gy) = (-1, 0);
    assert!(!grid.find_empty(1, &mut gx, &mut gy, &hm));
    assert!(!grid.find_empty_soa(1, &mut gx, &mut gy, &hm));
    let mut ig = ItemGrid::new(0, 0, 4, 4);
    assert_eq!(ig.get(-1, 0), 0);
    assert!(!ig.find_empty(&mut gx, &mut gy, &hm));
    ig.set(0, 0, 1);
    let (mut ix, mut iy) = (0, 0);
    assert!(!ig.find_empty(&mut ix, &mut iy, &HeightMap::new(0, 0, 0, 0)));

    let out_item = [GroundItem {
        item: mk_item(3145, 0, 0, 0, 0),
        pos_x: 100,
        pos_y: 100,
        state: STATE_CLOSED,
        ..GroundItem::default()
    }];
    let bi = build_create_item(&out_item, 0, &[(3, 999); MAX_GUILDZONE], 0);
    assert_eq!(bi.item.index, 3145);
    assert_eq!(tmsrv_core::packets::MsgAction::default().route, [0; 24]);

    let mut mobs_small = vec![ServerMob::default(); 2];
    mobs_small[0].mob.clan = -1;
    let mut soa = MobPosSoA::default();
    soa.sync_all(&mobs_small);
    assert_eq!(get_enemy_from_view_scalar(0, &mobs_small, &grid), 0);
    assert_eq!(get_enemy_from_view_soa(0, &mobs_small, &soa, &grid), 0);
}
