//! Real-data characterization parity tests against `tests/w2pp_characterization_tests.cpp`.

use std::fs;
use std::path::{Path, PathBuf};

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::MOB_SIZE;
use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::mob_codec::decode_mob;
use tmsrv_core::combat::skill_damage::get_skill_damage;
use tmsrv_core::combat::{
    get_accuracy_rate, get_damage, get_damage_rate, get_double_critical, get_hit_rate, get_mana_spent,
    get_skill_damage_raw, get_speed,
};
use tmsrv_core::strings::{
    EnglishTable, check_hangul, check_valid_string, get_sum, get_sum2, space_to_underbar, underbar_to_space,
};
use tmsrv_core::tables::effects::{EF_AC, EF_DAMAGE, EffectTable};
use tmsrv_core::tables::spell::{SpellTable, load_skill_data_file};
use tmsrv_core::tables::{HitRateTable, MAX_SKILLINDEX};
use tmsrv_core::world::{get_arena, get_distance, get_guild_zone, get_sub_guild, get_village};

const EXPECTED_COMBAT_FORMULAS: u64 = 0xc3f0_4ebb_ee89_2ba9;
const EXPECTED_WORLD: u64 = 0x5617_8979_7a21_3c5e;
const EXPECTED_STRINGS: u64 = 0x3beb_a7e0_89bb_f0b7;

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

    let hdr = fs::read_to_string(repo_root().join("server").join("common").join("ItemEffect.h"))
        .expect("read server/common/ItemEffect.h");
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
