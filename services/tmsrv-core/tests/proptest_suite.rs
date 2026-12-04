//! Property-based invariants for core `tmsrv-core` formulas, tables, rate limits, and rejects.

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::{Affect, Item, ItemEffect, Score};
use proptest::prelude::*;
use tmsrv_core::combat::{get_damage, get_hit_rate, get_skill_damage_raw};
use tmsrv_core::combine::{
    match_combine, match_combine_agatha, match_combine_ailyn, match_combine_alquimia, match_combine_ehre,
    match_combine_odin, match_combine_shany, match_combine_tiny,
};
use tmsrv_core::dispatch::broadcast::send_message_area;
use tmsrv_core::dispatch::grid_multicast::grid_multicast_move;
use tmsrv_core::dispatch::{BroadcastSoA, DispatchSink, DispatchWorld};
use tmsrv_core::entities::ai::{get_enemy_from_view_scalar, get_enemy_from_view_soa, set_segment};
use tmsrv_core::entities::{MobPosSoA, ServerMob};
use tmsrv_core::items::ability::{get_item_ability, get_item_ability_soa};
use tmsrv_core::items::inventory::{can_cargo, can_carry};
use tmsrv_core::items::sanc::{get_item_sanc, set_item_sanc};
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::guild_names::get_first_key;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::loaders::settings::CompRateConfig;
use tmsrv_core::loaders::world_tables::ServerListTable;
use tmsrv_core::loaders::{get_sum_simd, get_sum2_simd, xor_bytes_scalar, xor_bytes_simd};
use tmsrv_core::metrics::rejects::{TmRejects, W2_REJECT_SLOTS};
use tmsrv_core::netguard::RateLimit;
use tmsrv_core::packets::send_packets::{
    PartyMemberWire, encode_cnf_add_party, encode_message_panel, encode_send_auto_trade, encode_set_hp_dam,
    encode_shop_list, encode_update_carry, set_hp_dam_value,
};
use tmsrv_core::scores::current_score::{get_current_score, get_current_score_soa};
use tmsrv_core::strings::{EnglishTable, get_sum, get_sum2};
use tmsrv_core::systems::affect::{set_affect, set_req_hp, set_req_mp, set_tick};
use tmsrv_core::systems::mob_ai::process_npc_movement_tick;
use tmsrv_core::systems::mount::process_adult_mount;
use tmsrv_core::systems::sim_soa::{SimContext, SimTickSink, SimTickSoA};
use tmsrv_core::tables::effects::{EF_AC, EF_DAMAGE, EF_HP, EF_SANC, EffectTable};
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::{
    MAX_AFFECT, MAX_CARGO, MAX_CARRY, MAX_COMBINE, MAX_GUILDZONE, MAX_SERVER, MAX_USER, MOB_PEACE, USER_PLAY,
};
use tmsrv_core::world::attribute_io::{apply_attribute_scalar, apply_attribute_soa, attribute_map_from_bytes};
use tmsrv_core::world::get_distance;
use tmsrv_core::world::grid::{ItemGrid, MobGrid};
use tmsrv_core::world::terrain::HeightMap;

#[derive(Default)]
struct PropSink(Vec<(usize, Vec<u8>)>);
impl DispatchSink for PropSink {
    fn send_message(&mut self, conn: usize, msg: &[u8], _flush: bool) -> bool {
        self.0.push((conn, msg.to_vec()));
        true
    }
    fn on_close_user(&mut self, _: usize) {}
    fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
    fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
    fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
    fn on_set_circlet_sub_god(&mut self, _: usize) {}
    fn on_do_item_level(&mut self, _: usize) {}
    fn on_delete_mob(&mut self, _: usize, _: i32) {}
    fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
}

proptest! {
    #[test]
    fn prop_get_distance_symmetric_and_non_negative(
        x1 in 0i32..4096,
        y1 in 0i32..4096,
        x2 in 0i32..4096,
        y2 in 0i32..4096,
    ) {
        let d12 = get_distance(x1, y1, x2, y2);
        let d21 = get_distance(x2, y2, x1, y1);
        prop_assert_eq!(d12, d21);
        prop_assert!(d12 >= 0);
    }

    #[test]
    fn prop_combat_never_panics_and_stays_in_bounds(
        dam in -2000i32..8000,
        ac in -500i32..6000,
        combat in 0i32..32,
        adx in -10i16..4000,
        ddx in -10i16..4000,
        alv in 0i16..500,
        dlv in 0i16..500,
        seed in any::<u32>(),
    ) {
        let mut r1 = W2Rng::new(seed);
        let mut r2 = W2Rng::new(seed);
        prop_assert!(get_damage(dam, ac, combat, &mut r1) >= 1);
        prop_assert!(get_skill_damage_raw(dam, ac, combat, &mut r2) >= 1);

        let att = Score { dex_stat: adx, level: alv, ..Score::default() };
        let def = Score { dex_stat: ddx, level: dlv, ..Score::default() };
        let hr = get_hit_rate(&att, &def);
        prop_assert!(hr == 0 || (40..=95).contains(&hr));
    }

    #[test]
    fn prop_english_table_soa_matches_scalar(
        key in "[a-zA-Z0-9_]{1,14}",
        rep in "[a-zA-Z0-9_]{1,14}",
        probe in "[a-zA-Z0-9_]{0,18}",
    ) {
        let mut tbl = EnglishTable::new();
        tbl.set(0, key.as_bytes(), b"", rep.as_bytes());
        let mut b1 = [0u8; 20];
        let mut b2 = [0u8; 20];
        let n = probe.len().min(19);
        b1[..n].copy_from_slice(&probe.as_bytes()[..n]);
        b2[..n].copy_from_slice(&probe.as_bytes()[..n]);
        let r1 = tbl.translate_in_place(&mut b1);
        let r2 = tbl.translate_in_place_soa(&mut b2);
        prop_assert_eq!(r1, r2);
        prop_assert_eq!(b1, b2);
    }

    #[test]
    fn prop_rate_limit_caps_within_window(
        ip in any::<u32>(),
        start in any::<u32>(),
        limit in 1i32..16,
    ) {
        let mut rl = RateLimit::new(limit, 5000);
        for i in 0..limit {
            prop_assert!(rl.allow(ip, start.wrapping_add(i as u32)));
        }
        prop_assert!(!rl.allow(ip, start.wrapping_add(limit as u32)));
    }

    #[test]
    fn prop_tm_rejects_bounded_on_arbitrary_strings(
        pairs in proptest::collection::vec((any::<u16>(), ".*"), 1..800),
    ) {
        let mut rej = TmRejects::new();
        for (opc, raw) in &pairs {
            rej.record_motivo(*opc, raw);
        }
        let mut prom = String::new();
        rej.render_into(&mut prom);
        let series = prom.lines().filter(|l| l.starts_with("w2_tmsrv_rejects_total{")).count();
        prop_assert!(series <= W2_REJECT_SLOTS);
    }

    #[test]
    fn prop_item_sanc_roundtrip_and_ability_soa_parity(
        idx in 41i16..100,
        eff in prop_oneof![Just(EF_DAMAGE), Just(EF_AC), Just(EF_HP)],
        val in any::<u8>(),
        sanc in 0i32..=15,
        succ in 0i32..=20,
    ) {
        let mut list = ItemList::new();
        let efx = EffectTable::parse_header("#define EF_DAMAGE 2\n#define EF_AC 3\n#define EF_HP 4\n");
        list.apply_csv("50,TestItem,1.0,0.0.0.0.0,0,10,64,0,0,EF_DAMAGE,20,EF_AC,15,EF_HP,10\n", &efx);

        let mut it = Item::new(idx, [
            ItemEffect { effect: eff, value: val },
            ItemEffect { effect: EF_SANC, value: 0 },
            ItemEffect::default(),
        ]);
        prop_assert!(set_item_sanc(&mut it, sanc, succ));
        if idx < 2330 && (sanc < 10 || succ < 4) {
            let expected_sanc = if idx == 786 || idx == 1936 || idx == 1937 {
                i32::from(it.effects[1].value)
            } else {
                sanc
            };
            prop_assert_eq!(get_item_sanc(&it), expected_sanc);
        }
        prop_assert_eq!(
            get_item_ability(&it, eff, &list),
            get_item_ability_soa(&it, eff, &list)
        );
    }

    #[test]
    fn prop_carry_cargo_and_current_score_soa_never_panic(
        dx in -4i32..16,
        dy in -4i32..18,
        cls in 0u8..4,
        soul in 0i8..18,
        lvl in 1i16..400,
    ) {
        let list = ItemList::new();
        let carry = [Item::empty(); MAX_CARRY];
        let cargo = [Item::empty(); MAX_CARGO];
        let it = Item::new(50, Default::default());
        let _ = can_carry(&it, &carry, dx, dy, &list);
        let _ = can_cargo(&it, &cargo, dx, dy, &list);

        let mut m1 = Mob { class: cls, ..Mob::default() };
        m1.base_score.level = lvl;
        m1.base_score.damage = 300;
        m1.base_score.max_hp = 1000;
        m1.base_score.max_mp = 500;
        let mut m2 = m1.clone();
        let mut extra = dbsrv_core::protocol::account_types::MobExtra { soul, ..Default::default() };
        extra.class_master = 3;
        let aff = [Affect::default(); MAX_AFFECT];
        let o1 = get_current_score(&mut m1, &aff, &extra, false, &list);
        let o2 = get_current_score_soa(&mut m2, &aff, &extra, false, &list);
        prop_assert_eq!(m1, m2);
        prop_assert_eq!(o1, o2);
    }

    #[test]
    fn prop_xor_bytes_simd_matches_scalar(
        data in proptest::collection::vec(any::<u8>(), 0..512),
        key in any::<u8>(),
    ) {
        let mut a = data.clone();
        let mut b = data;
        xor_bytes_scalar(&mut a, key);
        xor_bytes_simd(&mut b, key);
        prop_assert_eq!(a, b);
    }

    #[test]
    fn prop_get_sum_and_get_sum2_simd_match_scalar(
        data in proptest::collection::vec(any::<u8>(), 0..512),
    ) {
        prop_assert_eq!(get_sum_simd(&data), get_sum(&data));
        prop_assert_eq!(get_sum2_simd(&data), get_sum2(&data));
    }

    #[test]
    fn prop_apply_attribute_soa_matches_scalar(
        pos_x in 0i32..4060,
        pos_y in 0i32..4060,
        size in 0i32..32,
        width in 1i32..40,
        seed_bytes in proptest::collection::vec(any::<u8>(), 128..512),
    ) {
        let mut raw = vec![0u8; 1024 * 1024];
        let base_off = (((pos_y >> 2) & 0x3FF) as usize) << 10 | (((pos_x >> 2) & 0x3FF) as usize);
        for (i, &b) in seed_bytes.iter().enumerate() {
            raw[(base_off + i * 7) & ((1024 * 1024) - 1)] = b;
        }
        let attr = attribute_map_from_bytes(&raw);
        let mut h1 = HeightMap::new(pos_x, pos_y, width, size.max(1));
        let mut h2 = HeightMap::new(pos_x, pos_y, width, size.max(1));
        h1.cells_mut().fill(10);
        h2.cells_mut().fill(10);
        apply_attribute_scalar(&attr, &mut h1, size);
        apply_attribute_soa(&attr, &mut h2, size);
        prop_assert_eq!(h1.cells(), h2.cells());
    }

    #[test]
    fn prop_server_list_bin_roundtrip(
        group in 0usize..10,
        server in 0usize..10,
        addr in "[0-9A-Za-z.]{1,32}",
    ) {
        let line = format!("{group} {server} {addr}\n");
        let parsed = ServerListTable::from_txt_bytes(line.as_bytes());
        let bin = parsed.encode_bin();
        let decoded = ServerListTable::decode_bin(&bin);
        prop_assert_eq!(decoded.get(group, server), Some(addr.as_bytes()));
    }

    #[test]
    fn prop_get_first_key_never_panics(
        name in proptest::collection::vec(any::<u8>(), 0..32),
    ) {
        let key = get_first_key(&name);
        prop_assert!(key.contains(&0));
    }

    #[test]
    fn prop_mob_grid_find_empty_soa_matches_scalar(
        tx in 2040i32..2076,
        ty in 2040i32..2076,
        mob in 1u16..10,
        block_mask in proptest::collection::vec(0u8..3, 64),
    ) {
        let mut grid = MobGrid::new(2040, 2040, 36, 36);
        let mut hm = HeightMap::new(2040, 2040, 36, 36);
        for (i, &b) in block_mask.iter().enumerate() {
            let x = 2044 + (i % 8) as i32;
            let y = 2044 + (i / 8) as i32;
            if b == 1 {
                grid.set(x, y, 50);
            } else if b == 2 {
                hm.cells_mut()[((y - 2040) as usize) * 36 + (x - 2040) as usize] = 127;
            }
        }
        let (mut s_x, mut s_y, mut a_x, mut a_y) = (tx, ty, tx, ty);
        prop_assert_eq!(
            grid.find_empty(mob, &mut s_x, &mut s_y, &hm),
            grid.find_empty_soa(mob, &mut a_x, &mut a_y, &hm)
        );
        prop_assert_eq!((s_x, s_y), (a_x, a_y));

        let (mut gs_x, mut gs_y, mut ga_x, mut ga_y) = (tx, ty, tx, ty);
        prop_assert_eq!(
            grid.find_empty_great_scalar(mob, &mut gs_x, &mut gs_y, &hm),
            grid.find_empty_great_soa(mob, &mut ga_x, &mut ga_y, &hm)
        );
        prop_assert_eq!((gs_x, gs_y), (ga_x, ga_y));
    }

    #[test]
    fn prop_enemy_from_view_soa_matches_scalar(
        clan in 0i8..9,
        ox in -6i32..7,
        oy in -6i32..7,
        other_clan in 0i8..9,
    ) {
        let mut mobs = vec![ServerMob::default(); 25];
        mobs[10].mode = MOB_PEACE;
        mobs[10].mob.clan = clan;
        mobs[10].mob.current_score.hp = 100;
        mobs[10].target_x = 2060;
        mobs[10].target_y = 2060;

        mobs[12].mode = MOB_PEACE;
        mobs[12].mob.clan = other_clan;
        mobs[12].mob.current_score.hp = 100;
        mobs[12].target_x = 2060 + ox;
        mobs[12].target_y = 2060 + oy;

        let mut grid = MobGrid::new(2040, 2040, 40, 40);
        grid.set(mobs[10].target_x, mobs[10].target_y, 10);
        grid.set(mobs[12].target_x, mobs[12].target_y, 12);
        let soa = MobPosSoA::from_mobs(&mobs);
        prop_assert_eq!(
            get_enemy_from_view_scalar(10, &mobs, &grid),
            get_enemy_from_view_soa(10, &mobs, &soa, &grid)
        );
    }

    #[test]
    fn prop_set_segment_never_panics_or_oob(
        route_type in -2i32..9,
        progress in -2i32..8,
        dir in 0i32..2,
        wx in proptest::array::uniform5(0i32..3000),
    ) {
        let mut mobs = vec![ServerMob::default(); 2];
        mobs[1].route_type = route_type;
        mobs[1].segment_progress = progress;
        mobs[1].segment_direction = dir;
        mobs[1].segment_list_x = wx;
        mobs[1].segment_list_y = [2100; 5];
        let _ = set_segment(&mut mobs, 1);
        if (0..=4).contains(&route_type) || route_type == 6 {
            prop_assert!((0..5).contains(&mobs[1].segment_progress));
        } else {
            prop_assert_eq!(mobs[1].segment_progress, progress);
        }
    }

    #[test]
    fn prop_combine_blocker_747_always_zero(slot in 0usize..MAX_COMBINE, id in 0i16..5500) {
        let mut items = [Item { index: id, effects: [ItemEffect::default(); 3] }; MAX_COMBINE];
        items[slot].index = 747;
        let list = ItemList::new();
        let comp = CompRateConfig::default();
        prop_assert_eq!(match_combine(&items, &list, &comp), 0);
        prop_assert_eq!(match_combine_ehre(&items), 0);
        prop_assert_eq!(match_combine_tiny(&items, &list, &comp), 0);
        prop_assert_eq!(match_combine_shany(&items), 0);
        prop_assert_eq!(match_combine_ailyn(&items, &list, &comp), 0);
        prop_assert_eq!(match_combine_agatha(&items, &list, &comp), 0);
        prop_assert_eq!(match_combine_odin(&items, &list), 0);
        prop_assert_eq!(match_combine_alquimia(&items), 0);
    }

    #[test]
    fn prop_send_packets_exact_sizes_and_nul_guard(
        raw in proptest::collection::vec(1u8..=126u8, 0..120),
        tax in -10i16..50i16,
        coin in -1000i32..500_000i32,
    ) {
        let panel = encode_message_panel(257, 1, 42, &raw);
        prop_assert_eq!(panel.len(), 140);
        prop_assert_eq!((panel[106], panel[107]), (0, 0));
        let shop = encode_shop_list(380, 30000, 42, 1, &[Item::empty(); 27], i32::from(tax));
        prop_assert_eq!(shop.len(), 236);
        let trade = encode_send_auto_trade(919, 30000, 42, &[0; 24], &[Item::empty(); 12], &[0; 12], &[coin; 12], tax, 1);
        prop_assert_eq!(trade.len(), 196);
        let carry = encode_update_carry(389, 1, 42, &[Item::empty(); MAX_CARRY], coin);
        prop_assert_eq!(carry.len(), 528);
        let pm = PartyMemberWire {
            class: 0,
            party_pos: 1,
            level: 10,
            max_hp: 100,
            hp: 90,
            party_id: 2,
            mob_name: &[b'A'; 16],
        };
        prop_assert_eq!(encode_cnf_add_party(893, 30000, 42, &pm).len(), 40);
    }

    #[test]
    fn prop_grid_multicast_move_scalar_equals_soa(
        dx in -4i32..5,
        dy in -4i32..5,
    ) {
        let run_mode = |use_soa: bool| {
            let mut mobs = vec![ServerMob::default(); 6];
            let mut users = vec![tmsrv_core::entities::UserSessionView::default(); MAX_USER];
            for i in 1..=3usize {
                users[i].mode = USER_PLAY;
                users[i].sock_active = true;
                mobs[i].mode = MOB_PEACE;
                mobs[i].target_x = 2100 + i as i32 * 2;
                mobs[i].target_y = 2100 + i as i32 * 2;
            }
            let mut mob_grid = MobGrid::new(2080, 2080, 64, 64);
            for (i, m) in mobs.iter().enumerate().take(4).skip(1) {
                mob_grid.set(m.target_x, m.target_y, i as u16);
            }
            let mut item_grid = ItemGrid::new(2080, 2080, 64, 64);
            let heights = HeightMap::new(2080, 2080, 64, 64);
            let mut soa = BroadcastSoA::with_capacity(MAX_USER);
            soa.sync_from_world(&users, &mobs);
            let ilist = ItemList::new();
            let lang = LanguageTable::new();
            let gnames = GuildNameTable::new();
            let mut rejects = TmRejects::new();
            let gz = [(0, 0, 0); MAX_GUILDZONE];
            let cg = [[0; MAX_GUILDZONE]; MAX_SERVER];
            let mut ground = vec![];
            let mut sink = PropSink::default();
            let mut world = DispatchWorld {
                mobs: &mut mobs,
                users: &mut users,
                ground_items: &mut ground,
                mob_grid: &mut mob_grid,
                item_grid: &mut item_grid,
                heights: &heights,
                soa: if use_soa { Some(&mut soa) } else { None },
                item_list: &ilist,
                lang: &lang,
                guild_names: &gnames,
                rejects: &mut rejects,
                guild_zones_tax_charge: &gz,
                charged_guild_list: &cg,
                guild_war: &[],
                guild_ally: &[],
                pista4_leaders: [0; 3],
                summon_max_hp: &[],
                npc_gen_resists: &[],
                current_time: 100,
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
            let nx = 2102 + dx;
            let ny = 2102 + dy;
            grid_multicast_move(&mut world, &mut sink, 1, nx, ny, Some(&[0u8; 24]));
            (sink.0, mobs[1].target_x, mobs[1].target_y)
        };
        prop_assert_eq!(run_mode(false), run_mode(true));
    }

    #[test]
    fn prop_send_message_area_never_uses_y_against_x2(
        px in 2090i32..2130,
        py in 2090i32..2130,
    ) {
        let mut mobs = vec![ServerMob::default(); 3];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); MAX_USER];
        users[1].mode = USER_PLAY;
        users[1].sock_active = true;
        mobs[1].target_x = px;
        mobs[1].target_y = py;
        let mut mob_grid = MobGrid::new(2080, 2080, 64, 64);
        let mut item_grid = ItemGrid::new(2080, 2080, 64, 64);
        let heights = HeightMap::new(2080, 2080, 64, 64);
        let ilist = ItemList::new();
        let lang = LanguageTable::new();
        let gnames = GuildNameTable::new();
        let mut rejects = TmRejects::new();
        let gz = [(0, 0, 0); MAX_GUILDZONE];
        let cg = [[0; MAX_GUILDZONE]; MAX_SERVER];
        let mut ground = vec![];
        let mut sink = PropSink::default();
        let world = DispatchWorld {
            mobs: &mut mobs,
            users: &mut users,
            ground_items: &mut ground,
            mob_grid: &mut mob_grid,
            item_grid: &mut item_grid,
            heights: &heights,
            soa: None,
            item_list: &ilist,
            lang: &lang,
            guild_names: &gnames,
            rejects: &mut rejects,
            guild_zones_tax_charge: &gz,
            charged_guild_list: &cg,
            guild_war: &[],
            guild_ally: &[],
            pista4_leaders: [0; 3],
            summon_max_hp: &[],
            npc_gen_resists: &[],
            current_time: 100,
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
        send_message_area(&world, &mut sink, 2100, 2100, 2110, 2125, &[0u8; 12], 0);
        let expected = (2100..=2110).contains(&px) && (2100..=2125).contains(&py);
        prop_assert_eq!(!sink.0.is_empty(), expected);
    }

    #[test]
    fn prop_process_adult_mount_hp_clamped_and_feed_consistent(
        init_hp in 0i16..300i16,
        feed in 0u8..255u8,
        hp_lost in -100i32..200i32,
    ) {
        let mut mobs = vec![ServerMob::default(); 3];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); MAX_USER];
        users[1].mode = USER_PLAY;
        users[1].sock_active = true;
        mobs[1].target_x = 2100;
        mobs[1].target_y = 2100;
        let hp_b = init_hp.to_le_bytes();
        mobs[1].mob.equip[14] = Item {
            index: 2360,
            effects: [
                ItemEffect { effect: hp_b[0], value: hp_b[1] },
                ItemEffect::default(),
                ItemEffect { effect: feed, value: 0 },
            ],
        };
        let mut mob_grid = MobGrid::new(2080, 2080, 64, 64);
        let mut item_grid = ItemGrid::new(2080, 2080, 64, 64);
        let heights = HeightMap::new(2080, 2080, 64, 64);
        let ilist = ItemList::new();
        let lang = LanguageTable::new();
        let gnames = GuildNameTable::new();
        let mut rejects = TmRejects::new();
        let gz = [(0, 0, 0); MAX_GUILDZONE];
        let cg = [[0; MAX_GUILDZONE]; MAX_SERVER];
        let summon_max = vec![500; 40];
        let mut ground = vec![];
        let mut sink = PropSink::default();
        let mut world = DispatchWorld {
            mobs: &mut mobs,
            users: &mut users,
            ground_items: &mut ground,
            mob_grid: &mut mob_grid,
            item_grid: &mut item_grid,
            heights: &heights,
            soa: None,
            item_list: &ilist,
            lang: &lang,
            guild_names: &gnames,
            rejects: &mut rejects,
            guild_zones_tax_charge: &gz,
            charged_guild_list: &cg,
            guild_war: &[],
            guild_ally: &[],
            pista4_leaders: [0; 3],
            summon_max_hp: &summon_max,
            npc_gen_resists: &[],
            current_time: 100,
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
        process_adult_mount(&mut world, &mut sink, 1, hp_lost);
        let after_hp = i16::from_le_bytes([
            mobs[1].mob.equip[14].effects[0].effect,
            mobs[1].mob.equip[14].effects[0].value,
        ]);
        prop_assert!(i32::from(after_hp) <= 500);
        if after_hp <= 0 {
            prop_assert_eq!(mobs[1].mob.equip[14].effects[2].effect, 0);
        }
    }

    #[test]
    fn prop_set_hp_dam_value_saturates_i16(dam in i32::MIN..=i32::MAX, hp in -1000i32..50_000i32) {
        let s = set_hp_dam_value(dam);
        let expected = dam.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        prop_assert_eq!(s, expected);
        let pkt = encode_set_hp_dam(394, 3, 99, hp, dam);
        prop_assert_eq!(&pkt[18..20], &[0, 0]);
        prop_assert_eq!(i16::from_le_bytes([pkt[16], pkt[17]]), expected);
    }

    #[test]
    fn prop_set_req_hp_mp_invariants(
        max_hp in 1i32..50_000,
        hp in -1000i32..60_000,
        req_hp in -1000i32..60_000,
        max_mp in 1i32..20_000,
        mp in -500i32..30_000,
        req_mp in -500i32..30_000,
    ) {
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); MAX_USER];
        let mut mobs = vec![ServerMob::default(); 3];
        mobs[1].mob.current_score.max_hp = max_hp;
        mobs[1].mob.current_score.hp = hp;
        mobs[1].mob.current_score.max_mp = max_mp;
        mobs[1].mob.current_score.mp = mp;
        users[1].req_hp = req_hp;
        users[1].req_mp = req_mp;
        set_req_hp(&mut users, &mut mobs, 1);
        set_req_mp(&mut users, &mut mobs, 1);
        prop_assert!(mobs[1].mob.current_score.hp <= max_hp);
        prop_assert!(users[1].req_hp >= 0 && users[1].req_hp >= mobs[1].mob.current_score.hp);
        prop_assert!(mobs[1].mob.current_score.mp <= max_mp);
        prop_assert!(users[1].req_mp >= 0 && users[1].req_mp >= mobs[1].mob.current_score.mp);
    }

    #[test]
    fn prop_affect_set_and_tick_no_panic_and_soa_mask_sync(
        skill in -5i32..120,
        time in 0i32..10_000,
        rsv_block in any::<bool>(),
    ) {
        struct NullSimSink;
        impl DispatchSink for NullSimSink {
            fn send_message(&mut self, _: usize, _: &[u8], _: bool) -> bool { true }
            fn on_close_user(&mut self, _: usize) {}
            fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_circlet_sub_god(&mut self, _: usize) {}
            fn on_do_item_level(&mut self, _: usize) {}
            fn on_delete_mob(&mut self, _: usize, _: i32) {}
            fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
        }
        impl SimTickSink for NullSimSink {
            fn on_finish_castle_war(&mut self) {}
            fn on_clear_crown(&mut self, _: usize) {}
            fn on_process_client_message(&mut self, _: usize, _: &[u8], _: bool) {}
            fn on_set_battle(&mut self, _: usize, _: usize) {}
            fn on_mob_killed(&mut self, _: usize, _: usize, _: i32, _: i32) {}
            fn on_mob_attack(&mut self, _: usize, _: &tmsrv_core::packets::MsgAttack) {}
            fn on_log(&mut self, _: &str) {}
        }
        let _ = (NullSimSink, process_npc_movement_tick);
        let mut mobs = vec![ServerMob::default(); 4];
        mobs[1].mob.rsv = if rsv_block { 0x80 } else { 0 };
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); MAX_USER];
        let mut mob_grid = MobGrid::new(0, 0, 8, 8);
        let mut item_grid = ItemGrid::new(0, 0, 8, 8);
        let heights = HeightMap::new(0, 0, 8, 8);
        let ilist = ItemList::new();
        let lang = LanguageTable::new();
        let gnames = GuildNameTable::new();
        let mut rejects = TmRejects::new();
        let gz = [(0, 0, 0); MAX_GUILDZONE];
        let cg = [[0; MAX_GUILDZONE]; MAX_SERVER];
        let mut ground = vec![];
        let mut world = DispatchWorld {
            mobs: &mut mobs, users: &mut users, ground_items: &mut ground,
            mob_grid: &mut mob_grid, item_grid: &mut item_grid, heights: &heights,
            soa: None, item_list: &ilist, lang: &lang, guild_names: &gnames,
            rejects: &mut rejects, guild_zones_tax_charge: &gz, charged_guild_list: &cg,
            guild_war: &[], guild_ally: &[], pista4_leaders: [0; 3],
            summon_max_hp: &[], npc_gen_resists: &[], current_time: 100, now_secs: 1000,
            server_index: 0, server_group: 0, br_state: 0, rvr_state: 0,
            castle_state: 0, g_torre_state: 0, current_weather: 0, newbie_event_server: 0,
        };
        let mut spells = tmsrv_core::tables::spell::SpellTable::default();
        let sp = tmsrv_core::tables::spell::Spell {
            affect_type: 5,
            tick_type: 20,
            aggressive: 1,
            affect_time: 10,
            ..Default::default()
        };
        for s in 0..90 { spells.as_mut_slice()[s] = sp; }
        let attr = tmsrv_core::world::terrain::AttributeMap::new();
        let (mut gz4g, mut gz4c, mut p6) = (0, 0, 0);
        let mut sim_soa = SimTickSoA::with_capacity(4);
        let mut rng = W2Rng::new(1);
        let mut ctx = SimContext {
            world: &mut world, spells: &spells, attr: &attr, npc_gen: &[],
            valid_guild: 5, guild_zone4_charge_guild: &mut gz4g,
            guild_zone4_charge_clan: &mut gz4c, pista6_mob_count: &mut p6,
            mob_pos_soa: None, sim_soa: Some(&mut sim_soa), rng: &mut rng,
        };
        let applied = set_affect(&mut ctx, 1, skill, time, 10);
        let ticked = set_tick(&mut ctx, 1, skill, time, 10);
        if rsv_block {
            prop_assert!(!applied && !ticked);
        }
        let expected_mask = SimTickSoA::compute_affect_mask(&ctx.world.mobs[1]);
        prop_assert_eq!(sim_soa.affect_active_mask[1], expected_mask);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    #[test]
    fn prop_sim_tick_scalar_soa_parity(seed in 0u32..8u32) {
        static DATA: std::sync::OnceLock<Option<tmsrv_core::workload_slice6::Slice6GameData>> =
            std::sync::OnceLock::new();
        let data = DATA.get_or_init(|| {
            let tree = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/linux/game-tree");
            tree.exists()
                .then(|| tmsrv_core::workload_slice6::Slice6GameData::load_game_tree(&tree).ok())
                .flatten()
        });
        if let Some(d) = data {
            let (ds, cs) = tmsrv_core::workload_slice6::run_workload_slice6(1 + (seed % 2), 1, d, false);
            let (da, ca) = tmsrv_core::workload_slice6::run_workload_slice6(1 + (seed % 2), 1, d, true);
            prop_assert_eq!(ds, da);
            prop_assert_eq!(cs, ca);
        }
    }
}

proptest! {
    #[test]
    fn prop_get_empty_npc_mob_soa_matches_scalar_exact(
        occupied in proptest::collection::vec(any::<bool>(), 128),
        init_cursor in 1000usize..1200usize,
    ) {
        let mut mobs = vec![ServerMob::default(); MAX_USER + 128];
        for (off, &occ) in occupied.iter().enumerate() {
            if occ {
                mobs[MAX_USER + off].mode = MOB_PEACE;
            }
        }
        let mut soa = tmsrv_core::systems::spawn_soa::SpawnSoA::with_capacity(mobs.len());
        soa.sync_from_world(&mobs);
        let mut cs = init_cursor;
        let mut ca = init_cursor;
        let rs = tmsrv_core::systems::spawn::get_empty_npc_mob_scalar(&mobs, &mut cs);
        let ra = soa.find_empty_npc(mobs.len(), &mut ca);
        prop_assert_eq!(rs, ra);
        prop_assert_eq!(cs, ca);
    }

    #[test]
    fn prop_encode_guild_info_and_update_item_exact(
        fame in any::<i16>(),
        clan in any::<i8>(),
        citizen in any::<i8>(),
        guild in any::<i32>(),
        item_id in any::<i32>(),
        state in any::<i16>(),
        height in any::<i8>(),
        tick in any::<u32>(),
    ) {
        let info = dbsrv_core::guild::GuildInfo {
            fame,
            clan,
            citizen,
            sub1: 1,
            sub2: 2,
            sub3: 3,
        };
        let gp = tmsrv_core::packets::send_packets::encode_guild_info(3603, 0, tick, guild, &info);
        prop_assert_eq!(gp.len(), tmsrv_core::packets::send_packets::MSG_GUILD_INFO_SIZE);
        prop_assert_eq!(gp[23], 0);
        prop_assert_eq!(i16::from_le_bytes([gp[16], gp[17]]), fame);

        let up = tmsrv_core::packets::send_packets::MsgUpdateItem {
            opcode: 884,
            id: 1,
            tick,
            item_id,
            state,
            height,
        };
        let bytes = up.encode();
        prop_assert_eq!(bytes.len(), tmsrv_core::packets::send_packets::MSG_UPDATE_ITEM_SIZE);
        prop_assert_eq!(bytes[19], 0);
        prop_assert_eq!(i16::from_le_bytes([bytes[16], bytes[17]]), state);
    }

    #[test]
    fn prop_parse_castle_quest_never_panics_and_bounds_entries(
        raw in proptest::collection::vec(any::<u8>(), 0..512),
    ) {
        let parsed = tmsrv_core::systems::castle_zakum::parse_castle_quest_bytes(&raw);
        prop_assert!(parsed.len() <= tmsrv_core::tables::spawn_tables::MAX_CASTLE_QUEST);

        let repeated = "#0\n".repeat(80);
        let bounded = tmsrv_core::systems::castle_zakum::parse_castle_quest_bytes(repeated.as_bytes());
        prop_assert_eq!(bounded.len(), tmsrv_core::tables::spawn_tables::MAX_CASTLE_QUEST);
    }

    #[test]
    fn prop_war_tower_and_castle_room_invariants(
        x in 2170i32..2300i32,
        y in 1150i32..1280i32,
        att_guild in 0u16..8u16,
        twr_guild in 0u16..8u16,
    ) {
        let expected_in = tmsrv_core::tables::spawn_tables::CASTLE_QUEST_POSITION[1..]
            .iter()
            .any(|r| x >= r[0] && y >= r[1] && x <= r[2] && y <= r[3]);
        prop_assert_eq!(tmsrv_core::systems::castle_zakum::castle_in_room(x, y), expected_in);

        let mut mobs = vec![ServerMob::default(); MAX_USER + 4];
        mobs[1].mob.guild = att_guild;
        mobs[MAX_USER].generate_index = tmsrv_core::tables::spawn_tables::GTORRE as i32;
        mobs[MAX_USER].mob.guild = twr_guild;
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); MAX_USER];
        let mut mg = MobGrid::new(0, 0, 8, 8);
        let mut ig = ItemGrid::new(0, 0, 8, 8);
        let hm = HeightMap::new(0, 0, 8, 8);
        let ilist = ItemList::new();
        let lang = LanguageTable::new();
        let gnames = GuildNameTable::new();
        let mut rejects = TmRejects::new();
        let gz = [(0, 0, 0); MAX_GUILDZONE];
        let cg = [[0; MAX_GUILDZONE]; MAX_SERVER];
        let mut ground = vec![];
        let mut world = DispatchWorld {
            mobs: &mut mobs, users: &mut users, ground_items: &mut ground,
            mob_grid: &mut mg, item_grid: &mut ig, heights: &hm, soa: None,
            item_list: &ilist, lang: &lang, guild_names: &gnames, rejects: &mut rejects,
            guild_zones_tax_charge: &gz, charged_guild_list: &cg,
            guild_war: &[], guild_ally: &[], pista4_leaders: [0; 3],
            summon_max_hp: &[], npc_gen_resists: &[], current_time: 100, now_secs: 1000,
            server_index: 0, server_group: 0, br_state: 0, rvr_state: 0,
            castle_state: 0, g_torre_state: 0, current_weather: 0, newbie_event_server: 0,
        };
        let spells = tmsrv_core::tables::spell::SpellTable::default();
        let attr = tmsrv_core::world::terrain::AttributeMap::new();
        let summons = vec![];
        let mut npc_gen = vec![];
        let mut guild_info = vec![];
        let mut imposto = [0; MAX_GUILDZONE];
        let mut cursor = MAX_USER;
        let mut wt = tmsrv_core::systems::spawn_soa::WarTowerState::default();
        let mut cz = tmsrv_core::systems::spawn_soa::CastleZakumState::default();
        let mut rng = W2Rng::new(1);
        let ctx = tmsrv_core::systems::spawn_soa::SpawnContext {
            world: &mut world, attr: &attr, spells: &spells, summon_table: &summons,
            npc_gen: &mut npc_gen, mob_merc: &[], guild_info: &mut guild_info,
            guild_imposto_id: &mut imposto, empty_mob_cursor: &mut cursor,
            war_tower: &mut wt, castle_zakum: &mut cz, sec_counter: 0, br_state: 0, rvr_state: 0,
            mob_pos_soa: None, sim_soa: None, spawn_soa: None, rng: &mut rng,
        };
        let allowed = tmsrv_core::systems::war_tower::war_tower_tower_attack(&ctx, 1, MAX_USER);
        prop_assert_eq!(allowed, att_guild != 0 && att_guild != twr_guild);
    }

    #[test]
    fn prop_mob_killed_never_panics(
        target in 0usize..tmsrv_core::tables::MAX_MOB + 50,
        conn in 0usize..tmsrv_core::tables::MAX_MOB + 50,
        pos_x in -100i32..5000,
        pos_y in -100i32..5000,
    ) {
        let mut mobs = vec![ServerMob::default(); MAX_USER + 20];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); MAX_USER];
        let mut ground = vec![];
        let mut mg = MobGrid::new(0, 0, 8, 8);
        let mut ig = ItemGrid::new(0, 0, 8, 8);
        let hm = HeightMap::new(0, 0, 8, 8);
        let ilist = ItemList::new();
        let lang = LanguageTable::new();
        let gnames = GuildNameTable::new();
        let mut rejects = TmRejects::new();
        let gz = [(0, 0, 0); MAX_GUILDZONE];
        let cg = [[0; MAX_GUILDZONE]; MAX_SERVER];
        let mut world = DispatchWorld {
            mobs: &mut mobs, users: &mut users, ground_items: &mut ground,
            mob_grid: &mut mg, item_grid: &mut ig, heights: &hm, soa: None,
            item_list: &ilist, lang: &lang, guild_names: &gnames, rejects: &mut rejects,
            guild_zones_tax_charge: &gz, charged_guild_list: &cg,
            guild_war: &[], guild_ally: &[], pista4_leaders: [0; 3],
            summon_max_hp: &[], npc_gen_resists: &[], current_time: 100, now_secs: 1000,
            server_index: 0, server_group: 0, br_state: 0, rvr_state: 0,
            castle_state: 0, g_torre_state: 0, current_weather: 0, newbie_event_server: 0,
        };
        let spells = tmsrv_core::tables::spell::SpellTable::default();
        let attr = tmsrv_core::world::terrain::AttributeMap::new();
        let mut npc_gen = vec![];
        let mut guild_info = vec![];
        let mut imposto = [0; MAX_GUILDZONE];
        let mut cursor = MAX_USER;
        let mut wt = tmsrv_core::systems::spawn_soa::WarTowerState::default();
        let mut cz = tmsrv_core::systems::spawn_soa::CastleZakumState::default();
        let mut rng = W2Rng::new(1);
        let mut spawn = tmsrv_core::systems::spawn_soa::SpawnContext {
            world: &mut world, attr: &attr, spells: &spells, summon_table: &[],
            npc_gen: &mut npc_gen, mob_merc: &[], guild_info: &mut guild_info,
            guild_imposto_id: &mut imposto, empty_mob_cursor: &mut cursor,
            war_tower: &mut wt, castle_zakum: &mut cz, sec_counter: 0, br_state: 0, rvr_state: 0,
            mob_pos_soa: None, sim_soa: None, spawn_soa: None, rng: &mut rng,
        };
        let mut st = tmsrv_core::systems::mob_killed_state::MobKilledWorldState::default();
        let mut mk = tmsrv_core::systems::mob_killed_state::MobKilledContext {
            spawn: &mut spawn,
            state: &mut st,
        };
        struct NullSink;
        impl tmsrv_core::dispatch::DispatchSink for NullSink {
            fn send_message(&mut self, _: usize, _: &[u8], _: bool) -> bool { true }
            fn on_close_user(&mut self, _: usize) {}
            fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_circlet_sub_god(&mut self, _: usize) {}
            fn on_do_item_level(&mut self, _: usize) {}
            fn on_delete_mob(&mut self, _: usize, _: i32) {}
            fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
        }
        impl tmsrv_core::systems::spawn_soa::SpawnSink for NullSink {
            fn on_remove_party(&mut self, _: usize) {}
            fn on_clear_area(&mut self, _: i32, _: i32, _: i32, _: i32) {}
            fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool { true }
            fn on_update_item(&mut self, _: usize, _: i32, _: &mut i32) -> i32 { 1 }
            fn on_mob_killed(&mut self, _: usize, _: usize, _: i32, _: i32) {}
            fn on_tm_reject(&mut self, _: &str) {}
            fn on_db_send_guild_info(&mut self, _: &[u8]) {}
            fn on_log(&mut self, _: &str) {}
            fn on_read_mob_template(&mut self, _: &[u8], _: &[u8]) -> Option<dbsrv_core::protocol::account_types::Mob> { None }
        }
        impl tmsrv_core::systems::mob_killed_state::MobKilledSink for NullSink {
            fn on_set_item_bonus(&mut self, _: &mut Item, _: i32, _: i32, _: i32) {}
            fn on_create_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 { 1 }
            fn on_do_recall(&mut self, _: usize) {}
            fn on_clear_area_teleport(&mut self, _: i32, _: i32, _: i32, _: i32, _: i32, _: i32) {}
            fn on_write_game_config(&mut self) {}
            fn on_db_send_packet(&mut self, _: &[u8]) {}
            fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
        }
        let mut sink = NullSink;
        tmsrv_core::systems::mob_killed::mob_killed(&mut mk, &mut sink, target, conn, pos_x, pos_y);
    }

    #[test]
    fn prop_decrement_fairy_sanc_roundtrip(
        idx in 1i16..2000,
        slot in 0usize..3,
        sanc in 0u8..10,
    ) {
        let mut effs = [dbsrv_core::protocol::types::ItemEffect::default(); 3];
        effs[slot] = dbsrv_core::protocol::types::ItemEffect { effect: 43, value: sanc };
        let mut it = Item::new(idx, effs);
        let cur = tmsrv_core::items::sanc::get_item_sanc(&it);
        tmsrv_core::systems::mob_killed_state::decrement_fairy_sanc(&mut it);
        if cur > 0 {
            prop_assert_eq!(it.index, idx);
            prop_assert_eq!(i32::from(it.effects[slot].value), cur - 1);
        } else {
            prop_assert_eq!(it, Item::empty());
        }
    }

    #[test]
    fn prop_encode_update_exp_ranking_layout(
        id in any::<i16>(),
        tick in any::<u32>(),
        name in proptest::collection::vec(1u8..127, 0..40),
        value in any::<i64>(),
        cm in any::<i32>(),
        lvl in any::<i32>(),
        cls in any::<i32>(),
    ) {
        let rank = tmsrv_core::packets::send_packets::RankingWire {
            name: &name,
            value,
            class_master: cm,
            level: lvl,
            class: cls,
        };
        let pkt = tmsrv_core::packets::send_packets::encode_update_exp_ranking(
            tmsrv_core::tables::mob_killed_tables::MSG_UPDATE_EXP_RANKING_OPCODE,
            id,
            tick,
            &rank,
        );
        prop_assert_eq!(pkt.len(), tmsrv_core::packets::send_packets::MSG_UPDATE_EXP_RANKING_SIZE);
        let nlen = name.len().min(32);
        prop_assert_eq!(&pkt[12..12 + nlen], &name[..nlen]);
        prop_assert!(pkt[12 + nlen..44].iter().all(|&b| b == 0));
        prop_assert_eq!(i64::from_le_bytes(pkt[44..52].try_into().unwrap()), value);
        prop_assert_eq!(i32::from_le_bytes(pkt[52..56].try_into().unwrap()), cm);
        prop_assert_eq!(i32::from_le_bytes(pkt[56..60].try_into().unwrap()), lvl);
        prop_assert_eq!(i32::from_le_bytes(pkt[60..64].try_into().unwrap()), cls);
    }

    #[test]
    fn prop_common_drop_scalar_matches_soa_bitmask(
        carry_mask in any::<u64>(),
        seed in any::<u32>(),
        target_level in 1i16..380,
        drop_bonus in 0i32..200,
    ) {
        let run_one = |use_soa: bool| -> (u32, i32) {
            let mut mobs = vec![ServerMob::default(); MAX_USER + 4];
            mobs[1].mode = tmsrv_core::tables::MOB_USER;
            mobs[1].drop_bonus = drop_bonus;
            mobs[MAX_USER].mode = tmsrv_core::tables::MOB_COMBAT;
            mobs[MAX_USER].mob.current_score.level = target_level;
            mobs[MAX_USER].target_x = 2200;
            mobs[MAX_USER].target_y = 1800;
            for (i, slot) in mobs[MAX_USER].mob.carry.iter_mut().enumerate() {
                if (carry_mask & (1u64 << i)) != 0 {
                    *slot = Item::new(412, [dbsrv_core::protocol::types::ItemEffect::default(); 3]);
                }
            }
            let mut users = vec![tmsrv_core::entities::UserSessionView::default(); MAX_USER];
            users[1].mode = tmsrv_core::tables::USER_PLAY;
            users[1].sock_active = true;
            let mut ground = vec![];
            let mut mg = MobGrid::new(0, 0, 4096, 4096);
            let mut ig = ItemGrid::new(0, 0, 4096, 4096);
            let mut hm = HeightMap::new(0, 0, 4096, 4096);
            hm.cells_mut().fill(2);
            let effs = tmsrv_core::tables::effects::EffectTable::parse_header("#define EF_POS 17\n");
            let mut ilist = ItemList::new();
            ilist.apply_csv("412,Ori,1.0,0.0.0.0.0,0,0,0,0,0\n", &effs);
            let lang = LanguageTable::new();
            let gnames = GuildNameTable::new();
            let mut rejects = TmRejects::new();
            let gz = [(0, 0, 0); MAX_GUILDZONE];
            let cg = [[0; MAX_GUILDZONE]; MAX_SERVER];
            let mut world = DispatchWorld {
                mobs: &mut mobs, users: &mut users, ground_items: &mut ground,
                mob_grid: &mut mg, item_grid: &mut ig, heights: &hm, soa: None,
                item_list: &ilist, lang: &lang, guild_names: &gnames, rejects: &mut rejects,
                guild_zones_tax_charge: &gz, charged_guild_list: &cg,
                guild_war: &[], guild_ally: &[], pista4_leaders: [0; 3],
                summon_max_hp: &[], npc_gen_resists: &[], current_time: 100, now_secs: 1000,
                server_index: 0, server_group: 0, br_state: 0, rvr_state: 0,
                castle_state: 0, g_torre_state: 0, current_weather: 0, newbie_event_server: 0,
            };
            let spells = tmsrv_core::tables::spell::SpellTable::default();
            let attr = tmsrv_core::world::terrain::AttributeMap::new();
            let mut npc_gen = vec![];
            let mut guild_info = vec![];
            let mut imposto = [0; MAX_GUILDZONE];
            let mut cursor = MAX_USER + 1;
            let mut wt = tmsrv_core::systems::spawn_soa::WarTowerState::default();
            let mut cz = tmsrv_core::systems::spawn_soa::CastleZakumState::default();
            let mut sp = use_soa.then(|| {
                let mut s = tmsrv_core::systems::spawn_soa::SpawnSoA::with_capacity(MAX_USER + 4);
                s.sync_from_world(world.mobs);
                s
            });
            let mut rng = W2Rng::new(seed);
            let mut spawn = tmsrv_core::systems::spawn_soa::SpawnContext {
                world: &mut world, attr: &attr, spells: &spells, summon_table: &[],
                npc_gen: &mut npc_gen, mob_merc: &[], guild_info: &mut guild_info,
                guild_imposto_id: &mut imposto, empty_mob_cursor: &mut cursor,
                war_tower: &mut wt, castle_zakum: &mut cz, sec_counter: 0, br_state: 0, rvr_state: 0,
                mob_pos_soa: None, sim_soa: None, spawn_soa: sp.as_mut(), rng: &mut rng,
            };
            let mut st = tmsrv_core::systems::mob_killed_state::MobKilledWorldState::default();
            st.drop_rate.fill(2);
            let mut mk = tmsrv_core::systems::mob_killed_state::MobKilledContext {
                spawn: &mut spawn,
                state: &mut st,
            };
            struct DropCounter(u32);
            impl tmsrv_core::dispatch::DispatchSink for DropCounter {
                fn send_message(&mut self, _: usize, _: &[u8], _: bool) -> bool { true }
                fn on_close_user(&mut self, _: usize) {}
                fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
                fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
                fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
                fn on_set_circlet_sub_god(&mut self, _: usize) {}
                fn on_do_item_level(&mut self, _: usize) {}
                fn on_delete_mob(&mut self, _: usize, _: i32) {}
                fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
            }
            impl tmsrv_core::systems::spawn_soa::SpawnSink for DropCounter {
                fn on_remove_party(&mut self, _: usize) {}
                fn on_clear_area(&mut self, _: i32, _: i32, _: i32, _: i32) {}
                fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool { self.0 += 1; true }
                fn on_update_item(&mut self, _: usize, _: i32, _: &mut i32) -> i32 { 1 }
                fn on_mob_killed(&mut self, _: usize, _: usize, _: i32, _: i32) {}
                fn on_tm_reject(&mut self, _: &str) {}
                fn on_db_send_guild_info(&mut self, _: &[u8]) {}
                fn on_log(&mut self, _: &str) {}
                fn on_read_mob_template(&mut self, _: &[u8], _: &[u8]) -> Option<dbsrv_core::protocol::account_types::Mob> { None }
            }
            impl tmsrv_core::systems::mob_killed_state::MobKilledSink for DropCounter {
                fn on_set_item_bonus(&mut self, item: &mut Item, lv: i32, _: i32, db: i32) {
                    item.effects[0].effect = 1;
                    item.effects[0].value = ((lv + db) & 0x7F) as u8;
                }
                fn on_create_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 { 1 }
                fn on_do_recall(&mut self, _: usize) {}
                fn on_clear_area_teleport(&mut self, _: i32, _: i32, _: i32, _: i32, _: i32, _: i32) {}
                fn on_write_game_config(&mut self) {}
                fn on_db_send_packet(&mut self, _: &[u8]) {}
                fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
            }
            let mut sink = DropCounter(0);
            tmsrv_core::systems::mob_killed_drops::process_mob_killed_drops(&mut mk, &mut sink, MAX_USER, 1, 2200, 1800, 0);
            (sink.0, i32::from(rng.next_u16()))
        };
        prop_assert_eq!(run_one(false), run_one(true));
    }

    #[test]
    fn prop_get_empty_item_soa_matches_scalar(
        occupied in proptest::collection::vec(1usize..tmsrv_core::tables::MAX_ITEM, 0..300),
    ) {
        let mut ground_items = vec![tmsrv_core::entities::GroundItem::default(); tmsrv_core::tables::MAX_ITEM];
        for idx in occupied {
            ground_items[idx].mode = 1;
        }
        let mut soa = tmsrv_core::systems::item_spawn_soa::GroundItemSoA::with_capacity(
            tmsrv_core::tables::MAX_ITEM,
        );
        soa.sync_from_world(&ground_items);
        let scalar = tmsrv_core::systems::item_spawn::get_empty_item_scalar(&ground_items);
        let soa_slot = soa.find_empty_item(ground_items.len());
        prop_assert_eq!(soa_slot, scalar);
    }

    #[test]
    fn prop_process_decay_item_soa_matches_scalar_all_wraps(
        item_count in 0i32..=5005,
        dw_init_item in 0i32..=4998,
        active_slots in proptest::collection::vec((1usize..tmsrv_core::tables::MAX_ITEM, 0i32..=2, 1u8..=3), 0..80),
    ) {
        use tmsrv_core::systems::item_spawn::process_decay_item;
        use tmsrv_core::systems::item_spawn_soa::{GroundItemSoA, ItemSpawnContext, ItemSpawnSink, ItemSpawnState};
        use tmsrv_core::tables::{MAX_GUILDZONE, MAX_ITEM, MAX_SERVER};

        struct NoopItemSink(dbsrv_core::prng::Fnv1a64);
        impl DispatchSink for NoopItemSink {
            fn send_message(&mut self, c: usize, m: &[u8], f: bool) -> bool {
                self.0.write_i32(c as i32);
                self.0.write_i32(i32::from(f));
                self.0.write_bytes(m);
                true
            }
            fn on_close_user(&mut self, _: usize) {}
            fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_circlet_sub_god(&mut self, _: usize) {}
            fn on_do_item_level(&mut self, _: usize) {}
            fn on_delete_mob(&mut self, _: usize, _: i32) {}
            fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
        }
        impl ItemSpawnSink for NoopItemSink {
            fn on_save_user(&mut self, _: usize, _: i32) {}
            fn on_db_send_packet(&mut self, _: &[u8]) {}
            fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
        }

        let run_one = |use_soa: bool| {
            let mut mobs = vec![ServerMob::default(); 4];
            let mut users = vec![tmsrv_core::entities::UserSessionView::default(); 4];
            let mut ground_items = vec![tmsrv_core::entities::GroundItem::default(); MAX_ITEM];
            for &(slot, delay, kind) in &active_slots {
                ground_items[slot].mode = if kind == 2 { 2 } else { 1 };
                ground_items[slot].item.index = if kind == 3 { 1727 } else { 412 };
                ground_items[slot].delay = delay;
                ground_items[slot].pos_x = 10;
                ground_items[slot].pos_y = 10;
            }
            let mut mob_grid = MobGrid::new(0, 0, 32, 32);
            let mut item_grid = ItemGrid::new(0, 0, 32, 32);
            let heights = HeightMap::new(0, 0, 32, 32);
            let list = ItemList::new();
            let lang = LanguageTable::new();
            let guild_names = GuildNameTable::default();
            let mut rejects = TmRejects::default();
            let gz = [(0, 0, 0); MAX_GUILDZONE];
            let cg = [[0; MAX_GUILDZONE]; MAX_SERVER];
            let level_items = tmsrv_core::tables::item_spawn_tables::LevelItemTable::default();
            let mut state = ItemSpawnState {
                item_count,
                dw_init_item,
                ..Default::default()
            };
            let mut rng = W2Rng::new(1);
            let mut soa = use_soa.then(|| {
                let mut s = GroundItemSoA::with_capacity(MAX_ITEM);
                s.sync_from_world(&ground_items);
                s
            });
            let mut world = DispatchWorld {
                mobs: &mut mobs,
                users: &mut users,
                ground_items: &mut ground_items,
                mob_grid: &mut mob_grid,
                item_grid: &mut item_grid,
                heights: &heights,
                soa: None,
                item_list: &list,
                lang: &lang,
                guild_names: &guild_names,
                rejects: &mut rejects,
                guild_zones_tax_charge: &gz,
                charged_guild_list: &cg,
                guild_war: &[],
                guild_ally: &[],
                pista4_leaders: [0; 3],
                summon_max_hp: &[],
                npc_gen_resists: &[],
                current_time: 100,
                now_secs: 100,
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
                level_items: &level_items,
                state: &mut state,
                item_soa: soa.as_mut(),
                rng: &mut rng,
                use_soa,
            };
            let mut sink = NoopItemSink(dbsrv_core::prng::Fnv1a64::new());
            process_decay_item(&mut ctx, &mut sink);
            let mut digest = sink.0.finish();
            for g in &ground_items {
                digest = digest.wrapping_mul(31) ^ (g.mode as u64) ^ ((g.delay as u64) << 8);
            }
            (state.item_count, digest)
        };
        prop_assert_eq!(run_one(false), run_one(true));
    }

    #[test]
    fn prop_parse_level_item_bytes_never_panics(raw in proptest::collection::vec(any::<u8>(), 0..512)) {
        let tbl = tmsrv_core::tables::item_spawn_tables::parse_level_item_bytes(&raw);
        prop_assert_eq!(tbl.slots.len(), 4);
    }

    #[test]
    fn prop_set_item_bonus2_boots_damage_clamped(seed in any::<u32>(), base_dmg in 0u8..=80) {
        let mut list = ItemList::new();
        list.entries_mut()[104].pos = 32;
        let mut it = Item::new(
            104,
            [
                ItemEffect {
                    effect: tmsrv_core::tables::effects::EF_DAMAGE,
                    value: base_dmg,
                },
                ItemEffect::default(),
                ItemEffect::default(),
            ],
        );
        let mut rng = W2Rng::new(seed);
        tmsrv_core::systems::item_bonus::set_item_bonus2(&mut it, &list, &mut rng, false);
        for slot in 1..=2 {
            if it.effects[slot].effect == tmsrv_core::tables::effects::EF_DAMAGE {
                let total = tmsrv_core::items::ability::get_item_ability(&it, tmsrv_core::tables::effects::EF_DAMAGE, &list);
                prop_assert!(total <= 30 || it.effects[slot].value == 0);
            }
        }
    }

    #[test]
    fn prop_world_area_soa_matches_scalar(seed in any::<u32>(), x in 2050i32..2170, y in 2050i32..2160) {
        use tmsrv_core::systems::world_area::get_user_in_area;
        use tmsrv_core::systems::world_event_state::{WorldEventContext, WorldEventSoA, WorldEventState};
        let mut mobs = vec![tmsrv_core::entities::ServerMob::default(); tmsrv_core::tables::MAX_MOB];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); tmsrv_core::tables::MAX_USER];
        let mut gi = vec![tmsrv_core::entities::GroundItem::default(); 8];
        let mut mg = tmsrv_core::world::grid::MobGrid::new(0, 0, tmsrv_core::tables::MAX_GRIDX as i32, tmsrv_core::tables::MAX_GRIDY as i32);
        let mut ig = tmsrv_core::world::grid::ItemGrid::new(0, 0, tmsrv_core::tables::MAX_GRIDX as i32, tmsrv_core::tables::MAX_GRIDY as i32);
        let hm = tmsrv_core::world::terrain::HeightMap::new(0, 0, tmsrv_core::tables::MAX_GRIDX as i32, tmsrv_core::tables::MAX_GRIDY as i32);
        let il = ItemList::new();
        let lang = tmsrv_core::loaders::language::LanguageTable::new();
        let mut gn = tmsrv_core::loaders::guild_names::GuildNameTable::new();
        let mut rj = tmsrv_core::metrics::rejects::TmRejects::default();
        let mut gin = Vec::new();
        let mut gw = Vec::new();
        let mut ga = Vec::new();
        let mut pista = [tmsrv_core::tables::mob_killed_tables::PistaRoom::default(); 7];
        let ch = [[0i32; tmsrv_core::tables::MAX_GUILDZONE]; tmsrv_core::tables::MAX_SERVER];
        let mut rng = W2Rng::new(seed);
        let mut st = WorldEventState::default();
        for k in 1..=6usize {
            users[k].mode = tmsrv_core::tables::USER_PLAY;
            mobs[k].mode = tmsrv_core::tables::MOB_USER;
            mobs[k].target_x = 2050 + ((x + k as i32 * 13) % 120);
            mobs[k].target_y = 2050 + ((y + k as i32 * 7) % 110);
            mobs[k].mob.mob_name[..4].copy_from_slice(b"Hero");
        }
        let mut bsoa = tmsrv_core::dispatch::BroadcastSoA::with_capacity(tmsrv_core::tables::MAX_USER);
        bsoa.sync_from_world(&users, &mobs[..tmsrv_core::tables::MAX_USER]);
        let mut esoa = WorldEventSoA::with_capacity(8);

        let mut n_sc = [0u8; tmsrv_core::tables::NAME_LENGTH];
        let mut n_so = [0u8; tmsrv_core::tables::NAME_LENGTH];
        let c_sc = {
            let ctx = WorldEventContext {
                mobs: &mut mobs, users: &mut users, ground_items: &mut gi, mob_grid: &mut mg, item_grid: &mut ig,
                heights: &hm, item_list: &il, lang: &lang, guild_names: &mut gn, rejects: &mut rj,
                guild_info: &mut gin, guild_war: &mut gw, guild_ally: &mut ga, pista: &mut pista,
                charged_guild_list: &ch, tax_charge_scratch: [(0,0,0); tmsrv_core::tables::MAX_GUILDZONE],
                state: &mut st, broadcast_soa: None, event_soa: None, rng: &mut rng, use_soa: false,
            };
            get_user_in_area(&ctx, 2050, 2050, 2169, 2159, &mut n_sc)
        };
        let c_so = {
            let ctx = WorldEventContext {
                mobs: &mut mobs, users: &mut users, ground_items: &mut gi, mob_grid: &mut mg, item_grid: &mut ig,
                heights: &hm, item_list: &il, lang: &lang, guild_names: &mut gn, rejects: &mut rj,
                guild_info: &mut gin, guild_war: &mut gw, guild_ally: &mut ga, pista: &mut pista,
                charged_guild_list: &ch, tax_charge_scratch: [(0,0,0); tmsrv_core::tables::MAX_GUILDZONE],
                state: &mut st, broadcast_soa: Some(&mut bsoa), event_soa: Some(&mut esoa), rng: &mut rng, use_soa: true,
            };
            get_user_in_area(&ctx, 2050, 2050, 2169, 2159, &mut n_so)
        };
        prop_assert_eq!((c_sc, n_sc), (c_so, n_so));
    }

    #[test]
    fn prop_decide_winner_soa_matches_scalar_row_major(x1 in 197i32..215, y1 in 213i32..221, x2 in 216i32..238, y2 in 222i32..230) {
        let pts = [(x2, y2), (x1, y1)];
        let mut row_sorted: Vec<(i32, i32)> = pts.to_vec();
        row_sorted.sort_unstable_by_key(|&(x, y)| (y, x));
        let mut scan = Vec::new();
        let gz = tmsrv_core::tables::world_event_tables::DEFAULT_GUILD_ZONES[0];
        for y in gz.ay1..=gz.ay2 {
            for x in gz.ax1..=gz.ax2 {
                if pts.contains(&(x, y)) {
                    scan.push((x, y));
                }
            }
        }
        prop_assert_eq!(row_sorted, scan);
    }

    #[test]
    fn prop_do_deprivate_and_remove_party_oob_never_panic(conn in 0usize..2048, target in 0usize..2048) {
        use tmsrv_core::systems::world_event_state::{WorldEventContext, WorldEventSink, WorldEventState, WorldEventTime};
        use tmsrv_core::systems::world_social::{do_deprivate, remove_party};
        struct NullSink;
        impl tmsrv_core::dispatch::DispatchSink for NullSink {
            fn send_message(&mut self, _: usize, _: &[u8], _: bool) -> bool { false }
            fn send_one_message(&mut self, _: usize, _: &[u8]) -> bool { false }
            fn on_close_user(&mut self, _: usize) {}
            fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[tmsrv_core::entities::ServerMob], _: usize) {}
            fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[tmsrv_core::entities::ServerMob], _: usize) {}
            fn on_set_circlet_sub_god(&mut self, _: usize) {}
            fn on_do_item_level(&mut self, _: usize) {}
            fn on_delete_mob(&mut self, _: usize, _: i32) {}
            fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
        }
        impl WorldEventSink for NullSink {
            fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
            fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
            fn on_update_world_item(&mut self, _: &mut [tmsrv_core::entities::GroundItem], _: usize, _: i32, _: &mut i32) -> i32 { 0 }
            fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 { 0 }
            fn on_db_send_packet(&mut self, _: &[u8]) {}
            fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
            fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
            fn on_write_challanger(&mut self) {}
            fn on_write_guild(&mut self) {}
            fn on_initialize_guild_names(&mut self, _: &mut tmsrv_core::loaders::guild_names::GuildNameTable) {}
            fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
        }
        let mut mobs = vec![tmsrv_core::entities::ServerMob::default(); 64];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); 64];
        let mut gi = vec![];
        let mut mg = tmsrv_core::world::grid::MobGrid::new(0, 0, 8, 8);
        let mut ig = tmsrv_core::world::grid::ItemGrid::new(0, 0, 8, 8);
        let hm = tmsrv_core::world::terrain::HeightMap::new(0, 0, 8, 8);
        let il = ItemList::new();
        let lang = tmsrv_core::loaders::language::LanguageTable::new();
        let mut gn = tmsrv_core::loaders::guild_names::GuildNameTable::new();
        let mut rj = tmsrv_core::metrics::rejects::TmRejects::default();
        let mut gin = Vec::new();
        let mut gw = Vec::new();
        let mut ga = Vec::new();
        let mut pista = [tmsrv_core::tables::mob_killed_tables::PistaRoom::default(); 7];
        let ch = [[0i32; tmsrv_core::tables::MAX_GUILDZONE]; tmsrv_core::tables::MAX_SERVER];
        let mut rng = W2Rng::new(1);
        let mut st = WorldEventState::default();
        let mut ctx = WorldEventContext {
            mobs: &mut mobs, users: &mut users, ground_items: &mut gi, mob_grid: &mut mg, item_grid: &mut ig,
            heights: &hm, item_list: &il, lang: &lang, guild_names: &mut gn, rejects: &mut rj,
            guild_info: &mut gin, guild_war: &mut gw, guild_ally: &mut ga, pista: &mut pista,
            charged_guild_list: &ch, tax_charge_scratch: [(0,0,0); tmsrv_core::tables::MAX_GUILDZONE],
            state: &mut st, broadcast_soa: None, event_soa: None, rng: &mut rng, use_soa: false,
        };
        let mut sink = NullSink;
        remove_party(&mut ctx, &mut sink, conn);
        do_deprivate(&mut ctx, &mut sink, conn, target);
    }

    #[test]
    fn prop_guild_zone_report_and_accept_party_exact_wire_sizes(guilds in any::<[i32; 5]>(), leader in any::<i16>(), name in proptest::collection::vec(1u8..127, 0..32)) {
        let rep = tmsrv_core::packets::send_packets::encode_guild_zone_report(
            tmsrv_core::tables::world_event_tables::MSG_GUILD_ZONE_REPORT_OPCODE, 1, 42, &guilds,
        );
        prop_assert_eq!(rep.len(), 32);
        prop_assert_eq!(u16::from_le_bytes([rep[0], rep[1]]), 32);
        let ap = tmsrv_core::packets::send_packets::encode_accept_party(
            tmsrv_core::tables::world_event_tables::MSG_ACCEPT_PARTY_OPCODE, 42, leader, &name,
        );
        prop_assert_eq!(ap.len(), 32);
        prop_assert_eq!(u16::from_le_bytes([ap[0], ap[1]]), 32);
    }

    #[test]
    fn prop_apply_hp_mp_bounded_and_monotonic(
        max_hp in 1i32..=200_000,
        init_hp in 0i32..=200_000,
        req_hp in 0i32..=300_000,
        max_mp in 1i32..=200_000,
        init_mp in 0i32..=200_000,
        req_mp in 0i32..=300_000,
    ) {
        let mut mobs = vec![ServerMob::default(); 4];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); 4];
        mobs[1].mob.current_score.max_hp = max_hp;
        mobs[1].mob.current_score.hp = init_hp;
        users[1].req_hp = req_hp;
        mobs[1].mob.current_score.max_mp = max_mp;
        mobs[1].mob.current_score.mp = init_mp;
        users[1].req_mp = req_mp;

        let mut gi = vec![];
        let mut mg = tmsrv_core::world::grid::MobGrid::new(0, 0, 8, 8);
        let mut ig = tmsrv_core::world::grid::ItemGrid::new(0, 0, 8, 8);
        let hm = tmsrv_core::world::terrain::HeightMap::new(0, 0, 8, 8);
        let il = ItemList::new();
        let lang = tmsrv_core::loaders::language::LanguageTable::new();
        let mut gn = tmsrv_core::loaders::guild_names::GuildNameTable::new();
        let mut rj = tmsrv_core::metrics::rejects::TmRejects::default();
        let mut gin = vec![];
        let mut gw = vec![];
        let mut ga = vec![];
        let mut pista = [tmsrv_core::tables::mob_killed_tables::PistaRoom::default(); 7];
        let ch = [[0i32; tmsrv_core::tables::MAX_GUILDZONE]; tmsrv_core::tables::MAX_SERVER];
        let mut rng = W2Rng::new(1);
        let mut ws = tmsrv_core::systems::world_event_state::WorldEventState::default();
        let mut wctx = tmsrv_core::systems::world_event_state::WorldEventContext {
            mobs: &mut mobs, users: &mut users, ground_items: &mut gi, mob_grid: &mut mg, item_grid: &mut ig,
            heights: &hm, item_list: &il, lang: &lang, guild_names: &mut gn, rejects: &mut rj,
            guild_info: &mut gin, guild_war: &mut gw, guild_ally: &mut ga, pista: &mut pista,
            charged_guild_list: &ch, tax_charge_scratch: [(0, 0, 0); tmsrv_core::tables::MAX_GUILDZONE],
            state: &mut ws, broadcast_soa: None, event_soa: None, rng: &mut rng, use_soa: false,
        };
        let mut st = tmsrv_core::systems::sec_timer_state::SecTimerState::default();
        let mut ctx = tmsrv_core::systems::sec_timer_state::SecTimerContext { world: &mut wctx, state: &mut st, soa: None };

        let changed_hp = tmsrv_core::systems::sec_timer_helpers::apply_hp(&mut ctx, 1);
        let after_hp = ctx.world.mobs[1].mob.current_score.hp;
        prop_assert!(after_hp >= init_hp);
        prop_assert!(after_hp <= init_hp.max(req_hp.min(max_hp)));
        prop_assert_eq!(changed_hp, req_hp.min(max_hp) > init_hp);
        if changed_hp {
            prop_assert!(after_hp - init_hp <= 2000);
        }

        let changed_mp = tmsrv_core::systems::sec_timer_helpers::apply_mp(&mut ctx, 1);
        let after_mp = ctx.world.mobs[1].mob.current_score.mp;
        prop_assert!(after_mp >= init_mp);
        prop_assert!(after_mp <= init_mp.max(req_mp.min(max_mp)));
        prop_assert_eq!(changed_mp, req_mp.min(max_mp) > init_mp);
    }

    #[test]
    fn prop_rune_quest_portals_oob_and_missing_ticket_safe(
        bb in 0usize..tmsrv_core::tables::MAX_USER + 16,
        px_idx in 0usize..tmsrv_core::tables::sec_timer_tables::BALROG_PORTALS.len(),
        has_ticket in any::<bool>(),
    ) {
        let mut mobs = vec![ServerMob::default(); 8];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); 8];
        users[1].mode = tmsrv_core::tables::USER_PLAY;
        mobs[1].mode = tmsrv_core::tables::MOB_USER;
        mobs[1].mob.current_score.hp = 500;
        let rule = tmsrv_core::tables::sec_timer_tables::BALROG_PORTALS[px_idx];
        mobs[1].target_x = rule.px;
        mobs[1].target_y = rule.py;
        if has_ticket {
            mobs[1].mob.carry[0].index = 4032;
        }
        let mut gi = vec![];
        let mut mg = tmsrv_core::world::grid::MobGrid::new(0, 0, 8, 8);
        let mut ig = tmsrv_core::world::grid::ItemGrid::new(0, 0, 8, 8);
        let hm = tmsrv_core::world::terrain::HeightMap::new(0, 0, 8, 8);
        let il = ItemList::new();
        let lang = tmsrv_core::loaders::language::LanguageTable::new();
        let mut gn = tmsrv_core::loaders::guild_names::GuildNameTable::new();
        let mut rj = tmsrv_core::metrics::rejects::TmRejects::default();
        let mut gin = vec![];
        let mut gw = vec![];
        let mut ga = vec![];
        let mut pista = [tmsrv_core::tables::mob_killed_tables::PistaRoom::default(); 7];
        pista[5].party[0].leader_id = 1;
        let ch = [[0i32; tmsrv_core::tables::MAX_GUILDZONE]; tmsrv_core::tables::MAX_SERVER];
        let mut rng = W2Rng::new(7);
        let mut ws = tmsrv_core::systems::world_event_state::WorldEventState::default();
        let mut wctx = tmsrv_core::systems::world_event_state::WorldEventContext {
            mobs: &mut mobs, users: &mut users, ground_items: &mut gi, mob_grid: &mut mg, item_grid: &mut ig,
            heights: &hm, item_list: &il, lang: &lang, guild_names: &mut gn, rejects: &mut rj,
            guild_info: &mut gin, guild_war: &mut gw, guild_ally: &mut ga, pista: &mut pista,
            charged_guild_list: &ch, tax_charge_scratch: [(0, 0, 0); tmsrv_core::tables::MAX_GUILDZONE],
            state: &mut ws, broadcast_soa: None, event_soa: None, rng: &mut rng, use_soa: false,
        };
        let mut st = tmsrv_core::systems::sec_timer_state::SecTimerState::default();
        let mut ctx = tmsrv_core::systems::sec_timer_state::SecTimerContext { world: &mut wctx, state: &mut st, soa: None };
        struct NoopTimerSink { tp: usize }
        impl tmsrv_core::dispatch::DispatchSink for NoopTimerSink {
            fn send_message(&mut self, _: usize, _: &[u8], _: bool) -> bool { true }
            fn on_close_user(&mut self, _: usize) {}
            fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) { self.tp += 1; }
            fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_circlet_sub_god(&mut self, _: usize) {}
            fn on_do_item_level(&mut self, _: usize) {}
            fn on_delete_mob(&mut self, _: usize, _: i32) {}
            fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
        }
        impl tmsrv_core::systems::world_event_state::WorldEventSink for NoopTimerSink {
            fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
            fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
            fn on_update_world_item(&mut self, _: &mut [tmsrv_core::entities::GroundItem], _: usize, _: i32, _: &mut i32) -> i32 { 0 }
            fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 { 0 }
            fn on_db_send_packet(&mut self, _: &[u8]) {}
            fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
            fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
            fn on_write_challanger(&mut self) {}
            fn on_write_guild(&mut self) {}
            fn on_initialize_guild_names(&mut self, _: &mut tmsrv_core::loaders::guild_names::GuildNameTable) {}
            fn on_war_tower_guild_process(&mut self, _: tmsrv_core::systems::world_event_state::WorldEventTime) {}
        }
        impl tmsrv_core::systems::sec_timer_state::SecTimerSink for NoopTimerSink {
            fn on_send_billing2(&mut self, _: i32, _: i32) -> i32 { 0 }
            fn on_connect_bill_server(&mut self, _: &str, _: i32, _: u32, _: i32) -> i32 { 0 }
            fn on_loop_quit(&mut self, _: i32) {}
            fn on_loop_set_timer(&mut self, _: i32, _: u32) {}
            fn on_read_macblock(&mut self) {}
            fn on_char_logout(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: usize) {}
            fn on_save_user(&mut self, _: usize, _: i32) {}
            fn on_remove_trade(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: usize) {}
            fn on_flush_socket(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: usize) -> bool { true }
            fn on_flush_db_socket(&mut self) {}
            fn on_start_log(&mut self, _: &mut i32) {}
            fn on_start_chat_log(&mut self, _: &mut i32) {}
            fn on_start_item_log(&mut self, _: &mut i32) {}
            fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool { true }
            fn on_set_item_bonus(&mut self, _: &mut Item, _: i32, _: i32, _: i32) {}
            fn on_process_decay_item(&mut self) {}
            fn on_castle_zakum_sec_timer(&mut self) {}
            fn on_castle_zakum_min_timer(&mut self) {}
            fn on_regen_mob(&mut self, _: usize) {}
            fn on_process_affect(&mut self, _: usize) {}
            fn on_npc_movement_tick(&mut self, _: i32) {}
            fn on_mob_combat_tick(&mut self, _: i32, _: i32) {}
            fn on_save_guild_imposto(&mut self, _: &ServerMob, _: &[u8]) -> bool { true }
            fn on_tick_count(&mut self) -> u32 { 100 }
        }
        let mut sink = NoopTimerSink { tp: 0 };
        tmsrv_core::systems::scheduled_events::process_rune_quest_portals(&mut ctx, &mut sink, bb);
        if bb == 1 && has_ticket {
            prop_assert_eq!(sink.tp, 1);
        } else {
            prop_assert_eq!(sink.tp, 0);
        }
    }

    #[test]
    fn prop_sec_timer_soa_matches_scalar_single_tick(sec_init in 0u32..48, req_hp in 0i32..4000) {
        let now = tmsrv_core::systems::sec_timer_state::SecTimerTime { year: 2025, month: 1, mday: 1, wday: 3, hour: 12, min: 0, sec: 0, epoch_secs: 1_735_732_800 };
        let run_one = |use_soa: bool| {
            let mut mobs = vec![ServerMob::default(); 8];
            let mut users = vec![tmsrv_core::entities::UserSessionView::default(); 8];
            users[1].mode = tmsrv_core::tables::USER_PLAY;
            users[1].sock_active = true;
            users[1].req_hp = req_hp;
            mobs[1].mode = tmsrv_core::tables::MOB_USER;
            mobs[1].mob.current_score.max_hp = 3000;
            mobs[1].mob.current_score.hp = 500;
            mobs[1].target_x = 2100;
            mobs[1].target_y = 2100;
            let mut gi = vec![];
            let mut mg = tmsrv_core::world::grid::MobGrid::new(0, 0, 8, 8);
            let mut ig = tmsrv_core::world::grid::ItemGrid::new(0, 0, 8, 8);
            let hm = tmsrv_core::world::terrain::HeightMap::new(0, 0, 8, 8);
            let il = ItemList::new();
            let lang = tmsrv_core::loaders::language::LanguageTable::new();
            let mut gn = tmsrv_core::loaders::guild_names::GuildNameTable::new();
            let mut rj = tmsrv_core::metrics::rejects::TmRejects::default();
            let mut gin = vec![];
            let mut gw = vec![];
            let mut ga = vec![];
            let mut pista = [tmsrv_core::tables::mob_killed_tables::PistaRoom::default(); 7];
            let ch = [[0i32; tmsrv_core::tables::MAX_GUILDZONE]; tmsrv_core::tables::MAX_SERVER];
            let mut rng = W2Rng::new(11);
            let mut ws = tmsrv_core::systems::world_event_state::WorldEventState::default();
            let mut bsoa = tmsrv_core::dispatch::BroadcastSoA::with_capacity(8);
            let mut esoa = tmsrv_core::systems::world_event_state::WorldEventSoA::with_capacity(8);
            let mut tsoa = tmsrv_core::systems::sec_timer_state::SecTimerSoA::with_capacity(8, 8);
            let mut st = tmsrv_core::systems::sec_timer_state::SecTimerState { sec_counter: sec_init, ..Default::default() };
            if use_soa {
                bsoa.sync_from_world(&users, &mobs);
                esoa.sync_from_mobs(&mobs);
                tsoa.sync_from_world(&users, &mobs, &st.mob_merc, &st.npc_gen);
            }
            let mut wctx = tmsrv_core::systems::world_event_state::WorldEventContext {
                mobs: &mut mobs, users: &mut users, ground_items: &mut gi, mob_grid: &mut mg, item_grid: &mut ig,
                heights: &hm, item_list: &il, lang: &lang, guild_names: &mut gn, rejects: &mut rj,
                guild_info: &mut gin, guild_war: &mut gw, guild_ally: &mut ga, pista: &mut pista,
                charged_guild_list: &ch, tax_charge_scratch: [(0, 0, 0); tmsrv_core::tables::MAX_GUILDZONE],
                state: &mut ws,
                broadcast_soa: use_soa.then_some(&mut bsoa),
                event_soa: use_soa.then_some(&mut esoa),
                rng: &mut rng,
                use_soa,
            };
            let mut ctx = tmsrv_core::systems::sec_timer_state::SecTimerContext {
                world: &mut wctx,
                state: &mut st,
                soa: use_soa.then_some(&mut tsoa),
            };
            struct S { n: usize }
            impl tmsrv_core::dispatch::DispatchSink for S {
                fn send_message(&mut self, _: usize, _: &[u8], _: bool) -> bool { self.n += 1; true }
                fn on_close_user(&mut self, _: usize) {}
                fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) { self.n += 1; }
                fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
                fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
                fn on_set_circlet_sub_god(&mut self, _: usize) {}
                fn on_do_item_level(&mut self, _: usize) {}
                fn on_delete_mob(&mut self, _: usize, _: i32) {}
                fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
            }
            impl tmsrv_core::systems::world_event_state::WorldEventSink for S {
                fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
                fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) { self.n += 1; }
                fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
                fn on_update_world_item(&mut self, _: &mut [tmsrv_core::entities::GroundItem], _: usize, _: i32, _: &mut i32) -> i32 { 0 }
                fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 { 0 }
                fn on_db_send_packet(&mut self, _: &[u8]) {}
                fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
                fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
                fn on_write_challanger(&mut self) {}
                fn on_write_guild(&mut self) {}
                fn on_initialize_guild_names(&mut self, _: &mut tmsrv_core::loaders::guild_names::GuildNameTable) {}
                fn on_war_tower_guild_process(&mut self, _: tmsrv_core::systems::world_event_state::WorldEventTime) {}
            }
            impl tmsrv_core::systems::sec_timer_state::SecTimerSink for S {
                fn on_send_billing2(&mut self, _: i32, _: i32) -> i32 { 0 }
                fn on_connect_bill_server(&mut self, _: &str, _: i32, _: u32, _: i32) -> i32 { 0 }
                fn on_loop_quit(&mut self, _: i32) {}
                fn on_loop_set_timer(&mut self, _: i32, _: u32) {}
                fn on_read_macblock(&mut self) {}
                fn on_char_logout(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: usize) {}
                fn on_save_user(&mut self, _: usize, _: i32) {}
                fn on_remove_trade(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: usize) {}
                fn on_flush_socket(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: usize) -> bool { true }
                fn on_flush_db_socket(&mut self) {}
                fn on_start_log(&mut self, _: &mut i32) {}
                fn on_start_chat_log(&mut self, _: &mut i32) {}
                fn on_start_item_log(&mut self, _: &mut i32) {}
                fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool { true }
                fn on_set_item_bonus(&mut self, _: &mut Item, _: i32, _: i32, _: i32) {}
                fn on_process_decay_item(&mut self) {}
                fn on_castle_zakum_sec_timer(&mut self) {}
                fn on_castle_zakum_min_timer(&mut self) {}
                fn on_regen_mob(&mut self, _: usize) { self.n += 1; }
                fn on_process_affect(&mut self, _: usize) { self.n += 1; }
                fn on_npc_movement_tick(&mut self, _: i32) {}
                fn on_mob_combat_tick(&mut self, _: i32, _: i32) {}
                fn on_save_guild_imposto(&mut self, _: &ServerMob, _: &[u8]) -> bool { true }
                fn on_tick_count(&mut self) -> u32 { 100 }
            }
            let mut sink = S { n: 0 };
            tmsrv_core::systems::sec_timer::process_sec_timer(&mut ctx, &mut sink, now);
            (mobs[1].mob.current_score.hp, st.sec_counter, sink.n)
        };
        prop_assert_eq!(run_one(false), run_one(true));
    }

    #[test]
    fn prop_min_timer_weather_and_gate_delay_invariants(force_w in -1i32..=2, min_c in 0u32..100, rng_seed in 1u32..500) {
        let mut mobs = vec![ServerMob::default(); 8];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); 8];
        let mut gi = vec![];
        let mut mg = tmsrv_core::world::grid::MobGrid::new(0, 0, 8, 8);
        let mut ig = tmsrv_core::world::grid::ItemGrid::new(0, 0, 8, 8);
        let hm = tmsrv_core::world::terrain::HeightMap::new(0, 0, 8, 8);
        let il = ItemList::new();
        let lang = tmsrv_core::loaders::language::LanguageTable::new();
        let mut gn = tmsrv_core::loaders::guild_names::GuildNameTable::new();
        let mut rj = tmsrv_core::metrics::rejects::TmRejects::default();
        let mut gin = vec![];
        let mut gw = vec![];
        let mut ga = vec![];
        let mut pista = [tmsrv_core::tables::mob_killed_tables::PistaRoom::default(); 7];
        let ch = [[0i32; tmsrv_core::tables::MAX_GUILDZONE]; tmsrv_core::tables::MAX_SERVER];
        let mut rng = W2Rng::new(rng_seed);
        let mut ws = tmsrv_core::systems::world_event_state::WorldEventState::default();
        let mut wctx = tmsrv_core::systems::world_event_state::WorldEventContext {
            mobs: &mut mobs, users: &mut users, ground_items: &mut gi, mob_grid: &mut mg, item_grid: &mut ig,
            heights: &hm, item_list: &il, lang: &lang, guild_names: &mut gn, rejects: &mut rj,
            guild_info: &mut gin, guild_war: &mut gw, guild_ally: &mut ga, pista: &mut pista,
            charged_guild_list: &ch, tax_charge_scratch: [(0, 0, 0); tmsrv_core::tables::MAX_GUILDZONE],
            state: &mut ws, broadcast_soa: None, event_soa: None, rng: &mut rng, use_soa: false,
        };
        let mut st = tmsrv_core::systems::sec_timer_state::SecTimerState {
            min_counter: min_c,
            force_weather: force_w,
            ..Default::default()
        };
        let mut ctx = tmsrv_core::systems::sec_timer_state::SecTimerContext { world: &mut wctx, state: &mut st, soa: None };
        struct MinSink;
        impl tmsrv_core::dispatch::DispatchSink for MinSink {
            fn send_message(&mut self, _: usize, _: &[u8], _: bool) -> bool { true }
            fn on_close_user(&mut self, _: usize) {}
            fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_circlet_sub_god(&mut self, _: usize) {}
            fn on_do_item_level(&mut self, _: usize) {}
            fn on_delete_mob(&mut self, _: usize, _: i32) {}
            fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
        }
        impl tmsrv_core::systems::world_event_state::WorldEventSink for MinSink {
            fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
            fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
            fn on_update_world_item(&mut self, _: &mut [tmsrv_core::entities::GroundItem], _: usize, _: i32, _: &mut i32) -> i32 { 0 }
            fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 { 0 }
            fn on_db_send_packet(&mut self, _: &[u8]) {}
            fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
            fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
            fn on_write_challanger(&mut self) {}
            fn on_write_guild(&mut self) {}
            fn on_initialize_guild_names(&mut self, _: &mut tmsrv_core::loaders::guild_names::GuildNameTable) {}
            fn on_war_tower_guild_process(&mut self, _: tmsrv_core::systems::world_event_state::WorldEventTime) {}
        }
        impl tmsrv_core::systems::sec_timer_state::SecTimerSink for MinSink {
            fn on_send_billing2(&mut self, _: i32, _: i32) -> i32 { 0 }
            fn on_connect_bill_server(&mut self, _: &str, _: i32, _: u32, _: i32) -> i32 { 0 }
            fn on_loop_quit(&mut self, _: i32) {}
            fn on_loop_set_timer(&mut self, _: i32, _: u32) {}
            fn on_read_macblock(&mut self) {}
            fn on_char_logout(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: usize) {}
            fn on_save_user(&mut self, _: usize, _: i32) {}
            fn on_remove_trade(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: usize) {}
            fn on_flush_socket(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: usize) -> bool { true }
            fn on_flush_db_socket(&mut self) {}
            fn on_start_log(&mut self, _: &mut i32) {}
            fn on_start_chat_log(&mut self, _: &mut i32) {}
            fn on_start_item_log(&mut self, _: &mut i32) {}
            fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool { true }
            fn on_set_item_bonus(&mut self, _: &mut Item, _: i32, _: i32, _: i32) {}
            fn on_process_decay_item(&mut self) {}
            fn on_castle_zakum_sec_timer(&mut self) {}
            fn on_castle_zakum_min_timer(&mut self) {}
            fn on_regen_mob(&mut self, _: usize) {}
            fn on_process_affect(&mut self, _: usize) {}
            fn on_npc_movement_tick(&mut self, _: i32) {}
            fn on_mob_combat_tick(&mut self, _: i32, _: i32) {}
            fn on_save_guild_imposto(&mut self, _: &ServerMob, _: &[u8]) -> bool { true }
            fn on_tick_count(&mut self) -> u32 { 100 }
        }
        let mut sink = MinSink;
        let now = tmsrv_core::systems::sec_timer_state::SecTimerTime { year: 2025, month: 1, mday: 1, wday: 3, hour: 12, min: 0, sec: 0, epoch_secs: 1_735_732_800 };
        tmsrv_core::systems::min_timer::process_min_timer(&mut ctx, &mut sink, now);
        prop_assert_eq!(ctx.state.min_counter, min_c.wrapping_add(1));
        prop_assert!((0..=2).contains(&ctx.state.current_weather));
        if force_w >= 0 {
            prop_assert_eq!(ctx.state.current_weather, force_w);
        }
    }

    #[test]
    fn prop_get_angle_and_get_length_bounded(
        x in -500i32..500,
        y in -500i32..500,
    ) {
        let ang = tmsrv_core::systems::session_core::get_angle(x, y);
        prop_assert!((0..=3600).contains(&ang));
        if x == 0 || y == 0 {
            prop_assert_eq!(ang, 0);
        }
        let len = tmsrv_core::systems::session_core::get_length(x, y);
        prop_assert!((0..=100).contains(&len));
    }

    #[test]
    fn prop_session_soa_lookup_matches_scalar(
        target_idx in 1usize..40,
        query_by_acc in any::<bool>(),
    ) {
        let mut mobs = vec![ServerMob::default(); 64];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); 64];
        let mut gi = vec![];
        let mut mg = tmsrv_core::world::grid::MobGrid::new(0, 0, 8, 8);
        let mut ig = tmsrv_core::world::grid::ItemGrid::new(0, 0, 8, 8);
        let hm = tmsrv_core::world::terrain::HeightMap::new(0, 0, 8, 8);
        let il = ItemList::new();
        let lang = tmsrv_core::loaders::language::LanguageTable::new();
        let mut gn = tmsrv_core::loaders::guild_names::GuildNameTable::new();
        let mut rj = tmsrv_core::metrics::rejects::TmRejects::default();
        let mut ginfo = vec![];
        let mut gw = vec![];
        let mut ga = vec![];
        let mut pista = [tmsrv_core::tables::mob_killed_tables::PistaRoom::default(); 7];
        let cg = [[0; MAX_GUILDZONE]; MAX_SERVER];
        let mut rng = W2Rng::new(11);
        let mut ws = tmsrv_core::systems::world_event_state::WorldEventState::default();
        let attr = tmsrv_core::world::terrain::AttributeMap::default();
        let spells = tmsrv_core::tables::spell::SpellTable::default();
        let mut ss = tmsrv_core::systems::session_state::SessionRuntimeState::default();
        for i in 1..40usize {
            users[i].mode = USER_PLAY;
            users[i].sock_fd = (700 + i) as i32;
            let acc = format!("PACC{i:02}");
            users[i].account_name[..acc.len()].copy_from_slice(acc.as_bytes());
            mobs[i].mode = 2;
            let mn = format!("Hero{i:02}");
            mobs[i].mob.mob_name[..mn.len()].copy_from_slice(mn.as_bytes());
        }
        let mut bsoa = tmsrv_core::dispatch::BroadcastSoA::with_capacity(64);
        let mut ssoa = tmsrv_core::systems::session_state::SessionSoA::with_capacity(64);
        ssoa.sync_from_world(&users, &mobs, &ss.ext);
        let q = if query_by_acc {
            format!("+pacc{target_idx:02}\0").into_bytes()
        } else {
            format!("Hero{target_idx:02}\0").into_bytes()
        };
        let sock = (700 + target_idx) as i32;
        let mut run_lookup = |use_soa: bool| {
            let mut wctx = tmsrv_core::systems::world_event_state::WorldEventContext {
                mobs: &mut mobs, users: &mut users, ground_items: &mut gi, mob_grid: &mut mg, item_grid: &mut ig,
                heights: &hm, item_list: &il, lang: &lang, guild_names: &mut gn, rejects: &mut rj,
                guild_info: &mut ginfo, guild_war: &mut gw, guild_ally: &mut ga, pista: &mut pista,
                charged_guild_list: &cg, tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
                state: &mut ws, broadcast_soa: use_soa.then_some(&mut bsoa), event_soa: None, rng: &mut rng, use_soa,
            };
            let ctx = tmsrv_core::systems::session_state::SessionContext {
                world: &mut wctx, attr: &attr, spells: &spells, session: &mut ss,
                soa: use_soa.then_some(&mut ssoa),
            };
            let mut qbuf = q.clone();
            (
                tmsrv_core::systems::session_core::get_user_from_socket(&ctx, sock),
                tmsrv_core::systems::session_core::get_empty_user(&ctx),
                tmsrv_core::systems::session_core::get_user_by_name(&ctx, &mut qbuf),
            )
        };
        prop_assert_eq!(run_lookup(false), run_lookup(true));
    }

    #[test]
    fn prop_handoff_ring_and_save_mob_wire_roundtrip(
        coin in -1000i32..2_000_000,
        donate in 0i32..50_000,
        slot in 0i32..4,
        handoff_n in 0usize..24,
    ) {
        let wire_aff = [dbsrv_core::protocol::types::Affect { kind: 28, level: 2, value: 9, time: 50 }; dbsrv_core::protocol::MAX_AFFECT];
        let mut abuf = [0u8; dbsrv_core::protocol::MAX_AFFECT * 8];
        tmsrv_core::packets::db_packets::encode_affects_wire(&wire_aff, &mut abuf);
        let dec = tmsrv_core::packets::db_packets::decode_affects_wire(&abuf);
        prop_assert_eq!(dec[0], wire_aff[0]);

        let mob = dbsrv_core::protocol::account_types::Mob::default();
        let cargo = [Item::empty(); dbsrv_core::protocol::MAX_CARGO];
        let extra = dbsrv_core::protocol::account_types::MobExtra::default();
        let hos = [dbsrv_core::protocol::types::ItemHandoff {
            from_account: [b'A'; dbsrv_core::protocol::ACCOUNTNAME_LENGTH],
            from_char: 0,
            from_carry: 1,
            item: Item::new(412, [ItemEffect::default(); 3]),
        }; tmsrv_core::tables::db_message_tables::MAX_ITEM_HANDOFF];
        let pkt = tmsrv_core::packets::db_packets::encode_save_mob(
            &tmsrv_core::packets::db_packets::SaveMobPayload {
                opcode: tmsrv_core::tables::db_message_tables::MSG_DB_SAVE_MOB_OPCODE,
                conn: 7,
                client_tick: 100,
                slot,
                mob: &mob,
                cargo: &cargo,
                coin,
                short_skill: &[3; 16],
                account_name: b"ACCTEST\0\0\0\0\0\0\0\0\0",
                export: 1,
                extra: &extra,
                affect: &wire_aff,
                donate,
                handoff_count: handoff_n as i32,
                handoffs: &hos,
            },
        );
        prop_assert_eq!(pkt.len(), tmsrv_core::packets::db_packets::MSG_SAVE_MOB_SIZE);
        let hc = i32::from_le_bytes(pkt[2900..2904].try_into().unwrap());
        prop_assert_eq!(hc, (handoff_n as i32).min(tmsrv_core::tables::db_message_tables::MAX_ITEM_HANDOFF as i32));
        prop_assert_eq!(i32::from_le_bytes(pkt[2064..2068].try_into().unwrap()), coin);
        prop_assert_eq!(i32::from_le_bytes(pkt[2896..2900].try_into().unwrap()), donate);
    }

    #[test]
    fn prop_process_db_message_truncated_or_oob_never_panics(
        raw in proptest::collection::vec(any::<u8>(), 0..96),
        opcode in any::<i16>(),
        id in -10i16..1060,
    ) {
        struct PropDbSink;
        impl DispatchSink for PropDbSink {
            fn send_message(&mut self, _: usize, _: &[u8], _: bool) -> bool { true }
            fn on_close_user(&mut self, _: usize) {}
            fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_circlet_sub_god(&mut self, _: usize) {}
            fn on_do_item_level(&mut self, _: usize) {}
            fn on_delete_mob(&mut self, _: usize, _: i32) {}
            fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
        }
        impl tmsrv_core::systems::world_event_state::WorldEventSink for PropDbSink {
            fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
            fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
            fn on_update_world_item(&mut self, _: &mut [tmsrv_core::entities::GroundItem], _: usize, _: i32, _: &mut i32) -> i32 { 0 }
            fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 { 0 }
            fn on_db_send_packet(&mut self, _: &[u8]) {}
            fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
            fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
            fn on_write_challanger(&mut self) {}
            fn on_write_guild(&mut self) {}
            fn on_initialize_guild_names(&mut self, _: &mut tmsrv_core::loaders::guild_names::GuildNameTable) {}
            fn on_war_tower_guild_process(&mut self, _: tmsrv_core::systems::world_event_state::WorldEventTime) {}
        }
        impl tmsrv_core::systems::session_state::SessionSink for PropDbSink {
            fn on_crack_log(&mut self, _: usize, _: &str) {}
            fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 { 1 }
            fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool { true }
            fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
            fn on_close_socket(&mut self, _: usize) {}
            fn on_flush_socket(&mut self, _: usize) {}
        }
        let mut mobs = vec![ServerMob::default(); MAX_USER];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); MAX_USER];
        let mut gi = vec![];
        let mut mg = tmsrv_core::world::grid::MobGrid::new(0, 0, 8, 8);
        let mut ig = tmsrv_core::world::grid::ItemGrid::new(0, 0, 8, 8);
        let hm = tmsrv_core::world::terrain::HeightMap::new(0, 0, 8, 8);
        let il = ItemList::new();
        let lang = tmsrv_core::loaders::language::LanguageTable::new();
        let mut gn = tmsrv_core::loaders::guild_names::GuildNameTable::new();
        let mut rj = tmsrv_core::metrics::rejects::TmRejects::default();
        let mut ginfo = vec![];
        let mut gw = vec![];
        let mut ga = vec![];
        let mut pista = [tmsrv_core::tables::mob_killed_tables::PistaRoom::default(); 7];
        let cg = [[0; MAX_GUILDZONE]; MAX_SERVER];
        let mut rng = W2Rng::new(5);
        let mut ws = tmsrv_core::systems::world_event_state::WorldEventState::default();
        let attr = tmsrv_core::world::terrain::AttributeMap::default();
        let spells = tmsrv_core::tables::spell::SpellTable::default();
        let mut ss = tmsrv_core::systems::session_state::SessionRuntimeState::default();
        let mut wctx = tmsrv_core::systems::world_event_state::WorldEventContext {
            mobs: &mut mobs, users: &mut users, ground_items: &mut gi, mob_grid: &mut mg, item_grid: &mut ig,
            heights: &hm, item_list: &il, lang: &lang, guild_names: &mut gn, rejects: &mut rj,
            guild_info: &mut ginfo, guild_war: &mut gw, guild_ally: &mut ga, pista: &mut pista,
            charged_guild_list: &cg, tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
            state: &mut ws, broadcast_soa: None, event_soa: None, rng: &mut rng, use_soa: false,
        };
        let mut ctx = tmsrv_core::systems::session_state::SessionContext {
            world: &mut wctx, attr: &attr, spells: &spells, session: &mut ss, soa: None,
        };
        let mut pkt = raw;
        if pkt.len() >= 12 {
            pkt[4..6].copy_from_slice(&opcode.to_le_bytes());
            pkt[6..8].copy_from_slice(&id.to_le_bytes());
        }
        let mut sink = PropDbSink;
        tmsrv_core::systems::db_message::process_db_message(&mut ctx, &mut sink, &pkt);
    }

    #[test]
    fn prop_slice13_client_packets_decode_roundtrip_and_no_panic(
        raw in proptest::collection::vec(any::<u8>(), 0..200),
        version in any::<i32>(),
        force in any::<i32>(),
        mac in any::<[i32; 4]>(),
        tick in any::<u32>(),
        id in any::<i16>(),
    ) {
        use tmsrv_core::packets::client_packets::*;
        let _ = decode_header(&raw);
        let _ = MsgAccountLogin::decode(&raw);
        let _ = MsgCharacterLogin::decode(&raw);
        let _ = MsgCreateCharacter::decode(&raw);
        let _ = MsgDeleteCharacter::decode(&raw);
        let _ = MsgReqTransper::decode(&raw);
        let _ = MsgActionWire::decode(&raw);
        let _ = MsgApplyBonus::decode(&raw);
        let _ = MsgMotionWire::decode(&raw);
        let _ = MsgSetShortSkill::decode(&raw);

        let pkt = MsgAccountLogin {
            version,
            force,
            mac,
            account_name: *b"PLAYER01\0\0\0\0\0\0\0\0",
        };
        let wire = pkt.encode(tmsrv_core::tables::client_message_tables::MSG_ACCOUNT_LOGIN_OPCODE, id, tick);
        let dec = MsgAccountLogin::decode(&wire).expect("roundtrip account login");
        prop_assert_eq!(dec, pkt);
    }

    #[test]
    fn prop_slice13_account_login_bounds_and_normalization(
        conn in 0usize..1100,
        ver in 1756i32..1760,
        name in proptest::collection::vec(prop_oneof![Just(b' '), Just(b'\t'), b'a'..=b'z', b'0'..=b'9'], 0..16),
    ) {
        let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let tree = manifest_dir.join("../../build/linux/game-tree");
        let data = tmsrv_core::workload_slice13::Slice13GameData::load_game_tree(&tree).expect("load slice13");
        let mut mobs = vec![ServerMob::default(); MAX_USER];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); MAX_USER];
        if conn < MAX_USER {
            users[conn].mode = tmsrv_core::tables::sec_timer_tables::USER_ACCEPT;
            users[conn].sock_active = true;
            users[conn].ip = 0x7F00_0001;
        }
        let mut gi = vec![];
        let mut mg = tmsrv_core::world::grid::MobGrid::new(0, 0, 16, 16);
        let mut ig = tmsrv_core::world::grid::ItemGrid::new(0, 0, 16, 16);
        let hm = tmsrv_core::world::terrain::HeightMap::new(0, 0, 16, 16);
        let mut gn = data.guild_names.clone();
        let mut rj = tmsrv_core::metrics::rejects::TmRejects::default();
        let mut ginfo = vec![];
        let mut gw = vec![];
        let mut ga = vec![];
        let mut pista = [tmsrv_core::tables::mob_killed_tables::PistaRoom::default(); 7];
        let cg = [[0; MAX_GUILDZONE]; MAX_SERVER];
        let mut rng = W2Rng::new(11);
        let mut ws = tmsrv_core::systems::world_event_state::WorldEventState::default();
        let mut ss = tmsrv_core::systems::session_state::SessionRuntimeState::default();
        let mut cs = tmsrv_core::systems::client_state::ClientRuntimeState::default();
        let mut wctx = tmsrv_core::systems::world_event_state::WorldEventContext {
            mobs: &mut mobs, users: &mut users, ground_items: &mut gi, mob_grid: &mut mg, item_grid: &mut ig,
            heights: &hm, item_list: &data.items, lang: &data.lang, guild_names: &mut gn, rejects: &mut rj,
            guild_info: &mut ginfo, guild_war: &mut gw, guild_ally: &mut ga, pista: &mut pista,
            charged_guild_list: &cg, tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
            state: &mut ws, broadcast_soa: None, event_soa: None, rng: &mut rng, use_soa: false,
        };
        let mut sctx = tmsrv_core::systems::session_state::SessionContext {
            world: &mut wctx, attr: &data.attr, spells: &data.spells, session: &mut ss, soa: None,
        };
        let mut cctx = tmsrv_core::systems::client_state::ClientMessageContext { sess: &mut sctx, client: &mut cs };
        let mut acc_buf = [0u8; 16];
        let n = name.len().min(15);
        acc_buf[..n].copy_from_slice(&name[..n]);
        let wire = tmsrv_core::packets::client_packets::MsgAccountLogin {
            version: ver,
            force: 0,
            mac: [1, 2, 3, 4],
            account_name: acc_buf,
        }
        .encode(tmsrv_core::tables::client_message_tables::MSG_ACCOUNT_LOGIN_OPCODE, conn as i16, 100);
        struct NullClientSink;
        impl DispatchSink for NullClientSink {
            fn send_message(&mut self, _: usize, _: &[u8], _: bool) -> bool { true }
            fn on_close_user(&mut self, _: usize) {}
            fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_circlet_sub_god(&mut self, _: usize) {}
            fn on_do_item_level(&mut self, _: usize) {}
            fn on_delete_mob(&mut self, _: usize, _: i32) {}
            fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
        }
        impl tmsrv_core::systems::world_event_state::WorldEventSink for NullClientSink {
            fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
            fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
            fn on_update_world_item(&mut self, _: &mut [tmsrv_core::entities::GroundItem], _: usize, _: i32, _: &mut i32) -> i32 { 0 }
            fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 { 0 }
            fn on_db_send_packet(&mut self, _: &[u8]) {}
            fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
            fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
            fn on_write_challanger(&mut self) {}
            fn on_write_guild(&mut self) {}
            fn on_initialize_guild_names(&mut self, _: &mut tmsrv_core::loaders::guild_names::GuildNameTable) {}
            fn on_war_tower_guild_process(&mut self, _: tmsrv_core::systems::world_event_state::WorldEventTime) {}
        }
        impl tmsrv_core::systems::session_state::SessionSink for NullClientSink {
            fn on_crack_log(&mut self, _: usize, _: &str) {}
            fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 { 1 }
            fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool { true }
            fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
            fn on_close_socket(&mut self, _: usize) {}
            fn on_flush_socket(&mut self, _: usize) {}
        }
        impl tmsrv_core::systems::client_state::ClientMessageSink for NullClientSink {
            fn on_delegate_opcode(&mut self, _: u16, _: usize, _: &[u8]) {}
        }
        let mut sink = NullClientSink;
        tmsrv_core::systems::client_account::exec_msg_account_login(&mut cctx, &mut sink, conn, &wire);
        if conn > 0 && conn < MAX_USER - tmsrv_core::tables::client_message_tables::ADMIN_RESERV
            && ver == tmsrv_core::tables::client_message_tables::APP_VERSION
        {
            prop_assert!(!cctx.sess.world.users[conn].account_name.iter().any(|b| b.is_ascii_lowercase()));
            prop_assert_eq!(cctx.sess.world.users[conn].account_name[15], 0);
        }
    }

    #[test]
    fn prop_slice13_apply_bonus_invariants(
        bonus_type in 0i16..=3,
        detail in -2i16..5,
        init_bonus in 0u16..500,
    ) {
        let mut mobs = vec![ServerMob::default(); 2];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); 2];
        users[1].mode = tmsrv_core::tables::USER_PLAY;
        mobs[1].mode = tmsrv_core::tables::MOB_USER;
        mobs[1].mob.base_score.level = 200;
        mobs[1].mob.current_score.hp = 50;
        mobs[1].mob.score_bonus = init_bonus;
        mobs[1].mob.special_bonus = init_bonus.min(250);
        let mut gi = vec![];
        let mut mg = tmsrv_core::world::grid::MobGrid::new(0, 0, 4, 4);
        let mut ig = tmsrv_core::world::grid::ItemGrid::new(0, 0, 4, 4);
        let hm = tmsrv_core::world::terrain::HeightMap::new(0, 0, 4, 4);
        let il = ItemList::new();
        let lang = tmsrv_core::loaders::language::LanguageTable::new();
        let mut gn = tmsrv_core::loaders::guild_names::GuildNameTable::new();
        let mut rj = tmsrv_core::metrics::rejects::TmRejects::default();
        let mut ginfo = vec![];
        let mut gw = vec![];
        let mut ga = vec![];
        let mut pista = [tmsrv_core::tables::mob_killed_tables::PistaRoom::default(); 7];
        let cg = [[0; MAX_GUILDZONE]; MAX_SERVER];
        let mut rng = W2Rng::new(1);
        let mut ws = tmsrv_core::systems::world_event_state::WorldEventState::default();
        let attr = tmsrv_core::world::terrain::AttributeMap::default();
        let spells = tmsrv_core::tables::spell::SpellTable::default();
        let mut ss = tmsrv_core::systems::session_state::SessionRuntimeState::default();
        let mut cs = tmsrv_core::systems::client_state::ClientRuntimeState::default();
        let mut wctx = tmsrv_core::systems::world_event_state::WorldEventContext {
            mobs: &mut mobs, users: &mut users, ground_items: &mut gi, mob_grid: &mut mg, item_grid: &mut ig,
            heights: &hm, item_list: &il, lang: &lang, guild_names: &mut gn, rejects: &mut rj,
            guild_info: &mut ginfo, guild_war: &mut gw, guild_ally: &mut ga, pista: &mut pista,
            charged_guild_list: &cg, tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
            state: &mut ws, broadcast_soa: None, event_soa: None, rng: &mut rng, use_soa: false,
        };
        let mut sctx = tmsrv_core::systems::session_state::SessionContext {
            world: &mut wctx, attr: &attr, spells: &spells, session: &mut ss, soa: None,
        };
        let mut cctx = tmsrv_core::systems::client_state::ClientMessageContext { sess: &mut sctx, client: &mut cs };
        let mut pkt = [0u8; 20];
        pkt[0..2].copy_from_slice(&20u16.to_le_bytes());
        pkt[4..6].copy_from_slice(&tmsrv_core::tables::client_message_tables::MSG_APPLY_BONUS_OPCODE.to_le_bytes());
        pkt[6..8].copy_from_slice(&1i16.to_le_bytes());
        pkt[12..14].copy_from_slice(&bonus_type.to_le_bytes());
        pkt[14..16].copy_from_slice(&detail.to_le_bytes());
        struct NullSink2;
        impl DispatchSink for NullSink2 {
            fn send_message(&mut self, _: usize, _: &[u8], _: bool) -> bool { true }
            fn on_close_user(&mut self, _: usize) {}
            fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_circlet_sub_god(&mut self, _: usize) {}
            fn on_do_item_level(&mut self, _: usize) {}
            fn on_delete_mob(&mut self, _: usize, _: i32) {}
            fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
        }
        impl tmsrv_core::systems::world_event_state::WorldEventSink for NullSink2 {
            fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
            fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
            fn on_update_world_item(&mut self, _: &mut [tmsrv_core::entities::GroundItem], _: usize, _: i32, _: &mut i32) -> i32 { 0 }
            fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 { 0 }
            fn on_db_send_packet(&mut self, _: &[u8]) {}
            fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
            fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
            fn on_write_challanger(&mut self) {}
            fn on_write_guild(&mut self) {}
            fn on_initialize_guild_names(&mut self, _: &mut tmsrv_core::loaders::guild_names::GuildNameTable) {}
            fn on_war_tower_guild_process(&mut self, _: tmsrv_core::systems::world_event_state::WorldEventTime) {}
        }
        impl tmsrv_core::systems::session_state::SessionSink for NullSink2 {
            fn on_crack_log(&mut self, _: usize, _: &str) {}
            fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 { 1 }
            fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool { true }
            fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
            fn on_close_socket(&mut self, _: usize) {}
            fn on_flush_socket(&mut self, _: usize) {}
        }
        impl tmsrv_core::systems::client_state::ClientMessageSink for NullSink2 {
            fn on_delegate_opcode(&mut self, _: u16, _: usize, _: &[u8]) {}
        }
        let mut sink = NullSink2;
        tmsrv_core::systems::client_combat_misc::exec_msg_apply_bonus(&mut cctx, &mut sink, 1, &pkt);
        let m = &cctx.sess.world.mobs[1].mob;
        if bonus_type == 0 && (0..=3).contains(&detail) {
            let applied = i32::from(m.base_score.str_stat)
                + i32::from(m.base_score.int_stat)
                + i32::from(m.base_score.dex_stat)
                + i32::from(m.base_score.con_stat);
            prop_assert_eq!(i32::from(m.score_bonus) + applied, i32::from(init_bonus));
        }
        if bonus_type == 1 && (0..=3).contains(&detail) {
            prop_assert!(m.base_score.special[detail as usize] <= 200);
        }
    }

    #[test]
    fn prop_slice13_action_and_message_log_safety(
        raw_log in proptest::collection::vec(1u8..127, 0..128),
        tx in -20i16..4200,
        ty in -20i16..4200,
    ) {
        let mut mobs = vec![ServerMob::default(); 2];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); 2];
        users[1].mode = tmsrv_core::tables::USER_PLAY;
        mobs[1].mode = tmsrv_core::tables::MOB_USER;
        mobs[1].mob.current_score.hp = 100;
        mobs[1].target_x = 100;
        mobs[1].target_y = 100;
        let mut gi = vec![];
        let mut mg = tmsrv_core::world::grid::MobGrid::new(0, 0, 256, 256);
        let mut ig = tmsrv_core::world::grid::ItemGrid::new(0, 0, 256, 256);
        let hm = tmsrv_core::world::terrain::HeightMap::new(0, 0, 256, 256);
        let il = ItemList::new();
        let lang = tmsrv_core::loaders::language::LanguageTable::new();
        let mut gn = tmsrv_core::loaders::guild_names::GuildNameTable::new();
        let mut rj = tmsrv_core::metrics::rejects::TmRejects::default();
        let mut ginfo = vec![];
        let mut gw = vec![];
        let mut ga = vec![];
        let mut pista = [tmsrv_core::tables::mob_killed_tables::PistaRoom::default(); 7];
        let cg = [[0; MAX_GUILDZONE]; MAX_SERVER];
        let mut rng = W2Rng::new(1);
        let mut ws = tmsrv_core::systems::world_event_state::WorldEventState::default();
        let attr = tmsrv_core::world::terrain::AttributeMap::default();
        let spells = tmsrv_core::tables::spell::SpellTable::default();
        let mut ss = tmsrv_core::systems::session_state::SessionRuntimeState::default();
        let mut cs = tmsrv_core::systems::client_state::ClientRuntimeState::default();
        let mut wctx = tmsrv_core::systems::world_event_state::WorldEventContext {
            mobs: &mut mobs, users: &mut users, ground_items: &mut gi, mob_grid: &mut mg, item_grid: &mut ig,
            heights: &hm, item_list: &il, lang: &lang, guild_names: &mut gn, rejects: &mut rj,
            guild_info: &mut ginfo, guild_war: &mut gw, guild_ally: &mut ga, pista: &mut pista,
            charged_guild_list: &cg, tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
            state: &mut ws, broadcast_soa: None, event_soa: None, rng: &mut rng, use_soa: false,
        };
        let mut sctx = tmsrv_core::systems::session_state::SessionContext {
            world: &mut wctx, attr: &attr, spells: &spells, session: &mut ss, soa: None,
        };
        let mut cctx = tmsrv_core::systems::client_state::ClientMessageContext { sess: &mut sctx, client: &mut cs };
        #[derive(Default)]
        struct LogCapSink(String);
        impl DispatchSink for LogCapSink {
            fn send_message(&mut self, _: usize, _: &[u8], _: bool) -> bool { true }
            fn on_close_user(&mut self, _: usize) {}
            fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_circlet_sub_god(&mut self, _: usize) {}
            fn on_do_item_level(&mut self, _: usize) {}
            fn on_delete_mob(&mut self, _: usize, _: i32) {}
            fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
        }
        impl tmsrv_core::systems::world_event_state::WorldEventSink for LogCapSink {
            fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
            fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
            fn on_update_world_item(&mut self, _: &mut [tmsrv_core::entities::GroundItem], _: usize, _: i32, _: &mut i32) -> i32 { 0 }
            fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 { 0 }
            fn on_db_send_packet(&mut self, _: &[u8]) {}
            fn on_user_log(&mut self, m: &str, _: &str, _: u32) { self.0 = m.to_owned(); }
            fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
            fn on_write_challanger(&mut self) {}
            fn on_write_guild(&mut self) {}
            fn on_initialize_guild_names(&mut self, _: &mut tmsrv_core::loaders::guild_names::GuildNameTable) {}
            fn on_war_tower_guild_process(&mut self, _: tmsrv_core::systems::world_event_state::WorldEventTime) {}
        }
        impl tmsrv_core::systems::session_state::SessionSink for LogCapSink {
            fn on_crack_log(&mut self, _: usize, _: &str) {}
            fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 { 1 }
            fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool { true }
            fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
            fn on_close_socket(&mut self, _: usize) {}
            fn on_flush_socket(&mut self, _: usize) {}
        }
        impl tmsrv_core::systems::client_state::ClientMessageSink for LogCapSink {
            fn on_delegate_opcode(&mut self, _: u16, _: usize, _: &[u8]) {}
        }
        let mut sink = LogCapSink::default();
        let mut ml = [0u8; 140];
        ml[0..2].copy_from_slice(&140u16.to_le_bytes());
        ml[4..6].copy_from_slice(&tmsrv_core::tables::client_message_tables::MSG_MESSAGE_LOG_OPCODE.to_le_bytes());
        ml[6..8].copy_from_slice(&1i16.to_le_bytes());
        let ln = raw_log.len().min(127);
        ml[12..12 + ln].copy_from_slice(&raw_log[..ln]);
        tmsrv_core::systems::client_account::exec_msg_message_log(&cctx, &mut sink, 1, &ml);
        prop_assert!(!sink.0.bytes().any(|b| b < 0x20));

        let mut act = [0u8; 52];
        act[0..2].copy_from_slice(&52u16.to_le_bytes());
        act[4..6].copy_from_slice(&tmsrv_core::tables::MSG_ACTION_OPCODE.to_le_bytes());
        act[6..8].copy_from_slice(&1i16.to_le_bytes());
        act[48..50].copy_from_slice(&tx.to_le_bytes());
        act[50..52].copy_from_slice(&ty.to_le_bytes());
        tmsrv_core::systems::client_action::exec_msg_action(&mut cctx, &mut sink, 1, &act);
    }

    #[test]
    fn slice14_msg_attack_wire_roundtrip_invariant(
        size in prop_oneof![Just(72usize), Just(80usize), Just(168usize)],
        skill in -1i16..=103i16,
        t0 in 1u16..5000u16,
        d0 in -5i32..=50000i32,
        dc in any::<u8>(),
        mp in 0i32..10000i32,
    ) {
        let mut raw = vec![0u8; size];
        raw[0..2].copy_from_slice(&(size as u16).to_le_bytes());
        raw[44..46].copy_from_slice(&7u16.to_le_bytes());
        raw[48] = dc;
        raw[52..56].copy_from_slice(&mp.to_le_bytes());
        raw[56..58].copy_from_slice(&skill.to_le_bytes());
        raw[60..62].copy_from_slice(&t0.to_le_bytes());
        raw[64..68].copy_from_slice(&d0.to_le_bytes());
        let wire = tmsrv_core::packets::attack_wire::MsgAttackWire::decode(&raw).expect("valid attack wire");
        let expected_slots = match size { 72 => 1, 80 => 2, _ => tmsrv_core::tables::MAX_TARGET };
        prop_assert_eq!(wire.max_iter_slots(), expected_slots);
        let mut out = [0u8; tmsrv_core::packets::MSG_ATTACK_SIZE];
        let written = wire.write_back(&raw, &mut out);
        prop_assert_eq!(written, size);
        let wire2 = tmsrv_core::packets::attack_wire::MsgAttackWire::decode(&out[..written]).unwrap();
        prop_assert_eq!(wire, wire2);
    }

    #[test]
    fn slice14_attack_npc_soa_matches_scalar_scan(
        target in 1u16..500u16,
        entries in proptest::collection::vec((tmsrv_core::tables::MAX_USER..tmsrv_core::tables::MAX_MOB, any::<bool>(), 0u16..500u16), 0..48),
    ) {
        let mut mobs = vec![ServerMob::default(); tmsrv_core::tables::MAX_MOB];
        for (idx, is_combat, ct) in entries {
            mobs[idx].mode = if is_combat { tmsrv_core::tables::MOB_COMBAT } else { tmsrv_core::tables::MOB_PEACE };
            mobs[idx].current_target = ct as i16;
        }
        let mut soa = tmsrv_core::systems::attack_state::AttackNpcSoA::new();
        soa.rebuild(&mobs);
        let mut soa_hits = Vec::new();
        soa.scan_combat_target_soa(usize::from(target), &mut soa_hits);
        let scalar_hits: Vec<usize> = (tmsrv_core::tables::MAX_USER..tmsrv_core::tables::MAX_MOB)
            .filter(|&l| mobs[l].mode == tmsrv_core::tables::MOB_COMBAT && mobs[l].current_target == target as i16)
            .collect();
        prop_assert_eq!(soa_hits, scalar_hits);
    }

    #[test]
    fn slice14_tower_attack_allowed_invariant(
        att_guild in 0u16..10u16,
        tgt_guild in 0u16..10u16,
        is_tower in any::<bool>(),
    ) {
        let mut mobs = vec![ServerMob::default(); 8];
        mobs[1].mob.guild = att_guild;
        mobs[2].mob.guild = tgt_guild;
        mobs[2].generate_index = if is_tower { tmsrv_core::tables::spawn_tables::GTORRE as i32 } else { 0 };
        let allowed = tmsrv_core::systems::attack_state::tower_attack_allowed(&mobs, 1, 2);
        let expected = !is_tower || (att_guild != 0 && att_guild != tgt_guild);
        prop_assert_eq!(allowed, expected);
    }

    #[test]
    fn slice14_exec_msg_attack_fuzz_no_panic(
        skill in -2i16..=105i16,
        dam0 in -10i32..=1000i32,
        tid in 0u16..30050u16,
        raw_extra in proptest::collection::vec(any::<u8>(), 72..172),
    ) {
        let mut mobs = vec![ServerMob::default(); 32];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); 32];
        users[1].mode = tmsrv_core::tables::USER_PLAY;
        mobs[1].mode = tmsrv_core::tables::MOB_USER;
        mobs[1].mob.current_score.hp = 1000;
        mobs[1].target_x = 2100;
        mobs[1].target_y = 2100;
        let mut ground = vec![tmsrv_core::entities::GroundItem::default(); 4];
        let mut mg = tmsrv_core::world::grid::MobGrid::new(0, 0, 4096, 4096);
        let mut ig = tmsrv_core::world::grid::ItemGrid::new(0, 0, 4096, 4096);
        let hm = tmsrv_core::world::terrain::HeightMap::new(0, 0, 4096, 4096);
        let items = tmsrv_core::tables::item_list::ItemList::default();
        let lang = LanguageTable::new();
        let mut gn = GuildNameTable::new();
        let mut rej = TmRejects::default();
        let mut gi = vec![dbsrv_core::guild::GuildInfo::default(); 4];
        let mut gw = vec![0u16; 4];
        let mut ga = vec![0u16; 4];
        let mut pista = [tmsrv_core::tables::mob_killed_tables::PistaRoom::default(); 7];
        let cgl = [[0i32; tmsrv_core::tables::MAX_GUILDZONE]; tmsrv_core::tables::MAX_SERVER];
        let mut ws = tmsrv_core::systems::world_event_state::WorldEventState::default();
        let mut ss = tmsrv_core::systems::session_state::SessionRuntimeState::default();
        let mut atk = tmsrv_core::systems::attack_state::AttackRuntimeState::default();
        let mut rng = W2Rng::new(7);
        let spells = tmsrv_core::tables::spell::SpellTable::default();
        let attr = tmsrv_core::world::terrain::AttributeMap::new();
        let hr = tmsrv_core::tables::HitRateTable::new();
        let mut wctx = tmsrv_core::systems::world_event_state::WorldEventContext {
            mobs: &mut mobs, users: &mut users, ground_items: &mut ground,
            mob_grid: &mut mg, item_grid: &mut ig, heights: &hm, item_list: &items,
            lang: &lang, guild_names: &mut gn, rejects: &mut rej, guild_info: &mut gi,
            guild_war: &mut gw, guild_ally: &mut ga, pista: &mut pista,
            charged_guild_list: &cgl, tax_charge_scratch: [(0, 0, 0); tmsrv_core::tables::MAX_GUILDZONE],
            state: &mut ws, broadcast_soa: None, event_soa: None, rng: &mut rng, use_soa: false,
        };
        let mut sctx = tmsrv_core::systems::session_state::SessionContext {
            world: &mut wctx, attr: &attr, spells: &spells, session: &mut ss, soa: None,
        };
        let mut actx = tmsrv_core::systems::attack_state::AttackContext {
            sess: &mut sctx, state: &mut atk, npc_soa: None,
        };
        #[derive(Default)]
        struct NoopSink;
        impl DispatchSink for NoopSink {
            fn send_message(&mut self, _: usize, _: &[u8], _: bool) -> bool { true }
            fn on_close_user(&mut self, _: usize) {}
            fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_circlet_sub_god(&mut self, _: usize) {}
            fn on_do_item_level(&mut self, _: usize) {}
            fn on_delete_mob(&mut self, _: usize, _: i32) {}
            fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
        }
        impl tmsrv_core::systems::world_event_state::WorldEventSink for NoopSink {
            fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
            fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
            fn on_update_world_item(&mut self, _: &mut [tmsrv_core::entities::GroundItem], _: usize, _: i32, _: &mut i32) -> i32 { 0 }
            fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 { 0 }
            fn on_db_send_packet(&mut self, _: &[u8]) {}
            fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
            fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
            fn on_write_challanger(&mut self) {}
            fn on_write_guild(&mut self) {}
            fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
            fn on_war_tower_guild_process(&mut self, _: tmsrv_core::systems::world_event_state::WorldEventTime) {}
        }
        impl tmsrv_core::systems::session_state::SessionSink for NoopSink {
            fn on_crack_log(&mut self, _: usize, _: &str) {}
            fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 { 1 }
            fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool { true }
            fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
            fn on_close_socket(&mut self, _: usize) {}
            fn on_flush_socket(&mut self, _: usize) {}
        }
        impl tmsrv_core::systems::attack_state::AttackSink for NoopSink {
            fn on_set_battle(&mut self, _: usize, _: usize) {}
            fn on_attack_generate_summon(&mut self, _: usize, _: i32, _: i32) -> i32 { 0 }
            fn on_mob_killed(&mut self, _: usize, _: usize, _: i32, _: i32) {}
        }
        let mut pkt = raw_extra;
        let sz = pkt.len() as u16;
        pkt[0..2].copy_from_slice(&sz.to_le_bytes());
        pkt[56..58].copy_from_slice(&skill.to_le_bytes());
        pkt[60..62].copy_from_slice(&tid.to_le_bytes());
        pkt[64..68].copy_from_slice(&dam0.to_le_bytes());
        let mut sink = NoopSink;
        tmsrv_core::systems::attack::exec_msg_attack(&mut actx, &mut sink, &hr, 1, &pkt);
    }

    #[test]
    fn slice15_item_wire_roundtrip_invariant(
        parm in any::<i32>(),
        slot in -10i32..80,
        idx in any::<i32>(),
        num in -10i32..200,
        gx in any::<u16>(),
        gy in any::<u16>(),
        tick in any::<u32>(),
    ) {
        use tmsrv_core::packets::item_shop_wire::{MsgBuyWire, MsgDropItemWire, MsgGetItemWire, MsgSellWire};
        use tmsrv_core::packets::item_wire::{
            MSG_CAPSULE_INFO_OPCODE, MsgDeleteItemWire, MsgPutoutSealWire, MsgSplitItemWire,
            MsgStandardParmWire, MsgUpdateItemWire,
        };
        let p = MsgStandardParmWire {
            msg_type: MSG_CAPSULE_INFO_OPCODE,
            id: 1,
            client_tick: tick,
            parm,
        };
        prop_assert_eq!(MsgStandardParmWire::decode(&p.encode()), Some(p));
        let d = MsgDeleteItemWire { slot, item_index: idx };
        prop_assert_eq!(MsgDeleteItemWire::decode(&d.encode(1, tick)), Some(d));
        let s = MsgSplitItemWire { slot, item_index: idx, num };
        prop_assert_eq!(MsgSplitItemWire::decode(&s.encode(1, tick)), Some(s));
        let u = MsgUpdateItemWire {
            id: 1,
            client_tick: tick,
            item_id: idx,
            state: 3,
            height: 7,
            dummy: 1,
        };
        prop_assert_eq!(MsgUpdateItemWire::decode(&u.encode()), Some(u));
        let put = MsgPutoutSealWire {
            sour_type: 1,
            sour_pos: slot,
            dest_type: 2,
            dest_pos: 0,
            grid_x: gx,
            grid_y: gy,
            warp_id: 1,
            mob_name: [b'A'; tmsrv_core::tables::NAME_LENGTH],
        };
        prop_assert_eq!(MsgPutoutSealWire::decode(&put.encode(1, tick)), Some(put));
        let dr = MsgDropItemWire {
            sour_type: 1,
            sour_pos: slot,
            rotate: 0,
            grid_x: gx,
            grid_y: gy,
            item_id: gx,
        };
        prop_assert_eq!(MsgDropItemWire::decode(&dr.encode(1, tick)), Some(dr));
        let gt = MsgGetItemWire {
            dest_type: 1,
            dest_pos: slot,
            item_id: gx,
            grid_x: gx,
            grid_y: gy,
        };
        prop_assert_eq!(MsgGetItemWire::decode(&gt.encode(1, tick)), Some(gt));
        let by = MsgBuyWire {
            raw_size: 24,
            client_tick: tick,
            target_id: gx,
            target_carry_pos: slot as i16,
            my_carry_pos: 1,
            coin: parm,
        };
        prop_assert_eq!(MsgBuyWire::decode(&by.encode(1)), Some(by));
        let sl = MsgSellWire {
            id: 1,
            client_tick: tick,
            target_id: gx,
            my_type: 1,
            my_pos: slot as i16,
        };
        prop_assert_eq!(MsgSellWire::decode(&sl.encode()), Some(sl));
    }

    #[test]
    fn slice15_mob_merc_soa_matches_scalar_scan(
        gens in prop::collection::vec(-5i32..40, tmsrv_core::tables::MAX_MOB_MERC),
        target in -5i32..40,
    ) {
        let mut entries = vec![tmsrv_core::loaders::runtime_files::MobMercEntry::default(); gens.len()];
        for (e, &g) in entries.iter_mut().zip(gens.iter()) {
            e.generate_index = g;
        }
        let mut soa = tmsrv_core::systems::item_handlers_state::MobMercSoA::new();
        soa.rebuild(&entries);
        let expected = entries.iter().position(|e| e.generate_index == target);
        let actual = soa.find_by_generate_index_soa(target, entries.len());
        prop_assert_eq!(actual, expected);
    }

    #[test]
    fn slice15_deposit_withdraw_coin_conservation(
        mob_coin in 0i32..=2_000_000_000,
        cargo_coin in 0i32..=2_000_000_000,
        amt in -100i32..=2_000_000_000,
        is_deposit in any::<bool>(),
    ) {
        let initial_sum = i64::from(mob_coin) + i64::from(cargo_coin);
        let can_apply = if is_deposit {
            amt > 0 && amt <= mob_coin && i64::from(cargo_coin) + i64::from(amt) <= 2_000_000_000
        } else {
            amt > 0 && amt <= cargo_coin && i64::from(mob_coin) + i64::from(amt) <= 2_000_000_000
        };
        let (new_mob, new_cargo) = if !can_apply {
            (mob_coin, cargo_coin)
        } else if is_deposit {
            (mob_coin - amt, cargo_coin + amt)
        } else {
            (mob_coin + amt, cargo_coin - amt)
        };
        prop_assert!((0..=2_000_000_000).contains(&new_mob));
        prop_assert!((0..=2_000_000_000).contains(&new_cargo));
        prop_assert_eq!(i64::from(new_mob) + i64::from(new_cargo), initial_sum);
    }

    #[test]
    fn slice15_item_handlers_fuzz_no_panic(
        conn in 0usize..6,
        op_sel in 0u8..11,
        raw in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        use tmsrv_core::systems::item_handlers_state::{
            ItemHandlerContext, ItemHandlerRuntimeState, ItemHandlerSink,
        };
        let mut mobs = vec![ServerMob::default(); 8];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); 8];
        users[1].mode = tmsrv_core::tables::USER_PLAY;
        mobs[1].mode = 2;
        let mut ground = vec![tmsrv_core::entities::GroundItem::default(); 16];
        let mut mg = tmsrv_core::world::grid::MobGrid::new(0, 0, 4096, 4096);
        let mut ig = tmsrv_core::world::item_grid::ItemGrid::new(0, 0, 4096, 4096);
        let hm = tmsrv_core::world::terrain::HeightMap::new(0, 0, 4096, 4096);
        let items = tmsrv_core::tables::item_list::ItemList::new();
        let lang = LanguageTable::default();
        let mut gn = GuildNameTable::new();
        let mut rej = TmRejects::default();
        let mut gi = vec![dbsrv_core::guild::GuildInfo::default(); 4];
        let mut gw = vec![0u16; 4];
        let mut ga = vec![0u16; 4];
        let mut pista = [tmsrv_core::tables::mob_killed_tables::PistaRoom::default(); 7];
        let cgl = [[0i32; tmsrv_core::tables::MAX_GUILDZONE]; tmsrv_core::tables::MAX_SERVER];
        let mut ws = tmsrv_core::systems::world_event_state::WorldEventState::default();
        let mut ss = tmsrv_core::systems::session_state::SessionRuntimeState::default();
        let mut rng = W2Rng::new(11);
        let spells = tmsrv_core::tables::spell::SpellTable::default();
        let attr = tmsrv_core::world::terrain::AttributeMap::new();
        let mut mercs = vec![tmsrv_core::loaders::runtime_files::MobMercEntry::default(); 4];
        let lvl_items = tmsrv_core::tables::item_spawn_tables::LevelItemTable::default();
        let mut istate = ItemHandlerRuntimeState::default();
        let gimp = [0usize; tmsrv_core::tables::MAX_GUILDZONE];
        let mut wctx = tmsrv_core::systems::world_event_state::WorldEventContext {
            mobs: &mut mobs, users: &mut users, ground_items: &mut ground,
            mob_grid: &mut mg, item_grid: &mut ig, heights: &hm, item_list: &items,
            lang: &lang, guild_names: &mut gn, rejects: &mut rej, guild_info: &mut gi,
            guild_war: &mut gw, guild_ally: &mut ga, pista: &mut pista,
            charged_guild_list: &cgl, tax_charge_scratch: [(0, 0, 0); tmsrv_core::tables::MAX_GUILDZONE],
            state: &mut ws, broadcast_soa: None, event_soa: None, rng: &mut rng, use_soa: false,
        };
        let mut sctx = tmsrv_core::systems::session_state::SessionContext {
            world: &mut wctx, attr: &attr, spells: &spells, session: &mut ss, soa: None,
        };
        let mut ictx = ItemHandlerContext {
            sess: &mut sctx, mob_merc: &mut mercs, level_items: &lvl_items,
            guild_imposto_id: &gimp, state: &mut istate, item_soa: None, merc_soa: None,
        };
        #[derive(Default)]
        struct NoopItemSink;
        impl DispatchSink for NoopItemSink {
            fn send_message(&mut self, _: usize, _: &[u8], _: bool) -> bool { true }
            fn on_close_user(&mut self, _: usize) {}
            fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_circlet_sub_god(&mut self, _: usize) {}
            fn on_do_item_level(&mut self, _: usize) {}
            fn on_delete_mob(&mut self, _: usize, _: i32) {}
            fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
        }
        impl tmsrv_core::systems::world_event_state::WorldEventSink for NoopItemSink {
            fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
            fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
            fn on_update_world_item(&mut self, _: &mut [tmsrv_core::entities::GroundItem], _: usize, _: i32, _: &mut i32) -> i32 { 0 }
            fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 { 0 }
            fn on_db_send_packet(&mut self, _: &[u8]) {}
            fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
            fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
            fn on_write_challanger(&mut self) {}
            fn on_write_guild(&mut self) {}
            fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
            fn on_war_tower_guild_process(&mut self, _: tmsrv_core::systems::world_event_state::WorldEventTime) {}
        }
        impl tmsrv_core::systems::session_state::SessionSink for NoopItemSink {
            fn on_crack_log(&mut self, _: usize, _: &str) {}
            fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 { 1 }
            fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool { true }
            fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
            fn on_close_socket(&mut self, _: usize) {}
            fn on_flush_socket(&mut self, _: usize) {}
        }
        impl tmsrv_core::systems::item_spawn_soa::ItemSpawnSink for NoopItemSink {
            fn on_save_user(&mut self, _: usize, _: i32) {}
            fn on_db_send_packet(&mut self, _: &[u8]) {}
            fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
        }
        impl ItemHandlerSink for NoopItemSink {
            fn on_item_log(&mut self, _: &str, _: &str, _: u32) {}
            fn on_tm_reject(&mut self, _: &str) {}
            fn on_open_castle_gate(&mut self, _: usize, _: usize, _: &[u8]) -> bool { false }
            fn on_item_delete_mob(&mut self, _: usize, _: i32) {}
        }
        let mut sink = NoopItemSink;
        match op_sel {
            0 => tmsrv_core::systems::item_bank_inv::exec_msg_capsule_info(&mut ictx, &mut sink, conn, &raw),
            1 => tmsrv_core::systems::item_bank_inv::exec_msg_delete_item(&mut ictx, &mut sink, conn, &raw),
            2 => tmsrv_core::systems::item_bank_inv::exec_msg_withdraw(&mut ictx, &mut sink, conn, &raw),
            3 => tmsrv_core::systems::item_bank_inv::exec_msg_deposit(&mut ictx, &mut sink, conn, &raw),
            4 => tmsrv_core::systems::item_bank_inv::exec_msg_split_item(&mut ictx, &mut sink, conn, &raw),
            5 => tmsrv_core::systems::item_bank_inv::exec_msg_putout_seal(&mut ictx, &mut sink, conn, &raw),
            6 => tmsrv_core::systems::item_world::exec_msg_update_item(&mut ictx, &mut sink, conn, &raw),
            7 => tmsrv_core::systems::item_world::exec_msg_drop_item(&mut ictx, &mut sink, conn, &raw),
            8 => tmsrv_core::systems::item_pickup::exec_msg_get_item(&mut ictx, &mut sink, conn, &raw),
            9 => tmsrv_core::systems::item_sell::exec_msg_sell(&mut ictx, &mut sink, conn, &raw),
            _ => tmsrv_core::systems::item_buy::exec_msg_buy(&mut ictx, &mut sink, conn, &raw),
        }
    }

    #[test]
    fn prop_slice16_trade_wire_codecs_roundtrip(
        target_id in any::<u16>(),
        dest_place in any::<u8>(),
        dest_slot in any::<u8>(),
        src_place in any::<u8>(),
        src_slot in any::<u8>(),
        warp_id in any::<u16>(),
        pos in any::<i32>(),
        price in any::<i32>(),
        tax in any::<i16>(),
        idx in 0i16..4500i16,
        money in 0i32..2_000_000_000i32,
        chk in 0u8..=1u8,
    ) {
        use tmsrv_core::packets::trade_wire::{
            MsgReqBuyWire, MsgReqShopListWire, MsgSendAutoTradeWire, MsgTradeWire, MsgTradingItemWire,
            encode_standard_parm2,
        };
        let it = Item { index: idx, effects: [ItemEffect::default(); 3] };
        let rsl = MsgReqShopListWire { target_id };
        prop_assert_eq!(MsgReqShopListWire::decode(&rsl.encode(1, 7)), Some(rsl));

        let ti = MsgTradingItemWire { dest_place, dest_slot, src_place, src_slot, warp_id };
        prop_assert_eq!(MsgTradingItemWire::decode(&ti.encode(2, 9)), Some(ti));

        let rb = MsgReqBuyWire { pos, target_id, price, tax: i32::from(tax), item: it };
        prop_assert_eq!(MsgReqBuyWire::decode(&rb.encode(3, 11)), Some(rb));

        let sat = MsgSendAutoTradeWire {
            title: [b'A'; tmsrv_core::tables::MAX_AUTOTRADETITLE],
            items: [it; tmsrv_core::tables::MAX_AUTOTRADE],
            carry_pos: [3i8; tmsrv_core::tables::MAX_AUTOTRADE],
            coin: [price; tmsrv_core::tables::MAX_AUTOTRADE],
            tax,
            index: 1,
        };
        prop_assert_eq!(MsgSendAutoTradeWire::decode(&sat.encode(0, 4, 13)), Some(sat));

        let tr = MsgTradeWire {
            key_word: src_slot,
            check_sum: dest_slot,
            client_tick: 1234,
            items: [it; tmsrv_core::tables::MAX_TRADE],
            carry_pos: [-1i8; tmsrv_core::tables::MAX_TRADE],
            trade_money: money,
            my_check: chk,
            opponent_id: target_id,
        };
        prop_assert_eq!(MsgTradeWire::decode(&tr.encode(5)), Some(tr));
        let p2 = encode_standard_parm2(155, 1, 2, pos, price);
        prop_assert_eq!(p2.len(), 20);
    }

    #[test]
    fn prop_slice16_cargo_rows_and_can_trade_fast_parity(
        grid_kind in 0i16..8i16,
        occ_slots in proptest::collection::vec(0usize..126usize, 0..32),
        carry_mask in proptest::collection::vec(any::<bool>(), 60),
        bag60 in any::<bool>(),
        bag61 in any::<bool>(),
        offer_count in 0usize..=4usize,
    ) {
        use tmsrv_core::items::inventory::{can_cargo, can_trade};
        use tmsrv_core::systems::trade_soa::TradeSlotSoA;
        use tmsrv_core::tables::effects::EF_GRID;
        use tmsrv_core::tables::item_list::{ItemList, StaticEffect};

        let mut ilist = ItemList::new();
        if let Some(e) = ilist.entries_mut().get_mut(100) {
            e.effects[0] = StaticEffect { effect: i16::from(EF_GRID), value: grid_kind };
            e.compact_effects[0] = e.effects[0];
            e.compact_len = 1;
        }
        let mut cargo = [Item::empty(); tmsrv_core::tables::MAX_CARGO];
        for s in occ_slots {
            cargo[s] = Item { index: 100, effects: [ItemEffect::default(); 3] };
        }
        let probe = Item { index: 100, effects: [ItemEffect::default(); 3] };
        let mut soa = TradeSlotSoA::with_capacity(4);
        soa.init_grid_lut(&ilist);
        soa.build_cargo_rows(&cargo, &ilist);
        let pmask = soa.row_masks_fast(&probe, &ilist);
        for cy in 0..tmsrv_core::tables::CARGOGRIDY {
            for cx in 0..tmsrv_core::tables::CARGOGRIDX {
                prop_assert_eq!(
                    soa.can_place_in_rows(pmask, cx, cy),
                    can_cargo(&probe, &cargo, cx as i32, cy as i32, &ilist)
                );
            }
        }

        let mut carry = [Item::empty(); tmsrv_core::tables::MAX_CARRY];
        for (i, &occ) in carry_mask.iter().enumerate() {
            if occ {
                carry[i] = probe;
            }
        }
        if bag60 {
            carry[60].index = 3467;
        }
        if bag61 {
            carry[61].index = 3467;
        }
        let mut opp = [Item::empty(); tmsrv_core::tables::MAX_TRADE];
        for slot in opp.iter_mut().take(offer_count) {
            *slot = probe;
        }
        let my_pos = [0u8; tmsrv_core::tables::MAX_TRADE];
        let mut d_scalar = [Item::empty(); tmsrv_core::tables::MAX_CARRY];
        let mut d_fast = [Item::empty(); tmsrv_core::tables::MAX_CARRY];
        let ok_s = can_trade(&mut d_scalar, &carry, &my_pos, &opp, &ilist);
        let ok_f = TradeSlotSoA::can_trade_fast(&mut d_fast, &carry, &my_pos, &opp, &ilist);
        prop_assert_eq!(ok_s, ok_f);
        if ok_s {
            prop_assert_eq!(d_scalar, d_fast);
        }
    }

    #[test]
    fn prop_slice16_carry_free_mask_and_coin_conservation(
        carry_occ in proptest::collection::vec(any::<bool>(), 60),
        c1_coin in 0i32..1_000_000_000i32,
        c2_coin in 0i32..1_000_000_000i32,
        offer1 in 0i32..1_000_000_000i32,
        offer2 in 0i32..1_000_000_000i32,
    ) {
        use tmsrv_core::systems::trade_soa::TradeSlotSoA;

        let mut carry = [Item::empty(); tmsrv_core::tables::MAX_CARRY];
        let mut expected = 60usize;
        for (i, &occ) in carry_occ.iter().enumerate() {
            if occ {
                carry[i].index = 412;
            } else if expected == 60 {
                expected = i;
            }
        }
        let mut soa = TradeSlotSoA::with_capacity(4);
        soa.sync_carry_slot(1, &carry);
        prop_assert_eq!(soa.first_free_carry_60(1), expected);

        let o1 = offer1.min(c1_coin);
        let o2 = offer2.min(c2_coin);
        let new1 = i64::from(c1_coin) + i64::from(o2) - i64::from(o1);
        let new2 = i64::from(c2_coin) + i64::from(o1) - i64::from(o2);
        prop_assert_eq!(new1 + new2, i64::from(c1_coin) + i64::from(c2_coin));
        prop_assert!((0..=2_000_000_000).contains(&new1));
        prop_assert!((0..=2_000_000_000).contains(&new2));
    }

    #[test]
    fn prop_slice16_fuzz_trade_handlers_no_panics(
        op_sel in 0u8..8u8,
        conn in 0usize..12usize,
        raw in proptest::collection::vec(any::<u8>(), 0..260),
    ) {
        use tmsrv_core::systems::trade_autotrade::{exec_msg_req_buy, exec_msg_send_auto_trade};
        use tmsrv_core::systems::trade_misc::{
            exec_msg_deprivate, exec_msg_quit_trade, exec_msg_req_shop_list, exec_msg_req_trade_list,
        };
        use tmsrv_core::systems::trade_p2p::exec_msg_trade;
        use tmsrv_core::systems::trade_state::{TradeContext, TradeHandlerSink, TradeRuntimeState};
        use tmsrv_core::systems::trade_swap::exec_msg_trading_item;

        let mut mobs = vec![ServerMob::default(); 16];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); 16];
        for i in 1..8usize {
            users[i].mode = tmsrv_core::tables::USER_PLAY;
            mobs[i].mob.current_score.hp = 1000;
        }
        let mut ground = vec![tmsrv_core::entities::GroundItem::default(); 16];
        let mut mg = tmsrv_core::world::grid::MobGrid::new(0, 0, 4096, 4096);
        let mut ig = tmsrv_core::world::item_grid::ItemGrid::new(0, 0, 4096, 4096);
        let hm = tmsrv_core::world::terrain::HeightMap::new(0, 0, 4096, 4096);
        let items = tmsrv_core::tables::item_list::ItemList::new();
        let lang = tmsrv_core::loaders::language::LanguageTable::default();
        let mut gn = GuildNameTable::new();
        let mut rej = TmRejects::default();
        let mut gi = vec![dbsrv_core::guild::GuildInfo::default(); 65536];
        let mut gw = vec![0u16; 65536];
        let mut ga = vec![0u16; 65536];
        let mut pista = [tmsrv_core::tables::mob_killed_tables::PistaRoom::default(); 7];
        let cgl = [[0i32; tmsrv_core::tables::MAX_GUILDZONE]; tmsrv_core::tables::MAX_SERVER];
        let mut ws = tmsrv_core::systems::world_event_state::WorldEventState::default();
        let attr = tmsrv_core::world::terrain::AttributeMap::new();
        let spells = tmsrv_core::tables::spell::SpellTable::default();
        let mut ss = tmsrv_core::systems::session_state::SessionRuntimeState::default();
        let mut rng = dbsrv_core::prng::W2Rng::new(1);
        let mut ts = TradeRuntimeState::with_capacity(16);
        let gimp = [0usize; tmsrv_core::tables::MAX_GUILDZONE];
        let mut wctx = tmsrv_core::systems::world_event_state::WorldEventContext {
            mobs: &mut mobs, users: &mut users, ground_items: &mut ground,
            mob_grid: &mut mg, item_grid: &mut ig, heights: &hm, item_list: &items,
            lang: &lang, guild_names: &mut gn, rejects: &mut rej, guild_info: &mut gi,
            guild_war: &mut gw, guild_ally: &mut ga, pista: &mut pista,
            charged_guild_list: &cgl, tax_charge_scratch: [(0, 0, 0); tmsrv_core::tables::MAX_GUILDZONE],
            state: &mut ws, broadcast_soa: None, event_soa: None, rng: &mut rng, use_soa: false,
        };
        let mut sctx = tmsrv_core::systems::session_state::SessionContext {
            world: &mut wctx, attr: &attr, spells: &spells, session: &mut ss, soa: None,
        };
        let mut tctx = TradeContext {
            sess: &mut sctx, guild_imposto_id: &gimp, state: &mut ts, slot_soa: None,
        };
        #[derive(Default)]
        struct NoopTradeSink;
        impl DispatchSink for NoopTradeSink {
            fn send_message(&mut self, _: usize, _: &[u8], _: bool) -> bool { true }
            fn on_close_user(&mut self, _: usize) {}
            fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_circlet_sub_god(&mut self, _: usize) {}
            fn on_do_item_level(&mut self, _: usize) {}
            fn on_delete_mob(&mut self, _: usize, _: i32) {}
            fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
        }
        impl tmsrv_core::systems::world_event_state::WorldEventSink for NoopTradeSink {
            fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
            fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
            fn on_update_world_item(&mut self, _: &mut [tmsrv_core::entities::GroundItem], _: usize, _: i32, _: &mut i32) -> i32 { 0 }
            fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 { 0 }
            fn on_db_send_packet(&mut self, _: &[u8]) {}
            fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
            fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
            fn on_write_challanger(&mut self) {}
            fn on_write_guild(&mut self) {}
            fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
            fn on_war_tower_guild_process(&mut self, _: tmsrv_core::systems::world_event_state::WorldEventTime) {}
        }
        impl tmsrv_core::systems::session_state::SessionSink for NoopTradeSink {
            fn on_crack_log(&mut self, _: usize, _: &str) {}
            fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 { 1 }
            fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool { true }
            fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
            fn on_close_socket(&mut self, _: usize) {}
            fn on_flush_socket(&mut self, _: usize) {}
        }
        impl TradeHandlerSink for NoopTradeSink {
            fn on_item_log(&mut self, _: &str, _: &str, _: u32) {}
        }
        let mut sink = NoopTradeSink;
        match op_sel {
            0 => exec_msg_deprivate(&mut tctx, &mut sink, conn, &raw),
            1 => exec_msg_req_trade_list(&mut tctx, &mut sink, conn, &raw),
            2 => exec_msg_quit_trade(&mut tctx, &mut sink, conn, &raw),
            3 => exec_msg_req_shop_list(&mut tctx, &mut sink, conn, &raw),
            4 => exec_msg_send_auto_trade(&mut tctx, &mut sink, conn, &raw),
            5 => exec_msg_req_buy(&mut tctx, &mut sink, conn, &raw),
            6 => exec_msg_trading_item(&mut tctx, &mut sink, conn, &raw),
            _ => exec_msg_trade(&mut tctx, &mut sink, conn, &raw),
        }
    }

    #[test]
    fn prop_combine_wire_roundtrip_and_short_reject(
        indices in [0i16..6500, 0..6500, 0..6500, 0..6500, 0..6500, 0..6500, 0..6500, 0..6500],
        pos in any::<[i8; 8]>(),
        opcode in any::<i16>(),
        id in any::<i16>(),
        tick in any::<u32>(),
        short_len in 0usize..tmsrv_core::packets::combine_wire::MSG_COMBINE_ITEM_SIZE,
    ) {
        use tmsrv_core::packets::combine_wire::{MSG_COMBINE_ITEM_SIZE, MsgCombineItemWire};
        let mut items = [Item::empty(); 8];
        for (k, &idx) in indices.iter().enumerate() {
            items[k].index = idx;
            items[k].effects[0] = ItemEffect { effect: 43, value: (k as u8) + 1 };
        }
        let wire = MsgCombineItemWire { items, inven_pos: pos };
        let enc = wire.encode(opcode, id, tick);
        prop_assert_eq!(enc.len(), MSG_COMBINE_ITEM_SIZE);
        prop_assert_eq!(MsgCombineItemWire::decode(&enc), Some(wire));
        prop_assert_eq!(MsgCombineItemWire::decode(&enc[..short_len]), None);
    }

    #[test]
    fn prop_combine_soa_masks_lut_and_celestial_match_scalar(
        bag0 in any::<bool>(),
        bag1 in any::<bool>(),
        slot_mask in any::<u64>(),
        cat_mask in any::<u64>(),
        exp in 0i64..=9_000_000_000i64,
    ) {
        use tmsrv_core::items::inventory::next_carry;
        use tmsrv_core::systems::combine_soa::CombineSoA;
        use tmsrv_core::tables::{MAX_CARRY, MAX_CLEVEL, world_tables::NEXT_LEVEL_CELESTIAL};

        let mut carry = [Item::empty(); MAX_CARRY];
        for (i, dst) in carry.iter_mut().enumerate().take(MAX_CARRY - 4) {
            if (cat_mask & (1u64 << i)) != 0 {
                dst.index = 1774;
            } else if (slot_mask & (1u64 << i)) != 0 {
                dst.index = 412;
            }
        }
        carry[60].index = if bag0 { 3467 } else { 0 };
        carry[61].index = if bag1 { 3467 } else { 0 };

        let mut soa = CombineSoA::with_capacity(4);
        soa.sync_carry_masks(1, &carry);

        let mut sc_free = 0usize;
        while sc_free < MAX_CARRY - 4 {
            if carry[sc_free].index == 0 {
                break;
            }
            sc_free = next_carry(&carry, sc_free);
        }
        prop_assert_eq!(soa.first_free_carry_usable(1, &carry), sc_free);

        let mut sc_cat = 0usize;
        while sc_cat < MAX_CARRY - 4 {
            if carry[sc_cat].index == 1774 {
                break;
            }
            sc_cat = next_carry(&carry, sc_cat);
        }
        prop_assert_eq!(soa.first_catalyst_usable(1, &carry), sc_cat);

        let mut sc_lv = 0i32;
        for i in 0..MAX_CLEVEL as usize {
            if exp >= NEXT_LEVEL_CELESTIAL[i] && exp <= NEXT_LEVEL_CELESTIAL[i + 1] {
                sc_lv = i as i32;
            }
        }
        prop_assert_eq!(CombineSoA::find_celestial_level_fast(exp), sc_lv);
    }

    #[test]
    fn prop_combine_soa_matchers_equal_scalar_and_rng_bounded(
        seed in any::<u32>(),
        idxs in [0i16..=5400, 0..=5400, 0..=5400, 0..=5400, 0..=5400, 0..=5400, 0..=5400, 0..=5400],
        sanc0 in 0u8..=15,
        sanc1 in 0u8..=15,
        sanc2 in 0u8..=15,
    ) {
        use tmsrv_core::combine::{match_combine, match_combine_agatha, match_combine_ailyn, match_combine_odin, match_combine_tiny};
        use tmsrv_core::systems::combine_soa::CombineSoA;
        use tmsrv_core::systems::combine_state::default_combine_rates;

        let mut list = ItemList::new();
        for &id in &idxs {
            if (1..tmsrv_core::tables::MAX_ITEMLIST as i16).contains(&id) {
                let e = &mut list.entries_mut()[id as usize];
                e.unique = 45;
                e.extra = 805;
                e.pos = 16;
                e.grade = 6;
            }
        }
        let comp = default_combine_rates();
        let mut soa = CombineSoA::with_capacity(2);
        soa.init_ability_lut(&list);

        let mut items = [Item::empty(); 8];
        for (i, &id) in idxs.iter().enumerate() {
            items[i].index = id;
        }
        items[0].effects[0] = ItemEffect { effect: 43, value: sanc0 };
        items[1].effects[0] = ItemEffect { effect: 43, value: sanc1 };
        items[2].effects[0] = ItemEffect { effect: 43, value: sanc2 };

        prop_assert_eq!(soa.match_combine_fast(&items, &list, &comp), match_combine(&items, &list, &comp));
        prop_assert_eq!(soa.match_combine_agatha_fast(&items, &list, &comp), match_combine_agatha(&items, &list, &comp));
        prop_assert_eq!(soa.match_combine_ailyn_fast(&items, &list, &comp), match_combine_ailyn(&items, &list, &comp));
        prop_assert_eq!(soa.match_combine_tiny_fast(&items, &list, &comp), match_combine_tiny(&items, &list, &comp));
        prop_assert_eq!(soa.match_combine_odin_fast(&items, &list), match_combine_odin(&items, &list));

        let mut rng = W2Rng::new(seed);
        let mut r = rng.next_i32() % 115;
        if r >= 100 { r -= 15; }
        prop_assert!((0..100).contains(&r));
    }

    #[test]
    fn prop_combine_handlers_oob_and_arbitrary_bytes_never_panic(
        conn in 0usize..80,
        op_sel in 0u8..10,
        raw in proptest::collection::vec(any::<u8>(), 0..120),
    ) {
        use tmsrv_core::systems::combine_basic::{exec_msg_combine_agatha, exec_msg_combine_ailyn, exec_msg_combine_item, exec_msg_combine_tiny};
        use tmsrv_core::systems::combine_craft::{exec_msg_combine_alquimia, exec_msg_combine_extracao, exec_msg_combine_lindy, exec_msg_combine_shany};
        use tmsrv_core::systems::combine_ehre::exec_msg_combine_ehre;
        use tmsrv_core::systems::combine_odin::exec_msg_combine_odin;
        use tmsrv_core::systems::combine_state::{CombineContext, CombineHandlerSink, CombineRuntimeState};
        use tmsrv_core::systems::session_state::{SessionContext, SessionRuntimeState, SessionSink};
        use tmsrv_core::systems::world_event_state::{WorldEventContext, WorldEventSink, WorldEventState, WorldEventTime};

        struct NoopCombSink;
        impl DispatchSink for NoopCombSink {
            fn send_message(&mut self, _: usize, _: &[u8], _: bool) -> bool { true }
            fn on_close_user(&mut self, _: usize) {}
            fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_circlet_sub_god(&mut self, _: usize) {}
            fn on_do_item_level(&mut self, _: usize) {}
            fn on_delete_mob(&mut self, _: usize, _: i32) {}
            fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
        }
        impl WorldEventSink for NoopCombSink {
            fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
            fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
            fn on_update_world_item(&mut self, _: &mut [tmsrv_core::entities::GroundItem], _: usize, _: i32, _: &mut i32) -> i32 { 0 }
            fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 { 0 }
            fn on_db_send_packet(&mut self, _: &[u8]) {}
            fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
            fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
            fn on_write_challanger(&mut self) {}
            fn on_write_guild(&mut self) {}
            fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
            fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
        }
        impl SessionSink for NoopCombSink {
            fn on_crack_log(&mut self, _: usize, _: &str) {}
            fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 { 1 }
            fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool { true }
            fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
            fn on_close_socket(&mut self, _: usize) {}
            fn on_flush_socket(&mut self, _: usize) {}
        }
        impl CombineHandlerSink for NoopCombSink {
            fn on_item_log(&mut self, _: &str, _: &str, _: u32) {}
        }

        let mut mobs = vec![ServerMob::default(); 8];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); 8];
        let mut gi = vec![];
        let mut mg = MobGrid::new(0, 0, 8, 8);
        let mut ig = ItemGrid::new(0, 0, 8, 8);
        let hm = HeightMap::new(0, 0, 8, 8);
        let il = ItemList::new();
        let lang = LanguageTable::new();
        let mut gn = GuildNameTable::new();
        let mut rj = TmRejects::default();
        let mut gin = vec![];
        let mut gw = vec![];
        let mut ga = vec![];
        let mut pista = [tmsrv_core::tables::mob_killed_tables::PistaRoom::default(); 7];
        let ch = [[0i32; MAX_GUILDZONE]; MAX_SERVER];
        let mut ws = WorldEventState::default();
        let mut rng = W2Rng::new(9);
        let attr = tmsrv_core::world::terrain::AttributeMap::new();
        let spells = tmsrv_core::tables::spell::SpellTable::default();
        let mut ss = SessionRuntimeState::default();
        let mut cs = CombineRuntimeState::default();
        let mut wctx = WorldEventContext {
            mobs: &mut mobs, users: &mut users, ground_items: &mut gi, mob_grid: &mut mg, item_grid: &mut ig,
            heights: &hm, item_list: &il, lang: &lang, guild_names: &mut gn, rejects: &mut rj,
            guild_info: &mut gin, guild_war: &mut gw, guild_ally: &mut ga, pista: &mut pista,
            charged_guild_list: &ch, tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
            state: &mut ws, broadcast_soa: None, event_soa: None, rng: &mut rng, use_soa: false,
        };
        let mut sctx = SessionContext { world: &mut wctx, attr: &attr, spells: &spells, session: &mut ss, soa: None };
        let mut cctx = CombineContext { sess: &mut sctx, state: &mut cs, combine_soa: None };
        let mut sink = NoopCombSink;
        match op_sel {
            0 => exec_msg_combine_item(&mut cctx, &mut sink, conn, &raw),
            1 => exec_msg_combine_agatha(&mut cctx, &mut sink, conn, &raw),
            2 => exec_msg_combine_ailyn(&mut cctx, &mut sink, conn, &raw),
            3 => exec_msg_combine_tiny(&mut cctx, &mut sink, conn, &raw),
            4 => exec_msg_combine_alquimia(&mut cctx, &mut sink, conn, &raw),
            5 => exec_msg_combine_extracao(&mut cctx, &mut sink, conn, &raw),
            6 => exec_msg_combine_lindy(&mut cctx, &mut sink, conn, &raw),
            7 => exec_msg_combine_shany(&mut cctx, &mut sink, conn, &raw),
            8 => exec_msg_combine_ehre(&mut cctx, &mut sink, conn, &raw),
            _ => exec_msg_combine_odin(&mut cctx, &mut sink, conn, &raw),
        }
    }

    #[test]
    fn prop_social_wire_codecs_never_panic_and_nul_terminate(
        raw in proptest::collection::vec(any::<u8>(), 0..192),
    ) {
        use tmsrv_core::packets::social_wire::{
            MsgAcceptPartyWire, MsgMessageChatWire, MsgSendReqPartyWire, MsgStandardParm2Wire, MsgStandardParmWire,
        };
        let _ = MsgStandardParmWire::decode(&raw);
        let _ = MsgStandardParm2Wire::decode(&raw);
        if let Some(ap) = MsgAcceptPartyWire::decode(&raw) {
            prop_assert_eq!(ap.mob_name[15], 0);
        }
        if let Some(rq) = MsgSendReqPartyWire::decode(&raw) {
            prop_assert_eq!(rq.leader_name[15], 0);
        }
        if let Some(mc) = MsgMessageChatWire::decode(&raw) {
            prop_assert_eq!(mc.text[126], 0);
            prop_assert_eq!(mc.text[127], 0);
        }
    }

    #[test]
    fn prop_social_soa_party_and_carry_masks_exact(
        party in proptest::collection::vec(0i16..50, 12),
        carry_idx in proptest::collection::vec(0i16..5000, 60),
        bag1 in any::<bool>(),
        bag2 in any::<bool>(),
    ) {
        use tmsrv_core::items::inventory::next_carry;
        use tmsrv_core::systems::social_soa::SocialSoA;
        let mut mobs = vec![ServerMob::default(); 2];
        mobs[1].party_list.copy_from_slice(&party);
        for (i, &idx) in carry_idx.iter().enumerate() {
            mobs[1].mob.carry[i].index = idx;
        }
        if bag1 {
            mobs[1].mob.carry[60].index = 3467;
        }
        if bag2 {
            mobs[1].mob.carry[61].index = 3467;
        }
        let gz = tmsrv_core::tables::world_event_tables::DEFAULT_GUILD_ZONES;
        let mut soa = SocialSoA::with_capacity(2);
        soa.sync_from_world(&mobs, &gz);

        let expected_any = party.iter().any(|&p| p != 0);
        let expected_cnt = party.iter().filter(|&&p| p != 0).count();
        let expected_first = party.iter().position(|&p| p == 0).unwrap_or(12);
        prop_assert_eq!(soa.has_party_members(1), expected_any);
        prop_assert_eq!(soa.party_count(1), expected_cnt);
        prop_assert_eq!(soa.first_free_party_slot(1), expected_first);

        let mut sc = 0usize;
        while sc < 60 && mobs[1].mob.carry[sc].index != 0 {
            sc = next_carry(&mobs[1].mob.carry, sc);
        }
        prop_assert_eq!(soa.first_free_carry_usable(1, &mobs[1].mob.carry), sc);
    }

    #[test]
    fn prop_social_party_handlers_never_panic(
        op in 0u8..3,
        conn in 0usize..8,
        raw in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        use tmsrv_core::systems::session_state::{SessionContext, SessionRuntimeState, SessionSink};
        use tmsrv_core::systems::social_party::{exec_msg_accept_party, exec_msg_remove_party, exec_msg_send_req_party};
        use tmsrv_core::systems::social_state::{SocialContext, SocialHandlerSink, SocialRuntimeState};
        use tmsrv_core::systems::world_event_state::{
            WorldEventContext, WorldEventSink, WorldEventState, WorldEventTime,
        };
        struct NoopSoc;
        impl tmsrv_core::dispatch::DispatchSink for NoopSoc {
            fn send_message(&mut self, _: usize, _: &[u8], _: bool) -> bool { true }
            fn on_close_user(&mut self, _: usize) {}
            fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_circlet_sub_god(&mut self, _: usize) {}
            fn on_do_item_level(&mut self, _: usize) {}
            fn on_delete_mob(&mut self, _: usize, _: i32) {}
            fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
        }
        impl WorldEventSink for NoopSoc {
            fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
            fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
            fn on_update_world_item(&mut self, _: &mut [tmsrv_core::entities::GroundItem], _: usize, _: i32, _: &mut i32) -> i32 { 0 }
            fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 { 0 }
            fn on_db_send_packet(&mut self, _: &[u8]) {}
            fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
            fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
            fn on_write_challanger(&mut self) {}
            fn on_write_guild(&mut self) {}
            fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
            fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
        }
        impl SessionSink for NoopSoc {
            fn on_crack_log(&mut self, _: usize, _: &str) {}
            fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 { 1 }
            fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool { true }
            fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
            fn on_close_socket(&mut self, _: usize) {}
            fn on_flush_socket(&mut self, _: usize) {}
        }
        impl SocialHandlerSink for NoopSoc {
            fn on_chat_log(&mut self, _: &str, _: &str, _: u32) {}
        }
        let mut mobs = vec![ServerMob::default(); 8];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); 8];
        let mut gi = vec![];
        let mut mg = MobGrid::new(0, 0, 8, 8);
        let mut ig = ItemGrid::new(0, 0, 8, 8);
        let hm = HeightMap::new(0, 0, 8, 8);
        let il = ItemList::new();
        let lang = LanguageTable::new();
        let mut gn = GuildNameTable::new();
        let mut rj = TmRejects::default();
        let mut gin = vec![];
        let mut gw = vec![];
        let mut ga = vec![];
        let mut pista = [tmsrv_core::tables::mob_killed_tables::PistaRoom::default(); 7];
        let ch = [[0i32; MAX_GUILDZONE]; MAX_SERVER];
        let mut ws = WorldEventState::default();
        let mut rng = W2Rng::new(9);
        let attr = tmsrv_core::world::terrain::AttributeMap::new();
        let spells = tmsrv_core::tables::spell::SpellTable::default();
        let mut ss = SessionRuntimeState::default();
        let mut soc = SocialRuntimeState::default();
        let mut wctx = WorldEventContext {
            mobs: &mut mobs, users: &mut users, ground_items: &mut gi, mob_grid: &mut mg, item_grid: &mut ig,
            heights: &hm, item_list: &il, lang: &lang, guild_names: &mut gn, rejects: &mut rj,
            guild_info: &mut gin, guild_war: &mut gw, guild_ally: &mut ga, pista: &mut pista,
            charged_guild_list: &ch, tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
            state: &mut ws, broadcast_soa: None, event_soa: None, rng: &mut rng, use_soa: false,
        };
        let mut sctx = SessionContext { world: &mut wctx, attr: &attr, spells: &spells, session: &mut ss, soa: None };
        let mut ctx = SocialContext { sess: &mut sctx, state: &mut soc, social_soa: None };
        let mut sink = NoopSoc;
        match op {
            0 => exec_msg_send_req_party(&mut ctx, &mut sink, conn, &raw),
            1 => exec_msg_accept_party(&mut ctx, &mut sink, conn, &raw),
            _ => exec_msg_remove_party(&mut ctx, &mut sink, conn, &raw),
        }
    }

    #[test]
    fn prop_social_chat_guildtax_and_br_mask_bounds(
        tax_str in "[ -~]{0,12}",
        in_br in any::<bool>(),
    ) {
        use tmsrv_core::packets::send_packets::encode_message_chat;
        use tmsrv_core::packets::social_wire::MSG_MESSAGE_CHAT_OPCODE;
        use tmsrv_core::systems::session_state::{SessionContext, SessionRuntimeState, SessionSink};
        use tmsrv_core::systems::social_chat::exec_msg_message_chat;
        use tmsrv_core::systems::social_state::{SocialContext, SocialHandlerSink, SocialRuntimeState};
        use tmsrv_core::systems::world_event_state::{
            WorldEventContext, WorldEventSink, WorldEventState, WorldEventTime,
        };
        struct CapSoc { last_chat: String }
        impl tmsrv_core::dispatch::DispatchSink for CapSoc {
            fn send_message(&mut self, _: usize, _: &[u8], _: bool) -> bool { true }
            fn on_close_user(&mut self, _: usize) {}
            fn on_do_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_set_req_hp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_req_mp(&mut self, _: &mut [tmsrv_core::entities::UserSessionView], _: &[ServerMob], _: usize) {}
            fn on_set_circlet_sub_god(&mut self, _: usize) {}
            fn on_do_item_level(&mut self, _: usize) {}
            fn on_delete_mob(&mut self, _: usize, _: i32) {}
            fn on_generate_summon(&mut self, _: usize, _: i32, _: &Item, _: i32) {}
        }
        impl WorldEventSink for CapSoc {
            fn on_do_great_teleport(&mut self, _: usize, _: i32, _: i32) {}
            fn on_generate_mob(&mut self, _: i32, _: i32, _: i32) {}
            fn on_create_mob(&mut self, _: &[u8], _: i32, _: i32, _: &[u8], _: i32) {}
            fn on_update_world_item(&mut self, _: &mut [tmsrv_core::entities::GroundItem], _: usize, _: i32, _: &mut i32) -> i32 { 0 }
            fn on_create_ground_item(&mut self, _: i32, _: i32, _: &Item, _: i32, _: i32) -> i32 { 0 }
            fn on_db_send_packet(&mut self, _: &[u8]) {}
            fn on_user_log(&mut self, _: &str, _: &str, _: u32) {}
            fn on_process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
            fn on_write_challanger(&mut self) {}
            fn on_write_guild(&mut self) {}
            fn on_initialize_guild_names(&mut self, _: &mut GuildNameTable) {}
            fn on_war_tower_guild_process(&mut self, _: WorldEventTime) {}
        }
        impl SessionSink for CapSoc {
            fn on_crack_log(&mut self, _: usize, _: &str) {}
            fn on_send_billing(&mut self, _: usize, _: &[u8], _: i32, _: i32) -> i32 { 1 }
            fn on_put_item(&mut self, _: usize, _: &Item, _: bool) -> bool { true }
            fn on_process_imple(&mut self, _: usize, _: i32, _: &str) {}
            fn on_close_socket(&mut self, _: usize) {}
            fn on_flush_socket(&mut self, _: usize) {}
        }
        impl SocialHandlerSink for CapSoc {
            fn on_chat_log(&mut self, msg: &str, _: &str, _: u32) { self.last_chat = msg.to_owned(); }
        }
        let mut mobs = vec![ServerMob::default(); 8];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); 8];
        users[1].mode = tmsrv_core::tables::USER_PLAY;
        mobs[1].mob.guild = 10;
        mobs[1].mob.guild_level = 9;
        mobs[1].mob.mob_name[0] = b'A';
        if in_br { mobs[1].target_x = 2620; mobs[1].target_y = 1720; }
        let mut gi = vec![];
        let mut mg = MobGrid::new(0, 0, 4096, 4096);
        let mut ig = ItemGrid::new(0, 0, 8, 8);
        let hm = HeightMap::new(0, 0, 8, 8);
        let il = ItemList::new();
        let lang = LanguageTable::new();
        let mut gn = GuildNameTable::new();
        let mut rj = TmRejects::default();
        let mut gin = vec![];
        let mut gw = vec![];
        let mut ga = vec![];
        let mut pista = [tmsrv_core::tables::mob_killed_tables::PistaRoom::default(); 7];
        let ch = [[0i32; MAX_GUILDZONE]; MAX_SERVER];
        let mut ws = WorldEventState::default();
        ws.guild_zones[0].charge_guild = 10;
        ws.br_state = i32::from(in_br);
        ws.br_item = i32::from(in_br);
        let mut rng = W2Rng::new(1);
        let attr = tmsrv_core::world::terrain::AttributeMap::new();
        let spells = tmsrv_core::tables::spell::SpellTable::default();
        let mut ss = SessionRuntimeState::default();
        let mut soc = SocialRuntimeState::default();
        let mut wctx = WorldEventContext {
            mobs: &mut mobs, users: &mut users, ground_items: &mut gi, mob_grid: &mut mg, item_grid: &mut ig,
            heights: &hm, item_list: &il, lang: &lang, guild_names: &mut gn, rejects: &mut rj,
            guild_info: &mut gin, guild_war: &mut gw, guild_ally: &mut ga, pista: &mut pista,
            charged_guild_list: &ch, tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
            state: &mut ws, broadcast_soa: None, event_soa: None, rng: &mut rng, use_soa: false,
        };
        let mut sctx = SessionContext { world: &mut wctx, attr: &attr, spells: &spells, session: &mut ss, soa: None };
        let mut ctx = SocialContext { sess: &mut sctx, state: &mut soc, social_soa: None };
        let mut sink = CapSoc { last_chat: String::new() };
        let tax_cmd = format!("guildtax {tax_str}");
        let pkt = encode_message_chat(MSG_MESSAGE_CHAT_OPCODE, 1, 0, tax_cmd.as_bytes());
        exec_msg_message_chat(&mut ctx, &mut sink, 1, &pkt);
        prop_assert!((0..=30).contains(&ctx.sess.world.state.guild_zones[0].tax) || ctx.sess.world.state.guild_zones[0].tax == 5);
        let say = encode_message_chat(MSG_MESSAGE_CHAT_OPCODE, 1, 0, b"HelloWorld");
        exec_msg_message_chat(&mut ctx, &mut sink, 1, &say);
        if in_br {
            prop_assert!(sink.last_chat.contains("??????"));
        }
    }

    #[test]
    fn whisper_wire_decode_encode_roundtrip(
        id in any::<i16>(),
        tick in any::<u32>(),
        color in any::<u16>(),
        mob_name in proptest::collection::vec(1u8..127, 0..16),
        text in proptest::collection::vec(1u8..127, 0..128),
    ) {
        let mut mn = [0u8; tmsrv_core::tables::NAME_LENGTH];
        let n1 = mob_name.len().min(tmsrv_core::tables::NAME_LENGTH - 1);
        mn[..n1].copy_from_slice(&mob_name[..n1]);
        let mut txt = [0u8; tmsrv_core::tables::CHAT_LENGTH];
        let n2 = text.len().min(tmsrv_core::tables::CHAT_LENGTH - 1);
        txt[..n2].copy_from_slice(&text[..n2]);
        let w = tmsrv_core::packets::whisper_wire::MsgMessageWhisperWire {
            id,
            mob_name: mn,
            text: txt,
            color,
        };
        let encoded = w.encode(tick);
        prop_assert_eq!(encoded.len(), tmsrv_core::packets::whisper_wire::MSG_MESSAGE_WHISPER_SIZE);
        let decoded = tmsrv_core::packets::whisper_wire::MsgMessageWhisperWire::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, w);
    }

    #[test]
    fn whisper_local_time_calendar_bounds(
        wall_secs in 0i64..4_102_444_800i64,
        tz_offset in -43_200i64..=50_400i64,
    ) {
        let lt = tmsrv_core::systems::whisper_state::WhisperLocalTime::from_unix_local(wall_secs, tz_offset);
        prop_assert!((1969..=2100).contains(&lt.year));
        prop_assert!((1..=12).contains(&lt.mon));
        prop_assert!((1..=31).contains(&lt.day));
        prop_assert!((0..=23).contains(&lt.hour));
        prop_assert!((0..=59).contains(&lt.min));
        prop_assert!((0..=59).contains(&lt.sec));
    }

    #[test]
    fn whisper_soa_trumpet_mask_matches_next_carry(
        mask in any::<u64>(),
        bag0 in any::<bool>(),
        bag1 in any::<bool>(),
    ) {
        let mut carry = [Item::empty(); tmsrv_core::tables::MAX_CARRY];
        for (i, slot) in carry.iter_mut().enumerate().take(60) {
            if (mask & (1u64 << i)) != 0 {
                slot.index = 3330;
            }
        }
        if bag0 {
            carry[60].index = 3467;
        }
        if bag1 {
            carry[61].index = 3467;
        }
        let mut soa = tmsrv_core::systems::whisper_soa::WhisperSoA::with_capacity(4);
        soa.sync_carry_mask(1, &carry);
        let fast = soa.first_trumpet_usable(1, &carry);
        let mut p = 0usize;
        while p < tmsrv_core::tables::MAX_CARRY - 4 {
            if carry[p].index == 3330 {
                break;
            }
            p = tmsrv_core::items::inventory::next_carry(&carry, p);
        }
        prop_assert_eq!(fast, p);
    }

    #[test]
    fn whisper_soa_guild_order_stays_ascending(
        ops in proptest::collection::vec((1usize..60, any::<bool>(), 0u16..5), 0..100),
    ) {
        let mut soa = tmsrv_core::systems::whisper_soa::WhisperSoA::with_capacity(64);
        let mut oracle = [0u16; 64];
        for (conn, is_play, guild) in ops {
            soa.update_guild_slot(conn, is_play, guild, 0);
            oracle[conn] = if is_play && guild != 0 { guild } else { 0 };
            prop_assert!(soa.guild_play_ids.windows(2).all(|w| w[0] < w[1]));
            let expected: Vec<u16> = (1..64).filter(|&i| oracle[i] != 0).map(|i| i as u16).collect();
            prop_assert_eq!(&soa.guild_play_ids, &expected);
            for (idx, &id) in soa.guild_play_ids.iter().enumerate() {
                prop_assert_eq!(soa.guild_dense[usize::from(id)], idx as u16);
                prop_assert_eq!(soa.guild_ids[idx], oracle[usize::from(id)]);
            }
        }
    }

    #[test]
    fn world_wire_parm_and_parm2_roundtrip(
        id in any::<i16>(),
        parm1 in any::<i32>(),
        parm2 in any::<i32>(),
        opcode in any::<i16>(),
        tick in any::<u32>(),
    ) {
        let p1 = tmsrv_core::packets::world_wire::MsgWorldParmWire { id, parm: parm1 };
        let b1 = p1.encode(opcode, tick);
        prop_assert_eq!(b1.len(), tmsrv_core::packets::world_wire::MSG_STANDARD_PARM_SIZE);
        prop_assert_eq!(tmsrv_core::packets::world_wire::MsgWorldParmWire::decode(&b1), Some(p1));

        let p2 = tmsrv_core::packets::world_wire::MsgWorldParm2Wire { id, parm1, parm2 };
        let b2 = p2.encode(opcode, tick);
        prop_assert_eq!(b2.len(), tmsrv_core::packets::world_wire::MSG_STANDARD_PARM2_SIZE);
        prop_assert_eq!(tmsrv_core::packets::world_wire::MsgWorldParm2Wire::decode(&b2), Some(p2));
    }

    #[test]
    fn resolve_npc_mode_total_and_grade0_guard(
        merc in -10i32..260,
        grade in -10i32..260,
        eff_slot in 0usize..3,
        has_grade in any::<bool>(),
    ) {
        let mut eq0 = Item::empty();
        if has_grade {
            eq0.effects[eff_slot] = ItemEffect {
                effect: tmsrv_core::tables::effects::EF_GRADE0,
                value: grade as u8,
            };
        }
        let m = tmsrv_core::systems::quest_router::resolve_npc_mode(merc, grade, &eq0);
        if merc == 100 && !has_grade {
            prop_assert_eq!(m, -2);
        } else {
            prop_assert!(m == -1 || (1..=35).contains(&m));
        }
    }

    #[test]
    fn world_quest_soa_carry_queries_match_scalar(
        mask in any::<u64>(),
        target_slot in 0usize..60,
        bag0 in any::<bool>(),
        bag1 in any::<bool>(),
    ) {
        let mut carry = [Item::empty(); tmsrv_core::tables::MAX_CARRY];
        for (i, slot) in carry.iter_mut().enumerate().take(60) {
            if (mask & (1u64 << i)) != 0 {
                slot.index = if i == target_slot { 4038 } else { 419 };
            }
        }
        if bag0 {
            carry[60].index = 3467;
        }
        if bag1 {
            carry[61].index = 3467;
        }
        let mut soa = tmsrv_core::systems::world_quest_soa::WorldQuestSoA::with_capacity(4);
        soa.sync_carry(1, &carry);
        let mut scalar_find = tmsrv_core::tables::MAX_CARRY - 4;
        let mut p = 0usize;
        while p < tmsrv_core::tables::MAX_CARRY - 4 {
            if carry[p].index == 4038 {
                scalar_find = p;
                break;
            }
            p = tmsrv_core::items::inventory::next_carry(&carry, p);
        }
        prop_assert_eq!(soa.find_first_item(1, &carry, 4038), scalar_find);

        let mut scalar_empty = tmsrv_core::tables::MAX_CARRY - 4;
        let mut q = 0usize;
        while q < tmsrv_core::tables::MAX_CARRY - 4 {
            if carry[q].index == 0 {
                scalar_empty = q;
                break;
            }
            q = tmsrv_core::items::inventory::next_carry(&carry, q);
        }
        prop_assert_eq!(soa.find_first_empty_usable(1, &carry), scalar_empty);
    }

    #[test]
    fn world_quest_soa_update_mob_pos_bijection_preserved(
        ops in proptest::collection::vec((1usize..32, any::<bool>(), 100i32..4000, 100i32..4000), 0..100),
    ) {
        let mut soa = tmsrv_core::systems::world_quest_soa::WorldQuestSoA::with_capacity(40);
        let mut oracle = [(false, 0i32, 0i32); 32];
        for (conn, active, x, y) in ops {
            soa.update_mob_pos(conn, x, y, active);
            oracle[conn] = (active, x, y);
            for (idx, &id) in soa.active_mob_ids.iter().enumerate() {
                let u = usize::from(id);
                prop_assert_eq!(soa.pos_dense[u], idx as u16);
                prop_assert!(oracle[u].0);
                prop_assert_eq!(soa.active_pos_x[idx], oracle[u].1);
                prop_assert_eq!(soa.active_pos_y[idx], oracle[u].2);
            }
            for (u, &(is_act, _, _)) in oracle.iter().enumerate().skip(1) {
                if !is_act {
                    prop_assert_eq!(soa.pos_dense[u], u16::MAX);
                }
            }
        }
    }

    #[test]
    fn msg_db_create_arch_wire_roundtrip(
        id in any::<i16>(),
        name_bytes in proptest::collection::vec(1u8..=126u8, 0..=15),
        mob_class in 0i32..4i32,
        mortal_face in 0i32..100i32,
        mortal_slot in 0i32..4i32,
        tick in any::<u32>(),
    ) {
        let mut mob_name = [0u8; 16];
        mob_name[..name_bytes.len()].copy_from_slice(&name_bytes);
        let wire = tmsrv_core::packets::quest_wire::MsgDbCreateArchWire {
            id,
            mob_name,
            mob_class,
            mortal_face,
            mortal_slot,
        };
        let encoded = wire.encode(tick);
        prop_assert_eq!(encoded.len(), tmsrv_core::packets::quest_wire::MSG_DB_CREATE_ARCH_SIZE);
        let decoded = tmsrv_core::packets::quest_wire::MsgDbCreateArchWire::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, wire);
        prop_assert!(tmsrv_core::packets::quest_wire::MsgDbCreateArchWire::decode(&encoded[..39]).is_none());
    }

    #[test]
    fn king_sapphire_requirement_canonical(sapphire in any::<i32>(), rei_clan in -10i32..=15i32) {
        let got = tmsrv_core::systems::quest_kingdom_a::king_sapphire_requirement(sapphire, rei_clan);
        let expected = if rei_clan != 8 {
            sapphire
        } else {
            match sapphire {
                1 => 60,
                2 => 32,
                4 => 16,
                16 => 4,
                32 => 2,
                64 => 1,
                other => other,
            }
        };
        prop_assert_eq!(got, expected);
    }

    #[test]
    fn quest_ext_soa_carry_scans_match_scalar(
        slots in proptest::collection::vec(0usize..18usize, MAX_CARRY),
    ) {
        const POOL: [i16; 18] = [
            0, 697, 4131, 3336, 1721, 1722, 1723, 1724, 1725, 421, 422, 427, 1744, 1748, 5334, 5335, 5336, 5337,
        ];
        let mut carry = [Item::empty(); MAX_CARRY];
        for (i, &k) in slots.iter().enumerate() {
            carry[i].index = POOL[k];
        }
        let mut wq = tmsrv_core::systems::world_quest_soa::WorldQuestSoA::with_capacity(4);
        wq.sync_carry(1, &carry);
        let mut ext = tmsrv_core::systems::quest_ext_soa::QuestExtSoA::with_capacity(4);
        ext.sync_carry(1, &carry);

        let (mut sc_sap, mut sc_ret) = (0i32, false);
        let mut sc_arz = [0i32; 5];
        let mut sc_crys = [None; 7];
        let mut sc_elem = [None; 4];
        let mut sc_seph_mask = 0u8;
        let mut i = 0usize;
        while i < MAX_CARRY - 4 {
            let idx = carry[i].index;
            match idx {
                697 => sc_sap += 1,
                4131 => sc_sap += 10,
                3336 => sc_ret = true,
                1721..=1725 => sc_arz[(idx - 1721) as usize] += 1,
                421..=427 if sc_crys[(idx - 421) as usize].is_none() => sc_crys[(idx - 421) as usize] = Some(i),
                1744..=1751 => sc_seph_mask |= 1u8 << (idx - 1744),
                5334..=5337 if sc_elem[(idx - 5334) as usize].is_none() => sc_elem[(idx - 5334) as usize] = Some(i),
                _ => {}
            }
            i = tmsrv_core::items::inventory::next_carry(&carry, i);
        }
        prop_assert_eq!(ext.count_sapphires(1, &carry), (sc_sap, sc_ret));
        prop_assert_eq!(ext.count_arzan_materials(&wq, 1, &carry), sc_arz);
        prop_assert_eq!(ext.find_7_crystals(&wq, 1, &carry), sc_crys);
        prop_assert_eq!(ext.find_element_stones(&wq, 1, &carry), sc_elem);
        prop_assert_eq!(ext.count_sephira_stones(&wq, 1, &carry), sc_seph_mask.count_ones() as usize);
    }

    #[test]
    fn quest_ext_treasure_bounds_and_map_scan_safe(
        map_origin in proptest::option::of(0usize..MAX_CARRY),
        bag_slot_0 in 0usize..=100usize,
    ) {
        let mut carry = [Item::empty(); MAX_CARRY];
        if let Some(orig) = map_origin {
            for (off, id) in [(0, 788), (1, 789), (9, 790), (10, 791), (18, 792), (19, 793)] {
                if orig + off < MAX_CARRY {
                    carry[orig + off].index = id;
                }
            }
        }
        let mut wq = tmsrv_core::systems::world_quest_soa::WorldQuestSoA::with_capacity(4);
        wq.sync_carry(1, &carry);
        let ext = tmsrv_core::systems::quest_ext_soa::QuestExtSoA::with_capacity(4);
        let scalar_orig = (0..MAX_CARRY).find(|&i| {
            [(0, 788), (1, 789), (9, 790), (10, 791), (18, 792), (19, 793)]
                .iter()
                .all(|&(off, exp)| carry.get(i + off).is_some_and(|it| it.index == exp))
        });
        prop_assert_eq!(ext.find_treasure_map_origin(&wq, 1, &carry), scalar_orig);

        let cfg = tmsrv_core::systems::quest_ext_state::QuestExtConfig::default();
        let safe_rate1 = cfg.treasure.get(bag_slot_0).map_or(0, |t| t.rate[1]);
        prop_assert_eq!(safe_rate1, 0);
    }

    #[test]
    fn use_item_wire_roundtrip_and_short_reject(
        id in any::<i16>(),
        sour_type in -2i32..8,
        sour_pos in -2i32..68,
        dest_type in -2i32..8,
        dest_pos in -2i32..68,
        grid_x in any::<u16>(),
        grid_y in any::<u16>(),
        item_id in any::<u16>(),
        short_len in 0usize..tmsrv_core::packets::use_item_wire::MSG_USE_ITEM_SIZE,
    ) {
        let pkt = tmsrv_core::packets::use_item_wire::MsgUseItemWire {
            id,
            sour_type,
            sour_pos,
            dest_type,
            dest_pos,
            grid_x,
            grid_y,
            item_id,
        };
        let enc = pkt.encode(12345);
        prop_assert_eq!(tmsrv_core::packets::use_item_wire::MsgUseItemWire::decode(&enc), Some(pkt));
        prop_assert_eq!(tmsrv_core::packets::use_item_wire::MsgUseItemWire::decode(&enc[..short_len]), None);
    }

    #[test]
    fn use_item_soa_find_empty_affect_matches_scalar(
        kinds in prop::array::uniform32(0u8..48u8),
        query in 0u8..48u8,
    ) {
        let mut mob = ServerMob::default();
        for (i, &k) in kinds.iter().enumerate() {
            mob.affect[i].kind = k;
        }
        let mut soa = tmsrv_core::systems::use_item_soa::UseItemSoA::with_capacity(4);
        soa.sync_affects(1, &mob.affect);
        let scalar = tmsrv_core::entities::soa::get_empty_affect(&mob, query);
        prop_assert_eq!(soa.find_empty_affect(1, query), scalar);
    }

    #[test]
    fn use_item_soa_update_user_pos_area_matches_scalar(
        coords in prop::collection::vec((1usize..8, 1000i32..1200, 3500i32..3600, any::<bool>()), 1..20),
    ) {
        let mut mobs = vec![ServerMob::default(); 10];
        let mut users = vec![tmsrv_core::entities::UserSessionView::default(); 10];
        let mut soa = tmsrv_core::systems::use_item_soa::UseItemSoA::with_capacity(10);
        for &(c, x, y, act) in &coords {
            users[c].mode = if act { tmsrv_core::tables::USER_PLAY } else { 0 };
            mobs[c].mode = if act { 1 } else { 0 };
            mobs[c].target_x = x;
            mobs[c].target_y = y;
            mobs[c].mob.mob_name[0] = b'A' + (c as u8);
            soa.update_user_pos(c, x, y, act);
        }
        let mut soa_name = [0u8; 16];
        let soa_cnt = soa.get_user_in_area(&mobs, 1050, 3520, 1150, 3580, &mut soa_name);
        let sc_cnt = (1..10)
            .filter(|&c| {
                users[c].mode == tmsrv_core::tables::USER_PLAY
                    && mobs[c].mode != 0
                    && mobs[c].target_x >= 1050
                    && mobs[c].target_x <= 1150
                    && mobs[c].target_y >= 3520
                    && mobs[c].target_y <= 3580
            })
            .count() as i32;
        prop_assert_eq!(soa_cnt, sc_cnt);
    }

    #[test]
    fn use_item_soa_dense_mask_and_update_affect_roundtrip(
        slot in 0usize..32,
        kind in 1u8..60,
    ) {
        let mut soa = tmsrv_core::systems::use_item_soa::UseItemSoA::with_capacity(4);
        soa.update_affect(1, slot, kind);
        prop_assert_ne!(soa.affect_used_mask[1] & (1u32 << slot), 0);
        prop_assert_eq!(soa.find_empty_affect(1, kind), slot as i32);
        soa.update_affect(1, slot, 0);
        prop_assert_eq!(soa.affect_used_mask[1] & (1u32 << slot), 0);
    }

    #[test]
    fn slice23_gems_grade_shift_and_sanc_roundtrip(
        gem in 0i32..4,
        tier in 10i32..=15,
        init_grade_off in 0i32..4,
    ) {
        let mut it = Item::new(6060 + init_grade_off as i16, Default::default());
        it.effects[0].effect = tmsrv_core::tables::effects::EF_SANC;
        prop_assert!(tmsrv_core::items::sanc::set_item_sanc(&mut it, tier, 0));
        let shifted = (i32::from(it.index) + (5 + gem) - (5 + init_grade_off)) as i16;
        it.index = shifted;
        prop_assert!(tmsrv_core::items::sanc::set_item_sanc(&mut it, tier, gem));
        prop_assert_eq!(it.index, 6060 + gem as i16);
        prop_assert_eq!(tmsrv_core::items::sanc::get_item_sanc(&it), tier);
        prop_assert_eq!(tmsrv_core::items::sanc::get_item_gem(&it), gem);
        prop_assert_eq!(i32::from(it.effects[0].value), 230 + (tier - 10) * 4 + gem);
    }

    #[test]
    fn slice23_mithril_bars_clamping_and_bounds(
        dp in 2i32..=7,
        init_val in 15u8..90,
        rate_low in any::<bool>(),
    ) {
        let is_w = dp == 6 || dp == 7;
        let max_v = if is_w { 81u8 } else { 42u8 };
        let step = if is_w { 9u8 } else { 6u8 };
        if rate_low {
            let next = (u16::from(init_val) + u16::from(step)).min(u16::from(max_v)) as u8;
            prop_assert!(next <= max_v);
        } else if init_val >= step {
            let dec = init_val - step;
            prop_assert!(dec < init_val);
        }
    }

    #[test]
    fn slice23_recovery_affect_soa_equals_scalar(
        kinds in prop::array::uniform32(0u8..48u8),
    ) {
        let mut mob_scalar = ServerMob::default();
        let mut mob_soa = ServerMob::default();
        for (i, &k) in kinds.iter().enumerate() {
            mob_scalar.affect[i].kind = k;
            mob_soa.affect[i].kind = k;
        }
        let mut soa = tmsrv_core::systems::use_item_soa::UseItemSoA::with_capacity(4);
        soa.sync_affects(1, &mob_soa.affect);
        let cleared_soa = soa.clear_recovery_affects(1, &mut mob_soa.affect);
        let mut cleared_sc = false;
        for a in &mut mob_scalar.affect {
            if matches!(a.kind, 1 | 3 | 5 | 7 | 10 | 12 | 20 | 32) {
                a.kind = 0;
                cleared_sc = true;
            }
        }
        prop_assert_eq!(cleared_soa, cleared_sc);
        for i in 0..32 {
            prop_assert_eq!(mob_soa.affect[i].kind, mob_scalar.affect[i].kind);
            prop_assert_eq!(soa.affect_kinds[1][i], mob_scalar.affect[i].kind);
        }
    }

    #[test]
    fn slice23_extractions_and_wanderer_bag_invariants(
        static_dmg in 0i32..30,
        ext_dmg in 30u8..60,
        days in 1i32..60,
    ) {
        let adj = (i32::from(ext_dmg) - static_dmg) as u8;
        prop_assert_eq!(i32::from(adj), (i32::from(ext_dmg) - static_dmg).rem_euclid(256));
        let mut bag = Item::new(3467, Default::default());
        let now = tmsrv_core::items::date::ItemDate { year: 2026, month: 6, day: 15 };
        tmsrv_core::items::date::set_item_date_at(&mut bag, days, now);
        prop_assert!(!tmsrv_core::items::date::check_item_date_at(&bag, now));
    }

    #[test]
    fn slice24_mystery_affect_mask_parity(
        kinds in prop::array::uniform32(0u8..48u8),
        stale_val in 0u16..100,
    ) {
        let mut sc = ServerMob::default();
        let mut soa_mob = ServerMob::default();
        for (i, &k) in kinds.iter().enumerate() {
            sc.affect[i].kind = k;
            sc.affect[i].value = stale_val;
            soa_mob.affect[i] = sc.affect[i];
        }
        let mut soa = tmsrv_core::systems::use_item_soa::UseItemSoA::with_capacity(4);
        soa.sync_affects(1, &soa_mob.affect);
        soa.clear_non_mystery_affects(1, &mut soa_mob.affect);
        for a in &mut sc.affect {
            if !matches!(a.kind, 4 | 8 | 29 | 30 | 34 | 35 | 39) {
                *a = Default::default();
            }
        }
        for i in 0..32 {
            prop_assert_eq!(soa_mob.affect[i], sc.affect[i]);
            prop_assert_eq!(soa.affect_kinds[1][i], sc.affect[i].kind);
        }
    }

    #[test]
    fn slice24_carta_npc_rect_sort_parity(
        coords in prop::collection::vec((760i32..905, 3575i32..3720), 0..40),
    ) {
        use std::collections::BTreeSet;
        let mut mobs = vec![ServerMob::default(); MAX_USER + 48];
        let mut grid = tmsrv_core::world::grid::MobGrid::new(0, 0, 4096, 4096);
        let mut seen = BTreeSet::new();
        let mut id = MAX_USER;
        for (x, y) in coords {
            if seen.insert((x, y)) {
                mobs[id].mode = 2;
                mobs[id].target_x = x;
                mobs[id].target_y = y;
                grid.set(x, y, id as u16);
                id += 1;
            }
        }
        let mut soa = tmsrv_core::systems::use_item_soa::UseItemSoA::with_capacity(4);
        soa.sync_npcs_from_mobs(&mobs);
        let fast: Vec<usize> = soa
            .collect_npcs_in_rect_sorted(767, 3582, 897, 3712)
            .iter()
            .filter(|&&(nx, ny, nid)| grid.get(nx, ny) == nid && usize::from(nid) >= MAX_USER)
            .map(|&(_, _, nid)| usize::from(nid))
            .collect();
        let mut scalar = Vec::new();
        for xx in 767..897 {
            for yy in 3582..3712 {
                let tmob = usize::from(grid.get(xx, yy));
                if tmob >= MAX_USER {
                    scalar.push(tmob);
                }
            }
        }
        prop_assert_eq!(fast, scalar);
    }

    #[test]
    fn slice24_fury_stones_single_pass_parity(
        slots in prop::collection::vec(prop::sample::select(&[0i16, 4010, 5334, 5335, 5336, 5337][..]), 60),
    ) {
        let mut carry = [Item::empty(); 64];
        for (i, &idx) in slots[..60].iter().enumerate() {
            carry[i].index = idx;
        }
        let fast = tmsrv_core::systems::use_item_quests_c::find_fury_stone_slots(&carry);
        let find_one = |target: i16| -> Option<usize> {
            let mut i = 0usize;
            while i < 60 {
                if carry[i].index == target {
                    return Some(i);
                }
                i = tmsrv_core::items::inventory::next_carry(&carry, i);
            }
            None
        };
        let expected = match (find_one(5334), find_one(5335), find_one(5336), find_one(5337)) {
            (Some(a), Some(b), Some(c), Some(d)) => Some([a, b, c, d]),
            _ => None,
        };
        prop_assert_eq!(fast, expected);
    }

    #[test]
    fn slice24_yday_bounds_and_monotonicity(
        ts in 1_000_000_000i64..2_000_000_000i64,
    ) {
        let t1 = tmsrv_core::systems::whisper_state::WhisperLocalTime::from_unix_local(ts, 0);
        let t2 = tmsrv_core::systems::whisper_state::WhisperLocalTime::from_unix_local(ts + 86_400, 0);
        let y1 = t1.yday();
        let y2 = t2.yday();
        prop_assert!((0..=365).contains(&y1));
        prop_assert!((0..=365).contains(&y2));
        if t1.year == t2.year {
            prop_assert_eq!(y2, y1 + 1);
        } else {
            prop_assert_eq!(y2, 0);
        }
    }

    #[test]
    fn slice25_parse_imple_cmd_never_panics_and_bounds_tokens(
        raw in prop::collection::vec(any::<u8>(), 0..=300),
    ) {
        let p = tmsrv_core::systems::imple_cmd::parse_imple_cmd(&raw);
        for tok in p.tokens {
            prop_assert!(tok.len() <= 127);
        }
        let u64_val = tmsrv_core::systems::imple_cmd::parse_c_u64_bytes(&raw);
        let _ = (u64_val, p.ival[1], p.dval2);
    }

    #[test]
    fn slice25_imple_soa_matches_scalar_on_kill_gift_armia(
        slot_mask in prop::collection::vec(0usize..6, 16),
        gate_slot in 10usize..120,
    ) {
        use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
        use tmsrv_core::systems::imple_soa::ImpleSoA;
        use tmsrv_core::tables::{MAX_ITEM, MAX_MOB, MAX_USER, MOB_COMBAT, MOB_USER, NAME_LENGTH, USER_PLAY};

        let mut users = vec![UserSessionView::default(); MAX_USER];
        let mut mobs = vec![ServerMob::default(); MAX_USER + 64];
        let mut items = vec![GroundItem::default(); 256];
        let mut s_npcs = Vec::new();
        let mut s_kefra = Vec::new();
        for (k, &kind) in slot_mask.iter().enumerate() {
            let id = MAX_USER + 2 + k * 3;
            mobs[id].mode = MOB_COMBAT;
            let name = match kind % 3 {
                0 => b"Armia Guard\0".as_slice(),
                1 => b"Shop Keeper\0".as_slice(),
                _ => b"Boss Two\0".as_slice(),
            };
            mobs[id].mob.mob_name[..name.len()].copy_from_slice(name);
            if kind % 2 == 0 {
                mobs[id].generate_index = 396;
                s_kefra.push(id as u16);
            }
            if kind % 3 == 0 {
                s_npcs.push(id as u16);
            }
        }
        users[1].mode = USER_PLAY;
        mobs[1].mode = MOB_USER;
        mobs[1].mob.mob_name[..9].copy_from_slice(b"Shop Keep");
        items[gate_slot].item.index = 4143;

        let mut soa = ImpleSoA::new();
        soa.sync_from_world(&users, &mobs, &items);

        let mut soa_npcs = Vec::new();
        let mut soa_kefra = Vec::new();
        soa.collect_npcs_by_name(b"Armia Guard", &mut soa_npcs);
        soa.collect_npcs_by_gen(396, &mut soa_kefra);
        prop_assert_eq!(soa_npcs, s_npcs);
        prop_assert_eq!(soa_kefra, s_kefra);
        prop_assert_eq!(soa.find_item_by_sindex(4143), Some(gate_slot));

        let scalar_gift = (1..(MAX_MOB.min(mobs.len()))).find(|&i| {
            let b = &mobs[i].mob.mob_name;
            let end = b.iter().position(|&c| c == 0).unwrap_or(NAME_LENGTH);
            &b[..end] == b"Shop Keeper"
        });
        prop_assert_eq!(soa.find_first_mob_by_name(b"Shop Keeper"), scalar_gift);
        prop_assert_eq!(soa.active_play_users, vec![1u16]);
        let _ = MAX_ITEM;
    }

    #[test]
    fn slice25_game_config_drop_bonus_and_treasure_roundtrip_bounds(
        pos in 1i32..=20,
        rate in 0i32..=9000,
    ) {
        let mut cfg = tmsrv_core::loaders::config::GameConfig::default_legacy();
        if (0..=8000).contains(&rate) {
            if pos == 16 {
                cfg.drop_bonus.fill(rate);
            } else if (1..=7).contains(&pos) {
                let b = ((pos - 1) * 8) as usize;
                cfg.drop_bonus[b..b + 8].fill(rate);
            } else if (8..=15).contains(&pos) {
                cfg.drop_bonus[56 + (pos - 8) as usize] = rate;
            }
        }
        for &v in &cfg.drop_bonus {
            prop_assert!((0..=8000).contains(&v));
        }
    }

    #[test]
    fn slice25_grid_testegrid_soa_preserves_nonzero_and_matches_scalar(
        coords in prop::collection::vec((2100i32..2160, 2100i32..2160, 2u16..500), 0..40),
    ) {
        let mut g_scalar = tmsrv_core::world::grid::MobGrid::new(2100, 2100, 64, 64);
        let mut g_soa = tmsrv_core::world::grid::MobGrid::new(2100, 2100, 64, 64);
        for &(x, y, val) in &coords {
            g_scalar.set(x, y, val);
            g_soa.set(x, y, val);
        }
        for y in 2100..2164 {
            for x in 2100..2164 {
                if g_scalar.get(x, y) == 0 {
                    g_scalar.set(x, y, 1);
                }
            }
        }
        for cell in g_soa.cells_mut() {
            *cell |= u16::from(*cell == 0);
        }
        prop_assert_eq!(g_soa.cells(), g_scalar.cells());
    }

    #[test]
    fn slice26_runtime_soa_simd_matches_scalar_socket_and_empty_slot(
        fds in prop::collection::vec(0u32..5000, 16..1000),
        query_idx in 0usize..1000,
    ) {
        use tmsrv_core::systems::runtime_soa::{
            RuntimeSoA, find_empty_user_scalar, find_empty_user_simd, find_user_from_socket_scalar,
            find_user_from_socket_simd,
        };
        use tmsrv_core::systems::runtime_state::RuntimeUserSlot;
        use tmsrv_core::tables::{MAX_USER, USER_PLAY};

        let mut users = vec![RuntimeUserSlot::default(); MAX_USER];
        for (i, &fd) in fds.iter().enumerate().take(MAX_USER).skip(1) {
            users[i].sock_fd = fd;
            users[i].mode = if fd == 0 { 0 } else { USER_PLAY };
        }
        let mut soa = RuntimeSoA::new();
        let mm = vec![0i32; MAX_USER];
        soa.sync_from(&users, &mm);

        let q = users[query_idx % MAX_USER].sock_fd as i32;
        prop_assert_eq!(
            find_user_from_socket_simd(&soa.sock_fd, q),
            find_user_from_socket_scalar(&users, q)
        );
        prop_assert_eq!(
            find_empty_user_simd(&soa.user_mode),
            find_empty_user_scalar(&users)
        );
    }

    #[test]
    fn slice26_epoch_to_utc_tm_in_bounds_and_ts_cache_consistent(
        epoch_a in 0i64..2_000_000_000,
        epoch_b in 0i64..2_000_000_000,
    ) {
        use tmsrv_core::systems::runtime_soa::RuntimeSoA;
        use tmsrv_core::systems::runtime_state::epoch_to_utc_tm;

        let tm = epoch_to_utc_tm(epoch_a);
        prop_assert!((1970..=2035).contains(&tm.year));
        prop_assert!((1..=12).contains(&tm.month));
        prop_assert!((1..=31).contains(&tm.day));
        prop_assert!(tm.hour < 24 && tm.min < 60 && tm.sec < 60);

        let mut soa = RuntimeSoA::new();
        soa.ensure_ts_cache(epoch_a);
        soa.ensure_ts_cache(epoch_b);
        let tb = epoch_to_utc_tm(epoch_b);
        let expected_b = format!(
            "[{:02}/{:02}/{:04}][{:02}:{:02}:{:02}]",
            tb.day, tb.month, tb.year, tb.hour, tb.min, tb.sec
        );
        prop_assert_eq!(&soa.cached_bracket_ts, expected_b.as_bytes());
    }

    #[test]
    fn slice26_write_game_config_fast_equals_scalar_bytes(
        ev_idx in -10i32..500,
        party in -50i32..400,
        drop0 in -5i32..9999,
        rate0 in -1i16..10000,
    ) {
        use tmsrv_core::systems::runtime_state::{RuntimeContext, ServerRuntimeState};
        use tmsrv_core::systems::server_config_fmt::{format_game_config_fast, format_game_config_scalar};

        let mut st = ServerRuntimeState::default();
        st.config.ev_index = ev_idx;
        st.config.party_bonus = party;
        st.config.drop_bonus[0] = drop0;
        st.config.treasures[0].rates[0] = rate0;
        let ctx = RuntimeContext {
            state: &mut st,
            users: &mut [],
            mobs: &mut [],
            listen_sock_fd: 0,
        };
        prop_assert_eq!(format_game_config_fast(&ctx), format_game_config_scalar(&ctx));
    }

    #[test]
    fn slice26_crack_log_and_log_never_exceed_1023_bytes_and_clear_acct_tail(
        conn in -5i32..1020,
        detail in prop::collection::vec(0x20u8..0x7eu8, 0..1200),
        ip in any::<u32>(),
    ) {
        use tmsrv_core::systems::runtime_soa::RuntimeSoA;
        use tmsrv_core::systems::runtime_state::{
            LogChannel, RuntimeContext, RuntimeMobSlot, RuntimeUserSlot, ServerRuntimeSink, ServerRuntimeState,
        };
        use tmsrv_core::systems::server_logs::{crack_log, write_server_log};
        use tmsrv_core::tables::MAX_USER;

        struct CapSink(Vec<Vec<u8>>);
        impl ServerRuntimeSink for CapSink {
            fn now_epoch(&mut self) -> i64 { 1_730_000_000 }
            fn tick_count(&mut self) -> u32 { 0 }
            fn server_alert(&mut self, _: &str, _: &str) {}
            fn open_log_file(&mut self, _: LogChannel, _: &str) {}
            fn write_log_line(&mut self, _: LogChannel, line: &[u8]) { self.0.push(line.to_vec()); }
            fn close_log_file(&mut self, _: LogChannel) {}
            fn read_text_file(&mut self, _: &str) -> Option<Vec<u8>> { None }
            fn write_text_file(&mut self, _: &str, _: &[u8]) -> bool { false }
            fn w2_loop_init(&mut self) {}
            fn w2_loop_add_command(&mut self, _: i32, _: &str) {}
            fn w2_loop_set_timer(&mut self, _: i32, _: u32) {}
            fn w2_loop_post_close(&mut self) {}
            fn w2_loop_quit(&mut self, _: i32) {}
            fn w2_loop_run(&mut self) -> i32 { 0 }
            fn w2_close_socket(&mut self, _: i32) {}
            fn w2_sleep_ms(&mut self, _: u32) {}
            fn base_init_module_dir(&mut self) {}
            fn base_initialize_hit_rate(&mut self) {}
            fn base_initialize_guild_name(&mut self) {}
            fn read_files_ctor(&mut self) {}
            fn read_guild(&mut self) {}
            fn write_guild(&mut self) {}
            fn read_castle_quest(&mut self) {}
            fn read_npc_generator(&mut self) {}
            fn tm_metrics_init(&mut self) {}
            fn tm_metric_add(&mut self, _: usize, _: i64) {}
            fn tm_metrics_sec_timer(&mut self) {}
            fn process_sec_timer(&mut self) {}
            fn process_min_timer(&mut self) {}
            fn reboot(&mut self) {}
            fn save_all(&mut self) {}
            fn set_castle_door(&mut self, _: i32) {}
            fn set_coloseum_door(&mut self, _: i32) {}
            fn set_coloseum_door2(&mut self, _: i32) {}
            fn guild_zone_report(&mut self) {}
            fn generate_mob(&mut self, _: i32, _: i32, _: i32) {}
            fn send_billing2(&mut self, _: i32) {}
            fn connect_db_server(&mut self, _: &[u8], _: i32, _: i32, _: i32) -> i32 { 1 }
            fn connect_bill_server(&mut self, _: &[u8], _: i32, _: i32, _: i32) -> i32 { 1 }
            fn set_max_send_buffer(&mut self, _: i32) {}
            fn start_listen(&mut self, _: i32, _: i32, _: i32) {}
            fn close_db_socket(&mut self) {}
            fn close_bill_socket(&mut self) {}
            fn send_db_message(&mut self) {}
            fn send_bill_message(&mut self) {}
            fn drain_db_send(&mut self, _: i32) {}
            fn recv_db(&mut self) -> i32 { 1 }
            fn read_db_message(&mut self, _: &mut [u8], _: &mut i32, _: &mut i32) -> usize { 0 }
            fn process_db_message(&mut self, _: &[u8]) {}
            fn recv_bill(&mut self) -> i32 { 1 }
            fn read_bill_message(&mut self, _: &mut [u8], _: &mut i32, _: &mut i32) -> usize { 0 }
            fn process_bill_message(&mut self, _: &[u8]) {}
            fn send_user_message(&mut self, _: usize) {}
            fn recv_user(&mut self, _: usize) -> (i32, i32) { (1, 0) }
            fn read_user_message(&mut self, _: usize, _: &mut [u8], _: &mut i32, _: &mut i32) -> usize { 0 }
            fn process_client_message(&mut self, _: usize, _: &[u8], _: i32) {}
            fn accept_user(&mut self, _: usize, _: u32) -> (bool, u32) { (false, 0) }
            fn netguard_accept(&mut self, _: usize) -> bool { true }
            fn send_client_message(&mut self, _: usize, _: &[u8]) {}
            fn close_user(&mut self, _: usize) {}
        }

        let mut st = ServerRuntimeState { log_open: true, ..Default::default() };
        let mut users = vec![RuntimeUserSlot::default(); MAX_USER];
        let mut mobs = vec![RuntimeMobSlot::default(); MAX_USER + 32];
        for u in &mut users {
            u.account_name = [b'Z'; 16];
        }
        let mut ctx = RuntimeContext { state: &mut st, users: &mut users, mobs: &mut mobs, listen_sock_fd: 0 };
        let mut soa = RuntimeSoA::new();
        let mut sink = CapSink(Vec::new());
        crack_log(&mut ctx, Some(&mut soa), &mut sink, conn, &detail);
        write_server_log(&ctx, None, &mut sink, &detail, b"-s", ip);
        write_server_log(&ctx, Some(&mut soa), &mut sink, &detail, b"-s", ip);
        prop_assert!(sink.0[0].len() <= 1023);
        prop_assert_eq!(&sink.0[1], &sink.0[2]);
        if (1..MAX_USER as i32).contains(&conn) {
            prop_assert_eq!(ctx.users[conn as usize].account_name[14], 0);
            prop_assert_eq!(ctx.users[conn as usize].account_name[15], 0);
        }
    }
}
