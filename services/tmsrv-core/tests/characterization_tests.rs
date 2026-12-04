//! Real-data characterization parity tests against `tests/w2pp_characterization_tests.cpp`.

use std::fs;
use std::path::{Path, PathBuf};

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::account_types::{Mob, MobExtra};
use dbsrv_core::protocol::mob_codec::{decode_mob, decode_mob_extra};
use dbsrv_core::protocol::types::{Affect, Item, Score};
use dbsrv_core::protocol::{MOB_SIZE, MOBEXTRA_SIZE};
use tmsrv_core::combat::skill_damage::get_skill_damage;
use tmsrv_core::combat::{
    get_accuracy_rate, get_damage, get_damage_rate, get_double_critical, get_hit_rate, get_mana_spent,
    get_skill_damage_raw, get_speed,
};
use tmsrv_core::items::ability::{
    get_bonus_item_ability, get_bonus_item_ability_nosanc, get_item_ability, get_item_ability_nosanc,
    get_static_item_ability,
};
use tmsrv_core::items::equip::can_equip;
use tmsrv_core::items::inventory::{can_cargo, can_carry};
use tmsrv_core::items::sanc::{
    get_growth_rate, get_item_gem, get_item_sanc, get_item_sanc_success, get_success_rate, set_item_sanc,
};
use tmsrv_core::items::stack::{get_item_amount, set_item_amount};
use tmsrv_core::items::visual::{visual_anct_code, visual_item_code, write_item_code_buf};
use tmsrv_core::items::{clear_item, get_item_guild, get_item_index, need_log};
use tmsrv_core::scores::bonus_points::{get_bonus_score_point, get_bonus_skill_point, get_hp_mp};
use tmsrv_core::scores::current_score::{get_current_score, get_current_score_soa};
use tmsrv_core::scores::{get_max_ability, get_mob_ability, get_mob_checksum};
use tmsrv_core::strings::{
    EnglishTable, check_hangul, check_valid_string, get_sum, get_sum2, space_to_underbar, underbar_to_space,
};
use tmsrv_core::tables::effects::{EF_AC, EF_DAMAGE, EffectTable};
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::spell::{SpellTable, load_skill_data_file};
use tmsrv_core::tables::{
    CARGOGRIDY, HitRateTable, MAX_AFFECT, MAX_CARGO, MAX_CLEVEL, MAX_EQUIP, MAX_LEVEL, MAX_SKILLINDEX,
};
use tmsrv_core::world::{get_arena, get_distance, get_guild_zone, get_sub_guild, get_village};

const EXPECTED_COMBAT_FORMULAS: u64 = 0xc3f0_4ebb_ee89_2ba9;
const EXPECTED_WORLD: u64 = 0x5617_8979_7a21_3c5e;
const EXPECTED_STRINGS: u64 = 0x3beb_a7e0_89bb_f0b7;
const EXPECTED_ITEM_ABILITY: u64 = 0x7b2a_d29d_5b56_944c;
const EXPECTED_ITEM_SANC_AMOUNT: u64 = 0xbef6_c597_d5df_770a;
const EXPECTED_VISUAL_CODES: u64 = 0x351d_11e9_1b68_4a43;
const EXPECTED_CAN_EQUIP_CARRY: u64 = 0xc0f0_2aa3_102d_fcd2;
const EXPECTED_MOB_SCORES: u64 = 0x06db_b0dd_a15e_8607;
const EXPECTED_CURRENT_SCORE: u64 = 0xd9fb_1825_ddd4_5059;

struct Lcg(u32);

impl Lcg {
    fn new(seed: u32) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0 >> 8
    }

    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % ((hi - lo + 1) as u32)) as i32
    }
}

/// Exact FNV-1a parameters from `tests/w2pp_characterization_tests.cpp:64`.
struct CharHash(u64);

impl CharHash {
    fn new() -> Self {
        Self(1_469_598_103_934_665_603)
    }

    fn bytes(&mut self, data: &[u8]) {
        for &b in data {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(1_099_511_628_211);
        }
    }

    fn int(&mut self, v: i64) {
        self.bytes(&v.to_le_bytes());
    }
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn read_mob_file(path: &Path, english: &EnglishTable) -> Mob {
    let raw = fs::read(path).expect("read mob file");
    assert!(!raw.is_empty(), "empty mob file: {}", path.display());
    let mut padded = [0u8; MOB_SIZE];
    let n = raw.len().min(MOB_SIZE);
    padded[..n].copy_from_slice(&raw[..n]);
    let mut mob = decode_mob(&padded);
    mob.mob_name[15] = 0;
    english.translate_in_place(&mut mob.mob_name);
    mob.base_score = mob.current_score;
    mob
}

fn read_mob_dir(dir: &Path, english: &EnglishTable, out: &mut Vec<Mob>) {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .expect("read mob dir")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no mobs in {}", dir.display());
    for p in paths {
        out.push(read_mob_file(&p, english));
    }
}

fn load_game_tree(tree: &Path) -> (SpellTable, Vec<Mob>) {
    let tmsrv_run = tree.join("TMSRV").join("Run");
    let dbsrv_mob = tree.join("DBSRV").join("Run").join("BaseMob");
    let spells = load_skill_data_file(&tree.join("Common").join("SkillData.csv")).expect("load Common/SkillData.csv");
    let english = EnglishTable::new();
    let mut mobs = Vec::new();
    for cls in ["TK", "FM", "BM", "HT"] {
        mobs.push(read_mob_file(&dbsrv_mob.join(cls), &english));
    }
    read_mob_dir(&tmsrv_run.join("BaseSummon"), &english, &mut mobs);
    read_mob_dir(&tmsrv_run.join("npc"), &english, &mut mobs);
    (spells, mobs)
}

fn get_or_build_game_tree() -> (PathBuf, bool) {
    let existing = repo_root().join("build").join("linux").join("game-tree");
    if existing.join("Common").join("SkillData.csv").is_file() {
        return (existing, false);
    }
    let tmp = std::env::temp_dir().join(format!("tmsrv_char_tree_{}", std::process::id()));
    let status = std::process::Command::new("python3")
        .arg(repo_root().join("tools").join("global_server_data.py"))
        .args(["build"])
        .arg(repo_root().join("data").join("w2pp"))
        .arg(repo_root().join("data").join("global"))
        .arg(&tmp)
        .args(["--ip", "127.0.0.1", "--no-binaries", "--user", "derust"])
        .status()
        .expect("run global_server_data.py");
    assert!(status.success(), "global_server_data.py build failed");
    (tmp, true)
}

#[test]
fn characterization_case_world_matches_golden_hash() {
    let mut r = Lcg::new(8);
    let mut h = CharHash::new();
    for _ in 0..16_000 {
        let x = r.range(0, 4095);
        let y = r.range(0, 4095);
        h.int(i64::from(get_village(x, y)));
        h.int(i64::from(get_arena(x, y)));
        h.int(i64::from(get_guild_zone(x, y)));
        // GCC evaluates arguments right-to-left: y2 then x2.
        let dy = r.range(-40, 40);
        let dx = r.range(-40, 40);
        h.int(i64::from(get_distance(x, y, x + dx, y + dy)));
    }
    for i in (0..70_000).step_by(7) {
        h.int(i64::from(get_sub_guild(i)));
    }
    assert_eq!(h.0, EXPECTED_WORLD);
}

#[test]
fn characterization_case_strings_matches_golden_hash() {
    let alphabet = b"abcXYZ019_ -!@\xB0\xA1\xC8\xFE";
    let english = EnglishTable::new();
    let mut r = Lcg::new(9);
    let mut h = CharHash::new();
    for _ in 0..4000 {
        let mut s = [0u8; 32];
        let n = r.range(0, 20) as usize;
        for slot in s.iter_mut().take(n) {
            *slot = alphabet[r.range(0, (alphabet.len() - 1) as i32) as usize];
        }
        let mut t = s;
        h.int(i64::from(check_valid_string(&t)));
        t = s;
        h.int(i64::from(english.translate_in_place(&mut t)));
        t = s;
        space_to_underbar(&mut t);
        h.bytes(&t);
        underbar_to_space(&mut t);
        h.bytes(&t);
        h.int(i64::from(check_hangul(r.range(0, 65_535) as u16)));
        h.int(i64::from(get_sum(&s)));
        h.int(i64::from(get_sum2(&s)));
    }
    assert_eq!(h.0, EXPECTED_STRINGS);
}

#[test]
fn characterization_case_combat_formulas_matches_golden_hash() {
    let (tree, should_clean) = get_or_build_game_tree();
    let (spells, mobs) = load_game_tree(&tree);
    if should_clean {
        let _ = fs::remove_dir_all(&tree);
    }

    let hdr = fs::read_to_string(repo_root().join("shared").join("protocol").join("ItemEffect.h"))
        .expect("read shared/protocol/ItemEffect.h");
    let effects = EffectTable::parse_header(&hdr);
    assert_eq!(effects.name_of(EF_DAMAGE as usize), Some("EF_DAMAGE"));
    assert_eq!(effects.name_of(EF_AC as usize), Some("EF_AC"));

    let hit_rates = HitRateTable::new();
    let mut r = Lcg::new(7);
    let mut rng = W2Rng::new(12_345);
    let n_mobs = mobs.len() as i32;
    let mut h = CharHash::new();

    for i in 0..mobs.len() {
        let a = mobs[i].current_score;
        let d = mobs[r.range(0, n_mobs - 1) as usize].current_score;
        let combat = r.range(0, 30);
        h.int(i64::from(get_damage(a.damage, d.ac, combat, &mut rng)));
        h.int(i64::from(get_skill_damage_raw(a.damage, d.ac, combat, &mut rng)));
        h.int(i64::from(get_hit_rate(&a, &d)));
        h.int(i64::from(get_accuracy_rate(&a)));
        h.int(i64::from(get_speed(&a)));
    }

    for skill in 0..(MAX_SKILLINDEX as i32) {
        for _ in 0..8 {
            let m = &mobs[r.range(0, n_mobs - 1) as usize];
            // GCC right-to-left: special then save_mana.
            let special = r.range(0, 255);
            let save_mana = r.range(0, 255);
            h.int(i64::from(get_mana_spent(&spells, skill, save_mana, special)));
            h.int(i64::from(get_damage_rate(&m.current_score, skill)));
            // GCC right-to-left: weapon_damage then weather.
            let wdam = r.range(0, 3000);
            let weather = r.range(0, 3);
            h.int(i64::from(get_skill_damage(
                &spells,
                skill,
                m,
                weather,
                wdam,
                i32::from(m.equip[0].index),
            )));
        }
    }

    for m in &mobs {
        let mut sp = r.range(0, 1023) as u16;
        let mut cp = r.range(0, 1023) as u16;
        let (ok, dc0) = get_double_critical(m, &hit_rates, Some(&mut sp), &mut cp);
        h.int(i64::from(ok));
        h.int(i64::from(sp));
        h.int(i64::from(cp));
        h.bytes(&[dc0, 0, 0, 0]);
    }

    assert_eq!(h.0, EXPECTED_COMBAT_FORMULAS);
}

const CHAR_EFFS: [u8; 52] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 26, 27, 28, 42, 43, 44, 45, 46, 47, 48, 50, 53, 54, 59, 60, 61, 62, 63, 66, 67,
    68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 116, 117, 118, 119, 120, 121, 122, 123, 124, 125,
];

fn load_slice2_game_data() -> (ItemList, Vec<i16>, SpellTable, Vec<Mob>) {
    let (tree, should_clean) = get_or_build_game_tree();
    let (spells, mobs) = load_game_tree(&tree);
    let common = tree.join("Common");
    let hdr = fs::read_to_string(repo_root().join("shared").join("protocol").join("ItemEffect.h"))
        .expect("read shared/protocol/ItemEffect.h");
    let effects = EffectTable::parse_header(&hdr);
    let items = ItemList::load_common_dir(&common, &effects).expect("load ItemList");
    let pop = items.populated_indices();
    if should_clean {
        let _ = fs::remove_dir_all(&tree);
    }
    assert!(pop.len() >= 1000);
    (items, pop, spells, mobs)
}

fn item_instance(r: &mut Lcg, index: i16) -> Item {
    let mut it = Item { index, ..Item::empty() };
    for eff in &mut it.effects {
        eff.effect = CHAR_EFFS[r.range(0, (CHAR_EFFS.len() - 1) as i32) as usize];
        eff.value = r.range(0, 255) as u8;
    }
    if (2360..2390).contains(&index) {
        it.effects[1].effect = r.range(0, 119) as u8;
    }
    it
}

fn random_item(r: &mut Lcg, pop: &[i16]) -> Item {
    let idx = pop[r.range(0, (pop.len() - 1) as i32) as usize];
    item_instance(r, idx)
}

fn for_each_item(r: &mut Lcg, pop: &[i16], mobs: &[Mob], mut fn_it: impl FnMut(&Item, &mut Lcg)) {
    for &idx in pop {
        let it = item_instance(r, idx);
        fn_it(&it, r);
    }
    for m in mobs {
        for eq in &m.equip {
            if eq.index != 0 {
                fn_it(eq, r);
            }
        }
        for c in &m.carry {
            if c.index != 0 {
                fn_it(c, r);
            }
        }
    }
}

fn hash_score(h: &mut CharHash, s: &Score) {
    for v in [
        i64::from(s.level),
        i64::from(s.ac),
        i64::from(s.damage),
        i64::from(s.merchant),
        i64::from(s.attack_run),
        i64::from(s.direction),
        i64::from(s.chaos_rate),
        i64::from(s.max_hp),
        i64::from(s.max_mp),
        i64::from(s.hp),
        i64::from(s.mp),
        i64::from(s.str_stat),
        i64::from(s.int_stat),
        i64::from(s.dex_stat),
        i64::from(s.con_stat),
    ] {
        h.int(v);
    }
    for &sp in &s.special {
        h.int(i64::from(sp));
    }
}

fn hash_mob(h: &mut CharHash, m: &Mob) {
    h.bytes(&m.mob_name);
    for v in [
        i64::from(m.clan),
        i64::from(m.merchant),
        i64::from(m.guild),
        i64::from(m.class),
        i64::from(m.rsv),
        i64::from(m.quest),
        i64::from(m.coin),
        m.exp,
        i64::from(m.home_town_x),
        i64::from(m.home_town_y),
    ] {
        h.int(v);
    }
    hash_score(h, &m.base_score);
    hash_score(h, &m.current_score);
    for eq in &m.equip {
        h.bytes(&eq.to_bits().to_le_bytes());
    }
    for c in &m.carry {
        h.bytes(&c.to_bits().to_le_bytes());
    }
    h.int(i64::from(m.learned_skill[0] as i32));
    for v in [
        i64::from(m.magic),
        i64::from(m.score_bonus),
        i64::from(m.special_bonus),
        i64::from(m.skill_bonus),
        i64::from(m.critical),
        i64::from(m.save_mana),
    ] {
        h.int(v);
    }
    for &ss in &m.short_skill {
        h.int(i64::from(ss));
    }
    for v in [i64::from(m.guild_level), i64::from(m.regen_hp), i64::from(m.regen_mp)] {
        h.int(v);
    }
    for &rs in &m.resist {
        h.int(i64::from(rs as i8));
    }
}

fn random_extra(r: &mut Lcg) -> MobExtra {
    let mut buf = [0u8; MOBEXTRA_SIZE];
    for slot in &mut buf {
        *slot = r.range(0, 3) as u8;
    }
    let mut extra = decode_mob_extra(&buf);
    extra.class_master = r.range(0, 5) as i16;
    extra.citizen = r.range(0, 5) as i8;
    extra.fame = r.range(0, 100_000);
    extra.soul = r.range(0, 9) as i8;
    extra.mortal_face = r.range(0, 30) as i16;
    extra.celestial_levels[0] = r.range(0, MAX_LEVEL) as i16;
    extra.celestial_levels[1] = r.range(0, MAX_CLEVEL) as i16;
    extra.celestial_levels[2] = r.range(0, MAX_CLEVEL) as i16;
    extra
}

#[test]
fn characterization_case_item_ability_and_sanc_and_visual_match_golden_hashes() {
    let (items, pop, _, mobs) = load_slice2_game_data();

    let mut r1 = Lcg::new(1);
    let mut h1 = CharHash::new();
    for_each_item(&mut r1, &pop, &mobs, |it, _| {
        for t in (0..256).step_by(3) {
            let tb = t as u8;
            h1.int(i64::from(get_item_ability(it, tb, &items)));
            h1.int(i64::from(get_item_ability_nosanc(it, tb, &items)));
            h1.int(i64::from(get_static_item_ability(it, tb, &items)));
            h1.int(i64::from(get_bonus_item_ability(it, tb, &items)));
            h1.int(i64::from(get_bonus_item_ability_nosanc(it, tb)));
        }
    });
    assert_eq!(h1.0, EXPECTED_ITEM_ABILITY);

    let mut r2 = Lcg::new(2);
    let mut h2 = CharHash::new();
    for_each_item(&mut r2, &pop, &mobs, |it, r2| {
        h2.int(i64::from(get_item_sanc(it)));
        h2.int(i64::from(get_item_sanc_success(it)));
        h2.int(i64::from(get_item_gem(it)));
        h2.int(i64::from(get_growth_rate(it)));
        h2.int(i64::from(get_item_amount(it)));
        let ori = r2.range(0, 2);
        h2.int(i64::from(get_success_rate(it, ori)));
        let money = r2.range(0, 2_000_000_000);
        h2.int(i64::from(need_log(it, money, &items)));
        h2.int(i64::from(get_item_guild(it)));
        h2.int(i64::from(get_item_index(it)));

        let mut a = *it;
        let amt = r2.range(0, 200);
        set_item_amount(&mut a, amt);
        h2.bytes(&a.to_bits().to_le_bytes());

        let mut s = *it;
        // GCC right-to-left: success then sanc.
        let suc = r2.range(0, 255);
        let sanc = r2.range(0, 15);
        h2.int(i64::from(set_item_sanc(&mut s, sanc, suc)));
        h2.bytes(&s.to_bits().to_le_bytes());

        let mut c = *it;
        clear_item(&mut c);
        h2.bytes(&c.to_bits().to_le_bytes());
    });
    assert_eq!(h2.0, EXPECTED_ITEM_SANC_AMOUNT);

    let mut r3 = Lcg::new(3);
    let mut h3 = CharHash::new();
    let mut code = [0u8; 256];
    for_each_item(&mut r3, &pop, &mobs, |it, r3| {
        let mnt = r3.range(0, 1);
        h3.int(i64::from(visual_item_code(it, mnt)));
        h3.int(i64::from(visual_anct_code(it)));
        write_item_code_buf(it, &items, &mut code);
        h3.bytes(&code);
    });
    assert_eq!(h3.0, EXPECTED_VISUAL_CODES);
}

#[test]
fn characterization_case_can_equip_mob_scores_and_current_score_match_golden_hashes() {
    let (items, pop, spells, mobs) = load_slice2_game_data();

    let mut r4 = Lcg::new(4);
    let mut h4 = CharHash::new();
    for m in &mobs {
        for _ in 0..8 {
            let it = random_item(&mut r4, &pop);
            let cls = i32::from(m.equip[0].index);
            let soul_lim = (m.learned_skill[0] & 0x4000_0000) != 0;
            for pos in 0..MAX_EQUIP {
                h4.int(i64::from(can_equip(
                    &it,
                    &m.current_score,
                    pos as i32,
                    cls,
                    &m.equip,
                    cls,
                    soul_lim,
                    &items,
                )));
            }
            // GCC right-to-left: dest_y then dest_x.
            let dy = r4.range(0, 8);
            let dx = r4.range(0, 8);
            match can_carry(&it, &m.carry, dx, dy, &items) {
                Ok(()) => {
                    h4.int(1);
                    h4.int(0);
                }
                Err(e) => {
                    h4.int(0);
                    h4.int(i64::from(e));
                }
            }
        }
        let mut cargo = [Item::empty(); MAX_CARGO];
        for slot in &mut cargo {
            if r4.range(0, 2) != 0 {
                *slot = random_item(&mut r4, &pop);
            }
        }
        let it = random_item(&mut r4, &pop);
        let dy = r4.range(0, (CARGOGRIDY - 1) as i32);
        let dx = r4.range(0, 8);
        h4.int(i64::from(can_cargo(&it, &cargo, dx, dy, &items)));
    }
    assert_eq!(h4.0, EXPECTED_CAN_EQUIP_CARRY);

    let mut r5 = Lcg::new(5);
    let mut h5 = CharHash::new();
    for mob in &mobs {
        let mut m = mob.clone();
        let e = random_extra(&mut r5);
        h5.int(i64::from(get_bonus_skill_point(&mut m, &e, &spells)));
        h5.int(i64::from(get_bonus_score_point(&mut m, &e)));
        h5.int(i64::from(get_hp_mp(&mut m, &e)));
        h5.int(i64::from(get_mob_checksum(&mut m)));
        for t in (0..256).step_by(5) {
            let tb = t as u8;
            h5.int(i64::from(get_mob_ability(&m, tb, &items)));
            h5.int(i64::from(get_max_ability(&m, tb, &items)));
        }
        hash_mob(&mut h5, &m);
    }
    assert_eq!(h5.0, EXPECTED_MOB_SCORES);

    let mut r6 = Lcg::new(6);
    let mut h6 = CharHash::new();
    for mob in &mobs {
        for k in 0..4 {
            let mut m = mob.clone();
            let mut m_soa = mob.clone();
            let e = random_extra(&mut r6);
            let mut aff = [Affect::default(); MAX_AFFECT];
            for slot in &mut aff {
                if k == 0 || r6.range(0, 2) != 0 {
                    continue;
                }
                slot.kind = r6.range(1, 60) as u8;
                slot.level = r6.range(0, 255) as u8;
                slot.value = r6.range(0, 400) as u16;
                slot.time = r6.range(0, 10_000) as u32;
            }
            let is_summon = r6.range(0, 1) != 0;
            let out = get_current_score(&mut m, &aff, &e, is_summon, &items);
            let out_soa = get_current_score_soa(&mut m_soa, &aff, &e, is_summon, &items);
            assert_eq!(m_soa, m);
            assert_eq!(out_soa, out);
            hash_mob(&mut h6, &m);
            for v in [
                out.exp_bonus,
                out.force_mob_damage,
                out.accuracy,
                out.abs_hp,
                out.force_damage,
            ] {
                h6.int(i64::from(v));
            }
        }
    }
    assert_eq!(h6.0, EXPECTED_CURRENT_SCORE);
}
