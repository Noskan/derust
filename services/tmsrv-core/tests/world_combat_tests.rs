//! Integration & edge tests for world, terrain, grid, tables, strings, and combat modules.

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::Score;
use tmsrv_core::combat::batch::{CombatBatch, CombatLaneBatch};
use tmsrv_core::combat::skill_damage::get_skill_damage;
use tmsrv_core::combat::{
    get_accuracy_rate, get_damage, get_damage_rate, get_double_critical, get_hit_rate, get_mana_spent,
    get_skill_damage_raw, get_speed, is_valid_combat_skill,
};
use tmsrv_core::strings::{
    EnglishTable, check_hangul, check_valid_string, get_sum, get_sum2, space_to_underbar, underbar_to_space,
};
use tmsrv_core::tables::effects::{EF_AC, EF_DAMAGE, EffectTable};
use tmsrv_core::tables::spell::{SpellTable, load_skill_data_csv};
use tmsrv_core::tables::{HitRateTable, MAX_SKILLINDEX, MAX_SPELL_LIST};
use tmsrv_core::world::grid::MobGrid;
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};
use tmsrv_core::world::{get_arena, get_dest_by_action, get_distance, get_guild_zone, get_sub_guild, get_village};

#[test]
fn tables_hit_rate_spell_and_effects_cover_edges() {
    let hr = HitRateTable::default();
    assert_eq!(hr.get(0), 512);
    assert_eq!(hr.get(512), 512);
    assert_eq!(hr.get(1024), hr.get(0));

    let csv = "# comment\n\n5,10,2,30,4,5,1,80,15,20,0,0,0,0\n999,1,0,0,0,0,0,0,0,0\n";
    let mut spells = load_skill_data_csv(csv);
    let sp = spells.get(5).expect("skill 5");
    assert_eq!(
        (sp.skill_point, sp.target_type, sp.mana_spent, sp.instance_value),
        (10, 2, 30, 80)
    );
    assert!(spells.get(-1).is_none());
    assert!(spells.get(MAX_SPELL_LIST as i32).is_none());
    spells.as_mut_slice()[7].mana_spent = 42;
    assert_eq!(spells.as_slice()[7].mana_spent, 42);

    let hdr = "#define EF_NONE 0\n#define EF_DAMAGE 2\n#define EF_AC 3\n#define EF_OOB 128\n";
    let tbl = EffectTable::parse_header(hdr);
    assert_eq!(tbl.name_of(0), Some("EF_NONE"));
    assert_eq!(tbl.name_of(EF_DAMAGE as usize), Some("EF_DAMAGE"));
    assert_eq!(tbl.name_of(EF_AC as usize), Some("EF_AC"));
    assert!(tbl.name_of(128).is_none());
    assert_eq!(tbl.find_index("EF_DAMAGE"), Some(EF_DAMAGE as usize));
    assert_eq!(tbl.find_index("NO_SUCH_EF"), None);
}

#[test]
fn strings_validation_hangul_sums_and_english_table() {
    assert!(check_valid_string(b"Hero-1\0"));
    assert!(!check_valid_string(b"abc\0"));
    assert!(!check_valid_string(b"Hero_1\0"));
    assert!(!check_valid_string(b"Bad Name\0"));
    assert!(!check_valid_string(b"Bad!Name\0"));
    assert!(!check_valid_string(b"TooLongName123456\0"));
    assert!(!check_valid_string(&[b'A', b'B', b'C', b'D', 0xB0, 0]));
    assert!(check_valid_string(&[0xB0, 0xA1, 0xB0, 0xA2, 0]));

    assert!(check_hangul(0xA1B0));
    assert!(!check_hangul(0x0041));

    let mut buf = *b"ab cd_ef\0";
    space_to_underbar(&mut buf);
    assert_eq!(&buf, b"ab_cd_ef\0");
    underbar_to_space(&mut buf);
    assert_eq!(&buf, b"ab cd ef\0");

    assert_ne!(get_sum(b"Hero_01\0"), 0);
    assert_ne!(get_sum2(b"Hero_01\0"), 0);

    let mut eng = EnglishTable::default();
    eng.set(0, b"Porco_K", b"desc", b"Pig");
    eng.set(999, b"Ignored", b"", b"Nope");

    let mut n1 = *b"Porco_K\0\0\0\0\0\0\0\0\0";
    let mut n2 = n1;
    assert!(eng.translate_in_place(&mut n1));
    assert!(eng.translate_in_place_soa(&mut n2));
    assert_eq!(n1, n2);
    assert!(n1.starts_with(b"Pig\0"));

    let mut miss1 = *b"Unknown_Mob\0";
    let mut miss2 = miss1;
    assert!(!eng.translate_in_place(&mut miss1));
    assert!(!eng.translate_in_place_soa(&mut miss2));

    let mut long = *b"SixteenBytesPlus!\0";
    assert!(!eng.translate_in_place(&mut long));
    assert!(!eng.translate_in_place_soa(&mut long));

    let mut empty1 = [0u8; 8];
    let mut empty2 = [0u8; 8];
    eng.set(1, b"", b"", b"Blank");
    assert!(eng.translate_in_place(&mut empty1));
    assert!(eng.translate_in_place_soa(&mut empty2));
    assert_eq!(empty1, empty2);

    // Verify duplicate key first-match order, overwrite rebuild, and clear().
    eng.set(3, b"DupKey", b"", b"Second");
    eng.set(2, b"DupKey", b"", b"First");
    let mut d1 = *b"DupKey\0\0\0\0\0\0\0\0\0\0";
    let mut d2 = d1;
    assert!(eng.translate_in_place(&mut d1));
    assert!(eng.translate_in_place_soa(&mut d2));
    assert_eq!(d1, d2);
    assert!(d2.starts_with(b"First\0"));

    eng.set(2, b"RenamedKey", b"", b"Replaced");
    let mut d3 = *b"DupKey\0\0\0\0\0\0\0\0\0\0";
    assert!(eng.translate_in_place_soa(&mut d3));
    assert!(d3.starts_with(b"Second\0"));

    eng.clear();
    let mut miss_cleared = *b"RenamedKey\0\0\0\0\0\0";
    assert!(!eng.translate_in_place_soa(&mut miss_cleared));
}

#[test]
fn world_zones_distance_actions_terrain_and_mob_grid() {
    assert_eq!(get_village(2100, 2100), 0);
    assert_eq!(get_guild_zone(2500, 1700), 1);
    assert_eq!(get_village(0, 0), 5);
    assert_eq!(get_arena(210, 220), 0);
    assert_eq!(get_arena(50, 50), 5);
    assert_eq!(get_sub_guild(3), 1);
    assert_eq!(get_sub_guild(8), 3);
    assert_eq!(get_sub_guild(2), 0);
    assert_eq!(get_distance(100, 100, 102, 103), 4);
    assert_eq!(get_distance(100, 100, 110, 112), 13);

    // Explicitly verify BASE_GetDestByAction coordinate fix (*x++ pointer bug in C++).
    assert_eq!(get_dest_by_action(100, 100, b"1234678950\0"), (100, 100));
    assert_eq!(get_dest_by_action(100, 100, b"9962\0"), (103, 99));
    assert_eq!(get_dest_by_action(0, 0, b"7\0"), (0, 0));

    let mut attr = AttributeMap::default();
    attr.set_cell(512, 512, 2);
    attr.set_cell(9999, 9999, 7);
    assert_eq!(attr.get_world(2048, 2048), 2);

    let mut hm = HeightMap::new(2048, 2048, 64, 64);
    hm.apply_attribute(&attr, 64);
    assert_eq!(hm.get(2048, 2048), Some(127));
    assert_eq!(hm.get(10, 10), None);
    hm.cells_mut()[10 * 64 + 10] = 0;

    // Cardinal and diagonal routes across clear ground.
    for (sx, sy, tx0, ty0, expected_moved) in [
        (2060, 2060, 2064, 2060, true),
        (2060, 2060, 2056, 2060, true),
        (2060, 2060, 2060, 2064, true),
        (2060, 2060, 2060, 2056, true),
        (2060, 2060, 2063, 2057, true),
        (2060, 2060, 2063, 2063, true),
        (2060, 2060, 2057, 2063, true),
        (2060, 2060, 2057, 2057, true),
        (2060, 2060, 2060, 2060, false),
        (2048, 2048, 2060, 2060, false),
    ] {
        let (mut tx, mut ty) = (tx0, ty0);
        let (moved, _route) = hm.compute_route(sx, sy, &mut tx, &mut ty, 20, 6);
        assert_eq!(moved, expected_moved);
    }

    // Surrounded completely except detours -> test wall detours & completely blocked box.
    let mut boxed = HeightMap::new(2048, 2048, 16, 16);
    for dy in 7..=9usize {
        for dx in 7..=9usize {
            if !(dx == 8 && dy == 8) {
                boxed.cells_mut()[dy * 16 + dx] = 100;
            }
        }
    }
    let (mut tx, mut ty) = (2060, 2060);
    assert!(!boxed.compute_route(2056, 2056, &mut tx, &mut ty, 10, 6).0);

    // MobGrid lookup and spiral placement.
    let mut grid = MobGrid::new(2090, 2090, 32, 32);
    let mut hm2 = HeightMap::new(2090, 2090, 32, 32);
    assert_eq!(grid.get(2095, 2095), 0);
    assert_eq!(grid.get(10, 10), 0);
    grid.set(2100, 2100, 7);
    assert_eq!(grid.get(2100, 2100), 7);

    let (mut gx, mut gy) = (2100, 2100);
    assert!(grid.find_empty(7, &mut gx, &mut gy, &hm2));
    assert_eq!((gx, gy), (2100, 2100));

    let (mut fx, mut fy) = (2100, 2100);
    assert!(grid.find_empty(8, &mut fx, &mut fy, &hm2));
    assert_ne!((fx, fy), (2100, 2100));

    let (mut ox, mut oy) = (5000, 5000);
    assert!(!grid.find_empty(8, &mut ox, &mut oy, &hm2));

    hm2.cells_mut().fill(127);
    let (mut bx, mut by) = (2100, 2100);
    assert!(!grid.find_empty(8, &mut bx, &mut by, &hm2));
}

#[test]
fn combat_formulas_skill_damage_and_soa_batches() {
    let mut rng = W2Rng::new(99);
    assert_eq!(get_damage(0, 500, 4, &mut rng), 1);
    assert!(get_damage(50, 100, 2, &mut rng) >= 1);
    assert!(get_damage(500, 100, 20, &mut rng) > 50);

    assert_eq!(get_skill_damage_raw(0, 500, 4, &mut rng), 1);
    assert!(get_skill_damage_raw(40, 100, 20, &mut rng) >= 1);
    assert!(get_skill_damage_raw(600, 100, 20, &mut rng) > 45);

    let mut att = Score::default();
    let mut def = Score::default();
    // Regression: att.dex == 0 && def.dex == 1 used to divide by zero in C++.
    att.dex_stat = 0;
    def.dex_stat = 1;
    def.level = 10;
    assert_eq!(get_hit_rate(&att, &def), 95);
    att.dex_stat = -5;
    assert_eq!(get_hit_rate(&att, &def), 0);
    att.dex_stat = 200;
    def.dex_stat = 0;
    assert_eq!(get_hit_rate(&att, &def), 95);
    def.dex_stat = 200;
    att.level = 100;
    def.level = 100;
    assert!((40..=95).contains(&get_hit_rate(&att, &def)));
    assert_eq!(get_accuracy_rate(&att), 100);
    att.attack_run = 0;
    assert_eq!(get_speed(&att), 1);
    att.attack_run = 15;
    assert_eq!(get_speed(&att), 7);

    let mut spells = SpellTable::default();
    for (idx, itype) in [
        (11, 0),
        (13, 0),
        (41, 0),
        (43, 0),
        (44, 0),
        (45, 0),
        (99, 0),
        (8, 2),
        (9, 3),
        (10, 5),
        (29, 6),
        (79, 2),
        (97, 2),
        (50, 11),
        (51, 9),
    ] {
        let s = &mut spells.as_mut_slice()[idx];
        s.mana_spent = 100;
        s.instance_type = itype;
        s.instance_value = 40;
        s.affect_value = 15;
    }
    assert_eq!(get_mana_spent(&spells, -1, 10, 10), 0);
    assert!(get_mana_spent(&spells, 8, 20, 40) > 0);
    assert!(is_valid_combat_skill(0));
    assert!(!is_valid_combat_skill(MAX_SKILLINDEX as i32));

    let hit_rates = HitRateTable::new();
    let mut mob = Mob::default();
    mob.current_score.level = 250;
    mob.current_score.str_stat = 400;
    mob.current_score.int_stat = 400;
    mob.current_score.dex_stat = 300;
    mob.current_score.damage = 700;
    mob.current_score.special = [200; 4];
    mob.magic = 50;
    mob.critical = 200;
    mob.learned_skill[0] = u32::MAX;

    assert!(get_damage_rate(&mob.current_score, 8) >= 0);
    for class in 0..=4u8 {
        mob.class = class;
        for skill in [11, 13, 41, 43, 44, 45, 99, 8, 9, 10, 29, 79, 97, 50, 51, 999] {
            for weather in [0, 1, 2] {
                let _ = get_skill_damage(&spells, skill, &mob, weather, 150, 16);
                let _ = get_skill_damage(&spells, skill, &mob, weather, 150, 1);
            }
        }
    }

    let (mut sp, mut cp) = (1025, 10);
    let (ok_fail, _) = get_double_critical(&mob, &hit_rates, Some(&mut sp), &mut cp);
    assert!(!ok_fail);
    assert_eq!(cp, 1);
    let (mut sp2, mut cp2) = (200, 200);
    let (ok_ok, _dc0) = get_double_critical(&mob, &hit_rates, Some(&mut sp2), &mut cp2);
    assert!(ok_ok);
    let (mut sp3, mut cp3) = (10, 13);
    assert!(get_double_critical(&mob, &hit_rates, Some(&mut sp3), &mut cp3).0);
    let _ = get_double_critical(&mob, &hit_rates, None, &mut cp2);

    // SoA batch parity against scalar combat calls.
    let mut lane = CombatLaneBatch::<6>::default();
    let mut batch = CombatBatch::with_capacity(6);
    for i in 0..6 {
        lane.dam[i] = (i as i32) * 150;
        lane.ac[i] = 200;
        lane.rnd_phys[i] = 100 + i as i32;
        lane.rnd_skill[i] = 95 + i as i32;
        lane.att_dex[i] = if i == 0 { 0 } else { 50 * i as i16 };
        lane.def_dex[i] = if i == 0 { 1 } else { 40 * i as i16 };
        lane.att_lvl[i] = 100;
        lane.def_lvl[i] = if i == 1 { 0 } else { 90 };

        batch.dam.push(lane.dam[i]);
        batch.ac.push(lane.ac[i]);
        batch.rnd_phys.push(lane.rnd_phys[i]);
        batch.rnd_skill.push(lane.rnd_skill[i]);
        batch.att_dex.push(lane.att_dex[i]);
        batch.def_dex.push(lane.def_dex[i]);
        batch.att_lvl.push(lane.att_lvl[i]);
        batch.def_lvl.push(lane.def_lvl[i]);
    }
    lane.evaluate_all();
    batch.evaluate_batch();
    assert_eq!(batch.out_phys, lane.out_phys);
    assert_eq!(batch.out_skill, lane.out_skill);
    assert_eq!(batch.out_hit_rate, lane.out_hit_rate);
    assert_eq!(batch.out_accuracy, lane.out_accuracy);
    assert_eq!(lane.out_hit_rate[0], 95);
    assert_eq!(lane.out_hit_rate[1], 95);
}
